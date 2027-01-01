//! Builds outgoing messages.

use std::path::Path;

use deskpost_core::model::{Address, AppError, Draft, DraftAttachment, DraftKind, Millis};
use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as BuilderAddress;
use mail_builder::headers::date::Date;
use mail_builder::headers::message_id::MessageId;
use mail_parser::DateTime;
use tokio::io::AsyncReadExt;

use crate::parse::{is_mime_type, safe_filename};

/// Gmail and Outlook refuse messages over 25 MB. Encoding adds a third to the
/// size of attachments, so this is the most that can get through.
const MAX_ATTACHMENT_BYTES: u64 = 18 * 1024 * 1024;
/// Keeps the References header within what mail servers accept.
const MAX_REFERENCES: usize = 30;

/// Everything needed to write one message.
#[derive(Debug, Clone)]
pub struct ComposeInput {
    pub from: Address,
    /// `draft.body` holds only what the user wrote. The signature and the
    /// quoted original are added here.
    pub draft: Draft,
    /// Plain text to put below the body. Leave it empty if the body already
    /// contains it.
    pub signature: String,
    /// The message being answered or forwarded.
    pub source: Option<ReplySource>,
    /// The contents of `draft.attachments`, from `load_attachments`, and for a
    /// forward the attachments of the original.
    pub attachments: Vec<OutgoingAttachment>,
    pub date: Millis,
}

