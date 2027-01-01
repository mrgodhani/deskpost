//! Finds details that no AI provider needs in order to sort, summarise or
//! answer mail: card numbers, passwords and the like. They are recognised by
//! their shape or by the words next to them, so some will be missed. When in
//! doubt, a number is hidden.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use deskpost_core::model::HiddenKind;
use regex::Regex;

use crate::redact::{dates_and_amounts, find_phones, pattern};

/// What may stand between a name and its value: "number", "is", a colon, or
/// a line break, which HTML mail has at every tag.
const GAP: &str = r#"(?:[^\S\n]*(?:(?:numbers?|num|no|nr|numéro|id)\b\.?|n[°º]))?[\s:=#(\-–—"'«“*]{0,8}(?:(?:is|was|est)\b[\s:"'«“*]{0,4})?"#;

pub(crate) struct Found {
    pub kind: HiddenKind,
    pub span: Range<usize>,
}

type Rule = fn(&str) -> Vec<Range<usize>>;

/// A change to what these find needs a higher `RECOGNISERS` in `lib.rs`, or
/// mail that was looked at before is never looked at again.
///
/// Where two rules find the same text, the first one names it. A longer find
/// takes the place of what lies inside it, and finds that share only a part
/// become one, so that nothing is left over.
const RULES: [(HiddenKind, Rule); 11] = [
    (HiddenKind::Link, link_details),
    (HiddenKind::Key, keys),
    // Part of one can look like a card number.
    (HiddenKind::BankAccount, ibans),
    (HiddenKind::Card, cards),
    (HiddenKind::IdentityNumber, named_identity_numbers),
    (HiddenKind::BirthDate, birth_dates),
    (HiddenKind::Password, pins),
    (HiddenKind::SignInCode, sign_in_codes),
    (HiddenKind::Password, passwords),
    (HiddenKind::BankAccount, named_bank_accounts),
    (HiddenKind::IdentityNumber, identity_numbers_by_shape),
];

/// All places to hide, in the order of the text and never overlapping.
pub(crate) fn find(text: &str) -> Vec<Found> {
    let mut found: BTreeMap<usize, Found> = BTreeMap::new();
    for (kind, rule) in RULES {
        for span in rule(text) {
            // What is already found and shares text with this one, from the
            // last in the text to the first.
            let shared: Vec<usize> = found
                .range(..span.end)
                .rev()
                .take_while(|(_, f)| f.span.end > span.start)
                .map(|(start, _)| *start)
                .collect();
            let holds = |f: &Range<usize>| {
                span.start <= f.start && f.end <= span.end && f.len() < span.len()
            };
            let (kind, span) = if shared.iter().all(|start| holds(&found[start].span)) {
                (kind, span)
            } else if let Some(joined) = joined(&found, &shared, &span) {
                joined
            } else {
                continue;
            };
            for start in shared {
                found.remove(&start);
            }
            found.insert(span.start, Found { kind, span });
        }
    }
    found.into_values().collect()
}

/// Whether any rule but the one for the tails of links finds something. So
/// it is true wherever `find` names a place as anything but a link's tail,
/// and also where such a detail stands inside a tail.
pub(crate) fn holds_more_than_link_details(text: &str) -> bool {
    RULES
        .iter()
        .any(|(kind, rule)| *kind != HiddenKind::Link && !rule(text).is_empty())
}

/// One find in the place of `span` and of the earlier finds it shares text
/// with, named by the first of those in the text. None when they hide all of
/// `span` already.
///
/// The result ends where `span` or one of those finds ends. Finds never
/// overlap, so any other find lies wholly before or after it.
fn joined(
    found: &BTreeMap<usize, Found>,
    shared: &[usize],
    span: &Range<usize>,
) -> Option<(HiddenKind, Range<usize>)> {
    let first = &found[shared.last()?];
    let last = &found[shared.first()?];
    let mut hidden_to = span.start;
    let mut hidden = true;
    for start in shared.iter().rev() {
        hidden &= *start <= hidden_to;
        hidden_to = found[start].span.end;
    }
    if hidden && hidden_to >= span.end {
        return None;
    }
    let start = first.span.start.min(span.start);
    let end = last.span.end.max(span.end);
    Some((first.kind, start..end))
}

/// The values that follow a name, which are group 1 of `named`.
fn after_name(text: &str, named: &Regex) -> Vec<Range<usize>> {
    named
        .captures_iter(text)
        .filter_map(|c| c.get(1))
        .map(|m| m.range())
        .filter(|span| !joins_word(text, span))
        .collect()
}

/// Part of a longer word or number, such as a file name or an id.
fn joins_word(text: &str, span: &Range<usize>) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    word(text[..span.start].chars().next_back()) || word(text[span.end..].chars().next())
}

/// Groups of digits with one space, dot or hyphen between them.
fn digit_groups(text: &str) -> impl Iterator<Item = Vec<Range<usize>>> {
    static RUN: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"[0-9]+(?:[ \u{a0}.\-\u{2011}\u{2013}][0-9]+)*"));
    static GROUP: LazyLock<Regex> = LazyLock::new(|| pattern("[0-9]+"));
    RUN.find_iter(text).map(|run| {
        GROUP
            .find_iter(run.as_str())
            .map(|m| run.start() + m.start()..run.start() + m.end())
            .collect()
    })
}

fn digits(text: &str) -> Vec<u32> {
    text.chars().filter_map(|c| c.to_digit(10)).collect()
}

/// The check digit of payment cards and Canadian social insurance numbers.
fn modulus_10(digits: &[u32]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| match (i % 2, d * 2) {
            (0, _) => *d,
            (_, double) if double > 9 => double - 9,
            (_, double) => double,
        })
        .sum();
    sum.is_multiple_of(10)
}

/// "Order number: " or similar right before a number says what it is.
fn is_reference(text: &str, at: usize) -> bool {
    static BEFORE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?i)\b(?:order|invoice|tracking|booking|reservation|shipment|parcel|commande|facture|réservation|suivi|colis)\b[^\w\n]{0,3}(?:(?:number|num|no|nr|numéro|id|code|is|est)\b|n[°º])?[^\w\n]{0,4}$",
        )
    });
    let start = text[..at]
        .char_indices()
        .rev()
        .nth(39)
        .map_or(0, |(i, _)| i);
    BEFORE.is_match(&text[start..at])
}

/// "Mobile: " or similar right before a number says what it is.
fn is_phone(text: &str, at: usize) -> bool {
    static BEFORE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?i)(?:\b(?:(?:tele)?phone|t[ée]l|t[ée]l[ée]phone|mobile|mob|cell(?:phone|ulaire)?|fax|whatsapp|sms|call|ring|dial|text|landline|ph)\b[^0-9\n]{0,20}|[+(])$",
        )
    });
    let start = text[..at]
        .char_indices()
        .rev()
        .nth(39)
        .map_or(0, |(i, _)| i);
    BEFORE.is_match(&text[start..at])
}

/// The value is a date, a time or an amount, or lies inside one.
fn is_date_or_amount(text: &str, span: &Range<usize>) -> bool {
    dates_and_amounts(text, span)
        .iter()
        .any(|m| m.start <= span.start && span.end <= m.end)
}

fn merged(mut spans: Vec<Range<usize>>) -> Vec<Range<usize>> {
    spans.sort_by_key(|s| s.start);
    let mut result: Vec<Range<usize>> = Vec::with_capacity(spans.len());
    for span in spans {
        match result.last_mut() {
            Some(last) if span.start < last.end => last.end = last.end.max(span.end),
            _ => result.push(span),
        }
    }
    result
}

