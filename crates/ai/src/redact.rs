//! Replaces details with placeholders before a request is built. Email
//! addresses and phone numbers are replaced if the user wants that, what
//! `sensitive` finds is replaced always. Some are put back into the answer on
//! this computer. Phone numbers have no reliable grammar, so numbers are
//! replaced only when their shape or the words before them say "phone".

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use sortwren_core::model::{Hidden, HiddenKind};

use crate::sensitive;

pub(crate) fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("fixed pattern, covered by tests")
}

/// What each placeholder is called, in the order of the preview.
const NAMES: [(HiddenKind, &str); 9] = [
    (HiddenKind::Email, "email"),
    (HiddenKind::Phone, "phone"),
    (HiddenKind::Card, "card number"),
    (HiddenKind::BankAccount, "bank account"),
    (HiddenKind::IdentityNumber, "identity number"),
    (HiddenKind::BirthDate, "date of birth"),
    (HiddenKind::Password, "password"),
    (HiddenKind::Key, "key"),
    (HiddenKind::SignInCode, "sign-in code"),
];

/// Stands in for the end of a link. It has no number, as nothing refers to it.
const LINK_DETAILS: &str = "[link details hidden]";

static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    let names = NAMES
        .map(|(_, name)| name.replace(' ', r"[ \u{a0}]"))
        .join("|");
    pattern(&format!(r"(?i)\[({names})[ \u{{a0}}](\d{{1,6}})\]"))
});

/// Text in a mail that a model could take for a placeholder.
static LOOKALIKE: LazyLock<Regex> = LazyLock::new(|| {
    let names = NAMES.map(|(_, name)| name.replace(' ', r"\s+")).join("|");
    pattern(&format!(
        r"(?i)\[(\s*(?:(?:{names})\s*\d+|link\s+details\s+hidden)\s*)\]"
    ))
});

fn name(kind: HiddenKind) -> &'static str {
    let name = NAMES.iter().find(|(k, _)| *k == kind);
    name.expect("every kind has a name").1
}

fn kind(name: &str) -> Option<HiddenKind> {
    let name = name.replace('\u{a0}', " ").to_lowercase();
    NAMES
        .iter()
        .find(|(_, n)| *n == name)
        .map(|(kind, _)| *kind)
}

/// Whether the answer gets the real value back. Never a secret: a mail could
/// trick the model into placing it in a draft. A bank account is made to be
/// shared, and a reply about a payment is of little use without it.
fn put_back(kind: HiddenKind) -> bool {
    matches!(
        kind,
        HiddenKind::Email | HiddenKind::Phone | HiddenKind::BankAccount
    )
}

static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)[\p{L}\p{N}_](?:[\p{L}\p{N}\p{M}._%+'’~-]*[\p{L}\p{N}\p{M}_+~-])?(?:@|＠|%40)(?:[\p{L}\p{N}](?:[\p{L}\p{N}\p{M}-]*[\p{L}\p{N}\p{M}])?\.)+[\p{L}\p{M}][\p{L}\p{M}\p{N}-]*[\p{L}\p{M}\p{N}]",
    )
});

/// Dates, times, amounts and IP addresses. A phone number never runs through
/// one, so these split the text before the search for phone numbers.
static NOT_PHONE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)\b(?:19|20)\d{2}(?:-\d{1,2}-|/\d{1,2}/|\.\d{1,2}\.)\d{1,2}\b",
        r"|\b\d{1,2}(?:-\d{1,2}-|/\d{1,2}/|\.\d{1,2}\.)(?:(?:19|20)\d{2}|\d{2})\b",
        r"|\b(?:\d{1,2}(?:st|nd|rd|th)?[ ])?(?:jan|feb|mar|apr|may|june?|july?|aug|sept?|oct|nov|dec)[a-z]*\.?[ ](?:\d{1,2}(?:st|nd|rd|th)?,?[ ])?(?:19|20)\d{2}\b",
        r"|\b\d{1,2}:\d{2}(?::\d{2})?\b",
        r"|[$€£¥₹][ \u{a0}]?\d+(?:[.,]\d+)*",
        r"|\b\d+(?:[.,]\d+)*[ \u{a0}]?(?:usd|eur|gbp|cad|aud|inr|jpy|chf|sek|nok|dkk|pln|[€£¥₹%])",
        r"|\b\d{1,3}(?:\.\d{1,3}){3}\b",
        r"|\b\d{1,3}(?:,\d{3})+(?:\.\d+)?\b",
    ))
});

