//! Finds details that no AI provider needs in order to sort, summarise or
//! answer mail: card numbers, passwords and the like. They are recognised by
//! their shape or by the words next to them, so some will be missed. When in
//! doubt, a number is hidden.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use sortwren_core::model::HiddenKind;

use crate::redact::{dates_and_amounts, pattern};

/// What may stand between a name and its value: "number", "is", a colon, or
/// a line break, which HTML mail has at every tag.
const GAP: &str = r#"(?:[^\S\n]*(?:(?:numbers?|num|no|nr|numéro|id)\b\.?|n[°º]))?[\s:=#(\-–—"'«“*]{0,8}(?:(?:is|was|est)\b[\s:"'«“*]{0,4})?"#;

pub(crate) struct Found {
    pub kind: HiddenKind,
    pub span: Range<usize>,
}

type Rule = fn(&str) -> Vec<Range<usize>>;

/// Where two rules find the same text, the first one names it. A longer find
/// takes the place of what lies inside it, so that nothing is left over.
const RULES: [(HiddenKind, Rule); 6] = [
    // Part of one can look like a card number.
    (HiddenKind::BankAccount, ibans),
    (HiddenKind::Card, cards),
    (HiddenKind::IdentityNumber, named_identity_numbers),
    (HiddenKind::BirthDate, birth_dates),
    (HiddenKind::BankAccount, named_bank_accounts),
    (HiddenKind::IdentityNumber, identity_numbers_by_shape),
];

/// All places to hide, in the order of the text and never overlapping.
pub(crate) fn find(text: &str) -> Vec<Found> {
    let mut found: BTreeMap<usize, Found> = BTreeMap::new();
    for (kind, rule) in RULES {
        for span in rule(text) {
            let inside: Vec<usize> = found
                .range(..span.end)
                .rev()
                .take_while(|(_, f)| f.span.end > span.start)
                .map(|(start, _)| *start)
                .collect();
            let holds = |f: &Range<usize>| {
                span.start <= f.start && f.end <= span.end && f.len() < span.len()
            };
            if inside.iter().all(|start| holds(&found[start].span)) {
                for start in inside {
                    found.remove(&start);
                }
                found.insert(span.start, Found { kind, span });
            }
        }
    }
    found.into_values().collect()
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
        for (text, expected) in examples {
            assert_eq!(hide(text), *expected, "{text}");
        }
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
    fn a_huge_message_does_not_stall() {
        let text = "4111 1111 1111 1111 or 2026-12-24 Card: ".repeat(40_000);
        let start = std::time::Instant::now();
        assert!(!hide(&text).contains("1111"));
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }
}
