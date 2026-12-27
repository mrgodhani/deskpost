//! Reads raw messages. Nothing a sender puts in one may stop the rest of the
//! mailbox from syncing, so every input produces a result.

use std::time::{SystemTime, UNIX_EPOCH};

use mail_parser::{
    AddressList, DateTime, HeaderForm, MessageParser, MessagePart, MessageRef, PartKind, PartRole,
};
use sortwren_core::model::{Address, IncomingAttachment, Millis};

use crate::authres::{Verifier, one_click_is_authentic};

const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_HTML_BYTES: usize = 10 * 1024 * 1024;
const MAX_PARTS: usize = 2_000;
const MAX_HEADER_VALUES: usize = 20_000;
const MAX_FIELD_CHARS: usize = 2_000;
const MAX_LIST_FIELD_CHARS: usize = 8_000;
const MAX_REFERENCES: usize = 200;
const MAX_FILENAME_CHARS: usize = 150;
const DAY_MS: Millis = 86_400_000;

const TOO_LARGE: &str = "This message is too large to download in full. Sortwren kept the start of its text and left out the attachments. Open it on your mail provider's website to see everything.";

/// A message taken apart. The HTML is raw and must be sanitised before it is
/// shown.
#[derive(Debug, Clone)]
pub struct ParsedMessage {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    /// The address is empty when the message names no sender.
    pub from: Address,
    /// Empty when the message has no Reply-To header.
    pub reply_to: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    /// `None` when neither the Date nor the Received headers can be used.
    pub date: Option<Millis>,
    pub text: String,
    pub html: Option<String>,
    pub list_id: Option<String>,
    pub list_unsubscribe: Option<String>,
    pub list_unsubscribe_post: bool,
    pub attachments: Vec<IncomingAttachment>,
}

pub(crate) fn now_ms() -> Millis {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            Millis::try_from(elapsed.as_millis()).unwrap_or(Millis::MAX)
        })
}

/// Parses a raw message. Never fails: what cannot be read is left empty.
///
/// `list_unsubscribe_post` is always false here, because without knowing which
/// server delivered the message nothing says that its DKIM signature passed.
/// `ImapSession::new_messages` knows, and sets it.
pub fn parse_message(raw: &[u8]) -> ParsedMessage {
    parse_from(raw, None, false)
}

/// `cut_short` says that `raw` is only the start of the message.
pub(crate) fn parse_from(raw: &[u8], verifier: Option<Verifier>, cut_short: bool) -> ParsedMessage {
    // One message that trips a parser bug must not block every sync after it.
    let parsed = std::panic::catch_unwind(|| read(raw, verifier, cut_short)).ok();
    let mut parsed = parsed.flatten().unwrap_or_else(|| unreadable(raw));
    if cut_short {
        parsed.text = if parsed.text.is_empty() {
            TOO_LARGE.to_owned()
        } else {
            format!("[{TOO_LARGE}]\n\n{}", parsed.text)
        };
        parsed.html = parsed
            .html
            .map(|html| format!("<p><strong>{TOO_LARGE}</strong></p>\n{html}"));
    }
    parsed
}

/// The last resort: no headers were found, so show the bytes as text.
fn unreadable(raw: &[u8]) -> ParsedMessage {
    let start = &raw[..raw.len().min(MAX_TEXT_BYTES)];
    ParsedMessage {
        message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        from: nobody(),
        reply_to: Vec::new(),
        to: Vec::new(),
        cc: Vec::new(),
        subject: String::new(),
        date: None,
        text: tidy_text(&String::from_utf8_lossy(start)),
        html: None,
        list_id: None,
        list_unsubscribe: None,
        list_unsubscribe_post: false,
        attachments: Vec::new(),
    }
}