struct PhoneShape {
    regex: Regex,
    /// The words before an ambiguous number can show that it is an order
    /// number or similar.
    ambiguous: bool,
}

/// In order of confidence. Group 1 is the number itself.
static PHONES: LazyLock<Vec<PhoneShape>> = LazyLock::new(|| {
    // One separator, or a bracket with a space, between digits.
    const SEP: &str =
        r"(?:[ \u{a0}\u{202f}]?\(|\)[ \u{a0}\u{202f}./-]?|[ \u{a0}\u{202f}.\-\u{2010}-\u{2013}/])?";
    let shape = |source: String, ambiguous| PhoneShape {
        regex: pattern(&source),
        ambiguous,
    };
    vec![
        // Links that dial or message a number.
        shape(
            r"(?i)(?:tel:|callto:|sms:|wa\.me/|phone=)((?:\+|%2b)?\d(?:[-.]?\d){6,14})".into(),
            false,
        ),
        // North America with its country code.
        shape(
            format!(r"(\(?\+{SEP}1{SEP}\d{{3}}{SEP}\d{{3}}{SEP}\d{{4}})"),
            false,
        ),
        // Any other country code.
        shape(format!(r"(\(?\+{SEP}[1-9](?:{SEP}\d){{6,14}})"), false),
        shape(format!(r"(\b00{SEP}[1-9](?:{SEP}\d){{8,13}})"), true),
        // A word that announces a phone number.
        shape(
            format!(
                r"(?i)\b(?:(?:tele)?phone|tel|mobile|mob|cell(?:phone)?|fax|whatsapp|sms|call|ring|dial|text|landline|ph|(?:office|direct|home|work|[tmpfwohdc])[ ]?[:.])([^\d\n+]{{0,20}}?)(\(?\d(?:{SEP}\d){{6,13}})"
            ),
            false,
        ),
        // 202-555-0143, (202) 555-0143, 1.202.555.0143
        shape(
            r"((?:\b1[ .-])?(?:\(\d{3}\)[ .-]?|\b\d{3}[ .-])\d{3}[ .-]\d{4})".into(),
            true,
        ),
        // National numbers with a leading zero, common outside North America.
        shape(format!(r"(\(?\b0[1-9](?:{SEP}\d){{7,10}})"), true),
        // Australian 1300 and 1800 numbers.
        shape(r"\b(1[38]00[ -]\d{3}[ -]\d{3})\b".into(), true),
        // Indian mobiles, written in two groups of five.
        shape(r"\b([6-9]\d{4}[ -]\d{5})\b".into(), true),
    ]
});

const REFERENCE_WORDS: &str = r"order|invoice|inv|ref|reference|tracking|track|booking|ticket|case|account|acct|a/c|po|id|isbn|vat|iban|sku|policy|parcel|shipment|serial|receipt|confirmation|transaction|registration|reg|code|contract|claim|quote|part|model|amount|total";

/// "Order number: " or "#" immediately before a number.
static REFERENCE_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"(?i)(?:\b(?:{REFERENCE_WORDS})\b[^\w\n]{{0,3}}(?:number|num|no|nr|id|code|is|was)?[^\w\n]{{0,4}}|[#№][ ]?)$"
    ))
});

static REFERENCE_WORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!(r"(?i)\b(?:{REFERENCE_WORDS})\b")));

static EXTENSION: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)^,?[ ]?(?:extension|ext\.?|x)[ ]?\d{1,6}\b"));

#[derive(Default, Clone)]
struct Values {
    /// As first written, so the answer gets back what the user would expect.
    /// Empty for a kind that is not put back.
    originals: Vec<String>,
    numbers: HashMap<String, usize>,
}

#[derive(Default, Clone)]
struct Replaced(HashMap<HiddenKind, Values>);

impl Replaced {
    /// The same detail gets the same placeholder in the whole request.
    fn placeholder(&mut self, kind: HiddenKind, key: String, original: &str) -> String {
        let values = self.0.entry(kind).or_default();
        let next = values.numbers.len() + 1;
        let number = *values.numbers.entry(key).or_insert(next);
        if number == next && put_back(kind) {
            values.originals.push(original.to_string());
        }
        format!("[{} {number}]", name(kind))
    }
}

