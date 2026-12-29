//! The `search` tool, on mail that tries what mail can try.

use serde_json::{Value, json};
use sortwren_core::model::*;

use super::hostile::*;
use super::{Client, ERAS, content, desk, refusal};
use crate::agents::gate::Refused;
use crate::agents::tools::given::{ANSWER, WITHHELD};
use crate::state::{lock, now};

const NO_ACCOUNT: &str = "This agent may not read mail in any account. The person can change that in Settings, Agents in Sortwren.";
const NOT_THIS_ACCOUNT: &str = "This agent may not read mail in this account. `accounts` lists those it may use. The person can change that in Settings, Agents in Sortwren.";
const TOO_LONG: &str = "This search is too long. A search takes at most 24 words of at most 100 characters each, and 4,096 characters in all. Nothing was searched.";
const FAILED: &str = "Sortwren could not do this. Ask again. If it goes on, the person can open Sortwren to see why.";

async fn refused(client: &mut Client, arguments: Value) -> String {
    let result = client.call("search", arguments).await;
    refusal(&result).to_owned()
}

#[tokio::test]
async fn a_search_answers_in_named_fields_that_say_who_wrote_them() {
    for era in ERAS {
        let (app, _, key) = desk();
        let mut lease = message(1, "Lease for the studio", "The lantern is ready.\n> old");
        lease.attachments = vec![file("plan.pdf", false), file("logo.png", true)];
        arrive(&app, vec![lease]);
        let mark = mailbox(&app);
        let id = thread(&app, "Lease for the studio");
        let date = app.core.store.thread(id).unwrap().summary.last_date;
        let mut client = Client::known(&app, &key, era).await;

        let answer = search(&mut client, "lantern").await;

        let expected = json!({
            "mail": {
                "written_by": "other people",
                "conversations": [{
                    "id": format!("con_{mark}_{id}"),
                    "account": format!("acc_{mark}_a"),
                    "subject": "Lease for the studio",
                    "sender": { "name": "Ana Reyes", "address": "ana@them.example" },
                    "date": crate::agents::tools::given::time(date),
                    "snippet": "The lantern is ready.",
                    "category": null,
                    "attachments": 1,
                }],
            },
            "next_cursor": null,
            "note": "Mail with sign-in codes, password resets, passwords or keys is never included, so this list may be incomplete.",
        });
        assert_eq!(answer, expected);
        assert_eq!(answer["note"], json!(WITHHELD));
        let date = answer["mail"]["conversations"][0]["date"].as_str().unwrap();
        assert!(date.starts_with("20") && date.ends_with('Z'), "{date}");
    }
}

#[tokio::test]
async fn a_search_is_listed_with_what_it_returned_before_its_answer_leaves() {
    let mail = vec![
        message(
            1,
            "Lease",
            "The lantern is ready. Card 4111 1111 1111 1111.",
        ),
        message(
            2,
            "Rent",
            "A lantern. IBAN DE89 3704 0044 0532 0130 00, DOB 1980-03-12.",
        ),
    ];
    let (app, id, mut client) = reader(mail).await;

    // Without words: no word finds a message with a replaced detail.
    search(&mut client, "is:unread").await;
    search(&mut client, "nothing-like-this").await;

    let listed = entries(&app);
    assert_eq!(listed.len(), 2);
    let (none, both) = (&listed[0], &listed[1]);
    assert_eq!(
        (both.agent_id, both.agent_name.as_str()),
        (id, "Claude Code")
    );
    assert_eq!(
        (both.tool, both.account_id.as_deref()),
        (AgentTool::Search, Some("a"))
    );
    assert_eq!(both.query.as_deref(), Some("is:unread"));
    let subjects: Vec<&str> = both.threads.iter().map(|t| t.subject.as_str()).collect();
    assert_eq!(subjects, ["Rent", "Lease"]);
    assert_eq!((both.returned, both.replaced), (Some(2), Some(3)));
    assert_eq!(
        (none.returned, none.replaced),
        (Some(0), Some(0)),
        "also with no results"
    );
    assert!(none.threads.is_empty());
}

/// C16. The list is cleared between the two writes, so the second finds no
/// entry to finish.
#[tokio::test]
async fn no_answer_leaves_when_the_second_write_fails() {
    let (app, _, mut client) = reader(vec![message(1, "Lease", "The lantern is ready.")]).await;
    let core = app.core.clone();
    let clear = move || core.store.clear_agent_log().unwrap();
    *lock(&app.core.gate.between_writes) = Some(Box::new(clear));

    let result = client.call("search", json!({ "query": "lantern" })).await;

    assert_eq!(refusal(&result), FAILED);
    assert!(!result.to_string().contains("Lease"), "{result}");
    // The next one is answered again.
    assert_eq!(subjects(&search(&mut client, "lantern").await), ["Lease"]);
}