/// The message being answered or forwarded.
#[derive(Debug, Clone)]
pub struct ReplySource {
    pub message_id: Option<String>,
    pub references: Vec<String>,
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub date: Millis,
    pub subject: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct OutgoingAttachment {
    pub filename: String,
    pub mime_type: String,
    pub data: Vec<u8>,
}

/// Reads the files the user attached.
pub async fn load_attachments(
    attachments: &[DraftAttachment],
) -> Result<Vec<OutgoingAttachment>, AppError> {
    let mut loaded = Vec::with_capacity(attachments.len());
    let mut total = 0u64;
    for attachment in attachments {
        let filename = safe_filename(&attachment.filename, "");
        let unreadable = |_| {
            AppError::new(
                "attachment_unreadable",
                format!(
                    "Could not read the attachment {filename}. It may have been moved or deleted. Attach it again, then send."
                ),
            )
        };
        let file = tokio::fs::File::open(Path::new(&attachment.path))
            .await
            .map_err(unreadable)?;
        if !file.metadata().await.map_err(unreadable)?.is_file() {
            return Err(AppError::new(
                "attachment_unreadable",
                format!(
                    "{filename} is not a file, so it cannot be attached. Attach a file, or a zip of the folder."
                ),
            ));
        }
        let allowed = MAX_ATTACHMENT_BYTES - total;
        let mut data = Vec::new();
        let read = file
            .take(allowed + 1)
            .read_to_end(&mut data)
            .await
            .map_err(unreadable)?;
        if read as u64 > allowed {
            return Err(too_large());
        }
        total += read as u64;
        loaded.push(OutgoingAttachment {
            mime_type: mime_type_for(&filename).to_owned(),
            filename,
            data,
        });
    }
    Ok(loaded)
}

fn too_large() -> AppError {
    AppError::new(
        "attachments_too_large",
        "The attachments add up to more than 18 MB, which most mail servers refuse. Remove some, or share them with a link instead.",
    )
}

/// Builds the complete message, ready to send and to file under Sent. Bcc
/// recipients are left out; `send` passes them to the server separately.
pub fn compose(input: &ComposeInput) -> Result<Vec<u8>, AppError> {
    let draft = &input.draft;
    let attached: usize = input.attachments.iter().map(|file| file.data.len()).sum();
    if attached as u64 > MAX_ATTACHMENT_BYTES {
        return Err(too_large());
    }
    let from = clean_address(&input.from)?;
    let domain = from
        .email
        .rsplit_once('@')
        .map(|(_, domain)| domain.to_owned())
        .unwrap_or_default();

    let mut message = MessageBuilder::new()
        .from(builder_address(from))
        .subject(one_line(&draft.subject))
        .date(Date::new(input.date / 1000))
        .message_id(format!("{}@{domain}", random_id()?));
    // Checked here as well as in `send`, so a bad address stops the message
    // before anything leaves the computer.
    for address in &draft.bcc {
        clean_address(address)?;
    }
    if !draft.to.is_empty() {
        message = message.to(address_list(&draft.to)?);
    }
    if !draft.cc.is_empty() {
        message = message.cc(address_list(&draft.cc)?);
    }

    if matches!(draft.kind, DraftKind::Reply | DraftKind::ReplyAll)
        && let Some(source) = &input.source
        && let Some(parent) = source.message_id.as_deref().and_then(clean_id)
    {
        message = message
            .references(MessageId::new_list(references(source, &parent).into_iter()))
            .in_reply_to(parent);
    }

    let mut body = draft.body.replace("\r\n", "\n").trim_end().to_owned();
    if !input.signature.trim().is_empty() {
        body.push_str("\n\n-- \n");
        body.push_str(input.signature.replace("\r\n", "\n").trim_end());
    }
    if let Some(quote) = input
        .source
        .as_ref()
        .and_then(|source| quoted_original(draft.kind, source))
    {
        body.push_str("\n\n");
        body.push_str(&quote);
    }
    body.push('\n');
    message = message.text_body(body.replace('\0', ""));

    for file in &input.attachments {
        let mime_type = file.mime_type.trim().to_ascii_lowercase();
        // Containers may not be base64-encoded, so they go as plain files.
        let container = mime_type.starts_with("multipart/") || mime_type.starts_with("message/");
        let mime_type = if is_mime_type(&mime_type) && !container {
            mime_type
        } else {
            "application/octet-stream".to_owned()
        };
        message = message.attachment(
            mime_type,
            safe_filename(&file.filename, &file.mime_type),
            file.data.as_slice(),
        );
    }

    message.write_to_vec().map_err(|_| {
        AppError::new(
            "compose_failed",
            "The message could not be put together. Your draft is safe. Remove any attachments and try again.",
        )
    })
}

/// The text added below a reply or forward, for showing in the editor. New
/// messages have none.
pub fn quoted_original(kind: DraftKind, source: &ReplySource) -> Option<String> {
    let sender = readable(&source.from);
    let when = readable_date(source.date);
    match kind {
        DraftKind::New => None,
        DraftKind::Reply | DraftKind::ReplyAll => {
            let mut quote = format!("On {when}, {sender} wrote:\n");
            for line in source.text.trim_end().lines() {
                quote.push_str(match line.chars().next() {
                    Some('>') => ">",
                    Some(_) => "> ",
                    None => ">",
                });
                quote.push_str(line);
                quote.push('\n');
            }
            Some(quote.trim_end().to_owned())
        }
        DraftKind::Forward => {
            let list = |addresses: &[Address]| {
                addresses
                    .iter()
                    .map(readable)
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let mut quote = format!(
                "---------- Forwarded message ----------\nFrom: {sender}\nDate: {when}\nSubject: {}\n",
                one_line(&source.subject)
            );
            if !source.to.is_empty() {
                quote.push_str(&format!("To: {}\n", list(&source.to)));
            }
            if !source.cc.is_empty() {
                quote.push_str(&format!("Cc: {}\n", list(&source.cc)));
            }
            quote.push('\n');
            quote.push_str(source.text.trim_end());
            Some(quote)
        }
    }
}

fn readable(address: &Address) -> String {
    let email = one_line(&address.email);
    match address.name.as_deref().map(one_line) {
        Some(name) if !name.is_empty() => format!("{name} <{email}>"),
        _ => email,
    }
}

fn readable_date(time: Millis) -> String {
    let date = DateTime::from_timestamp((time / 1000).max(0));
    let month = mail_parser::MONTH
        .get(usize::from(date.month).saturating_sub(1))
        .copied()
        .unwrap_or("Jan");
    format!(
        "{} {month} {} at {:02}:{:02} UTC",
        date.day, date.year, date.hour, date.minute
    )
}

/// The thread so far, ending with the message being answered. A long thread
/// keeps its first message and the most recent ones, as RFC 5537 suggests.
fn references(source: &ReplySource, parent: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in source.references.iter().filter_map(|id| clean_id(id)) {
        if id != parent && !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.len() >= MAX_REFERENCES {
        ids.drain(1..ids.len() + 2 - MAX_REFERENCES);
    }
    ids.push(parent.to_owned());
    ids
}

fn clean_id(id: &str) -> Option<String> {
    let id = id.trim().trim_matches(['<', '>']);
    let valid = !id.is_empty()
        && id.len() <= 900
        && id
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'<' && b != b'>');
    valid.then(|| id.to_owned())
}

pub(crate) fn no_randomness() -> AppError {
    AppError::retryable(
        "no_randomness",
        "This computer could not supply random numbers, which Deskpost needs for safety. Restart the computer and try again.",
    )
}

fn random_id() -> Result<String, AppError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| no_randomness())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Checks an address and puts it in the form servers accept, with any
/// international domain in its ASCII spelling.
pub(crate) fn clean_address(address: &Address) -> Result<Address, AppError> {
    let email = address.email.trim();
    let invalid = || {
        AppError::new(
            "bad_address",
            if email.is_empty() {
                "One of the addresses is empty. Remove it or fill it in, then try again.".to_owned()
            } else {
                format!(
                    "{} is not a valid email address. Correct it, then try again.",
                    one_line(email)
                )
            },
        )
    };
    let (local, domain) = email.rsplit_once('@').ok_or_else(invalid)?;
    let domain = if domain.is_ascii() {
        domain.to_owned()
    } else {
        match url::Host::parse(domain) {
            Ok(url::Host::Domain(domain)) => domain,
            _ => return Err(invalid()),
        }
    };
    let email = format!("{local}@{domain}");
    if email.len() > 320
        || email.chars().any(|c| c.is_control() || c.is_whitespace())
        || email.contains(['<', '>', ',', ';'])
        || email.parse::<lettre::Address>().is_err()
    {
        return Err(invalid());
    }
    let name = address
        .name
        .as_deref()
        .map(one_line)
        .filter(|name| !name.is_empty());
    Ok(Address { name, email })
}

fn builder_address(address: Address) -> BuilderAddress<'static> {
    BuilderAddress::new_address(address.name, address.email)
}