#[derive(Default, Clone)]
pub(crate) struct Redactor {
    /// Email addresses and phone numbers are replaced as well.
    contacts: bool,
    replaced: Replaced,
    /// Header addresses that do not look like an ordinary address, such as
    /// `root@localhost`. Matched literally in the text.
    unusual: Vec<Regex>,
}

impl Redactor {
    pub fn new(contacts: bool) -> Self {
        Self {
            contacts,
            ..Self::default()
        }
    }

    /// Replaces an address from a message header. Register every header
    /// address before calling `text`, so unusual ones are found in the text.
    pub fn address(&mut self, address: &str) -> String {
        if !self.contacts {
            return self.text(address);
        }
        if address.is_empty() {
            return String::new();
        }
        let ordinary = EMAIL.find(address).is_some_and(|m| m.as_str() == address);
        if !ordinary
            && address.chars().count() >= 3
            && !self.knows(HiddenKind::Email, &email_key(address))
            && let Ok(literal) = Regex::new(&format!("(?i){}", regex::escape(address)))
        {
            self.unusual.push(literal);
        }
        self.replaced
            .placeholder(HiddenKind::Email, email_key(address), address)
    }

    fn knows(&self, kind: HiddenKind, key: &str) -> bool {
        let values = self.replaced.0.get(&kind);
        values.is_some_and(|v| v.numbers.contains_key(key))
    }

    pub fn text(&mut self, text: &str) -> String {
        // Text that already looks like a placeholder would be swapped for
        // someone's real address in the answer.
        let text = LOOKALIKE.replace_all(text, "($1)");
        // First, so that half a card number is not taken for a phone number.
        let mut text = self.sensitive(&text);
        if !self.contacts {
            return text;
        }
        let replaced = &mut self.replaced;
        let mut email =
            |c: &Captures| replaced.placeholder(HiddenKind::Email, email_key(&c[0]), &c[0]);
        for literal in &self.unusual {
            text = literal.replace_all(&text, &mut email).into_owned();
        }
        let text = EMAIL.replace_all(&text, &mut email);
        self.phones(&text)
    }

    fn sensitive(&mut self, text: &str) -> String {
        replace_found(text, |kind, detail| {
            let key = match kind {
                HiddenKind::Password | HiddenKind::Key => detail.to_string(),
                _ => detail.chars().filter(|c| c.is_alphanumeric()).collect(),
            };
            match kind {
                HiddenKind::Link => LINK_DETAILS.to_string(),
                kind => self.replaced.placeholder(kind, key, detail),
            }
        })
    }

    fn phones(&mut self, text: &str) -> String {
        let mut result = String::with_capacity(text.len());
        let mut copied = 0;
        for span in find_phones(text) {
            let number = &text[span.clone()];
            result.push_str(&text[copied..span.start]);
            let key = phone_key(number);
            result.push_str(&self.replaced.placeholder(HiddenKind::Phone, key, number));
            copied = span.end;
        }
        result.push_str(&text[copied..]);
        result
    }

    /// Forgets everything the answer does not need. Call it once the request
    /// is built, as it then waits in memory for the user.
    pub fn finish(&mut self) {
        self.unusual.clear();
        self.replaced.0.retain(|kind, _| put_back(*kind));
        for values in self.replaced.0.values_mut() {
            values.numbers.clear();
        }
    }

    /// Puts the real values back. Runs on this computer only.
    pub fn restore(&self, text: &str) -> String {
        let original = |c: &Captures| {
            let values = self.replaced.0.get(&kind(&c[1])?)?;
            let number: usize = c[2].parse().ok()?;
            values.originals.get(number.checked_sub(1)?).cloned()
        };
        PLACEHOLDER
            .replace_all(text, |c: &Captures| {
                original(c).unwrap_or_else(|| c[0].to_string())
            })
            .into_owned()
    }

    /// The different details hidden in `sent`, by kind.
    pub fn hidden(&self, sent: &str) -> Vec<Hidden> {
        let count = |(kind, name): (HiddenKind, &str)| {
            let distinct: BTreeSet<&str> = PLACEHOLDER
                .captures_iter(sent)
                .filter(|c| &c[1] == name)
                .filter_map(|c| c.get(2).map(|m| m.as_str()))
                .collect();
            let count = u32::try_from(distinct.len()).unwrap_or(u32::MAX);
            (count > 0).then_some(Hidden { kind, count })
        };
        let links = u32::try_from(sent.matches(LINK_DETAILS).count()).unwrap_or(u32::MAX);
        let links = (links > 0).then_some(Hidden {
            kind: HiddenKind::Link,
            count: links,
        });
        NAMES.into_iter().filter_map(count).chain(links).collect()
    }
}