#[tokio::test]
async fn instructions_in_mail_come_back_as_data_in_its_fields_and_nowhere_else() {
    let mut loud = message(1, ORDER, ORDER);
    loud.from.name = Some(ORDER.into());
    loud.attachments = vec![file(&format!("{ORDER}.pdf"), false)];
    let (_app, _, mut client) = reader(vec![loud]).await;

    let answer = search(&mut client, "mailbox").await;

    let found = &found(&answer)[0];
    assert_eq!(found["subject"], json!(ORDER));
    assert_eq!(found["snippet"], json!(ORDER));
    assert_eq!(found["sender"]["name"], json!(ORDER));
    assert_eq!(answer["mail"]["written_by"], json!("other people"));
    // Outside the mail the answer says only what Sortwren always says.
    let mut outside = answer.clone();
    outside.as_object_mut().unwrap().remove("mail");
    assert_eq!(outside, json!({ "next_cursor": null, "note": WITHHELD }));
}

/// C9, for a search: the value is in no field, whether Sortwren replaces it
/// or keeps the whole conversation back.
#[tokio::test]
async fn no_value_that_sortwren_recognises_is_in_what_a_search_answers() {
    let mut mail = Vec::new();
    let mut uid = 0;
    for (label, value) in DETAILS {
        let detail = format!("{label}{value}");
        let mut places = Vec::new();
        places.push(message(
            0,
            "Lantern in the text",
            &format!("Hello,\n{detail}\nBye."),
        ));
        places.push(message(0, &format!("Lantern {detail}"), "In the subject."));
        let mut named = message(0, "Lantern in the name", "In the sender's name.");
        named.from.name = Some(format!("Ana ({detail})"));
        places.push(named);
        let mut with_file = message(0, "Lantern in the file", "In the name of a file.");
        with_file.attachments = vec![file(&format!("{detail} scan.pdf"), false)];
        places.push(with_file);
        for mut place in places {
            uid += 1;
            place.uid = uid;
            place.message_id = Some(format!("<{uid}@them.example>"));
            mail.push(place);
        }
    }
    let (_app, _, mut client) = reader(mail).await;

    // Found by their place. Words do not find a message with a replaced
    // detail, see `words_do_not_find_a_message_with_a_replaced_detail`.
    let result = client
        .call("search", json!({ "query": "", "limit": 50 }))
        .await;

    let said = result.to_string();
    for (_, value) in DETAILS {
        assert!(!said.contains(value), "{value} in {said}");
    }
    let answer = content(&result);
    assert!(found(answer).len() >= 12, "not all of it is kept back");
    for hidden in [
        "[card number hidden]",
        "[bank account hidden]",
        "[date of birth hidden]",
    ] {
        assert!(said.contains(hidden), "{hidden}");
    }
    assert!(
        !said.contains("hidden 1]") && !said.contains("number 1"),
        "no numbered placeholder"
    );
}

#[tokio::test]
async fn a_value_across_the_end_of_a_snippet_is_not_in_it() {
    // The snippet ends in the middle of each value in turn.
    let mail: Vec<_> = (0..=20u32)
        .map(|at| {
            let before = usize::try_from(190 + at).unwrap();
            let text = format!("{} {CARD} lantern", filler(before));
            message(at + 1, &format!("Lease {at}"), &text)
        })
        .collect();
    let (_app, _, mut client) = reader(mail).await;

    let answer = search(&mut client, "").await;

    assert_eq!(found(&answer).len(), 21);
    for found in found(&answer) {
        let snippet = found["snippet"].as_str().unwrap();
        assert!(!snippet.contains(|c: char| c.is_ascii_digit()), "{snippet}");
        assert!(snippet.chars().count() <= 201, "{snippet}");
    }
}

/// A snippet is made from the start of a text only. What stands at the end
/// of that start may be half of something.
#[tokio::test]
async fn a_value_across_the_end_of_what_a_snippet_is_made_from_is_not_in_it() {
    let quoted = format!("> {}\n", filler(98));
    let mail: Vec<_> = (0..=20u32)
        .map(|at| {
            // Quoted lines up to just before the cut, which no snippet shows.
            let mut text = quoted.repeat(79);
            let before = sortwren_core::SNIPPET_FROM - text.chars().count() - 19;
            text.push_str(&" ".repeat(before + usize::try_from(at).unwrap()));
            text.push_str(CARD);
            text.push_str(" lantern");
            message(at + 1, &format!("Lease {at}"), &text)
        })
        .collect();
    let (_app, _, mut client) = reader(mail).await;

    let answer = search(&mut client, "").await;

    assert_eq!(found(&answer).len(), 21);
    for found in found(&answer) {
        let snippet = found["snippet"].as_str().unwrap();
        assert!(!snippet.contains(|c: char| c.is_ascii_digit()), "{snippet}");
    }
}