fn cards(text: &str) -> Vec<Range<usize>> {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        pattern(&format!(
            r"(?i)\b(?:card|carte|visa|master[ ]?card|amex|american express|interac|debit|credit|débit|crédit)\b{GAP}([0-9](?:[ \u{{a0}}.-]?[0-9]){{11,18}})"
        ))
    });
    static SECURITY_CODE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(&format!(
            r"(?i)\b(?:cvv2?|cvc2?|cvn|csc|card security code|cryptogramme(?: visuel)?)\b{GAP}([0-9]{{3,4}})"
        ))
    });
    /// A date and time without separators has 14 digits too.
    static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"^(?:19|20)[0-9]{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12][0-9]|3[01])[0-9]{6}$")
    });

    let mut spans = after_name(text, &NAMED);
    spans.extend(after_name(text, &SECURITY_CODE));
    for groups in digit_groups(text) {
        for first in 0..groups.len() {
            for last in first..groups.len().min(first + 5) {
                let lengths: Vec<usize> = groups[first..=last].iter().map(Range::len).collect();
                let span = groups[first].start..groups[last].end;
                let written_like_a_card = match lengths.as_slice() {
                    [only] => {
                        (13..=19).contains(only)
                            && !TIMESTAMP.is_match(&text[span.clone()])
                            && !is_reference(text, span.start)
                    }
                    [4, 6, 4 | 5] | [4, 4, 4, 1..=4] | [4, 4, 4, 4, 1..=3] => true,
                    _ => false,
                };
                if written_like_a_card
                    && !joins_word(text, &span)
                    && modulus_10(&digits(&text[span.clone()]))
                {
                    spans.push(span);
                }
            }
        }
    }
    merged(spans)
}

/// An IBAN has two letters, two check digits and up to 30 letters and digits,
/// often in groups of four. Its end shows only in the check digits.
fn ibans(text: &str) -> Vec<Range<usize>> {
    static START: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b[A-Za-z]{2}[0-9]{2}"));
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        pattern(&format!(
            r"\b(?i:iban)\b{GAP}([A-Z]{{2}}[0-9]{{2}}(?:[ \u{{a0}}-]?[A-Z0-9]{{1,4}}){{3,8}})"
        ))
    });
    let mut spans = after_name(text, &NAMED);
    for start in START.find_iter(text) {
        let mut ends = Vec::new();
        let mut value = String::new();
        let mut characters = text[start.start()..].char_indices().peekable();
        while let Some((at, c)) = characters.next() {
            let next = characters.peek().map(|(_, c)| *c);
            if c.is_ascii_alphanumeric() && value.len() < 34 {
                value.push(c.to_ascii_uppercase());
                if value.len() >= 15 && !next.is_some_and(char::is_alphanumeric) {
                    ends.push((start.start() + at + 1, value.len()));
                }
            } else if !matches!(c, ' ' | '\u{a0}' | '-')
                || !next.is_some_and(|c| c.is_ascii_alphanumeric())
            {
                break;
            }
        }
        let end = ends
            .iter()
            .rev()
            .find(|(_, len)| modulus_97(&value[..*len]));
        spans.extend(end.map(|(end, _)| start.start()..*end));
    }
    merged(spans)
}

/// The check digits of an IBAN: the first four characters go to the end, a
/// letter counts as 10 to 35, and the remainder is 1.
fn modulus_97(iban: &str) -> bool {
    let (start, rest) = iban.split_at(4);
    let value = |c: char| c.to_digit(36).unwrap_or(0);
    let remainder = rest.chars().chain(start.chars()).fold(0, |sum, c| {
        let value = value(c);
        (sum * if value > 9 { 100 } else { 10 } + value) % 97
    });
    remainder == 1
}

fn named_bank_accounts(text: &str) -> Vec<Range<usize>> {
    static NAMED: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        [
            r"(?:account|acct|a/c|chequing|checking|savings|compte(?: bancaire)?)\b{GAP}([0-9](?:[ \u{a0}-]?[0-9]){4,19})",
            r"transit\b{GAP}([0-9]{5}(?:[ -][0-9]{3,4})?)",
            r"institution\b{GAP}(0?[0-9]{3})",
            r"(?:routing(?: transit)?|aba)\b{GAP}([0-9](?:[ -]?[0-9]){7,8})",
            r"(?:sort[ -]?code|bsb)\b{GAP}([0-9]{2}[ -]?[0-9]{2}[ -]?[0-9]{2}|[0-9]{3}[ -][0-9]{3})",
        ]
        .map(|source| pattern(&format!(r"(?i)\b{}", source.replace("{GAP}", GAP))))
    });
    let [accounts, codes @ ..] = &*NAMED;
    let mut spans = after_name(text, accounts);
    spans.retain(|span| !is_date_or_amount(text, span));
    // "12-34-56" is a sort code here, though it could be a date.
    spans.extend(codes.iter().flat_map(|named| after_name(text, named)));
    merged(spans)
}

fn named_identity_numbers(text: &str) -> Vec<Range<usize>> {
    // Short names count in capitals only, as "sin" and "tin" are words.
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        let names = [
            r"(?-i:SIN|NAS|SSN|ITIN|TIN|NINO|NI|NHS|OHIP|RAMQ|UTR)",
            r"(?:ssn|nino)",
            r"social (?:insurance|security)",
            r"assurance sociale",
            r"national insurance",
            r"aadhaa?r",
            r"passport",
            r"passeport",
            r"(?:driver['’]?s?['’]?|driving) licen[cs]e",
            r"permis de conduire",
            r"health (?:card|insurance)",
            r"carte (?:santé|d['’]assurance maladie|d['’]identité)",
            r"assurance maladie",
            r"medicare",
            r"(?:tax|national|personal) (?:id|identification|identity)",
            r"(?:identity|id) card",
            r"numéro (?:fiscal|d['’]identification fiscale)",
        ]
        .join("|");
        pattern(&format!(
            r"(?i)\b(?:{names})\b{GAP}((?:(?-i:[A-Z]{{1,4}})[ -]?|[a-z]{{1,4}})?[0-9][a-z0-9]*(?:[ \u{{a0}}/-](?:[a-z]{{0,2}}[0-9][a-z0-9]*|(?-i:[A-Z]{{1,2}})\b)){{0,4}})"
        ))
    });
    static LOWER_CASE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(&format!(
            r"\b(?:sin|nas)\b{GAP}([0-9]{{3}}[ -]?[0-9]{{3}}[ -]?[0-9]{{3}})"
        ))
    });
    let mut spans = after_name(text, &NAMED);
    spans.extend(after_name(text, &LOWER_CASE));
    spans.retain(|span| digits(&text[span.clone()]).len() >= 5 && !is_date_or_amount(text, span));
    merged(spans)
}

fn identity_numbers_by_shape(text: &str) -> Vec<Range<usize>> {
    /// The letters that HMRC does not use are left out.
    static NATIONAL_INSURANCE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"\b([A-CEGHJ-PR-TW-Z][A-CEGHJ-NPR-TW-Z])[ ]?[0-9]{2}[ ]?[0-9]{2}[ ]?[0-9]{2}[ ]?[A-D]\b",
        )
    });
    let mut spans: Vec<_> = NATIONAL_INSURANCE
        .captures_iter(text)
        .filter(|c| !["BG", "GB", "KN", "NK", "NT", "TN", "ZZ"].contains(&&c[1]))
        .filter_map(|c| c.get(0).map(|m| m.range()))
        .collect();
    for groups in digit_groups(text) {
        let (Some(first), Some(last)) = (groups.first(), groups.last()) else {
            continue;
        };
        let span = first.start..last.end;
        let lengths: Vec<usize> = groups.iter().map(Range::len).collect();
        let number = digits(&text[span.clone()]);
        let hyphens = || !text[span.clone()].contains([' ', '\u{a0}', '.']);
        let fits = match lengths.as_slice() {
            // Canada
            [3, 3, 3] => modulus_10(&number) && dates_and_amounts(text, &span).is_empty(),
            // United States
            [3, 2, 4] => hyphens(),
            // India
            [4, 4, 4] => verhoeff(&number),
            _ => false,
        };
        if fits
            && !joins_word(text, &span)
            && !is_reference(text, span.start)
            && !is_phone(text, span.start)
        {
            spans.push(span);
        }
    }
    merged(spans)
}