fn read(raw: &[u8], verifier: Option<Verifier>, cut_short: bool) -> Option<ParsedMessage> {
    let message = MessageParser::new()
        .max_parts(MAX_PARTS)
        .max_header_values(MAX_HEADER_VALUES)
        .parse(raw)?;
    let message = message.root();
    let headers = message.headers();

    let html = html_of(message);
    let attachments = if cut_short {
        Vec::new()
    } else {
        message
            .parts()
            .filter(|part| is_attachment(*part))
            .map(|part| attachment(part, html.as_deref()))
            .collect()
    };

    Some(ParsedMessage {
        message_id: headers.message_id().and_then(clean_id),
        in_reply_to: headers
            .in_reply_to()
            .and_then(|ids| ids.iter().find_map(clean_id)),
        references: references(message),
        from: sender(message),
        reply_to: headers.reply_to().into_iter().flat_map(addresses).collect(),
        to: headers.all_to().flat_map(addresses).collect(),
        cc: headers.all_cc().flat_map(addresses).collect(),
        subject: headers.subject().map(one_line).unwrap_or_default(),
        date: date_of(message),
        text: text_of(message),
        html,
        list_id: header_text(message, "List-Id").and_then(|value| list_id(&value)),
        list_unsubscribe: header_text(message, "List-Unsubscribe"),
        list_unsubscribe_post: one_click_is_authentic(&headers, verifier),
        attachments,
    })
}

fn references(message: MessageRef<'_>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for id in message
        .headers()
        .references()
        .into_iter()
        .flat_map(|ids| ids.iter())
        .filter_map(clean_id)
    {
        if !found.contains(&id) {
            found.push(id);
        }
        if found.len() == MAX_REFERENCES {
            break;
        }
    }
    found
}

fn clean_id(id: &str) -> Option<String> {
    let id = id.trim().trim_matches(['<', '>']).trim();
    (!id.is_empty() && id.len() <= MAX_FIELD_CHARS && !id.chars().any(char::is_control))
        .then(|| id.to_owned())
}

fn sender(message: MessageRef<'_>) -> Address {
    let headers = message.headers();
    headers
        .from()
        .into_iter()
        .chain(headers.sender())
        .flat_map(addresses)
        .next()
        .unwrap_or_else(nobody)
}

fn nobody() -> Address {
    Address {
        name: None,
        email: String::new(),
    }
}

fn addresses(list: AddressList<'_>) -> impl Iterator<Item = Address> {
    list.mailboxes().filter_map(|mailbox| {
        let email = one_line(mailbox.address()?);
        if email.is_empty() {
            return None;
        }
        let name = mailbox
            .name()
            .map(one_line)
            .filter(|name| !name.is_empty() && *name != email);
        Some(Address { name, email })
    })
}

/// The Date header, unless it is missing or lies in the future, which would
/// pin the message to the top. Then the time the last server received it.
fn date_of(message: MessageRef<'_>) -> Option<Millis> {
    let latest = now_ms() + DAY_MS;
    let usable = |date: DateTime| {
        let time = date
            .is_valid()
            .then(|| date.to_timestamp())?
            .checked_mul(1000)?;
        (time > 0 && time <= latest).then_some(time)
    };
    let headers = message.headers();
    headers.date().and_then(usable).or_else(|| {
        headers
            .all_received()
            .find_map(|received| received.date().and_then(usable))
    })
}

fn header_text(message: MessageRef<'_>, name: &'static str) -> Option<String> {
    let header = message.headers().get(name)?;
    let raw = String::from_utf8_lossy(header.raw_value()).into_owned();
    let text = if raw.contains("=?") {
        header
            .parse_as(HeaderForm::Text)
            .value()
            .as_text()
            .map_or(raw, str::to_owned)
    } else {
        raw
    };
    let text: String = text
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_LIST_FIELD_CHARS)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// `Weekly news <news.example.com>` identifies the list by its last part.
fn list_id(value: &str) -> Option<String> {
    let id = value
        .rsplit_once('<')
        .and_then(|(_, rest)| rest.split_once('>'))
        .map_or(value, |(id, _)| id)
        .trim();
    (!id.is_empty()).then(|| id.to_ascii_lowercase())
}

fn text_of(message: MessageRef<'_>) -> String {
    let mut text = String::new();
    for part in message.text_bodies() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(cut(&part, MAX_TEXT_BYTES));
        if text.len() >= MAX_TEXT_BYTES {
            break;
        }
    }
    tidy_text(cut(&text, MAX_TEXT_BYTES))
}