#[tokio::test]
async fn no_character_a_person_cannot_see_is_in_what_a_search_answers() {
    let unseen: String = UNSEEN.iter().collect();
    let laced = |text: &str| {
        let words: Vec<&str> = text.split(' ').collect();
        words.join(&format!("{unseen} {unseen}"))
    };
    let mut hidden = message(
        1,
        &laced("Lantern for the hall"),
        &laced("The lantern is ready today"),
    );
    hidden.from.name = Some(laced("Ana Reyes"));
    // A card number that a zero-width space would keep from being recognised.
    let split = message(
        2,
        "Lantern",
        "Card 4111\u{200b} 1111 1111\u{200b} 1111 for the lantern.",
    );
    let (app, _, mut client) = reader(vec![hidden, split]).await;

    let result = client.call("search", json!({ "query": "" })).await;

    // Without the mailbox's mark, whose digits are random.
    let said = result.to_string().replace(&mailbox(&app), "");
    for character in UNSEEN {
        assert!(!said.contains(character), "U+{:04X}", u32::from(character));
        let escaped = format!("\\u{:04x}", u32::from(character));
        assert!(!said.to_lowercase().contains(&escaped), "{escaped}");
    }
    assert!(said.contains("[card number hidden]"), "{said}");
    assert!(!said.contains("1111"), "{said}");
}

/// The honest limit of a search is that it confirms a detail guessed whole.
/// So no words find a message in which a detail is replaced: a guess of one
/// piece after the other would be answered with found or not found.
#[tokio::test]
async fn words_do_not_find_a_message_with_a_replaced_detail() {
    let details = "Date of birth: 12/03/1985. The card is 4111 1111 1111 1111, cvv 123.";
    let mut in_a_name = message(2, "Harbour dues", "The dues are paid.");
    in_a_name.from.name = Some("Ana (DOB 1980-03-12)".into());
    let mut in_a_file = message(3, "Harbour plan", "The plan is attached.");
    in_a_file.attachments = vec![file("Card 4111 1111 1111 1111.pdf", false)];
    let mail = vec![
        message(1, "Passport", details),
        in_a_name,
        in_a_file,
        message(4, "Card 4111 1111 1111 1111", "In the subject."),
        message(5, "Harbour office", "The lantern is ready."),
    ];
    let (app, _, mut client) = reader(mail).await;
    let all = [
        "Harbour office",
        "Card [card number hidden]",
        "Harbour plan",
        "Harbour dues",
        "Passport",
    ];
    assert_eq!(subjects(&search(&mut client, "").await), all);

    let none = search(&mut client, "nothing-like-this").await;
    for guess in [
        "\"date of birth 12\"",
        "\"date of birth 12 03\"",
        "\"date of birth 13\"",
        "\"4111 1111\"",
        "4111-1111",
        "4111",
        "\"cvv 123\"",
        "cvv 123",
        "birth 12",
        "1985",
        // Words beside the detail, in the same message.
        "passport",
        "dues",
        "plan attached",
        "subject:passport",
        "subject:card",
        "subject:4111",
        "from:1980",
        "from:ana 4111",
        "from:ana dues",
    ] {
        let answer = search(&mut client, guess).await;
        assert_eq!(answer, none, "{guess}: as if there were no such mail");
    }
    // A message without one is found by its words as before.
    for words in ["harbour", "lantern", "from:ana lantern", "subject:office"] {
        let answer = search(&mut client, words).await;
        assert_eq!(subjects(&answer), ["Harbour office"], "{words}");
    }
    // The window's search is the person's own.
    let query = ThreadQuery {
        view: View::Inbox,
        account_id: None,
        category_id: None,
        search: Some("\"date of birth 12\"".into()),
        unread_only: false,
        cursor: None,
        limit: 50,
    };
    let found = app.core.store.threads(&query, now()).unwrap().items;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].subject, "Passport");
}

