//! Small text helpers shared by ingest, sorting and rendering.

use crate::model::{Address, IncomingMessage};

/// Lower-case, trimmed address used for comparisons.
pub(crate) fn email_key(email: &str) -> String {
    email.trim().trim_matches(['<', '>']).to_lowercase()
}

pub(crate) fn domain_of(email: &str) -> &str {
    email.rsplit_once('@').map_or("", |(_, domain)| domain)
}

pub(crate) fn local_part(email: &str) -> &str {
    email.rsplit_once('@').map_or(email, |(local, _)| local)
}

/// A Message-ID without brackets or spaces, or `None` when it is blank.
pub(crate) fn normalise_id(id: &str) -> Option<String> {
    let id: String = id
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect();
    (!id.is_empty()).then_some(id)
}

/// The key a message is matched on. Mail without a Message-ID gets a
/// fingerprint of its content, so a second download does not duplicate it.
pub(crate) fn match_key(message: &IncomingMessage) -> String {
    if let Some(id) = message.message_id.as_deref().and_then(normalise_id) {
        return format!("id:{id}");
    }
    let mut hash = Fnv::new();
    for part in [
        message.from.email.as_str(),
        message.subject.as_str(),
        message.text.as_str(),
        message.html.as_deref().unwrap_or_default(),
    ] {
        hash.write(part.as_bytes());
        hash.write(&[0]);
    }
    format!("fp:{}:{:016x}", message.date, hash.0)
}

/// FNV-1a. Stored on disk, so it must not change between Rust releases the way
/// the standard hasher may.
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

/// The first readable line or two, without quoted text.
pub(crate) fn snippet(text: &str) -> String {
    let mut out = String::new();
    let words = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('>'))
        .flat_map(str::split_whitespace);
    for word in words {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.len() > 800 {
            break;
        }
    }
    truncate_chars(&out, 200)
}

/// A name that is safe to show and to save: no path, no control characters and
/// no direction overrides that disguise the extension.
pub(crate) fn safe_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = base
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .collect();
    let clean = clean.trim().trim_start_matches('.').trim_end_matches('.');
    if clean.is_empty() {
        "attachment".to_owned()
    } else if clean.chars().count() > 200 {
        // Keep the end, because that is where the file type is.
        let skip = clean.chars().count() - 200;
        clean.chars().skip(skip).collect()
    } else {
        clean.to_owned()
    }
}

/// "Name address" for every address, for the search index.
pub(crate) fn searchable<'a>(addresses: impl IntoIterator<Item = &'a Address>) -> String {
    let mut out = String::new();
    for address in addresses {
        for part in [address.name.as_deref().unwrap_or_default(), &address.email] {
            if !part.is_empty() {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(part);
            }
        }
    }
    out
}

pub(crate) fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_lose_brackets_and_blank_ids_are_none() {
        assert_eq!(
            normalise_id(" <a@x.example> ").as_deref(),
            Some("a@x.example")
        );
        assert_eq!(normalise_id("a@x.example").as_deref(), Some("a@x.example"));
        assert_eq!(normalise_id(" <> "), None);
    }

    #[test]
    fn filenames_cannot_escape_or_disguise_themselves() {
        assert_eq!(safe_filename("../../etc/passwd"), "passwd");
        assert_eq!(safe_filename("C:\\Users\\x\\report.pdf"), "report.pdf");
        assert_eq!(safe_filename("invoice\u{202e}fdp.exe"), "invoicefdp.exe");
        assert_eq!(safe_filename("..."), "attachment");
        assert_eq!(safe_filename(""), "attachment");
        let long = format!("{}.pdf", "a".repeat(400));
        assert!(safe_filename(&long).ends_with(".pdf"));
        assert_eq!(safe_filename(&long).chars().count(), 200);
    }

    #[test]
    fn snippets_skip_quotes_and_respect_character_boundaries() {
        assert_eq!(snippet("Hello\n> old text\n  there"), "Hello there");
        let long = snippet(&"é".repeat(500));
        assert_eq!(long.chars().count(), 201);
        assert_eq!(snippet(""), "");
    }
}