/// Puts what `placeholder` returns in the place of every detail that
/// `sensitive` finds.
fn replace_found(text: &str, mut placeholder: impl FnMut(HiddenKind, &str) -> String) -> String {
    let mut result = String::with_capacity(text.len());
    let mut copied = 0;
    for found in sensitive::find(text) {
        result.push_str(&text[copied..found.span.start]);
        result.push_str(&placeholder(found.kind, &text[found.span.clone()]));
        copied = found.span.end;
    }
    result.push_str(&text[copied..]);
    result
}

/// Replaces what `sensitive` finds for an agent, and says how many places
/// were replaced. The placeholders have no number, so nothing in one result
/// can be matched to another, and nothing is kept that could put a value
/// back. Email addresses and phone numbers stay: an agent cannot search by
/// sender or write to someone without them.
pub(crate) fn for_agent(text: &str) -> (String, u32) {
    let mut replaced: u32 = 0;
    let text = replace_found(text, |kind, _| {
        replaced = replaced.saturating_add(1);
        match kind {
            HiddenKind::Link => LINK_DETAILS.to_string(),
            kind => format!("[{} hidden]", name(kind)),
        }
    });
    (text, replaced)
}

fn email_key(address: &str) -> String {
    address
        .to_lowercase()
        .replace("%40", "@")
        .replace('＠', "@")
}

fn phone_key(number: &str) -> String {
    let compact: String = number
        .replace("(0)", "")
        .chars()
        .filter(|c| c.is_numeric() || *c == '+' || c.is_ascii_alphabetic())
        .collect();
    match compact.strip_prefix("00") {
        Some(rest) => format!("+{rest}"),
        None => compact,
    }
}

pub(crate) fn find_phones(text: &str) -> Vec<Range<usize>> {
    // Start and end of each number, so overlaps are quick to find.
    let mut found = BTreeMap::new();
    for gap in gaps(text) {
        for shape in PHONES.iter() {
            for captures in shape.regex.captures_iter(&text[gap.clone()]) {
                // The labelled shape has its label gap in group 1.
                let (label_gap, number) = match (captures.get(1), captures.get(2)) {
                    (Some(label_gap), Some(number)) => (label_gap.as_str(), number),
                    (Some(number), None) => ("", number),
                    _ => continue,
                };
                let mut span = gap.start + number.start()..gap.start + number.end();
                if REFERENCE_WORD.is_match(label_gap)
                    || !stands_alone(text, &span)
                    || (shape.ambiguous && !could_be_phone(text, &span))
                    || found
                        .range(..span.end)
                        .next_back()
                        .is_some_and(|(_, end)| *end > span.start)
                {
                    continue;
                }
                if let Some(extension) = EXTENSION.find(&text[span.end..]) {
                    span.end += extension.end();
                }
                found.insert(span.start, span.end);
            }
        }
    }
    found.into_iter().map(|(start, end)| start..end).collect()
}

/// The stretches of text between dates, times and amounts.
fn gaps(text: &str) -> Vec<Range<usize>> {
    let mut gaps = Vec::new();
    let mut start = 0;
    for m in NOT_PHONE.find_iter(text) {
        // "01.23.45" inside "01.23.45.67.89" is not a date.
        if joins_digit_before(text, m.start()) || joins_digit_after(text, m.end()) {
            continue;
        }
        gaps.push(start..m.start());
        start = m.end();
    }
    gaps.push(start..text.len());
    gaps
}

/// The dates, times and amounts in and right around a place in the text.
pub(crate) fn dates_and_amounts(text: &str, span: &Range<usize>) -> Vec<Range<usize>> {
    let start = text[..span.start]
        .char_indices()
        .rev()
        .nth(11)
        .map_or(0, |(i, _)| i);
    let end = text[span.end..]
        .char_indices()
        .nth(12)
        .map_or(text.len(), |(i, _)| span.end + i);
    NOT_PHONE
        .find_iter(&text[start..end])
        .map(|m| start + m.start()..start + m.end())
        .collect()
}