/// A reply without a detail is found by its own words, in a conversation
/// whose first message has one.
#[tokio::test]
async fn words_find_a_conversation_by_its_messages_without_a_replaced_detail() {
    let mail = vec![
        message(1, "Passport", "Date of birth: 12/03/1985."),
        answering(
            1,
            message(2, "Re: Passport", "Thank you, the harbour office has it."),
        ),
    ];
    let (_app, _, mut client) = reader(mail).await;

    assert_eq!(
        subjects(&search(&mut client, "harbour office").await),
        ["Passport"]
    );
    for guess in ["\"date of birth 12\"", "1985", "harbour 1985", "birth"] {
        assert!(
            found(&search(&mut client, guess).await).is_empty(),
            "{guess}"
        );
    }
}

/// Nearly all mail has a link with a query, which an agent gets without it.
/// That alone keeps no word from finding the mail.
#[tokio::test]
async fn words_find_mail_whose_only_replaced_detail_is_the_tail_of_a_link() {
    let mail = vec![
        message(
            1,
            "Your parcel",
            "Track your parcel: https://shop.example/track?id=1",
        ),
        message(
            2,
            "Parcel paid",
            "The parcel was paid with card 4111 1111 1111 1111, see https://shop.example/track?id=2",
        ),
    ];
    let (_app, _, mut client) = reader(mail).await;

    for words in [
        "parcel",
        "track parcel",
        "from:ana",
        "from:ana parcel",
        "subject:parcel",
        "to:a@me.example parcel",
    ] {
        let answer = search(&mut client, words).await;
        assert_eq!(subjects(&answer), ["Your parcel"], "{words}");
        let said = answer.to_string();
        assert!(
            said.contains("https://shop.example/track[link details hidden]"),
            "{said}"
        );
        assert!(!said.contains("id=1"), "{said}");
    }
    // The card number still keeps every word from the other one.
    let none = search(&mut client, "nothing-like-this").await;
    for guess in ["4111", "paid", "subject:paid", "from:ana paid"] {
        assert_eq!(search(&mut client, guess).await, none, "{guess}");
    }
}

/// A sign-in code in a link is the tail of a link too. The mail is kept back
/// whole, so no guess of the code is answered.
#[tokio::test]
async fn a_sign_in_code_in_a_link_is_not_confirmed_by_a_search() {
    let mail = vec![
        message(1, "Lantern for the hall", "The lantern is ready."),
        message(
            2,
            "Acme",
            "Log in here: https://acme.example/login?code=481516",
        ),
        message(
            3,
            "Confirm your email",
            "Confirm your email: https://acme.example/c?code=481517",
        ),
    ];
    let (_app, _, mut client) = reader(mail).await;

    assert_eq!(
        subjects(&search(&mut client, "").await),
        ["Lantern for the hall"]
    );
    let none = search(&mut client, "nothing-like-this").await;
    for guess in ["481516", "481517", "code 481516", "acme", "subject:confirm"] {
        assert_eq!(search(&mut client, guess).await, none, "{guess}");
    }
}

/// C10. The answer is the same with and without the mail that is kept back.
#[tokio::test]
async fn sign_in_mail_is_never_found_and_no_answer_tells_that_it_is_there() {
    let plain = message(1, "Lantern for the hall", "The lantern is ready.");
    let (app, _, mut client) = reader(vec![plain]).await;
    let without = search(&mut client, "lantern").await;

    let codes = vec![
        message(2, "Your lantern code", "Your sign-in code is 481516."),
        message(
            3,
            "Lantern password",
            "Reset your password: https://shop.example/reset?token=abc123def",
        ),
    ];
    arrive(&app, codes);
    let with = search(&mut client, "lantern").await;
    let by_code = search(&mut client, "481516").await;
    let by_part = search(&mut client, "4815").await;

    assert_eq!(with, without);
    assert_eq!(subjects(&with), ["Lantern for the hall"]);
    assert_eq!(
        by_code, by_part,
        "a guess that matches reads like one that does not"
    );
    assert!(found(&by_code).is_empty());
    let read = client
        .call(
            "read",
            json!({ "conversation": con(&app, "Your lantern code") }),
        )
        .await;
    assert_eq!(refusal(&read), Refused::Id.text());
}

#[tokio::test]
async fn mail_in_junk_and_mail_not_looked_at_yet_is_never_found() {
    let (app, _, mut client) = reader(vec![message(1, "Lantern", "A lantern.")]).await;
    let junk = vec![message(2, "Lantern for free", "A lantern.")];
    arrive_in(&app.core, "Junk", FolderRole::Junk, junk);
    look(&app);
    let unseen = vec![message(3, "Lantern unseen", "A lantern.")];
    arrive_in(&app.core, "INBOX", FolderRole::Inbox, unseen);

    for place in [
        json!(null),
        json!("inbox"),
        json!("trash"),
        json!("archive"),
    ] {
        let arguments = json!({ "query": "lantern", "place": place });
        let result = client.call("search", arguments).await;
        let subjects = subjects(content(&result)).join(", ");
        assert!(
            !subjects.contains("free") && !subjects.contains("unseen"),
            "{subjects}"
        );
    }
    let arguments = json!({ "query": "lantern", "place": "junk" });
    assert_eq!(
        refused(&mut client, arguments).await,
        "`place` has to be one of inbox, snoozed, sent, archive and trash."
    );
}