/// The check digit of an Aadhaar number, by the algorithm of J. Verhoeff.
fn verhoeff(digits: &[u32]) -> bool {
    /// Adds two symmetries of a pentagon: 0 to 4 turn it, 5 to 9 flip it.
    fn add(a: u32, b: u32) -> u32 {
        match (a < 5, b < 5) {
            (true, true) => (a + b) % 5,
            (true, false) => (a + b) % 5 + 5,
            (false, true) => (a - b % 5) % 5 + 5,
            (false, false) => (a + 5 - b) % 5,
        }
    }
    fn shuffle(digit: u32, times: usize) -> u32 {
        const ONCE: [u32; 10] = [1, 5, 7, 6, 2, 8, 3, 0, 9, 4];
        (0..times).fold(digit, |d, _| ONCE[d as usize])
    }
    let digits = digits.iter().rev().enumerate();
    digits.fold(0, |sum, (i, d)| add(sum, shuffle(*d, i % 8))) == 0
}

fn birth_dates(text: &str) -> Vec<Range<usize>> {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        let month = r"(?:jan|feb|f[ée]v|mar|apr|avr|may|mai|jun|juin|jul|juil|aug|ao[uû]|sep|oct|nov|d[ée]c)\p{L}*\.?";
        let day = r"[0-9]{1,2}(?:st|nd|rd|th|er)?";
        pattern(&format!(
            r"(?i)\b(?:date of birth|birth ?date|birthday|d\.?o\.?b\b\.?|born(?: on)?|date de naissance|née? le|né\(e\) le){GAP}([0-9]{{4}}[-/.][0-9]{{1,2}}[-/.][0-9]{{1,2}}|[0-9]{{1,2}}[-/. ][0-9]{{1,2}}[-/. ](?:[0-9]{{4}}|[0-9]{{2}})|{day} (?:of )?{month},? [0-9]{{4}}|{month} {day},? [0-9]{{4}})"
        ))
    });
    after_name(text, &NAMED)
}

/// The part of a link that often gives access to whoever has it: all from the
/// first "?" or "#", or from a part of the path that looks like a token.
fn link_details(text: &str) -> Vec<Range<usize>> {
    static LINK: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r#"(?i)\b(?:[a-z][a-z0-9+.-]{1,15}://|www\.)[^\s<>"]+|\b(?:[a-z0-9-]+\.)+[a-z]{2,24}/[^\s<>"]*"#,
        )
    });
    /// Long, with letters and digits mixed. "10-tips-for-better-sleep" is a
    /// title, as none of its words mixes them.
    fn is_token(part: &str) -> bool {
        let mixes = |word: &str| {
            word.contains(|c: char| c.is_ascii_digit()) && word.contains(char::is_alphabetic)
        };
        part.chars().count() >= 16 && part.split(['-', '_', '.', '~']).any(mixes)
    }
    let details = |link: regex::Match| {
        let whole = link.as_str().trim_end_matches(TRAILING);
        let host = whole.find("://").map_or(0, |at| at + 3);
        let path = host + whole[host..].find(['/', '?', '#'])?;
        let query = path + whole[path..].find(['?', '#']).unwrap_or(whole.len() - path);
        let mut at = path;
        for part in whole[path..query].split_inclusive('/') {
            if is_token(part.trim_end_matches('/')) {
                return Some(link.start() + at..link.start() + whole.len());
            }
            at += part.len();
        }
        (query < whole.len()).then(|| link.start() + query..link.start() + whole.len())
    };
    LINK.find_iter(text).filter_map(details).collect()
}

/// Marks that end a sentence rather than a value.
const TRAILING: [char; 13] = [
    '.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"', '”', '»',
];

fn keys(text: &str) -> Vec<Range<usize>> {
    static KNOWN: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            r"(?s)-----BEGIN [A-Z ]{0,30}PRIVATE KEY(?: BLOCK)?-----.*?(?:-----END [A-Z ]{0,30}PRIVATE KEY(?: BLOCK)?-----|$)",
            r"|\b(?:sk|pk|rk)[-_](?:[A-Za-z]{2,8}[-_])?[A-Za-z0-9_-]{16,}",
            r"|\bgh[opsur]_[A-Za-z0-9]{20,}|\bgithub_pat_[A-Za-z0-9_]{20,}|\bglpat-[A-Za-z0-9_-]{16,}",
            r"|\bxox[a-z]-[A-Za-z0-9-]{10,}|\b(?:AKIA|ASIA)[A-Z0-9]{16}\b|\bAIza[A-Za-z0-9_-]{30,}",
            r"|\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?",
        ))
    });
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        pattern(&format!(
            r"(?i)(?:\b|_)(?:api[ _-]?(?:key|token)|(?:secret|private|access)[ _-]?key|(?:access|auth)[ _-]?token|client[ _-]?secret|bearer|clé (?:api|secrète|privée|d['’]accès)|jeton d['’]accès)\b{GAP}([a-z0-9_\-.+/=~]{{8,}})"
        ))
    });
    let named = NAMED.captures_iter(text).filter_map(|c| c.get(1));
    let named = named
        .map(|value| trimmed(value.start(), value.as_str()))
        .filter(|span| text[span.clone()].contains(|c: char| c.is_ascii_digit()));
    merged(
        KNOWN
            .find_iter(text)
            .map(|m| m.range())
            .chain(named)
            .collect(),
    )
}

fn trimmed(start: usize, value: &str) -> Range<usize> {
    start..start + value.trim_end_matches(TRAILING_VALUE).len()
}

/// A password can end in "!" or "?", but rarely in one of these.
const TRAILING_VALUE: [char; 9] = ['.', ',', ';', ':', ')', '\'', '"', '”', '»'];

const PASSWORD: &str = r"passwords?|passwd|pwd|passcode|passphrase|mots? de passe|mdp|code secret";

fn passwords(text: &str) -> Vec<Range<usize>> {
    static NAMED: LazyLock<[Regex; 6]> = LazyLock::new(|| {
        // An app password is often shown as four groups of four letters.
        let value = r"(?-i:[a-z]{4}(?: [a-z]{4}){3})\b|\S+";
        [
            // Password: "blue horse"
            format!(r#"(?:{PASSWORD})\b[^\n:="“«]{{0,24}}[:=]?\s{{0,4}}(?:["“]|«\s?)([^"”»\n]{{3,64}}?)\s?["”»]"#),
            // Password: Winter-2026!
            format!(r#"(?:{PASSWORD})\b(?:[^\S\n]*(?:is|est|\([^)\n]{{0,30}}\)))?[^\S\n]*[:=][\s*"“«]{{0,8}}({value})"#),
            // The password is Winter-2026!
            format!(r#"(?:{PASSWORD})(?:(?: has been| was)? (?:set|changed|reset) to|[^\S\n]+(?:is|was|est)(?:[^\S\n]+now)?)[\s*"“«]{{1,8}}({value})"#),
            // In a table, the value stands alone in the next cell.
            format!(r"(?:{PASSWORD})[^\S\n]*\n[^\S\n]*(\S*[0-9]\S*)[^\S\n]*(?:\n|$)"),
            // password Winter-2026!
            format!(r"(?:{PASSWORD})[^\S\n]+(\S{{6,}})"),
            // https://name:password@host
            r"[a-z][a-z0-9+.-]*://([^\s/@:?#]*:[^\s/@]+)@".to_string(),
        ]
        .map(|source| pattern(&format!(r"(?i)\b{source}")))
    });
    /// "Your password is required" gives nothing away.
    static ORDINARY: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?i)^(?:not?|now|the|an?|too|very|still|also|about|only|never|always|required|needed|necessary|expir\p{L}*|incorrect|wrong|(?:in)?valid\p{L}*|weak|strong|safe|secure|secret|missing|empty|correct|new|old|your|my|our|at|in|on|by|to|for|and|or|of|with|set|sent|being|going|case|stored|kept|hashed|encrypted|protected|reset|changed|updated|different|same|something|long|longer|short|shorter|requis\p{L}*|nécessaire|incorrecte|trop|pas|plus|votre|vos|les?|la|une?|toujours|déjà|obligatoire|sensible|bien|été|et|ou|de|du)$",
        )
    });
    let [quoted, after_colon, after_is, next_line, direct, in_link] = &*NAMED;
    let values = |named: &Regex, fits: fn(&str) -> bool| -> Vec<Range<usize>> {
        named
            .captures_iter(text)
            .filter_map(|c| c.get(1))
            .map(|value| trimmed(value.start(), value.as_str()))
            .filter(|span| {
                let value = &text[span.clone()];
                // A link is shortened by its own rule.
                !value.contains("://") && value.contains(char::is_alphanumeric) && fits(value)
            })
            .collect()
    };
    let mixes = |value: &str| {
        value.contains(|c: char| c.is_ascii_digit()) && value.contains(char::is_alphabetic)
    };
    let mut spans = values(quoted, |_| true);
    spans.extend(values(after_colon, |_| true));
    spans.extend(values(after_is, |value| !ORDINARY.is_match(value)));
    spans.extend(values(next_line, |value| value.chars().count() >= 4));
    spans.extend(values(direct, mixes));
    spans.extend(values(in_link, |_| true));
    merged(spans)
}

