//! Finds details that no AI provider needs in order to sort, summarise or
//! answer mail: card numbers, passwords and the like. They are recognised by
//! their shape or by the words next to them, so some will be missed. When in
//! doubt, a number is hidden.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use sortwren_core::model::HiddenKind;

use crate::redact::pattern;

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
const RULES: [(HiddenKind, Rule); 1] = [(HiddenKind::Card, cards)];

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

    #[test]
    fn a_huge_message_does_not_stall() {
        let text = "4111 1111 1111 1111 or 2026-12-24 Card: ".repeat(40_000);
        let start = std::time::Instant::now();
        assert!(!hide(&text).contains("1111"));
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }
}
