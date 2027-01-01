//! Times what an agent's call waits for while details are replaced: a page of
//! 50 search results and a conversation of 40,000 characters. Also times the
//! look at every conversation for mail that lets someone in, which the app
//! takes in the background, and checks that mail written to stall it does
//! not. Synthetic mail.
//! See the numbers with
//! `cargo test --release -p deskpost-ai --test performance -- --nocapture`.
//!
//! It prints and sets no limit yet: the budget for `CONSTRAINTS.md` is the
//! owner's to choose from the first measurements.

use std::time::{Duration, Instant};

use deskpost_ai::{for_agent, lets_someone_in};
use deskpost_core::model::{Address, Message, ThreadCan, ThreadDetail, ThreadSummary};

const PAGE: usize = 50;
const CONVERSATION: usize = 40_000;
/// A long mail. Most are shorter, so most pages are faster than this one.
const MESSAGE: usize = 4_000;

/// A mailbox that is looked at in the background, three messages each. A
/// build without optimisation is many times slower, so it looks at fewer.
const CONVERSATIONS: usize = if cfg!(debug_assertions) { 200 } else { 1_000 };
/// Most mail is about this long.
const SHORT_MESSAGE: usize = 1_500;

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

/// Ordinary mail with the words and numbers that sign-in mail also has. None
/// of it lets someone in, so every line of it is read to the end.
const ORDINARY: [&str; 8] = [
    "Hello Sam, thank you for the quick answer about the garden party.",
    "The December invoice 20261204 is 1,250.00 EUR, due on 2027-01-15.",
    "Your order 4815162 is on its way. Log in to your account to track it:",
    "https://shop.example/account/orders/4815162",
    "Sign in to read the rest of this story at https://news.example/2026/12/tide",
    "Can you verify the numbers in the sheet before the meeting on Monday?",
    "Meeting ID: 481 516 237, and the room is booked from 10:00 to 11:30.",
    "> On Thursday you wrote that the train leaves at 09:40 from platform 4.",
];

/// Mail of this many characters, made of these lines.
fn text_of(lines: &[&str], seed: usize, characters: usize) -> String {
    let mut text = String::with_capacity(characters + 100);
    let mut line = seed;
    while text.len() < characters {
        text.push_str(lines[line % lines.len()]);
        text.push('\n');
        line += 1;
    }
    text.truncate(characters);
    text
}

/// Mail of this many characters, with a detail in every other line.
fn mail(seed: usize, characters: usize) -> String {
    text_of(&LINES, seed, characters)
}