fn pins(text: &str) -> Vec<Range<usize>> {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        pattern(&format!(
            r"\b(?:PIN|Pin|pin|NIP)(?:[ -](?i:code))?\b{GAP}([0-9]{{4,8}})"
        ))
    });
    after_name(text, &NAMED)
}

const CODE: &str = r"\b(?:[a-z]-[0-9]{4,8}|[0-9]{3}[ -][0-9]{3}|[a-z0-9]{3,5}-[a-z0-9]{3,5}|[a-z0-9]{4,10}|[0-9](?:\s{1,3}[0-9]){3,7})\b";

/// Names of codes that let someone in.
const SIGN_IN_CODE: &str = r"(?:verification|security|access|authentication|authori[sz]ation|activation|reset|recovery|temporary|two[- ]factor|2fa|mfa|sign[- ]?in|log[- ]?in) codes?|one[- ]?time (?:pass)?(?:codes?|words?|pin)|one[- ]?time password|otp|codes? (?:de vérification|de sécurité|à usage unique|d['’]accès|de connexion|d['’]authentification|d['’]activation|de réinitialisation|de récupération|temporaire)";

/// Names of codes that also stand for a booking or an order.
const CONFIRMATION_CODE: &str = r"confirmation code|code de confirmation";

/// HTML mail can have a line break between the words of a name.
fn across_lines(names: &str) -> String {
    names.replace(' ', r"\s+")
}

/// Codes that anyone may have, right before the found one.
static PUBLIC: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)\b(?:discount|promo|promotion(?:al|nel)?|coupon|gift|voucher|postal|zip|area|country|dress|source|error|product|réduction|rabais)\s+code|\bcode\s+(?:promo|postal|de réduction|de rabais)",
    )
});
static YEAR: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:19|20)[0-9]{2}$"));

fn sign_in_codes(text: &str) -> Vec<Range<usize>> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        // "Enter the code below" also counts, but not "Use code SAVE20".
        pattern(&across_lines(&format!(
            r"(?i)\b(?:{SIGN_IN_CODE}|{CONFIRMATION_CODE}|(?:enter|use|type|entrez|utilisez|saisissez) (?:the|this|le|ce) code)\b"
        )))
    });
    static CODES: LazyLock<Regex> = LazyLock::new(|| pattern(&format!("(?i){CODE}")));
    static AROUND: LazyLock<[Regex; 3]> = LazyLock::new(|| {
        let names = across_lines(&format!("{SIGN_IN_CODE}|{CONFIRMATION_CODE}"));
        [
            // 481920 is your verification code
            format!(r#"({CODE})["”»)]?\s*(?:is|est|as|comme|[-–:])\s+(?:[\p{{L}}'’-]+\s+){{0,6}}?(?:{names})\b"#),
            // Enter 481920 to sign in
            format!(r"\b(?:enter|use|type|entrez|utilisez|saisissez)\s+(?:(?:the|this|le|ce)\s+)?(?:code\s+)?({CODE})[^.\n]{{0,30}}\b(?:sign in|log ?in|verify|vérifier|connecter)\b"),
            // Your code is 481920
            format!(r"\b(?:your|this|the|votre|le)\s(?:[\p{{L}}'’-]+\s){{0,3}}code\s*(?:is|est|:)[\s*]{{0,6}}({CODE})"),
        ]
        .map(|source| pattern(&format!("(?i){source}")))
    });

    let has_digit = |span: &Range<usize>| text[span.clone()].contains(|c: char| c.is_ascii_digit());
    let mut spans = Vec::new();
    for name in NAME.find_iter(text) {
        let end = text[name.end()..]
            .char_indices()
            .nth(100)
            .map_or(text.len(), |(i, _)| name.end() + i);
        let window = &text[name.end()..end];
        // A code sent to a phone names that number too.
        let phones = find_phones(window);
        let candidates: Vec<Range<usize>> = CODES
            .find_iter(window)
            .filter(|m| {
                let long = |p: &Range<usize>| p.len() > m.len();
                !phones
                    .iter()
                    .any(|p| p.start <= m.start() && m.end() <= p.end && long(p))
            })
            .map(|m| name.end() + m.start()..name.end() + m.end())
            .filter(|span| has_digit(span) && !is_date_or_amount(text, span))
            .collect();
        let year = |span: &&Range<usize>| YEAR.is_match(&text[(*span).clone()]);
        let best = candidates.iter().find(|span| !year(span));
        spans.extend(best.or(candidates.first()).cloned());
    }
    for around in AROUND.iter() {
        spans.extend(
            around
                .captures_iter(text)
                .filter(|c| !PUBLIC.is_match(&c[0]))
                .filter_map(|c| c.get(1))
                .map(|m| m.range())
                .filter(|span| has_digit(span) && !is_date_or_amount(text, span)),
        );
    }
    merged(spans)
}

/// Mail that lets someone in: with a sign-in code or link, a password reset,
/// a password or a key. Mostly told by its words, so that it also counts when
/// the code itself is not recognised.
pub(crate) fn lets_someone_in(text: &str) -> bool {
    says_it_lets_someone_in(text) || holds_what_lets_someone_in(text)
}

/// A password, a key or a sign-in code was found in the text.
pub(crate) fn holds_what_lets_someone_in(text: &str) -> bool {
    static BOOKING: LazyLock<Regex> =
        LazyLock::new(|| pattern(&across_lines(&format!(r"(?i)\b(?:{CONFIRMATION_CODE})\b"))));
    find(text).iter().any(|f| match f.kind {
        HiddenKind::Password | HiddenKind::Key => true,
        HiddenKind::SignInCode => !BOOKING.is_match(text),
        _ => false,
    })
}