/// The HTML version, or nothing if the message was written as plain text.
fn html_of(message: MessageRef<'_>) -> Option<String> {
    if !message
        .html_body()
        .any(|part| matches!(part.kind(), PartKind::Html))
    {
        return None;
    }
    let mut html = String::new();
    for part in message.html_bodies() {
        html.push_str(cut(&part, MAX_HTML_BYTES.saturating_sub(html.len())));
        html.push('\n');
    }
    let html = html.replace('\0', "");
    (!html.trim().is_empty()).then_some(html)
}

fn is_attachment(part: MessagePart<'_>) -> bool {
    match part.role() {
        PartRole::Container => false,
        // Pictures shown between paragraphs are not in the text or the HTML,
        // so they would be lost if they were not listed.
        PartRole::Attachment | PartRole::MediaBody => true,
        PartRole::Dropped => part.attachment_name().is_some(),
        PartRole::TextBody | PartRole::HtmlBody | PartRole::CopiedBody => part.is_attachment(),
    }
}

fn attachment(part: MessagePart<'_>, html: Option<&str>) -> IncomingAttachment {
    let mime_type = mime_type(part);
    let content_id = part.content_id().and_then(clean_id);
    // What counts is whether the HTML shows it. Some apps mark every
    // attachment as inline, and those must still be offered for download.
    let inline = mime_type.starts_with("image/")
        && content_id
            .as_deref()
            .zip(html)
            .is_some_and(|(id, html)| html_shows(html, id));
    let name = match part.nested() {
        Some(nested) => part.attachment_name().map(str::to_owned).or_else(|| {
            nested
                .headers()
                .subject()
                .map(|subject| format!("{subject}.eml"))
        }),
        None => part.attachment_name().map(str::to_owned),
    };
    IncomingAttachment {
        filename: safe_filename(name.as_deref().unwrap_or_default(), &mime_type),
        mime_type,
        content_id,
        inline,
        data: part.decoded().into_owned(),
    }
}

fn html_shows(html: &str, id: &str) -> bool {
    let encoded = id.replace('%', "%25").replace('@', "%40");
    html.match_indices("cid:").any(|(at, prefix)| {
        let rest = &html[at + prefix.len()..];
        rest.starts_with(id) || rest.starts_with(&encoded)
    })
}

fn mime_type(part: MessagePart<'_>) -> String {
    let default = if part.is_message() {
        "message/rfc822"
    } else if part.is_text() {
        "text/plain"
    } else {
        "application/octet-stream"
    };
    part.content_type()
        .and_then(|content| Some(format!("{}/{}", content.ctype(), content.subtype()?)))
        .map(|mime| mime.to_ascii_lowercase())
        .filter(|mime| is_mime_type(mime))
        .unwrap_or_else(|| default.to_owned())
}

pub(crate) fn is_mime_type(value: &str) -> bool {
    let token = |text: &str| {
        !text.is_empty()
            && text.len() <= 100
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b))
    };
    value
        .split_once('/')
        .is_some_and(|(kind, subtype)| token(kind) && token(subtype))
}

/// A name that is safe to show and to save: no folders, no control characters
/// and none of the marks that reverse text to disguise an extension.
pub(crate) fn safe_filename(name: &str, mime_type: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_whitespace() => ' ',
            c => c,
        })
        .filter(|c| !c.is_control() && !is_direction_mark(*c))
        .collect();
    let cleaned = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if cleaned.is_empty() {
        let extension = extension_for(mime_type);
        return format!("attachment{extension}");
    }
    let length = cleaned.chars().count();
    if length <= MAX_FILENAME_CHARS {
        return cleaned.to_owned();
    }
    let extension = cleaned
        .rsplit_once('.')
        .map(|(_, extension)| extension)
        .filter(|extension| extension.chars().count() <= 10)
        .map(|extension| format!(".{extension}"))
        .unwrap_or_default();
    let keep = MAX_FILENAME_CHARS - extension.chars().count();
    let stem: String = cleaned.chars().take(keep).collect();
    format!("{stem}{extension}")
}

fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{061c}')
}

fn extension_for(mime_type: &str) -> &'static str {
    match mime_type {
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "application/pdf" => ".pdf",
        "text/calendar" => ".ics",
        "text/plain" => ".txt",
        "text/html" => ".html",
        "message/rfc822" => ".eml",
        _ => "",
    }
}

fn one_line(text: &str) -> String {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ").chars().take(MAX_FIELD_CHARS).collect()
}