fn conversation(id: i64, subject: &str, texts: Vec<String>) -> ThreadDetail {
    let sender = Address {
        name: Some("Ana Reyes".into()),
        email: "ana@reyes.example".into(),
    };
    let messages: Vec<Message> = (1..)
        .zip(texts)
        .map(|(n, text)| Message {
            id: id * 10 + n,
            thread_id: id,
            from: sender.clone(),
            reply_to: vec![],
            to: vec![],
            cc: vec![],
            date: n,
            subject: subject.into(),
            text,
            has_html: false,
            unread: true,
            attachments: vec![],
            can_unsubscribe: false,
        })
        .collect();
    ThreadDetail {
        summary: ThreadSummary {
            id,
            account_id: "account-1".into(),
            subject: subject.into(),
            participants: vec![],
            snippet: String::new(),
            last_date: 0,
            message_count: u32::try_from(messages.len()).unwrap(),
            unread: true,
            favourite: false,
            has_attachments: false,
            category_id: None,
            reason: None,
            snoozed_until: None,
            can: ThreadCan::default(),
        },
        messages,
    }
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

/// How long one pass takes, after the patterns were compiled on a few. One
/// pass, as a build without optimisation takes seconds for it.
fn once(conversations: &[ThreadDetail]) -> (Duration, usize) {
    let warm = conversations.iter().take(10);
    assert!(warm.filter(|c| lets_someone_in(c)).count() <= 10);
    let start = Instant::now();
    let found = conversations.iter().filter(|c| lets_someone_in(c)).count();
    (start.elapsed(), found)
}

#[test]
fn looking_for_mail_that_lets_someone_in_is_timed() {
    let mailbox = |subject: &str, lines: &[&str]| -> Vec<ThreadDetail> {
        (0..CONVERSATIONS)
            .map(|n| {
                let texts = (0..3).map(|m| text_of(lines, n + m, SHORT_MESSAGE));
                conversation(i64::try_from(n).unwrap() + 1, subject, texts.collect())
            })
            .collect()
    };
    let (time, found) = once(&mailbox("Your order 4815162 has shipped", &ORDINARY));
    println!(
        "{CONVERSATIONS} ordinary conversations of 3 messages of {SHORT_MESSAGE} characters: {time:.1?}"
    );
    assert_eq!(found, 0);

    let (time, found) = once(&mailbox("Invoice for December", &LINES));
    println!("{CONVERSATIONS} conversations with a password in them: {time:.1?}, {found} found");
    assert_eq!(found, CONVERSATIONS);

    let long = [conversation(
        1,
        "Minutes",
        vec![text_of(&ORDINARY, 0, CONVERSATION)],
    )];
    let (time, found) = once(&long);
    println!("One ordinary message of {CONVERSATION} characters: {time:.1?}");
    assert_eq!(found, 0);
}

/// Far longer than mail is. A build without optimisation is many times
/// slower, so it reads a small part of it.
const HUGE: usize = if cfg!(debug_assertions) {
    50_000
} else {
    2_000_000
};

/// Text of about `HUGE` bytes: `piece` again and again.
fn again(piece: &str) -> String {
    piece.repeat(HUGE / piece.len())
}

/// Mail written to keep the rules busy: the start of what they look for,
/// again and again, and never or only late its end. Reading it must take a
/// time that grows with its length and no faster, or one mail could stall the
/// look at a whole mailbox. At two million characters, twice as long a mail
/// taking four times as long would be minutes.
#[test]
fn mail_written_to_stall_is_read_in_time() {
    let link = |path: &str| format!("https://acme.example/{path}");
    let hostile: Vec<(&str, String)> = vec![
        ("sign in", again("sign in ")),
        ("log in to your", again("log in to your ")),
        ("words and blank lines", again("confirm\n\n\n your\n\n\n ")),
        ("one word, then spaces", format!("confirm{}", again(" "))),
        ("verify it's", again("verify it's ")),
        (
            "accept the",
            again("accept the invited you to set up your "),
        ),
        (
            "change your",
            again("can't change your new password change a "),
        ),
        ("digits", again("1 12 1 12 min ")),
        ("did not", again("did not didn't do not ne le ")),
        ("accents", again("vérifiez votre défini ")),
        ("your code", again("your code\n481516 x\n")),
        (
            "one link of pieces",
            format!("Sign in: {}", link(&again("a1b2c3/"))),
        ),
        (
            "one link of names",
            format!("Sign in: {}", link(&again("?a=1&to=ken&"))),
        ),
        (
            "one link of words",
            format!("Sign in: {}", link(&again("connectez-vous/"))),
        ),
        (
            "900 links of words",
            format!(
                "Il expire. {}",
                format!("{} ", link(&"connectez-vous/".repeat(HUGE / 900 / 15))).repeat(900)
            ),
        ),
        (
            "words between 100 links",
            format!("{} sign in ", link(&"a1b2c3/".repeat(HUGE / 100 / 7))).repeat(100),
        ),
        (
            "short links",
            again("log in https://a.example/1 confirm your account www.b.example/2 "),
        ),
    ];
    // The patterns are compiled on the first mail.
    assert!(lets_someone_in(&conversation(
        1,
        "Acme",
        vec!["Your sign-in code is 481516".into()]
    )));
    for (name, text) in hostile {
        let length = text.len();
        let mail = conversation(1, "Acme", vec![text]);
        let start = Instant::now();
        let found = lets_someone_in(&mail);
        let time = start.elapsed();
        println!("Written to stall, {name}, {length} bytes: {time:.1?}, {found}");
        assert!(time < Duration::from_secs(20), "{name}: {time:?}");
    }
}