/// The words of the text are those of mail that lets someone in.
pub(crate) fn says_it_lets_someone_in(text: &str) -> bool {
    /// Words that ordinary mail has no use for.
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        let words = [
            SIGN_IN_CODE,
            r"verification numbers?|numéros? de vérification",
            r"(?:backup|recovery) (?:codes?|keys?|phrase)",
            r"(?:codes?|clés?|phrase) de (?:secours|récupération)",
            r"(?:sign[- ]?in|log[- ]?in|magic) link|link to (?:sign|log)[- ]?in",
            r"one[- ]?time (?:(?:sign|log)[- ]?in )?link|single[- ]use link",
            r"lien (?:de connexion|magique|à usage unique|pour (?:vous )?connecter)",
            r"(?:code|[0-9]{4,8})\b[^.\n]{0,30} (?:to (?:sign|log)[- ]?in|pour (?:vous )?connecter)",
            r"reset(?:ting)? (?:[\p{L}\p{N}'’.&-]+ ){0,4}password",
            r"password (?:reset|recovery)",
            r"forgot(?:ten)? (?:your |my )?password",
            r"réinitialis\p{L}+ (?:(?:de )?votre|le|du|mon) mot de passe",
            r"mot de passe oublié",
        ];
        pattern(&across_lines(&format!(r"(?i)\b(?:{})\b", words.join("|"))))
    });
    /// A code that is named only as "your code": "481516 is your Acme code",
    /// or alone on the line after "Here is your code".
    static YOUR_CODE: LazyLock<Regex> = LazyLock::new(|| {
        let name = r"(?:your|votre)\s(?:[\p{L}\p{N}'’.&-]+\s){0,3}code";
        let number = r"(?:[0-9]{4,8}|[0-9]{3}[ -][0-9]{3})";
        pattern(&format!(
            r"(?i)\b[0-9]{{4,8}}\s(?:is|est)\s{name}\b|\b{name}\b[^\n]{{0,20}}\n\s*{number}[^\S\n]*(?:\n|$)"
        ))
    });
    /// Short names of a password. "Pass" is also a ticket, so it counts
    /// beside a user name only, and a value after "pw" mixes letters and digits.
    static SHORT_NAMES: LazyLock<[Regex; 3]> = LazyLock::new(|| {
        [
            r"\bpw\b\s*(?:[:=]|is\b|est\b)?\s*(\S{4,})",
            r"\bpass\s*[:=]\s*\S{4,}",
            r"\b(?:user ?name|user|login|identifiant|utilisateur)\s*[:=]",
        ]
        .map(|source| pattern(&format!("(?i){source}")))
    });
    let [pw, pass, user] = &*SHORT_NAMES;
    let mixes = |value: &str| {
        value.contains(|c: char| c.is_ascii_digit()) && value.contains(char::is_alphabetic)
    };
    WORDS.is_match(text)
        || YOUR_CODE
            .find_iter(text)
            .any(|m| !PUBLIC.is_match(m.as_str()))
        || pw.captures_iter(text).any(|c| mixes(&c[1]))
        || (pass.is_match(text) && user.is_match(text))
        || says_so_beside_a_link_or_a_code(text)
}

/// A text of at most this many characters is one line, as a subject is.
const ONE_LINE: usize = 80;
/// Sign-in mail is short. Counted without the links, which can be long.
const SHORT_MAIL: usize = 1_000;
/// How far from the words a link or a code may stand, before and after.
const NEAR: (usize, usize) = (80, 160);

/// Words that ordinary mail also has: "sign in", "log in", "verify your
/// account", "change your password", "confirm your email address". "Sign in
/// to read more" stands at the foot of a newsletter, a bank writes "log in to
/// see your statement", and a colleague sends a link to sign in to. So they
/// count only in a short mail, and only with more beside them:
///
/// - Words about signing in count beside a link that carries a token. Beside
///   any other link or a number they count when the mail also says that it
///   was asked for or runs out: "expires in 10 minutes", "if you didn't
///   request this". "Verify it's you" also counts beside a code alone.
/// - Words about a new password count beside the address of a link, and in a
///   single line, such as a subject.
/// - Words about an account to confirm or an invitation to accept count
///   beside a link that carries a token.
///
/// Mail that arrived with formatting only has lost the addresses of its
/// links. For words about signing in, the words "link" and "button" stand
/// for a link then.
fn says_so_beside_a_link_or_a_code(text: &str) -> bool {
    static NEW_PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
        words(&[
            r"(?:choose|set|create|change|pick|update) (?:a|your) (?:new )?password",
            r"set (?:up )?a new password",
            r"(?:choisi|défini|cré|modifi|chang)\p{L}* (?:un|votre|de) (?:nouveau )?mot de passe",
            r"recover(?:ing)? your account|account recovery",
            r"récupér\p{L}+ (?:de )?votre compte|récupération d[eu] (?:votre )?compte",
        ])
    });
    static SIGN_IN: LazyLock<Regex> = LazyLock::new(|| {
        words(&[
            r"sign in|log in|(?:signing|logging) in|login to",
            // "Login" also names a page, so it counts as "your login" only.
            r"(?:your|votre) (?:[\p{L}\p{N}'’.&-]+ )?login|login (?:details|credentials|information)",
            r"(?:vous|me|te|se|nous) connecter|connectez-vous|connexion à",
            IDENTITY,
            r"verify your (?:e-?mail(?: address)?|account|address|device|login)",
            r"vérifi(?:er|ez) votre (?:adresse|compte|e-?mail|courriel)",
        ])
    });
    static YOURSELF: LazyLock<Regex> = LazyLock::new(|| words(&[IDENTITY]));
    /// A new account, or one that was locked: its link signs in whoever
    /// opens it, and often asks for a first password.
    static FIRST_TIME: LazyLock<Regex> = LazyLock::new(|| {
        words(&[
            r"(?:confirm|activate|unlock) (?:your|my) (?:account|e-?mail(?: address)?)",
            r"(?:confirm|activ|déverrouill|débloqu)(?:er|ez) (?:votre|mon) (?:compte|adresse(?: e-?mail| électronique)?|e-?mail|courriel)",
            r"accept (?:the |this |your )?invitation|invited you to join",
            r"accept(?:er|ez) (?:l['’]|cette |votre )invitation|vous invite à rejoindre",
            r"set(?:ting)? up your account|configur(?:er|ez) votre compte",
        ])
    });
    /// The mail was asked for, runs out or is for one person only.
    static ASKED: LazyLock<Regex> = LazyLock::new(|| {
        words(&[
            r"expir(?:es?|era)|valid for|valable|only be used once|usage unique",
            r"did(?:n['’]t| not) (?:request|ask)|n['’]avez pas demandé",
            r"ignore this|ignorez|do(?:n['’]t| not) share|ne (?:le |la )?(?:communiquez|partagez)",
            // "It works for 10 minutes", but not "every 8 hours" or "(20 minutes)".
            r"(?:for|within|pendant|dans|sous) [0-9]{1,2} ?(?:min(?:ute)?s?|hours?|heures?)",
        ])
    });
    /// "I can't log in" asks for help, and "a new login to" reports one.
    static TROUBLE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?i)\b(?:can(?:['’]t|not| not)|could(?:n['’]t| not)|unable to|not able to|trouble|problems?|issues?|n['’]arrive pas à|impossible de|new|recent|unusual|suspicious|nouvelle|récente|inhabituelle|suspecte)\s+(?:\p{L}+\s+)?$",
        )
    });
    /// "Log in to your account to track it" is about the parcel.
    static PURPOSE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?i)^(?:\s+(?:to|into|at|on|à|sur)\s+(?:your|my|the|our|votre|mon|le|la)\s+[\p{L}' -]{1,30}?)?\s+(?:to|and|pour|et)\s+(?:read|view|see|track|manage|check|update|download|review|pay|reply|comment|join|follow|lire|voir|suivre|gérer|consulter|payer|répondre|télécharger)\b",
        )
    });
    static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\bhttps?://\S+|\bwww\.\S+"));
    static LINK_WORD: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?i)\b(?:link|button|lien|bouton)\b"));
    /// "#4815" is the number of a ticket.
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?:^|[^#0-9])\b([0-9]{4,8}|[0-9]{3}[ -][0-9]{3})\b"));

    let meant = |words: &regex::Match| {
        let before = back(text, words.start(), 40);
        !TROUBLE.is_match(&text[before..words.start()]) && !PURPOSE.is_match(&text[words.end()..])
    };
    let new_password: Vec<regex::Match> = NEW_PASSWORD.find_iter(text).filter(meant).collect();
    if new_password.is_empty() && !SIGN_IN.is_match(text) && !FIRST_TIME.is_match(text) {
        return false;
    }
    let length = text.chars().count();
    if !new_password.is_empty() && length <= ONE_LINE {
        return true;
    }
    // Each link with whether it carries a token.
    let links: Vec<(Range<usize>, bool)> = LINK
        .find_iter(text)
        .map(|m| (m.range(), carries_token(m.as_str())))
        .collect();
    let in_links: usize = links
        .iter()
        .map(|(link, _)| text[link.clone()].chars().count())
        .sum();
    if length - in_links > SHORT_MAIL {
        return false;
    }
    let near = |words: &regex::Match| {
        back(text, words.start(), NEAR.0)..forward(text, words.end(), NEAR.1)
    };
    // The links are in the order of the text, so those in a place are found
    // without looking at them all.
    let link_in = |near: &Range<usize>, with_token: bool| {
        let first = links.partition_point(|(link, _)| link.end <= near.start);
        links[first..]
            .iter()
            .take_while(|(link, _)| link.start < near.end)
            .any(|(_, token)| *token || !with_token)
    };
    let code_in = |near: &Range<usize>| {
        let window = &text[near.clone()];
        // A code sent to a phone names that number too.
        let phones = find_phones(window);
        NUMBER
            .captures_iter(window)
            .filter_map(|c| c.get(1))
            .filter(|m| !YEAR.is_match(m.as_str()))
            .filter(|m| {
                !phones
                    .iter()
                    .any(|p| p.start <= m.start() && m.end() <= p.end)
            })
            .map(|m| near.start + m.start()..near.start + m.end())
            .any(|span| !is_date_or_amount(text, &span))
    };
    let asked = ASKED.is_match(text);
    let signs_in = |words: regex::Match| {
        let near = near(&words);
        link_in(&near, true)
            || asked
                && (link_in(&near, false)
                    || LINK_WORD.is_match(&text[near.clone()])
                    || code_in(&near))
    };
    new_password.iter().any(|words| link_in(&near(words), true))
        || SIGN_IN.find_iter(text).filter(meant).any(signs_in)
        || YOURSELF.find_iter(text).any(|words| code_in(&near(&words)))
        || FIRST_TIME
            .find_iter(text)
            .any(|words| link_in(&near(&words), true))
}

