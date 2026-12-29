//! Times what an agent's call waits for while details are replaced: a page of
//! 50 search results and a conversation of 40,000 characters. Synthetic mail.
//! See the numbers with
//! `cargo test --release -p sortwren-ai --test performance -- --nocapture`.
//!
//! It prints and sets no limit yet: the budget for `CONSTRAINTS.md` is the
//! owner's to choose from the first measurements.

use std::time::{Duration, Instant};

use sortwren_ai::for_agent;

const PAGE: usize = 50;
const CONVERSATION: usize = 40_000;
/// A long mail. Most are shorter, so most pages are faster than this one.
const MESSAGE: usize = 4_000;

const LINES: [&str; 8] = [
    "Hello Sam, thank you for the quick answer about the garden party.",
    "The December invoice is 1,250.00 EUR, due on 2027-01-15.",
    "Order number: 0123456789, sent on 24 Dec 2026 at 10:15.",
    "Please pay by card 4111 1111 1111 1111 or to IBAN DE89 3704 0044 0532 0130 00.",
    "Ring me on +44 7700 900123 or write to ana@reyes.example before Monday.",
    "The password is Winter-2026! and the door code is on the paper I gave you.",
    "See https://shop.example/orders/81?token=9f8a77c2 for the parcel.",
    "> On Thursday you wrote that the train leaves at 09:40 from platform 4.",
];

/// Mail of this many characters, with a detail in every other line.
fn mail(seed: usize, characters: usize) -> String {
    let mut text = String::with_capacity(characters + 100);
    let mut line = seed;
    while text.len() < characters {
        text.push_str(LINES[line % LINES.len()]);
        text.push('\n');
        line += 1;
    }
    text.truncate(characters);
    text
}

fn slowest(mut work: impl FnMut()) -> Duration {
    // The first run compiles the patterns, which happens once in the app.
    work();
    (0..10)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed()
        })
        .max()
        .unwrap_or_default()
}

#[test]
fn replacing_details_for_an_agent_is_timed() {
    let page: Vec<[String; 3]> = (0..PAGE)
        .map(|n| {
            [
                format!("Invoice {n} for card 4111 1111 1111 1111"),
                format!("Ana Reyes {n} (ana@reyes.example)"),
                mail(n, MESSAGE),
            ]
        })
        .collect();
    let mut replaced = 0;
    let time = slowest(|| {
        replaced = 0;
        for [subject, sender, text] in &page {
            let subject = for_agent(subject);
            let sender = for_agent(sender);
            let text = for_agent(text);
            assert!(text.snippet().chars().count() <= 201);
            replaced += subject.replaced + sender.replaced + text.replaced;
        }
    });
    println!("A page of {PAGE} with mail of {MESSAGE} characters: {time:.1?}, {replaced} replaced");
    assert!(replaced > 0);

    let conversation = mail(0, CONVERSATION);
    assert_eq!(conversation.chars().count(), CONVERSATION);
    let mut given = for_agent("");
    let time = slowest(|| given = for_agent(&conversation));
    println!(
        "A conversation of {CONVERSATION} characters: {time:.1?}, {} replaced",
        given.replaced
    );
    assert!(!given.text.contains("4111 1111 1111 1111"));
    assert!(!given.text.contains("Winter-2026!"));
    assert!(!given.text.contains("9f8a77c2"));
}