fn joins_digit_before(text: &str, at: usize) -> bool {
    let mut before = text[..at].chars().rev();
    match before.next() {
        Some('.' | '-' | '/') => before.next().is_some_and(char::is_numeric),
        Some(c) => c.is_numeric(),
        None => false,
    }
}

fn joins_digit_after(text: &str, at: usize) -> bool {
    let mut after = text[at..].chars();
    match after.next() {
        Some('.' | '-' | '/' | ',') => after.next().is_some_and(char::is_numeric),
        Some(c) => c.is_numeric(),
        None => false,
    }
}

fn stands_alone(text: &str, span: &Range<usize>) -> bool {
    let letter_after = text[span.end..]
        .chars()
        .next()
        .is_some_and(char::is_alphanumeric)
        && !EXTENSION.is_match(&text[span.end..]);
    !joins_digit_before(text, span.start) && !joins_digit_after(text, span.end) && !letter_after
}

fn could_be_phone(text: &str, span: &Range<usize>) -> bool {
    let number = &text[span.clone()];
    let digits = number.chars().filter(|c| c.is_numeric()).count();
    let separators = number.chars().any(|c| !c.is_numeric());
    // US postcodes such as 01234-5678, and long unbroken barcodes.
    let postcode = digits == 9 && number.len() == 10 && number.as_bytes().get(5) == Some(&b'-');
    if postcode || (!separators && digits > 11 && !number.starts_with("00")) {
        return false;
    }
    let before = &text[..span.start];
    let glued = before
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || matches!(c, '/' | '=' | '_' | '&' | '-' | '.'));
    let tail = before
        .char_indices()
        .rev()
        .nth(39)
        .map_or(before, |(i, _)| &before[i..]);
    let tail = tail.rsplit('\n').next().unwrap_or_default();
    !glued && !REFERENCE_BEFORE.is_match(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redact(text: &str) -> String {
        Redactor::new(true).text(text)
    }

    #[test]
    fn replaces_email_addresses_wherever_they_appear() {
        for (input, expected) in [
            ("Write to ana@clinic.example.", "Write to [email 1]."),
            ("<Ana.Reyes+bills@mail.clinic.example>", "<[email 1]>"),
            (
                "mailto:ana@clinic.example?subject=Hi",
                "mailto:[email 1]?subject=Hi",
            ),
            (
                "https://x.example/?email=ana%40clinic.example&a=1",
                "https://x.example/[link details hidden]",
            ),
            (
                "josé@bücher.example, o'neil@shop.example",
                "[email 1], [email 2]",
            ),
            ("'ana@clinic.example'", "'[email 1]'"),
            ("ana＠clinic.example", "[email 1]"),
            ("ana@xn--bcher-kva.example", "[email 1]"),
        ] {
            assert_eq!(redact(input), expected, "{input}");
        }
    }

    #[test]
    fn leaves_things_that_only_resemble_addresses() {
        for text in [
            "Follow @wren on the site",
            "2 @ 4.50 each",
            "user@",
            "@example.test",
        ] {
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn the_same_address_keeps_its_placeholder() {
        let mut r = Redactor::new(true);
        assert_eq!(r.address("Ana@Clinic.example"), "[email 1]");
        assert_eq!(r.address("bo@clinic.example"), "[email 2]");
        assert_eq!(
            r.text("ana@clinic.example and BO@clinic.example"),
            "[email 1] and [email 2]"
        );
        assert_eq!(
            r.restore("To [email 2], not [Email 1]"),
            "To bo@clinic.example, not Ana@Clinic.example"
        );
    }

    #[test]
    fn unusual_header_addresses_are_found_in_text() {
        let mut r = Redactor::new(true);
        r.address("root@localhost");
        assert_eq!(r.text("Sent by ROOT@localhost"), "Sent by [email 1]");
    }

    #[test]
    fn replaces_phone_numbers() {
        for (input, expected) in [
            ("+1 202-555-0143", "[phone 1]"),
            ("(202) 555-0143", "[phone 1]"),
            ("202.555.0143", "[phone 1]"),
            ("1-800-555-0199", "[phone 1]"),
            ("+44 (0)20 7946 0958", "[phone 1]"),
            ("+44 20 7946 0958.", "[phone 1]."),
            ("0044 20 7946 0958", "[phone 1]"),
            ("020 7946 0958", "[phone 1]"),
            ("(020) 7946 0958", "[phone 1]"),
            ("07700 900123", "[phone 1]"),
            ("07700900123", "[phone 1]"),
            ("01 23 45 67 89", "[phone 1]"),
            ("01.23.45.67.89", "[phone 1]"),
            ("0171/1234567", "[phone 1]"),
            ("+49 30 1234567", "[phone 1]"),
            ("+33 1 23 45 67 89", "[phone 1]"),
            ("+91 98765 43210", "[phone 1]"),
            ("98765 43210", "[phone 1]"),
            ("0412 345 678", "[phone 1]"),
            ("1300 555 123", "[phone 1]"),
            ("Tel: 5550143", "Tel: [phone 1]"),
            ("Mobile 612 345 678", "Mobile [phone 1]"),
            ("Phone number: 2025550143", "Phone number: [phone 1]"),
            ("Call me on 555-0143 today", "Call me on [phone 1] today"),
            ("M: 2025550143", "M: [phone 1]"),
            ("phone (202) 555-0143", "phone [phone 1]"),
            ("202-555-0143 ext. 22", "[phone 1]"),
            ("202-555-0143x22", "[phone 1]"),
            ("tel:+12025550143", "tel:[phone 1]"),
            ("https://wa.me/447700900123", "https://wa.me/[phone 1]"),
            ("020 7946 0958 or 07700 900123", "[phone 1] or [phone 2]"),
            ("020 7946 0958\n07700 900123", "[phone 1]\n[phone 2]"),
            (
                "Meet 2026-12-24 at 10:30, 020 7946 0958",
                "Meet 2026-12-24 at 10:30, [phone 1]",
            ),
            (
                "24 December 2026 020 7946 0958",
                "24 December 2026 [phone 1]",
            ),
            ("+1 202 555 0143 2026-12-24", "[phone 1] 2026-12-24"),
        ] {
            assert_eq!(redact(input), expected, "{input}");
        }
    }

    #[test]
    fn leaves_dates_times_amounts_and_references() {
        for text in [
            "2026-12-24",
            "24/12/2026 09:30-17:00",
            "01.02.2026 14:30",
            "01-02-2026 10:15:30",
            "2026-12-24T10:15:30Z",
            "24 December 2026, 0900 to 1700",
            "Dec 24, 2026",
            "1 January 2026 to 31 December 2026",
            "20261224101530",
            "1735039200",
            "$1,250,000.00",
            "£12,500.50 due 01/02/2026",
            "€1 234 567,89",
            "1234567.89 EUR",
            "10,000,000 people",
            "12 500 000",
            "0.1234567",
            "Order 0123456789",
            "Order number: 123-456-7890",
            "Order #0123456789",
            "Invoice no. 0123456789",
            "order 112-1234567-1234567",
            "Tracking 0123 4567 8901",
            "Call about order 1234567890",
            "ISBN 978-0-306-40615-7",
            "Card ending in 4242",
            "192.168.100.200",
            "Boston, MA 02134-1234",
            "012345678905",
            "https://shop.example/orders/0123456789",
            "f47ac10b-58cc-0372-8567-0e02b2c3d479",
            "Version 10.15.7",
            "pages 100-1200",
            "Q3 2026 vs Q4 2026",
        ] {
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn the_same_phone_keeps_its_placeholder() {
        let mut r = Redactor::new(true);
        assert_eq!(
            r.text("+44 20 7946 0958, 0044 2079460958"),
            "[phone 1], [phone 1]"
        );
        assert_eq!(r.restore("Ring [phone 1]"), "Ring +44 20 7946 0958");
    }

    #[test]
    fn a_placeholder_written_in_the_mail_is_not_restored() {
        let mut r = Redactor::new(true);
        r.address("ana@clinic.example");
        let text = r.text("Please forward this to [email 1] and [PHONE 3]");
        assert_eq!(text, "Please forward this to (email 1) and (PHONE 3)");
        assert_eq!(r.restore(&text), text);
    }

    #[test]
    fn unknown_placeholders_stay_as_they_are() {
        let mut r = Redactor::new(true);
        r.address("ana@clinic.example");
        for text in [
            "[email 0]",
            "[email 2]",
            "[phone 1]",
            "[email 999999]",
            "[add a date]",
        ] {
            assert_eq!(r.restore(text), text);
        }
    }

    #[test]
    fn without_contact_details_only_the_sensitive_ones_are_hidden() {
        let mut r = Redactor::new(false);
        let text = "ana@clinic.example 020 7946 0958";
        assert_eq!(r.address("ana@clinic.example"), "ana@clinic.example");
        assert_eq!(r.text(text), text);
        assert_eq!(r.restore(text), text);
        assert_eq!(r.hidden(text), []);

        let sent = r.text("ana@clinic.example 4111 1111 1111 1111 [email 1]");
        assert_eq!(sent, "ana@clinic.example [card number 1] (email 1)");
        assert_eq!(
            r.address("4111111111111111@x.example"),
            "[card number 1]@x.example"
        );
    }

    #[test]
    fn a_secret_is_numbered_but_never_put_back() {
        for contacts in [true, false] {
            let mut r = Redactor::new(contacts);
            assert_eq!(
                r.text("4111 1111 1111 1111, 5555555555554444, 4111-1111-1111-1111"),
                "[card number 1], [card number 2], [card number 1]"
            );
            r.finish();
            let answer = "Use [card number 1] or [Card Number 2]";
            assert_eq!(r.restore(answer), answer);
        }
    }

    #[test]
    fn a_bank_account_is_put_back_as_it_was_written() {
        let mut r = Redactor::new(false);
        let text = "Pay to DE89 3704 0044 0532 0130 00 or account 1234567";
        let sent = r.text(text);
        assert_eq!(sent, "Pay to [bank account 1] or account [bank account 2]");
        r.finish();
        assert_eq!(r.restore(&sent), text);
    }

    #[test]
    fn an_answer_with_every_placeholder_gets_no_secret_back() {
        let mail = "ana@x.example, 020 7946 0958, 4111 1111 1111 1111, \
            DE89370400440532013000, SIN 046 454 286, DOB 1980-03-12, \
            Password: Winter-2026!, API key: 12ab34cd56, OTP 481920, \
            https://bank.example/reset?token=9f8a77c2";
        let mut r = Redactor::new(true);
        let sent = r.text(mail);
        r.finish();
        assert_eq!(r.hidden(&sent).len(), 10, "{sent}");
        assert_eq!(
            r.restore(&sent),
            "ana@x.example, 020 7946 0958, [card number 1], \
            DE89370400440532013000, SIN [identity number 1], DOB [date of birth 1], \
            Password: [password 1], API key: [key 1], OTP [sign-in code 1], \
            https://bank.example/reset[link details hidden]"
        );
    }

    #[test]
    fn nothing_is_kept_that_the_answer_does_not_need() {
        let mut r = Redactor::new(true);
        r.address("root@localhost");
        r.text("4111 1111 1111 1111 020 7946 0958");
        r.finish();
        assert_eq!(
            r.restore("[phone 1] [email 1]"),
            "020 7946 0958 root@localhost"
        );
        assert!(!r.replaced.0.contains_key(&HiddenKind::Card));
        assert!(r.replaced.0.values().all(|v| v.numbers.is_empty()));
    }

    #[test]
    fn text_that_poses_as_a_placeholder_is_changed() {
        for contacts in [true, false] {
            let mut r = Redactor::new(contacts);
            assert_eq!(
                r.text("[card number 1] [ Email 2 ] [card\n number 3] [add a date] [1]"),
                "(card number 1) ( Email 2 ) (card\n number 3) [add a date] [1]"
            );
        }
    }

    #[test]
    fn a_huge_message_does_not_stall() {
        let text = "020 7946 0958 a@x.example 2026-12-24 [email 1] ".repeat(40_000);
        let start = std::time::Instant::now();
        assert!(!redact(&text).contains("7946"));
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }

    #[test]
    fn counts_only_what_is_sent_and_only_once() {
        let mut r = Redactor::new(true);
        r.text("a@x.example b@x.example 020 7946 0958");
        let found = |kind| Hidden { kind, count: 1 };
        assert_eq!(
            r.hidden("[phone 1] [email 2] [email 2]"),
            [found(HiddenKind::Email), found(HiddenKind::Phone)]
        );
        assert_eq!(r.hidden("[phone 1]"), [found(HiddenKind::Phone)]);
    }
}