fn address_list(addresses: &[Address]) -> Result<BuilderAddress<'static>, AppError> {
    let list = addresses
        .iter()
        .map(|address| clean_address(address).map(builder_address))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(BuilderAddress::new_list(list))
}

/// Folds line breaks and control characters into spaces, so text can never
/// start a new header.
fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn mime_type_for(filename: &str) -> &'static str {
    let extension = filename
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "ics" => "text/calendar",
        "json" => "application/json",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::parse_message;

    pub fn address(name: &str, email: &str) -> Address {
        Address {
            name: (!name.is_empty()).then(|| name.to_owned()),
            email: email.to_owned(),
        }
    }

    pub fn draft(kind: DraftKind) -> Draft {
        Draft {
            id: 1,
            account_id: "a1".into(),
            to: vec![address("Zoë Lind", "zoe@studio.example")],
            cc: vec![],
            bcc: vec![],
            subject: "Re: Café plans".into(),
            body: "See you at noon.".into(),
            source_message_id: None,
            kind,
            attachments: vec![],
            updated_at: 0,
            written_by: None,
        }
    }

    pub fn input(kind: DraftKind) -> ComposeInput {
        ComposeInput {
            from: address("Ada Example", "ada@example.com"),
            draft: draft(kind),
            signature: String::new(),
            source: (kind != DraftKind::New).then(|| ReplySource {
                message_id: Some("two@studio.example".into()),
                references: vec!["one@studio.example".into()],
                from: address("Zoë Lind", "zoe@studio.example"),
                to: vec![address("", "ada@example.com")],
                cc: vec![],
                date: 1_704_186_000_000,
                subject: "Café plans".into(),
                text: "Lunch?\n\n> earlier\nZoë".into(),
            }),
            attachments: vec![],
            date: 1_704_189_600_000,
        }
    }

    fn header_block(raw: &[u8]) -> String {
        let raw = String::from_utf8(raw.to_vec()).unwrap();
        raw.split("\r\n\r\n").next().unwrap().to_owned()
    }

    #[test]
    fn a_reply_joins_the_thread_and_quotes_the_original() {
        let raw = compose(&input(DraftKind::Reply)).unwrap();
        let parsed = parse_message(&raw);
        assert_eq!(parsed.in_reply_to.as_deref(), Some("two@studio.example"));
        assert_eq!(
            parsed.references,
            ["one@studio.example", "two@studio.example"]
        );
        assert_eq!(parsed.subject, "Re: Café plans");
        assert_eq!(parsed.to[0].name.as_deref(), Some("Zoë Lind"));
        assert_eq!(parsed.date, Some(1_704_189_600_000));
        assert_eq!(
            parsed.text,
            "See you at noon.\n\nOn 2 Jan 2024 at 09:00 UTC, Zoë Lind <zoe@studio.example> wrote:\n> Lunch?\n>\n>> earlier\n> Zoë"
        );
    }

    #[test]
    fn a_forward_starts_a_new_thread_and_carries_the_files() {
        let mut input = input(DraftKind::Forward);
        input.attachments = vec![
            OutgoingAttachment {
                filename: "Übersicht.pdf".into(),
                mime_type: "application/pdf".into(),
                data: b"%PDF\r\n\0binary".to_vec(),
            },
            OutgoingAttachment {
                filename: "inner.eml".into(),
                mime_type: "message/rfc822".into(),
                data: b"From: x@example.com\n\nhi".to_vec(),
            },
        ];
        let parsed = parse_message(&compose(&input).unwrap());
        assert_eq!(parsed.in_reply_to, None);
        assert!(parsed.references.is_empty());
        assert!(parsed.text.contains(
            "---------- Forwarded message ----------\nFrom: Zoë Lind <zoe@studio.example>\nDate: 2 Jan 2024 at 09:00 UTC\nSubject: Café plans\nTo: ada@example.com\n\nLunch?"
        ));
        assert_eq!(parsed.attachments.len(), 2);
        assert_eq!(parsed.attachments[0].filename, "Übersicht.pdf");
        assert_eq!(parsed.attachments[0].data, b"%PDF\r\n\0binary");
        assert_eq!(parsed.attachments[1].data, b"From: x@example.com\n\nhi");
        assert_eq!(parsed.attachments[1].mime_type, "application/octet-stream");
    }

    /// The names of all headers, also of the parts, in small letters.
    fn header_names(raw: &[u8]) -> Vec<String> {
        let message = mail_parser::MessageParser::new().parse(raw).unwrap();
        message
            .parts()
            .flat_map(|part| part.headers())
            .map(|header| header.name().as_str().to_lowercase())
            .collect()
    }

    /// Looks at the names only: a random ID or boundary may have "bcc" in it.
    #[test]
    fn bcc_is_never_written() {
        let mut input = input(DraftKind::New);
        input.draft.bcc = vec![address("Hidden", "secret@example.com")];
        input.attachments = vec![OutgoingAttachment {
            filename: "a.txt".into(),
            mime_type: "text/plain".into(),
            data: b"hello".to_vec(),
        }];
        let raw = compose(&input).unwrap();
        let names = header_names(&raw);
        // Those of the message and of both parts were looked at.
        assert!(names.contains(&"to".to_owned()), "{names:?}");
        let types = names.iter().filter(|name| *name == "content-type");
        assert_eq!(types.count(), 3, "{names:?}");
        assert!(!names.iter().any(|name| name.contains("bcc")), "{names:?}");
        let raw = String::from_utf8(raw).unwrap();
        assert!(!raw.contains("secret@example.com"));
        assert!(!raw.contains("Hidden"));
    }

    #[test]
    fn no_field_can_add_a_header() {
        let evil = "x\r\nBcc: evil@example.com\r\n\r\nbody";
        let mut input = input(DraftKind::Reply);
        input.draft.subject = evil.into();
        input.from.name = Some(evil.into());
        input.draft.to[0].name = Some(evil.into());
        input.attachments = vec![OutgoingAttachment {
            filename: evil.into(),
            mime_type: evil.into(),
            data: vec![1],
        }];
        let source = input.source.as_mut().unwrap();
        source.message_id = Some("ok@example.com".into());
        source.references = vec![evil.into(), "a b@example.com".into()];
        let raw = compose(&input).unwrap();
        for line in String::from_utf8_lossy(&raw).lines() {
            assert!(!line.to_lowercase().starts_with("bcc"), "{line}");
        }
        let parsed = parse_message(&raw);
        assert_eq!(parsed.references, ["ok@example.com"]);
        assert_eq!(parsed.to.len(), 1);

        for email in [
            "a@example.com\r\nBcc: evil@example.com",
            "a@example.com>, <evil@example.com",
            "a@example.com, evil@example.com",
            "no-at-sign",
            "",
            "a b@example.com",
            "@example.com",
        ] {
            let mut input = self::input(DraftKind::New);
            input.draft.cc = vec![address("", email)];
            assert_eq!(compose(&input).unwrap_err().code, "bad_address", "{email}");
            input.draft.cc = vec![];
            input.draft.bcc = vec![address("", email)];
            assert_eq!(compose(&input).unwrap_err().code, "bad_address", "{email}");
        }
    }

    #[test]
    fn the_message_id_is_random_and_names_only_the_mail_domain() {
        let first = parse_message(&compose(&input(DraftKind::New)).unwrap());
        let second = parse_message(&compose(&input(DraftKind::New)).unwrap());
        let id = first.message_id.unwrap();
        assert!(id.ends_with("@example.com"), "{id}");
        assert_eq!(id.len(), 32 + "@example.com".len());
        assert_ne!(Some(id), second.message_id);
        let headers = header_block(&compose(&input(DraftKind::New)).unwrap()).to_lowercase();
        for revealing in ["user-agent", "x-mailer", "received"] {
            assert!(!headers.contains(revealing));
        }
    }

    #[test]
    fn international_domains_are_spelled_in_ascii() {
        let mut input = input(DraftKind::New);
        input.draft.to = vec![address("", "info@bücher.example")];
        let raw = compose(&input).unwrap();
        assert!(raw.is_ascii());
        assert_eq!(
            parse_message(&raw).to[0].email,
            "info@xn--bcher-kva.example"
        );
    }

    #[test]
    fn long_threads_keep_the_start_and_the_end() {
        let mut source = input(DraftKind::Reply).source.unwrap();
        source.references = (0..100).map(|n| format!("m{n}@example.com")).collect();
        let ids = references(&source, "last@example.com");
        assert_eq!(ids.len(), MAX_REFERENCES);
        assert_eq!(ids[0], "m0@example.com");
        assert_eq!(ids[MAX_REFERENCES - 2], "m99@example.com");
        assert_eq!(ids[MAX_REFERENCES - 1], "last@example.com");
    }

    #[test]
    fn a_reply_to_a_message_without_an_id_has_no_thread_headers() {
        let mut input = input(DraftKind::ReplyAll);
        input.source.as_mut().unwrap().message_id = None;
        let parsed = parse_message(&compose(&input).unwrap());
        assert_eq!(parsed.in_reply_to, None);
        assert!(parsed.references.is_empty());
        assert!(parsed.text.contains("wrote:"));
    }

    #[test]
    fn the_signature_sits_between_body_and_quote() {
        let mut input = input(DraftKind::Reply);
        input.signature = "Ada\r\nExample Studio".into();
        let text = parse_message(&compose(&input).unwrap()).text;
        assert!(
            text.starts_with("See you at noon.\n\n-- \nAda\nExample Studio\n\nOn 2 Jan"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn attachments_are_read_checked_and_capped() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.txt");
        std::fs::write(&path, "hello").unwrap();
        let attach = |path: &Path, filename: &str| DraftAttachment {
            path: path.to_string_lossy().into_owned(),
            filename: filename.into(),
            size: 0,
        };
        let loaded = load_attachments(&[attach(&path, "../notes.txt")])
            .await
            .unwrap();
        assert_eq!(loaded[0].data, b"hello");
        assert_eq!(loaded[0].mime_type, "text/plain");
        assert!(!loaded[0].filename.contains('/'));

        let missing = load_attachments(&[attach(&folder.path().join("gone"), "gone.txt")]).await;
        let missing = missing.unwrap_err();
        assert_eq!(missing.code, "attachment_unreadable");
        assert!(missing.message.contains("gone.txt"));
        let directory = load_attachments(&[attach(folder.path(), "folder")]).await;
        assert_eq!(directory.unwrap_err().code, "attachment_unreadable");

        let big = folder.path().join("big.bin");
        std::fs::File::create(&big)
            .unwrap()
            .set_len(MAX_ATTACHMENT_BYTES)
            .unwrap();
        let over = load_attachments(&[attach(&big, "big.bin"), attach(&path, "a.txt")]).await;
        assert_eq!(over.unwrap_err().code, "attachments_too_large");
    }
}