fn tidy_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\0', "")
        .trim_end()
        .to_owned()
}

fn cut(text: &str, max_bytes: usize) -> &str {
    &text[..text.floor_char_boundary(max_bytes)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use sortwren_core::model::{MailProvider, ServerConfig, TlsMode};

    fn address(name: Option<&str>, email: &str) -> Address {
        Address {
            name: name.map(str::to_owned),
            email: email.to_owned(),
        }
    }

    #[test]
    fn reads_an_ordinary_message() {
        let raw = b"Message-ID: <one@studio.example>\r\nIn-Reply-To: <zero@studio.example>\r\nReferences: <root@studio.example>\r\n <zero@studio.example> <root@studio.example>\r\nFrom: =?utf-8?Q?Zo=C3=AB?= <zoe@studio.example>\r\nTo: Team: ada@example.com, \"Lee, Sam\" <sam@example.com>;\r\nCc: kim@example.com\r\nSubject: =?utf-8?B?SMOpbGxv?=\r\nDate: Tue, 2 Jan 2024 10:00:00 +0100\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nCaf=E9 at noon?\r\n--b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"plan.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERg==\r\n--b--\r\n";
        let parsed = parse_message(raw);
        assert_eq!(parsed.message_id.as_deref(), Some("one@studio.example"));
        assert_eq!(parsed.in_reply_to.as_deref(), Some("zero@studio.example"));
        assert_eq!(
            parsed.references,
            ["root@studio.example", "zero@studio.example"]
        );
        assert_eq!(parsed.from, address(Some("Zoë"), "zoe@studio.example"));
        assert_eq!(
            parsed.to,
            [
                address(None, "ada@example.com"),
                address(Some("Lee, Sam"), "sam@example.com")
            ]
        );
        assert_eq!(parsed.cc, [address(None, "kim@example.com")]);
        assert_eq!(parsed.subject, "Héllo");
        assert_eq!(parsed.date, Some(1_704_186_000_000));
        assert_eq!(parsed.text, "Café at noon?");
        assert_eq!(parsed.html, None);
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].filename, "plan.pdf");
        assert_eq!(parsed.attachments[0].mime_type, "application/pdf");
        assert_eq!(parsed.attachments[0].data, b"%PDF");
        assert!(!parsed.attachments[0].inline);
    }

    #[test]
    fn reads_where_answers_should_go() {
        let parsed = parse_message(
            b"From: a@example.com\r\nReply-To: \"The list\" <list@example.com>, b@example.com\r\n\r\nHi",
        );
        assert_eq!(
            parsed.reply_to,
            [
                address(Some("The list"), "list@example.com"),
                address(None, "b@example.com")
            ]
        );
        let plain = parse_message(b"From: a@example.com\r\n\r\nHi");
        assert!(plain.reply_to.is_empty());
    }

    #[test]
    fn html_only_mail_gets_readable_text() {
        let parsed = parse_message(
            b"From: a@example.com\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hello <b>Ada</b></p><script>x()</script>",
        );
        assert!(parsed.text.contains("Hello Ada"), "{}", parsed.text);
        // The store keeps the raw HTML and sanitises it on every read.
        assert!(parsed.html.is_some_and(|html| html.contains("<script>")));
    }

    #[test]
    fn inline_means_shown_by_the_html() {
        let raw = b"From: a@example.com\r\nContent-Type: multipart/related; boundary=b\r\n\r\n--b\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:logo%40x\"><img src='cid:pic@x'>\r\n--b\r\nContent-Type: image/png\r\nContent-ID: <logo@x>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBO\r\n--b\r\nContent-Type: image/png; name=pic.png\r\nContent-ID: <pic@x>\r\nContent-Disposition: attachment\r\n\r\nx\r\n--b\r\nContent-Type: application/pdf; name=terms.pdf\r\nContent-Disposition: inline\r\n\r\nx\r\n--b\r\nContent-Type: image/png; name=photo.png\r\nContent-Disposition: inline\r\n\r\nx\r\n--b--\r\n";
        let parsed = parse_message(raw);
        let summary: Vec<_> = parsed
            .attachments
            .iter()
            .map(|a| (a.filename.as_str(), a.inline))
            .collect();
        assert_eq!(
            summary,
            [
                ("attachment.png", true),
                ("pic.png", true),
                ("terms.pdf", false),
                ("photo.png", false)
            ]
        );
        assert_eq!(parsed.attachments[0].content_id.as_deref(), Some("logo@x"));
    }

    #[test]
    fn a_picture_between_paragraphs_is_kept() {
        let raw = b"From: a@example.com\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nBefore\r\n--b\r\nContent-Type: image/jpeg; name=site.jpg\r\nContent-Disposition: inline\r\n\r\njpeg\r\n--b\r\nContent-Type: text/plain\r\n\r\nAfter\r\n--b--\r\n";
        let parsed = parse_message(raw);
        assert!(parsed.text.contains("Before") && parsed.text.contains("After"));
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].filename, "site.jpg");
    }

    #[test]
    fn a_forwarded_message_becomes_an_eml_file() {
        let raw = b"From: a@example.com\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nSee attached\r\n--b\r\nContent-Type: message/rfc822\r\n\r\nFrom: c@example.com\r\nSubject: Budget/2024\r\n\r\nInner text\r\n--b--\r\n";
        let parsed = parse_message(raw);
        assert_eq!(parsed.text, "See attached");
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].filename, "Budget_2024.eml");
        let data = String::from_utf8_lossy(&parsed.attachments[0].data).into_owned();
        assert!(data.contains("Inner text"), "{data}");
    }

    #[test]
    fn list_headers_are_read_but_one_click_needs_a_known_server() {
        let raw = "Authentication-Results: mx.google.com; dkim=pass header.d=news.example\r\nDKIM-Signature: d=news.example; h=from:list-unsubscribe:list-unsubscribe-post; b=x\r\nFrom: n@news.example\r\nList-Id: Weekly <Weekly.News.Example>\r\nList-Unsubscribe: <https://news.example/u/1>,\r\n <mailto:u@news.example>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n\r\nHi";
        let parsed = parse_message(raw.as_bytes());
        assert_eq!(parsed.list_id.as_deref(), Some("weekly.news.example"));
        assert_eq!(
            parsed.list_unsubscribe.as_deref(),
            Some("<https://news.example/u/1>, <mailto:u@news.example>")
        );
        assert!(!parsed.list_unsubscribe_post);
        let gmail = Verifier::for_server(&ServerConfig {
            host: "imap.gmail.com".into(),
            port: 993,
            tls: TlsMode::Implicit,
        });
        assert!(parse_from(raw.as_bytes(), gmail, false).list_unsubscribe_post);
        assert_eq!(
            crate::provider_for_email("a@gmail.com"),
            MailProvider::Gmail
        );
    }

    #[test]
    fn a_wrong_date_falls_back_to_when_it_was_received() {
        let received = "Received: from a by b.example; Tue, 2 Jan 2024 09:00:00 +0000\r\n";
        for date in [
            "Date: Fri, 1 Jan 2100 00:00:00 +0000\r\n",
            "Date: nonsense\r\n",
            "",
        ] {
            let raw = format!("{received}{date}From: a@example.com\r\n\r\nHi");
            assert_eq!(
                parse_message(raw.as_bytes()).date,
                Some(1_704_186_000_000),
                "{date}"
            );
        }
        assert_eq!(parse_message(b"From: a@example.com\r\n\r\nHi").date, None);
    }

    #[test]
    fn damaged_messages_still_give_what_they_have() {
        for raw in [
            &b""[..],
            b"\0\0\0",
            b"\xff\xfe\xfd",
            b"\r\n",
            b"Subject",
            b"Content-Type: multipart/mixed\r\n\r\n--x",
            b"Content-Type: multipart/mixed; boundary=\"\"\r\n\r\n----\r\n",
            b"From: <<<>>>\r\nTo: ,,,;:\r\nDate: 99 Foo 0000\r\n\r\n",
        ] {
            let _ = parse_message(raw);
        }
        assert_eq!(
            parse_message(b"no headers at all, just words").text,
            "no headers at all, just words"
        );

        let cut_off = parse_message(
            b"From: a@example.com\r\nSubject: Cut\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nStill here\r\n--b\r\nContent-Type: application/zip; name=a.zip\r\nContent-Transfer-Encoding: base64\r\n\r\nUEsD",
        );
        assert_eq!(cut_off.subject, "Cut");
        assert_eq!(cut_off.text, "Still here");
        assert_eq!(cut_off.attachments.len(), 1);

        let odd_charset = parse_message(
            b"From: a@example.com\r\nContent-Type: text/plain; charset=made-up\r\n\r\nplain \xff text",
        );
        assert!(odd_charset.text.starts_with("plain "));
        let shift_jis = parse_message(
            b"From: a@example.com\r\nContent-Type: text/plain; charset=shift_jis\r\n\r\n\x93\xfa\x96\x7b",
        );
        assert_eq!(shift_jis.text, "日本");
    }

    #[test]
    fn every_cut_and_every_flipped_byte_is_survivable() {
        let raw = b"From: \"A\" <a@example.com>\r\nSubject: =?utf-8?B?SMOp?=\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/html; charset=utf-7\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<p>=C3=A9</p>\r\n--b\r\nContent-Type: message/rfc822\r\nContent-Transfer-Encoding: base64\r\n\r\nRnJvbTogYQ0KDQpi\r\n--b--\r\n";
        for end in 0..raw.len() {
            assert!(
                read(&raw[..end], None, false).is_some() || end < 80,
                "{end}"
            );
        }
        for at in 0..raw.len() {
            for byte in [0u8, b'\n', b'"', b'=', 0xff] {
                let mut damaged = raw.to_vec();
                damaged[at] = byte;
                let _ = read(&damaged, None, false);
            }
        }
    }

    #[test]
    fn hostile_structure_stays_within_limits() {
        let mut nested = String::from("From: a@example.com\r\n");
        for level in 0..500 {
            nested.push_str(&format!(
                "Content-Type: multipart/mixed; boundary=b{level}\r\n\r\n--b{level}\r\n"
            ));
        }
        let _ = parse_message(nested.as_bytes());

        let mut many = String::from(
            "From: a@example.com\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n",
        );
        for _ in 0..10_000 {
            many.push_str("--b\r\nContent-Type: image/png\r\n\r\nx\r\n");
        }
        assert!(parse_message(many.as_bytes()).attachments.len() <= MAX_PARTS);

        let huge = format!(
            "From: a@example.com\r\nSubject: {}\r\n\r\n{}",
            "s".repeat(100_000),
            "é".repeat(3 * 1024 * 1024)
        );
        let parsed = parse_message(huge.as_bytes());
        assert_eq!(parsed.subject.chars().count(), MAX_FIELD_CHARS);
        assert!(parsed.text.len() <= MAX_TEXT_BYTES);
        assert!(parsed.text.ends_with('é'));
    }

    #[test]
    fn a_partly_downloaded_message_says_so_and_has_no_broken_files() {
        let raw = b"From: a@example.com\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHello\r\n--b\r\nContent-Type: application/zip; name=a.zip\r\n\r\nPK";
        let parsed = parse_from(raw, None, true);
        assert!(parsed.text.contains("too large"));
        assert!(parsed.text.ends_with("Hello"));
        assert!(parsed.attachments.is_empty());
    }

    #[test]
    fn filenames_are_made_safe() {
        for (name, expected) in [
            ("../../etc/passwd", "_.._etc_passwd"),
            ("C:\\temp\\a.exe", "C__temp_a.exe"),
            ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
            ("two\r\nlines.txt", "two  lines.txt"),
            ("...", "attachment.pdf"),
            ("", "attachment.pdf"),
        ] {
            assert_eq!(safe_filename(name, "application/pdf"), expected, "{name:?}");
        }
        let long = safe_filename(&format!("{}.docx", "x".repeat(500)), "a/b");
        assert_eq!(long.chars().count(), MAX_FILENAME_CHARS);
        assert!(long.ends_with(".docx"));
    }

    #[test]
    fn addresses_cannot_carry_line_breaks() {
        let parsed = parse_message(
            b"From: =?utf-8?Q?Ada=0D=0ABcc:_x@example.com?= <a@example.com>\r\nSubject: =?utf-8?Q?one=0D=0Atwo?=\r\n\r\nHi",
        );
        assert_eq!(parsed.subject, "one two");
        let name = parsed.from.name.unwrap_or_default();
        assert!(!name.contains(['\r', '\n']), "{name:?}");
    }
}