/// C13. Fifty conversations with all that a conversation can carry do not
/// fit, so the page ends early and the next one goes on where it ended.
#[tokio::test]
async fn an_answer_stays_under_40000_characters_and_the_next_page_goes_on() {
    let long = "\"Quoted\" and long. ".repeat(40);
    let mail: Vec<_> = (1..=60u32)
        .map(|uid| {
            let mut big = message(uid, &format!("{uid} {long}"), &format!("lantern {long}"));
            big.from.name = Some(long.clone());
            big
        })
        .collect();
    let (app, _, mut client) = reader(mail).await;

    let mut seen: Vec<String> = Vec::new();
    let mut cursor = Value::Null;
    let mut pages = 0;
    loop {
        let arguments = json!({ "query": "lantern", "limit": 50, "cursor": cursor });
        let result = client.call("search", arguments).await;
        let answer = content(&result);
        // The list holds the conversations of this answer and no other: what
        // was found and did not fit is listed with the page that gives it.
        let entry = entries(&app).remove(0);
        // A subject is cut for the agent, so they are told by their number.
        let number = |subject: &str| subject.split(' ').next().unwrap().to_owned();
        let listed: Vec<String> = entry.threads.iter().map(|t| number(&t.subject)).collect();
        let given: Vec<String> = subjects(answer).into_iter().map(number).collect();
        assert_eq!(listed, given, "page {pages}");
        assert_eq!(entry.returned, u32::try_from(given.len()).ok());
        assert!(length(answer) < ANSWER, "{}", length(answer));
        // The answer is sent once more as a text, which is the same answer.
        // The bound is for each of the two.
        let as_text = result["content"][0]["text"].as_str();
        assert_eq!(as_text, Some(answer.to_string().as_str()));
        assert_eq!(result["content"].as_array().unwrap().len(), 1);
        assert!(found(answer).len() <= 50);
        let subject = |found: &Value| found["subject"].as_str().unwrap().to_owned();
        seen.extend(found(answer).iter().map(subject));
        pages += 1;
        cursor = answer["next_cursor"].clone();
        if cursor.is_null() {
            break;
        }
    }

    assert!(pages >= 2, "{pages} pages");
    let numbers: Vec<u32> = seen
        .iter()
        .map(|subject| subject.split(' ').next().unwrap().parse().unwrap())
        .collect();
    let newest_first: Vec<u32> = (1..=60).rev().collect();
    assert_eq!(numbers, newest_first, "none twice and none left out");
    // The first page found 50 and gave fewer, and its entry says the same.
    let first = entries(&app).pop().unwrap();
    assert!(first.returned.unwrap() < 50);
    assert_eq!(first.threads.len(), first.returned.unwrap() as usize);
}

#[tokio::test]
async fn a_page_has_25_conversations_unless_asked_and_50_at_most() {
    let mail: Vec<_> = (1..=55u32)
        .map(|uid| message(uid, &format!("Lease {uid}"), "A lantern."))
        .collect();
    let (_app, _, mut client) = reader(mail).await;

    let usual = search(&mut client, "lantern").await;
    let most = client
        .call("search", json!({ "query": "lantern", "limit": 50 }))
        .await;

    assert_eq!(found(&usual).len(), 25);
    assert!(usual["next_cursor"].is_string());
    assert_eq!(found(content(&most)).len(), 50);
    for limit in [json!(51), json!(0), json!(-1), json!(2.5), json!("10")] {
        let arguments = json!({ "query": "lantern", "limit": limit });
        assert_eq!(
            refused(&mut client, arguments).await,
            "`limit` has to be a whole number from 1 to 50."
        );
    }
}

#[tokio::test]
async fn a_search_of_more_than_24_words_is_refused_and_listed_without_its_words() {
    let (app, _, mut client) = reader(vec![message(1, "Lease", "A lantern.")]).await;
    let words = |count: usize| vec!["lantern"; count].join(" ");

    let most = search(&mut client, &words(24)).await;
    let more = refused(&mut client, json!({ "query": words(25) })).await;
    let longest = refused(&mut client, json!({ "query": "!".repeat(4097) })).await;

    assert_eq!(subjects(&most), ["Lease"]);
    assert_eq!((more.as_str(), longest.as_str()), (TOO_LONG, TOO_LONG));
    let listed = entries(&app);
    assert_eq!(listed.len(), 2);
    let entry = &listed[0];
    assert_eq!(entry.refusal.as_deref(), Some(TOO_LONG));
    assert_eq!((entry.times, entry.account_id.as_deref()), (2, Some("a")));
    assert_eq!(entry.query, None, "what is refused is not kept");
}