/// "Verify it's you": the mail is there to tell who is signing in.
const IDENTITY: &str = r"verify (?:that )?it['’]s you|verify your identity|vérifi(?:er|ez) (?:votre identité|que c['’]est (?:bien )?vous)";

/// Any of these words, in either case and also across a line break.
fn words(any: &[&str]) -> Regex {
    pattern(&across_lines(&format!(r"(?i)\b(?:{})\b", any.join("|"))))
}

/// The link gives access to whoever has it: it names a token, a code or a
/// key, or a part of it is long and mixes letters and digits, as no word of
/// a title does. "/orders/4815162" and "/reports/q4-review" carry none.
fn carries_token(link: &str) -> bool {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)[?&](?:token|code|key)="));
    let host = link.find("://").map_or(0, |at| at + 3);
    let Some(path) = link[host..].find(['/', '?', '#']) else {
        return false;
    };
    let mixes = |part: &str| {
        part.len() >= 8
            && part.contains(|c: char| c.is_ascii_digit())
            && part.contains(|c: char| c.is_ascii_alphabetic())
    };
    NAMED.is_match(link)
        || link[host + path..]
            .split(['/', '?', '#', '&', '=', '.', '-'])
            .any(mixes)
}

/// The place this many characters before `at`, or the start of the text.
fn back(text: &str, at: usize, characters: usize) -> usize {
    text[..at]
        .char_indices()
        .rev()
        .nth(characters - 1)
        .map_or(0, |(i, _)| i)
}