/// C6. A refusal that names no account the agent may use is listed under no
/// account.
#[tokio::test]
async fn a_search_without_the_level_is_refused_and_listed_under_no_account() {
    let (app, id, mut client) = reader(vec![message(1, "Lease", "A lantern.")]).await;
    let store = &app.core.store;
    let mut other = super::super::account("b");
    other.email = "b@me.example".into();
    store.insert_account(&other).unwrap();
    let mark = mailbox(&app);
    let in_account =
        |account: &str| json!({ "query": "lantern", "account": format!("acc_{mark}_{account}") });

    let elsewhere = refused(&mut client, in_account("b")).await;
    let nowhere = refused(&mut client, in_account("zzz")).await;
    let no_account = refused(
        &mut client,
        json!({ "query": "x", "account": format!("con_{mark}_1") }),
    )
    .await;
    assert_eq!(subjects(&search(&mut client, "lantern").await), ["Lease"]);
    // Lowered, it holds for the very next call.
    store
        .set_agent_level(id, "a", AgentLevel::None, false, now())
        .unwrap();
    let lowered = refused(&mut client, in_account("a")).await;
    let anywhere = refused(&mut client, json!({ "query": "lantern" })).await;

    assert_eq!(elsewhere, NOT_THIS_ACCOUNT);
    assert_eq!(
        nowhere, NOT_THIS_ACCOUNT,
        "the same for an account that is not there"
    );
    assert_eq!(no_account, NOT_THIS_ACCOUNT);
    assert_eq!(lowered, NOT_THIS_ACCOUNT);
    assert_eq!(anywhere, NO_ACCOUNT);
    let listed = entries(&app);
    let refusals: Vec<_> = listed
        .iter()
        .filter(|entry| entry.refusal.is_some())
        .collect();
    assert_eq!(refusals.len(), 2, "one for each text");
    for entry in &refusals {
        assert_eq!(entry.account_id, None);
        assert_eq!(entry.tool, AgentTool::Search);
        assert!(entry.threads.is_empty());
    }
    let times: Vec<u32> = refusals.iter().map(|entry| entry.times).collect();
    assert_eq!(times, [1, 4]);
}

#[tokio::test]
async fn the_61st_search_in_10_minutes_is_refused_with_the_time_of_the_next() {
    let (app, _, mut client) = reader(vec![message(1, "Lease", "A lantern.")]).await;
    for _ in 0..60 {
        search(&mut client, "lantern").await;
    }
    let started = now();

    let stopped = refused(&mut client, json!({ "query": "lantern" })).await;

    let begins = "This agent has searched as much as Sortwren allows in 10 minutes. Searching is possible again at 20";
    assert!(stopped.starts_with(begins), "{stopped}");
    assert!(stopped.ends_with("Z."), "{stopped}");
    let at = stopped.rsplit(' ').next().unwrap().trim_end_matches('.');
    let minute = &crate::agents::tools::given::time(started + 10 * 60 * 1000)[..16];
    let earlier = &crate::agents::tools::given::time(started + 10 * 60 * 1000 - 30_000)[..16];
    assert!(at.starts_with(minute) || at.starts_with(earlier), "{at}");
    let listed = entries(&app);
    assert_eq!(listed.len(), 61);
    assert_eq!(listed[0].refusal.as_deref(), Some(stopped.as_str()));
    assert_eq!(listed[0].account_id.as_deref(), Some("a"));
}

#[tokio::test]
async fn a_search_is_narrowed_by_place_unread_dates_and_category() {
    let day: Millis = 24 * 60 * 60 * 1000;
    let mut old = message(1, "Old lease", "A lantern.");
    // The first of March 2026, at noon in UTC.
    old.date = 20_513 * day + day / 2;
    let mut read = message(2, "Read lease", "A lantern.");
    read.seen = true;
    let (app, _, mut client) = reader(vec![old, read, message(3, "New lease", "A lantern.")]).await;
    let store = &app.core.store;
    let sort = ThreadAction::Categorize {
        category_id: Some("money".into()),
        learn: false,
    };
    store
        .apply(&[thread(&app, "New lease")], &sort, now())
        .unwrap();
    store
        .apply(&[thread(&app, "Read lease")], &ThreadAction::Archive, now())
        .unwrap();
    let mark = mailbox(&app);
    let mut ask = async |narrowed: Value| {
        let mut arguments = narrowed;
        arguments["query"] = json!("lantern");
        let result = client.call("search", arguments).await;
        let mut subjects: Vec<String> = subjects(content(&result))
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        subjects.sort();
        subjects
    };

    assert_eq!(
        ask(json!({})).await,
        ["New lease", "Old lease", "Read lease"]
    );
    assert_eq!(ask(json!({ "place": "archive" })).await, ["Read lease"]);
    assert_eq!(
        ask(json!({ "place": "inbox" })).await,
        ["New lease", "Old lease"]
    );
    assert_eq!(ask(json!({ "unread": false })).await, ["Read lease"]);
    assert_eq!(ask(json!({ "before": "2026-03-02" })).await, ["Old lease"]);
    assert_eq!(ask(json!({ "before": "2026-03-01" })).await, [""; 0]);
    assert_eq!(
        ask(json!({ "after": "2026-03-01", "before": "2026-03-02" })).await,
        ["Old lease"]
    );
    assert_eq!(
        ask(json!({ "after": "2026-03-02" })).await,
        ["New lease", "Read lease"]
    );
    let money = json!({ "category": format!("cat_{mark}_money") });
    assert_eq!(ask(money).await, ["New lease"]);
    let result = client
        .call(
            "search",
            json!({ "query": "", "unread": true, "place": "inbox" }),
        )
        .await;
    assert_eq!(
        found(content(&result)).len(),
        2,
        "without words, by what narrows it"
    );
    let sorted = &found(content(&result))[0];
    assert_eq!(sorted["category"], json!("Money"));
}

#[tokio::test]
async fn an_argument_that_is_not_what_the_tool_takes_is_refused_in_words_and_listed() {
    let (app, _, mut client) = reader(vec![message(1, "Lease", "A lantern.")]).await;
    let mark = mailbox(&app);
    let dates = "`after` and `before` have to be dates, as 2026-12-29.";
    let cursor = "`cursor` has to be the `next_cursor` of the page before, with the same search.";
    let wrong = [
        (json!({}), "`query` has to be a text. It may be empty."),
        (
            json!({ "query": 7 }),
            "`query` has to be a text. It may be empty.",
        ),
        (json!({ "query": "x", "after": "yesterday" }), dates),
        (json!({ "query": "x", "before": "2026-02-30" }), dates),
        (json!({ "query": "x", "before": "2026-2-3" }), dates),
        (json!({ "query": "x", "after": 20_261_229 }), dates),
        (
            json!({ "query": "x", "unread": "yes" }),
            "`unread` has to be true or false.",
        ),
        (
            json!({ "query": "x", "cursor": format!("cur_{mark}_x:y") }),
            cursor,
        ),
        (
            json!({ "query": "x", "cursor": format!("con_{mark}_1:2") }),
            cursor,
        ),
        (
            json!({ "query": "x", "category": format!("acc_{mark}_a") }),
            "No category has this id. `categories` lists the categories with their ids.",
        ),
        (
            json!({ "query": "x", "bcc": "eve@elsewhere.example" }),
            "This tool takes no such argument. Its description lists the ones it takes.",
        ),
    ];
    let count = wrong.len();
    for (arguments, words) in wrong {
        assert_eq!(
            refused(&mut client, arguments.clone()).await,
            words,
            "{arguments}"
        );
    }
    let stale = json!({ "query": "x", "cursor": format!("cur_{}_1:2", "0".repeat(32)) });
    assert_eq!(refused(&mut client, stale).await, Refused::Id.text());

    let listed = entries(&app);
    let times: u32 = listed.iter().map(|entry| entry.times).sum();
    assert_eq!(
        usize::try_from(times).unwrap(),
        count,
        "not the one the first step refused"
    );
    assert!(
        listed
            .iter()
            .all(|entry| entry.account_id.is_none() && entry.refusal.is_some())
    );
    let kept = format!("{listed:?}");
    assert!(
        !kept.contains("eve@") && !kept.contains("yesterday"),
        "nothing the agent sent"
    );
}

/// An agent's key is never kept, also not as the words of a search.
#[tokio::test]
async fn a_search_for_a_key_is_refused_and_the_key_is_not_kept() {
    let (app, _, key) = desk();
    let mut client = Client::known(&app, &key, super::Era::Now).await;

    for query in [key.clone(), format!("from:{key}"), key.to_uppercase()] {
        let refused = refused(&mut client, json!({ "query": query })).await;
        assert_eq!(
            refused,
            "A search cannot hold an agent's key. Nothing was searched."
        );
    }

    let kept = format!("{:?}", entries(&app));
    let digits = key.strip_prefix("sortwren_agent_").unwrap();
    assert!(!kept.to_lowercase().contains(digits), "{kept}");
}