/// The place this many characters after `at`, or the end of the text.
fn forward(text: &str, at: usize, characters: usize) -> usize {
    text[at..]
        .char_indices()
        .nth(characters)
        .map_or(text.len(), |(i, _)| at + i)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with what was found in it replaced by its kind.
    fn hide(text: &str) -> String {
        let mut result = String::new();
        let mut copied = 0;
        for found in find(text) {
            result += &text[copied..found.span.start];
            result += &format!("<{:?}>", found.kind);
            copied = found.span.end;
        }
        result + &text[copied..]
    }

    fn check(examples: &[(&str, &str)]) {
        let wrong: Vec<_> = examples
            .iter()
            .map(|(text, expected)| (hide(text), expected))
            .filter(|(hidden, expected)| hidden != *expected)
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Numbers that card companies publish for testing.
    #[test]
    fn card_numbers() {
        check(&[
            ("Card 4111 1111 1111 1111", "Card <Card>"),
            ("4111-1111-1111-1111", "<Card>"),
            ("(4111111111111111)", "(<Card>)"),
            ("5555 5555 5555 4444, thanks", "<Card>, thanks"),
            ("Amex 3782 822463 10005.", "Amex <Card>."),
            ("378282246310005", "<Card>"),
            ("6011 0009 9013 9424", "<Card>"),
            // With its name, also with a wrong check digit.
            ("Card number: 4111 1111 1111 1112", "Card number: <Card>"),
            (
                "Carte de crédit : 4111111111111112",
                "Carte de crédit : <Card>",
            ),
            ("Card number\n4111111111111112", "Card number\n<Card>"),
            // An order number written like a card is one.
            ("Order 4111 1111 1111 1111", "Order <Card>"),
            // Nothing of it is left when another number stands before it.
            ("2026 4111 1111 1111 1111", "2026 <Card>"),
            ("CVV: 123", "CVV: <Card>"),
            ("CVC 1234, exp 04/29", "CVC <Card>, exp 04/29"),
            ("Cryptogramme visuel : 123", "Cryptogramme visuel : <Card>"),
        ]);
    }

    #[test]
    fn numbers_that_are_no_cards_stay() {
        for text in [
            "Card ending in 4242",
            "Visa **** 4242",
            "4111 1111 1111 1112",
            "Order number: 4111111111111111",
            "Tracking 4111111111111111",
            "Commande n° 4111111111111111",
            "Sent 20261224101535",
            "file_4111111111111111.pdf",
            "020 7946 0958 07700 900123",
            "Your card expires 04/2029",
        ] {
            assert_eq!(hide(text), text);
        }
    }

    /// Examples that banks and standards publish.
    #[test]
    fn bank_accounts() {
        check(&[
            ("IBAN DE89 3704 0044 0532 0130 00", "IBAN <BankAccount>"),
            ("DE89370400440532013000.", "<BankAccount>."),
            (
                "Pay GB29 NWBK 6016 1331 9268 19 by Friday",
                "Pay <BankAccount> by Friday",
            ),
            ("fr14 2004 1010 0505 0001 3m02 606", "<BankAccount>"),
            ("GB82-WEST-1234-5698-7654-32", "<BankAccount>"),
            // With its name, also with wrong check digits.
            ("IBAN: DE88 3704 0044 0532 0130 00", "IBAN: <BankAccount>"),
            (
                "Transit 00012, institution 003, account 1234567",
                "Transit <BankAccount>, institution <BankAccount>, account <BankAccount>",
            ),
            ("Transit number\n00012", "Transit number\n<BankAccount>"),
            (
                "Account number: 12-3456-789",
                "Account number: <BankAccount>",
            ),
            (
                "Numéro de compte : 1234567",
                "Numéro de compte : <BankAccount>",
            ),
            (
                "Compte bancaire n° 1234567",
                "Compte bancaire n° <BankAccount>",
            ),
            ("Routing number 021000021", "Routing number <BankAccount>"),
            ("Sort code 12-34-56", "Sort code <BankAccount>"),
        ]);
    }

    #[test]
    fn identity_numbers() {
        check(&[
            ("SIN 046 454 286", "SIN <IdentityNumber>"),
            (
                "My number is 046 454 286.",
                "My number is <IdentityNumber>.",
            ),
            ("My sin is 046454286", "My sin is <IdentityNumber>"),
            (
                "Social insurance number: 046454287",
                "Social insurance number: <IdentityNumber>",
            ),
            ("NAS : 046-454-286", "NAS : <IdentityNumber>"),
            (
                "Numéro d’assurance sociale\n046 454 286",
                "Numéro d’assurance sociale\n<IdentityNumber>",
            ),
            ("SSN 078-05-1120", "SSN <IdentityNumber>"),
            (
                "It is 078-05-1120, I think",
                "It is <IdentityNumber>, I think",
            ),
            ("ssn: 078051120", "ssn: <IdentityNumber>"),
            ("AB 12 34 56 C", "<IdentityNumber>"),
            ("NI number: QQ123456C", "NI number: <IdentityNumber>"),
            ("Aadhaar: 9999 4105 7058", "Aadhaar: <IdentityNumber>"),
            ("9999 4105 7058", "<IdentityNumber>"),
            (
                "Aadhaar number 999941057050",
                "Aadhaar number <IdentityNumber>",
            ),
            ("Passport no. AB123456", "Passport no. <IdentityNumber>"),
            ("Passeport : 12AB34567", "Passeport : <IdentityNumber>"),
            (
                "Driver's licence A1234-56789-01234",
                "Driver's licence <IdentityNumber>",
            ),
            (
                "Permis de conduire : A1234-567890-12",
                "Permis de conduire : <IdentityNumber>",
            ),
            (
                "Health card 1234-567-890-AB is due",
                "Health card <IdentityNumber> is due",
            ),
            ("RAMQ: ABCD 1234 5678", "RAMQ: <IdentityNumber>"),
            ("Tax ID: 12-3456789", "Tax ID: <IdentityNumber>"),
        ]);
    }

    #[test]
    fn dates_of_birth() {
        check(&[
            ("Date of birth: 12 March 1980", "Date of birth: <BirthDate>"),
            ("DOB 1980-03-12", "DOB <BirthDate>"),
            ("D.O.B.: 12/03/80", "D.O.B.: <BirthDate>"),
            (
                "She was born on March 12, 1980.",
                "She was born on <BirthDate>.",
            ),
            ("Date of birth\n12.03.1980", "Date of birth\n<BirthDate>"),
            (
                "Date de naissance : 1er février 1980",
                "Date de naissance : <BirthDate>",
            ),
            ("née le 12 août 1980", "née le <BirthDate>"),
        ]);
    }

    #[test]
    fn other_numbers_and_dates_stay() {
        for text in [
            "Account ending in 4242",
            "Your account, 2026-12-24",
            "Account balance: 12,500.00 EUR",
            "account 12500.00 EUR",
            "In transit since 14:30",
            "An institution since 1850",
            "Invoice 2041 for 3,480.00 EUR",
            "The savings are 1,250,000.00 CAD",
            "DE12 is a road, and so is GB34 in the north",
            "046 454 287",
            "Mobile 046 454 286",
            "+33 046 454 286",
            "Order 046 454 286",
            "Order 078-05-1120",
            "Tracking 9999 4105 7058",
            "1234 5678 9012",
            "Toronto, ON M5V 2T6",
            "Boston, MA 02134-1234",
            "Passport expires 2027-01-15",
            "Passport renewal takes 10 days",
            "Health card 2026-12-24",
            "It is a sin 12345 times over",
            "The meeting is on 12 March 2027",
            "Birthday party, 12 March 2027",
            "f47ac10b-58cc-0372-8567-0e02b2c3d479",
        ] {
            assert_eq!(hide(text), text);
        }
    }

    /// 2363 is the usual example. The others are published by UIDAI for tests.
    #[test]
    fn verhoeff_check_digits() {
        for valid in ["2363", "999941057058", "999971658847", "999933119405"] {
            assert!(verhoeff(&digits(valid)), "{valid}");
        }
        for wrong in ["2364", "2336", "999941057085", "999941057057"] {
            assert!(!verhoeff(&digits(wrong)), "{wrong}");
        }
    }

    #[test]
    fn passwords_and_pins() {
        check(&[
            ("Password: Winter-2026!", "Password: <Password>"),
            (
                "password = hunter2, thanks",
                "password = <Password>, thanks",
            ),
            ("Password: sunshine", "Password: <Password>"),
            (
                "Password (temporary): abc.def",
                "Password (temporary): <Password>",
            ),
            (
                "Password: \"blue horse battery\"",
                "Password: \"<Password>\"",
            ),
            (
                "App password: abcd efgh ijkl mnop",
                "App password: <Password>",
            ),
            ("Your password is sunshine.", "Your password is <Password>."),
            (
                "The password was changed to Winter-2026!",
                "The password was changed to <Password>",
            ),
            // HTML mail has a line break at every tag.
            ("Password:\nWinter-2026!\nBye", "Password:\n<Password>\nBye"),
            ("Password\nWinter-2026!\nBye", "Password\n<Password>\nBye"),
            (
                "Use password Winter-2026! there",
                "Use password <Password> there",
            ),
            ("Mot de passe : Hiver-2026!", "Mot de passe : <Password>"),
            (
                "Votre mot de passe est soleil",
                "Votre mot de passe est <Password>",
            ),
            ("PIN: 1234", "PIN: <Password>"),
            ("Your pin code is 123456", "Your pin code is <Password>"),
            ("NIP : 1234", "NIP : <Password>"),
            (
                "https://sam:pa55@host.example/a",
                "https://<Password>@host.example/a",
            ),
            // The longer find counts, so that nothing is left of the password.
            ("Password: 4111111111111111-ab!", "Password: <Password>"),
        ]);
    }

    /// Put together from parts, so that nobody takes them for real ones.
    #[test]
    fn keys_and_tokens() {
        let long = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6";
        for key in [
            format!("sk-{long}"),
            format!("sk-ant-api03-{long}"),
            format!("sk_live_{long}"),
            format!("ghp_{long}"),
            format!("github_pat_{long}"),
            format!("xoxb-{long}"),
            format!("AKIA{}", "ABCDEFGH12345678"),
            format!("AIza{long}"),
            format!("eyJ{long}.eyJ{long}.{long}"),
            format!(
                "-----BEGIN RSA PRIVATE KEY-----\n{long}\n{long}\n-----END RSA PRIVATE KEY-----"
            ),
        ] {
            assert_eq!(hide(&format!("Here: {key} ok")), "Here: <Key> ok", "{key}");
        }
        let cut_off = format!("-----BEGIN PRIVATE KEY-----\n{long}\n{long}");
        assert_eq!(hide(&cut_off), "<Key>");
        check(&[
            ("API key: 12ab34cd56", "API key: <Key>"),
            ("MY_API_KEY=12ab34cd56", "MY_API_KEY=<Key>"),
            ("access token\n12ab34cd56.", "access token\n<Key>."),
            ("Clé API : 12ab34cd56", "Clé API : <Key>"),
        ]);
    }

    #[test]
    fn sign_in_codes_before_and_after_their_words() {
        check(&[
            (
                "Your verification code is 481920",
                "Your verification code is <SignInCode>",
            ),
            (
                "481920 is your verification code",
                "<SignInCode> is your verification code",
            ),
            (
                "G-481920 is your Google verification code.",
                "<SignInCode> is your Google verification code.",
            ),
            (
                "Verification code\n481920\nBye",
                "Verification code\n<SignInCode>\nBye",
            ),
            ("Security code: 481 920", "Security code: <SignInCode>"),
            (
                "One-time password: 481920",
                "One-time password: <SignInCode>",
            ),
            (
                "Your sign-in code: X7K-92P",
                "Your sign-in code: <SignInCode>",
            ),
            (
                "Login code\n4\n8\n1\n9\n2\n0\nBye",
                "Login code\n<SignInCode>\nBye",
            ),
            (
                "The verification code expires in 10 minutes. Enter 481920.",
                "The verification code expires in 10 minutes. Enter <SignInCode>.",
            ),
            (
                "Your 2026 security code (sent 2026-12-24): 481920",
                "Your 2026 security code (sent 2026-12-24): <SignInCode>",
            ),
            (
                "Use 481920 as your login code",
                "Use <SignInCode> as your login code",
            ),
            ("Enter 481920 to sign in", "Enter <SignInCode> to sign in"),
            ("Your code is 481920", "Your code is <SignInCode>"),
            (
                "Your password reset code is 481920",
                "Your password reset code is <SignInCode>",
            ),
            ("Reset code\n481920", "Reset code\n<SignInCode>"),
            (
                "Your verification\ncode is\n481920",
                "Your verification\ncode is\n<SignInCode>",
            ),
            (
                "Your Example Account code is 481920",
                "Your Example Account code is <SignInCode>",
            ),
            (
                "Enter the code below to verify your address\n481920",
                "Enter the code below to verify your address\n<SignInCode>",
            ),
            (
                "Votre code de réinitialisation est 481920",
                "Votre code de réinitialisation est <SignInCode>",
            ),
            (
                "Your Example code: 481920",
                "Your Example code: <SignInCode>",
            ),
            (
                "Votre code de vérification : 481920",
                "Votre code de vérification : <SignInCode>",
            ),
            (
                "481920 est votre code de sécurité",
                "<SignInCode> est votre code de sécurité",
            ),
            ("Votre code est 481920", "Votre code est <SignInCode>"),
            (
                "Confirmation code: QX7P2M",
                "Confirmation code: <SignInCode>",
            ),
            // The number the code went to is not the code.
            (
                "We sent a security code to 202-555-0143",
                "We sent a security code to 202-555-0143",
            ),
        ]);
    }

    #[test]
    fn links() {
        check(&[
            (
                "https://bank.example/reset?token=9f8a77c2",
                "https://bank.example/reset<Link>",
            ),
            (
                "(https://bank.example/reset?token=9f8a77c2).",
                "(https://bank.example/reset<Link>).",
            ),
            (
                "https://docs.example/d/1AbCdEfGh2IjKlMnOp/edit",
                "https://docs.example/d/<Link>",
            ),
            ("https://x.example/#key=abc", "https://x.example/<Link>"),
            ("https://x.example?key=abc", "https://x.example<Link>"),
            ("www.x.example/a?b=1", "www.x.example/a<Link>"),
            (
                "bank.example/reset?token=9f8a77c2",
                "bank.example/reset<Link>",
            ),
            (
                "https://x.example/f47ac10b-58cc-0372-8567-0e02b2c3d479 ok",
                "https://x.example/<Link> ok",
            ),
            (
                "https://a.example/x?y=1 and https://b.example/z?w=2",
                "https://a.example/x<Link> and https://b.example/z<Link>",
            ),
            // A link is not taken for the password it can reset.
            (
                "Reset your password: https://bank.example/reset?token=9f8a77c2",
                "Reset your password: https://bank.example/reset<Link>",
            ),
        ]);
    }

    #[test]
    fn harmless_words_and_links_stay() {
        for text in [
            "Your password has expired",
            "Your password is required.",
            "Your password is too short",
            "We will never ask for your password by email",
            "Forgot your password? Ask us",
            "Votre mot de passe est expiré",
            "The password policy changes in January",
            "Use code SAVE20",
            "Your discount code is SAVE20",
            "Code promo : NOEL2026",
            "Your postal code is M5V2T6",
            "The meeting code of conduct",
            "The security code review is on 2026-12-24 at 10:30",
            "A pin on the map, 12 of them",
            "The key point: 2026 was good",
            "Press any key to go on",
            "https://news.example/2026/12/why-the-tide-turns",
            "https://news.example/10-tips-for-better-sleep-in-2027",
            "https://shop.example/orders/0123456789",
            "See https://x.example/a/b.",
            "Yes and/or no",
        ] {
            assert_eq!(hide(text), text);
        }
    }

    #[test]
    fn mail_that_lets_someone_in_is_told_by_its_words() {
        for text in [
            "Your verification code: four eight one nine",
            "Here is your sign-in link",
            "Reset your password",
            "Reset password",
            "Reset your Example Account password",
            "Password reset requested",
            "Password recovery",
            "Enter 481920 to sign in",
            "Use the code below to sign in: four eight one nine",
            "Your Example code: 481920",
            "Votre code de connexion",
            "Réinitialisation de votre mot de passe",
            "The password is sunshine",
            "API key: 12ab34cd56",
            "481516 is your Acme code",
            "481516 est votre code Acme",
            "Your verification number is 481516.",
            "Here is your one time link",
            "Your link to sign in",
            "Your recovery key is ABCD-EFGH-IJKL-MNOP",
            "Backup codes",
            "Vos codes de secours",
            "Change your password",
            "Set a new password",
            "Account recovery",
            "Choisissez un nouveau mot de passe",
            "Username: ada\nPass: Winter-2026!",
            "the pw is tulip-garden-77",
            "Here's your code\n481 516",
            "Tap to finish signing in: https://acme.example/s/3f9c0a7e",
            "Verify it's you\nEnter 481516 on the screen to continue.",
            "Cliquez ici pour vous connecter : https://acme.example/s/3f9c0a7e",
        ] {
            assert!(lets_someone_in(text), "{text}");
        }
        for text in [
            "We will never ask for your password by email",
            "Your booking is confirmed. Confirmation code: QX7P2M",
            "Use code SAVE20",
            "Your password was stored safely, and we reset the clock",
            "Card 4111 1111 1111 1111",
            "https://news.example/issue?utm=1",
            "90210 is your postal code",
            "Sign in to read more: https://news.example/issue/48",
            "Log in to your account to track it: https://shop.example/orders/4815162",
            "Can you verify the numbers in https://docs.example/d/1Zx81kqPw0aLm",
            "I can't log in to staging: https://staging.example/status",
            "The pass is valid until 2027",
            "Day pass: 2-day lift ticket",
            "Thanks for your code, I ran it on 20000 rows",
            "Sign in",
            "Your order 4815162 has shipped",
        ] {
            assert!(!lets_someone_in(text), "{text}");
        }
    }

    #[test]
    fn links_that_carry_a_token() {
        for link in [
            "https://acme.example/login/callback?token=abc",
            "https://acme.example/wp-login.php?action=rp&key=abc&login=ada",
            "https://acme.example/auth?code=abc",
            "https://acme.example/s/3f9c0a7e",
            "https://join.acme.example/t/acme/invite/zt-3f9c0a7e8d1c2e3f",
            "www.acme.example/l/Zx81kqPw0aLm.",
            "https://acme.example/auth?t=3f9c0a7e8d1c",
        ] {
            assert!(carries_token(link), "{link}");
        }
        for link in [
            "https://acme.example/login",
            "https://acme3.example4you.example",
            "https://shop.example/account/orders/4815162",
            "https://shop.example/orders/112-4815162-3421234",
            "https://jira.acme.example/browse/APP-48151",
            "https://slides.acme.example/d/q4-review",
            "https://news.example/issue/48?utm_source=mail",
            "https://news.example/2026/12/10-tips-for-better-sleep",
            "https://meet.example/abc-defg-hij",
            "https://acme.example/pw/new?t=abc",
        ] {
            assert!(!carries_token(link), "{link}");
        }
    }

    /// A later rule's find that shares only a part with an earlier one
    /// becomes one find with it, named by the earlier one.
    #[test]
    fn finds_that_share_a_part_become_one() {
        check(&[
            ("Account 12345678 4111 1111 1111 1111", "Account <Card>"),
            ("SIN 046 454 286 4111 1111 1111 1111", "SIN <Card>"),
            ("NHS 943 476 5919 4111 1111 1111 1111", "NHS <Card>"),
            (
                "Aadhaar 2345 6789 0124 5555 5555 5555 4444",
                "Aadhaar <Card>",
            ),
            (
                "passport AB1234567 DE89 3704 0044 0532 0130 00",
                "passport <BankAccount>",
            ),
        ]);
    }

    /// Joining two finds must not reach into a third.
    #[test]
    fn finds_are_in_the_order_of_the_text_and_never_overlap() {
        let values = [
            "Account 12345678",
            "4111 1111 1111 1111",
            "SIN 046 454 286",
            "NHS 943 476 5919",
            "Aadhaar 2345 6789 0124",
            "5555 5555 5555 4444",
            "passport AB1234567",
            "DE89 3704 0044 0532 0130 00",
            "PIN 4821",
            "DOB 1980-03-12",
        ];
        for first in values {
            for second in values {
                for third in values {
                    let text = format!("{first} {second} {third}");
                    let mut end = 0;
                    for found in find(&text) {
                        assert!(end <= found.span.start, "{text}");
                        assert!(found.span.start < found.span.end, "{text}");
                        end = found.span.end;
                    }
                    assert!(end <= text.len(), "{text}");
                }
            }
        }
    }

    #[test]
    fn a_huge_message_does_not_stall() {
        let text = "4111 1111 1111 1111 or 2026-12-24 Card: ".repeat(40_000);
        let start = std::time::Instant::now();
        assert!(!hide(&text).contains("1111"));
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }
}