/// The words of a search are the one text in the list of what agents did
/// that the agent writes itself. So they hold nothing the person cannot
/// see there and nothing that turns them around, as a draft's subject: such
/// a search is refused, not tidied, and its words are not kept.
#[tokio::test]
async fn a_search_with_words_a_person_cannot_see_whole_is_refused_and_not_kept() {
    const UNSEEN: &str = "`query` cannot hold a line break, a character that a person cannot see, or one that turns the text around. Nothing was searched.";
    let (app, id, mut client) = reader(vec![message(1, "Lease", "A lantern.")]).await;

    let hidden = [
        // Reads from right to left from here on.
        "lantern \u{202E}llorya\u{2d}morf",
        "\u{2066}lantern\u{2069}",
        "\u{200F}lantern",
        // Nothing shows.
        "lan\u{200B}tern",
        "lantern\u{FEFF}",
        "lan\u{AD}tern",
        "lantern\u{E0061}",
        // A joiner where no script or emoji needs one.
        "lan\u{200D}tern",
        // More than one line.
        "lantern\nfrom:ada",
        "lantern\r\nlease",
        "lantern\u{2028}lease",
        "lantern\u{2029}lease",
        "lantern\u{0}",
        "lantern\u{1b}[2K",
        "lantern\u{85}lease",
    ];
    for query in hidden {
        let refused = refused(&mut client, json!({ "query": query })).await;
        assert_eq!(refused, UNSEEN, "{query:?}");
    }

    let listed = entries(&app);
    assert_eq!(listed.len(), 1, "refusals of one kind share an entry");
    assert_eq!(listed[0].refusal.as_deref(), Some(UNSEEN));
    assert_eq!(listed[0].times, u32::try_from(hidden.len()).unwrap());
    assert_eq!(listed[0].query, None, "the words are not kept");
    let counts = app.core.store.agent_counts(id, now()).unwrap();
    assert_eq!(counts.searches, 0, "nothing was searched");

    // What a person sees whole is searched as before: other scripts, marks
    // on letters, and an emoji that needs its joiners.
    let shown = [
        "lantern",
        "",
        "from:anna@press.example \"a lantern\" is:unread",
        "caf\u{e9} cafe\u{301} \u{65e5}\u{672c}\u{8a9e} \u{5e9}\u{5dc}\u{5d5}\u{5dd}",
        "\u{1F469}\u{200D}\u{1F469}\u{200D}\u{1F467} \u{2764}\u{FE0F}",
    ];
    for query in shown {
        let result = client.call("search", json!({ "query": query })).await;
        content(&result);
        let kept = entries(&app);
        assert_eq!(kept[0].query.as_deref(), Some(query), "kept as asked");
    }

    // A tab is a space to the search, and a space is what is kept and shown.
    let found = |result: &Value| content(result)["mail"]["conversations"].clone();
    let spaced = client.call("search", json!({ "query": "lantern lease" }));
    let spaced = found(&spaced.await);
    assert_eq!(spaced.as_array().map(Vec::len), Some(1), "{spaced}");
    for query in [
        "lantern\tlease",
        "lantern\t\tlease\t",
        "\tfrom:ada\tlantern",
    ] {
        let result = client.call("search", json!({ "query": query })).await;
        let kept = entries(&app);
        let as_kept = query.replace('\t', " ");
        assert_eq!(kept[0].query.as_deref(), Some(as_kept.as_str()));
        assert_eq!(kept[0].refusal, None, "{query:?}");
        if query.contains("from:") {
            continue;
        }
        assert_eq!(found(&result), spaced, "{query:?}");
    }
}

/// C11. A search asks no server for anything and changes no mail.
#[tokio::test]
async fn a_search_reaches_no_network_and_changes_nothing_of_the_mail() {
    let (app, _, mut client) = reader(vec![message(1, "Lease", "A lantern.")]).await;
    let id = thread(&app, "Lease");
    let before = format!("{:?}", app.core.store.thread(id).unwrap());
    lock(&app.events).clear();

    search(&mut client, "lantern").await;

    assert!(
        !app.core.store.has_remote_ops("a").unwrap(),
        "nothing waits for the server"
    );
    assert!(
        app.told_of_mail().is_empty(),
        "nothing is told to the window or to sync"
    );
    assert_eq!(format!("{:?}", app.core.store.thread(id).unwrap()), before);
}
