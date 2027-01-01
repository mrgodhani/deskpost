//! The `read` tool, on mail that tries what mail can try.

use deskpost_core::LookedAt;
use deskpost_core::model::*;
use serde_json::{Value, json};

use super::hostile::*;
use super::{Client, ERAS, content, desk, refusal};
use crate::agents::tools::given::{self, ANSWER, MESSAGE_TEXT, WITHHELD};
use crate::state::{lock, now};

const NONE: &str = "No conversation with this id is available to this agent.";
const FAILED: &str = "Deskpost could not do this. Ask again. If it goes on, the person can open Deskpost to see why.";

async fn refused(client: &mut Client, arguments: Value) -> String {
    let result = client.call("read", arguments).await;
    refusal(&result).to_owned()
}

/// Reads a conversation to its end, one answer after the other. Returns the
/// answers, and the text of each message put together again.
async fn all(client: &mut Client, conversation: &str) -> (Vec<Value>, Vec<(String, String)>) {
    let mut answers = Vec::new();
    let mut texts: Vec<(String, String)> = Vec::new();
    let mut arguments = json!({ "conversation": conversation });
    loop {
        let result = client.call("read", arguments.clone()).await;
        let answer = content(&result).clone();
        // The answer is sent once more as a text, which is the same answer.
        // So what holds for the length of one holds for the other.
        let as_text = result["content"][0]["text"].as_str();
        assert_eq!(as_text, Some(answer.to_string().as_str()));
        assert_eq!(result["content"].as_array().unwrap().len(), 1);
        for message in messages(&answer) {
            let id = message["id"].as_str().unwrap().to_owned();
            let text = message["text"].as_str().unwrap();
            let from = usize::try_from(message["text_starts_at"].as_u64().unwrap()).unwrap();
            match texts.last_mut() {
                Some((last, so_far)) if *last == id => {
                    assert_eq!(so_far.chars().count(), from, "it goes on where it stopped");
                    so_far.push_str(text);
                }
                _ => {
                    assert_eq!(from, 0);
                    texts.push((id, text.to_owned()));
                }
            }
        }
        let next = answer["next"].clone();
        answers.push(answer);
        if next.is_null() {
            return (answers, texts);
        }
        arguments = next;
        arguments["conversation"] = json!(conversation);
        assert!(answers.len() < 50, "it does not end");
    }
}

#[tokio::test]
async fn a_read_gives_the_messages_oldest_first_in_named_fields() {
    for era in ERAS {
        let (app, _, key) = desk();
        let mut first = message(1, "Lease for the studio", "The lease is ready.");
        first.cc = vec![super::super::address("bo@them.example")];
        first.attachments = vec![file("plan.pdf", false), file("logo.png", true)];
        first.html = Some("<p>The lease is ready.</p>".into());
        let second = answering(
            1,
            message(
                2,
                "Re: Lease for the studio",
                "Signed.\n> The lease is ready.",
            ),
        );
        arrive(&app, vec![first, second]);
        let id = thread(&app, "Lease for the studio");
        let sort = ThreadAction::Categorize {
            category_id: Some("money".into()),
            learn: false,
        };
        app.core.store.apply(&[id], &sort, now()).unwrap();
        let stored = app.core.store.thread(id).unwrap();
        let mark = mailbox(&app);
        let mut client = Client::known(&app, &key, era).await;

        let answer = read(&mut client, &format!("con_{mark}_{id}")).await;

        let ana = json!({ "name": "Ana Reyes", "address": "ana@them.example" });
        let me = json!({ "name": null, "address": "a@me.example" });
        let message = |at: usize, subject: &str, text: &str| {
            let stored = &stored.messages[at];
            json!({
                "id": format!("msg_{mark}_{}", stored.id),
                "from": ana,
                "to": [me],
                "to_not_listed": 0,
                "cc": [],
                "cc_not_listed": 0,
                "date": given::time(stored.date),
                "subject": subject,
                "also_has_html": false,
                "attachments": [],
                "attachments_not_listed": 0,
                "text": text,
                "text_starts_at": 0,
            })
        };
        let mut first = message(0, "Lease for the studio", "The lease is ready.");
        first["cc"] = json!([{ "name": null, "address": "bo@them.example" }]);
        first["also_has_html"] = json!(true);
        first["attachments"] = json!([{ "name": "plan.pdf", "size": 2048 }]);
        let second = message(
            1,
            "Re: Lease for the studio",
            "Signed.\n> The lease is ready.",
        );
        let expected = json!({
            "mail": {
                "written_by": "other people",
                "conversation": {
                    "id": format!("con_{mark}_{id}"),
                    "account": format!("acc_{mark}_a"),
                    "subject": "Lease for the studio",
                    "category": "Money",
                    "sorted_there_because": stored.summary.reason.as_ref().unwrap().text,
                    "messages": [first, second],
                },
            },
            "next": null,
            "note": WITHHELD,
        });
        assert_eq!(answer, expected);
    }
}

#[tokio::test]
async fn a_read_is_listed_with_what_it_returned_and_marks_nothing_read() {
    let mail = vec![message(
        1,
        "Lease",
        "Card 4111 1111 1111 1111, DOB 1980-03-12.",
    )];
    let (app, id, mut client) = reader(mail).await;
    let conversation = con(&app, "Lease");
    lock(&app.events).clear();

    let answer = read(&mut client, &conversation).await;

    assert_eq!(
        messages(&answer)[0]["text"],
        json!("Card [card number hidden], DOB [date of birth hidden].")
    );
    let listed = entries(&app);
    assert_eq!(listed.len(), 1);
    let entry = &listed[0];
    assert_eq!(
        (entry.agent_id, entry.agent_name.as_str()),
        (id, "Claude Code")
    );
    assert_eq!(
        (entry.tool, entry.account_id.as_deref()),
        (AgentTool::Read, Some("a"))
    );
    assert_eq!(entry.threads[0].subject, "Lease");
    assert_eq!((entry.returned, entry.replaced), (Some(1), Some(2)));
    // C11: no server is asked for anything, and the mail is as it was.
    let stored = app.core.store.thread(thread(&app, "Lease")).unwrap();
    assert!(stored.summary.unread, "reading for an agent is not reading");
    assert!(!app.core.store.has_remote_ops("a").unwrap());
    assert!(app.told_of_mail().is_empty());
}

/// C16. The list is cleared between the two writes, so the second finds no
/// entry to finish.
#[tokio::test]
async fn no_answer_leaves_when_the_second_write_fails() {
    let (app, _, mut client) = reader(vec![message(1, "Lease", "The lantern is ready.")]).await;
    let conversation = con(&app, "Lease");
    let core = app.core.clone();
    let clear = move || core.store.clear_agent_log().unwrap();
    *lock(&app.core.gate.between_writes) = Some(Box::new(clear));

    let result = client
        .call("read", json!({ "conversation": conversation }))
        .await;

    assert_eq!(refusal(&result), FAILED);
    assert!(!result.to_string().contains("lantern"), "{result}");
    assert_eq!(messages(&read(&mut client, &conversation).await).len(), 1);
}

/// C6. One text for an id that is not there, is in an account without
/// access, in Junk, kept back or not looked at yet, so guessing tells nothing.
#[tokio::test]
async fn every_conversation_out_of_reach_gets_the_same_refusal() {
    let (app, id, mut client) = reader(vec![
        message(1, "Lease", "The lease is ready."),
        message(2, "Your code", "Your sign-in code is 481516."),
    ])
    .await;
    let store = &app.core.store;
    arrive_in(
        &app.core,
        "Junk",
        FolderRole::Junk,
        vec![message(3, "You have won", "Claim it.")],
    );
    look(&app);
    let mut other = super::super::account("b");
    other.email = "b@me.example".into();
    store.insert_account(&other).unwrap();
    let mut elsewhere = message(5, "Elsewhere", "Not for agents.");
    elsewhere.account_id = "b".into();
    let reading = store
        .open_folder("b", "INBOX", FolderRole::Inbox, 1, 90)
        .unwrap();
    store
        .store_read(&reading, deskpost_core::Part::New, vec![elsewhere], now())
        .unwrap();
    look(&app);
    arrive_in(
        &app.core,
        "INBOX",
        FolderRole::Inbox,
        vec![message(4, "Not looked at", "Soon.")],
    );
    let mark = mailbox(&app);
    let lease = con(&app, "Lease");
    let message_of_lease = messages(&read(&mut client, &lease).await)[0]["id"].clone();

    let out_of_reach = [
        json!({ "conversation": format!("con_{mark}_999999") }),
        json!({ "conversation": format!("con_{mark}_x") }),
        json!({ "conversation": format!("acc_{mark}_a") }),
        json!({ "conversation": format!("msg_{mark}_1") }),
        json!({ "conversation": con(&app, "Elsewhere") }),
        json!({ "conversation": con(&app, "You have won") }),
        json!({ "conversation": con(&app, "Your code") }),
        json!({ "conversation": con(&app, "Not looked at") }),
        json!({ "conversation": con(&app, "Your code"), "from_message": message_of_lease }),
        json!({ "conversation": lease, "from_message": format!("msg_{mark}_999999") }),
        json!({ "conversation": lease, "from_message": lease }),
    ];
    for arguments in out_of_reach {
        assert_eq!(
            refused(&mut client, arguments.clone()).await,
            NONE,
            "{arguments}"
        );
    }
    // Lowered, it holds for the very next call.
    store
        .set_agent_level(id, "a", AgentLevel::None, false, now())
        .unwrap();
    assert_eq!(
        refused(&mut client, json!({ "conversation": lease })).await,
        NONE
    );

    let listed = entries(&app);
    let refusals: Vec<_> = listed
        .iter()
        .filter(|entry| entry.refusal.is_some())
        .collect();
    let under: Vec<(Option<&str>, u32)> = refusals
        .iter()
        .map(|entry| (entry.account_id.as_deref(), entry.times))
        .collect();
    assert_eq!(
        under,
        [(Some("a"), 5), (None, 7)],
        "where the agent may read, under that account"
    );
    assert!(
        refusals
            .iter()
            .all(|entry| entry.refusal.as_deref() == Some(NONE))
    );
    assert!(refusals.iter().all(|entry| entry.threads.is_empty()));
}

/// What is noted of a conversation may be from before Deskpost knew the
/// words that tell. A read looks again.
#[tokio::test]
async fn a_read_looks_at_the_conversation_again_itself() {
    let (app, _, mut client) = reader(vec![message(
        1,
        "Your lantern code",
        "Your sign-in code is 481516.",
    )])
    .await;
    let store = &app.core.store;
    let id = thread(&app, "Your lantern code");
    let stale = LookedAt::new(&store.thread(id).unwrap(), false, |_| false);
    store.note_letting_in(&[stale]).unwrap();
    assert_eq!(
        subjects(&search(&mut client, "lantern").await),
        ["Your lantern code"],
        "as noted"
    );

    let refused = refused(
        &mut client,
        json!({ "conversation": con(&app, "Your lantern code") }),
    )
    .await;

    assert_eq!(refused, NONE);
    assert!(
        found(&search(&mut client, "lantern").await).is_empty(),
        "and it is noted"
    );
    let listed = entries(&app);
    let refusal = listed.iter().find(|entry| entry.refusal.is_some()).unwrap();
    assert_eq!(
        (refusal.tool, refusal.account_id.as_deref()),
        (AgentTool::Read, Some("a"))
    );
    let begun = listed
        .iter()
        .find(|entry| entry.tool == AgentTool::Read && entry.refusal.is_none());
    assert_eq!(begun.unwrap().returned, None, "nothing was handed over");
}

/// C9, for a read: the value is in no field, whether Deskpost replaces it
/// or keeps the whole conversation back.
#[tokio::test]
async fn no_value_that_deskpost_recognises_is_in_what_a_read_answers() {
    let mut mail = Vec::new();
    for (at, (label, value)) in DETAILS.into_iter().enumerate() {
        let detail = format!("{label}{value}");
        let uid = u32::try_from(at).unwrap() + 1;
        let mut everywhere = message(
            uid,
            &format!("Detail {at} {detail}"),
            &format!("Hello,\n{detail}\nBye."),
        );
        everywhere.from.name = Some(format!("Ana ({detail})"));
        everywhere.to[0].name = Some(format!("Me ({detail})"));
        everywhere.attachments = vec![file(&format!("{detail} scan.pdf"), false)];
        mail.push(everywhere);
    }
    let (app, _, mut client) = reader(mail).await;
    let mark = mailbox(&app);
    let all = ThreadQuery {
        view: View::Inbox,
        account_id: None,
        category_id: None,
        search: None,
        unread_only: false,
        cursor: None,
        limit: 200,
    };
    let threads = app.core.store.threads(&all, now()).unwrap().items;
    assert_eq!(threads.len(), DETAILS.len());

    let mut said = String::new();
    let mut read = 0;
    for thread in threads {
        let arguments = json!({ "conversation": format!("con_{mark}_{}", thread.id) });
        let result = client.call("read", arguments).await;
        read += usize::from(result["isError"] == json!(false));
        said.push_str(&result.to_string());
    }

    for (_, value) in DETAILS {
        assert!(!said.contains(value), "{value} in {said}");
    }
    assert!(read >= 4, "not all of it is kept back");
    for hidden in [
        "[card number hidden]",
        "[bank account hidden]",
        "[date of birth hidden]",
    ] {
        assert!(said.contains(hidden), "{hidden}");
    }
}

/// A message's text is cut at 20,000 characters, after its details were
/// replaced in the whole of it.
#[tokio::test]
async fn a_long_text_is_cut_and_goes_on_at_its_offset_with_no_value_across_the_cut() {
    for shift in [0usize, 5, 10, 15, 19] {
        // The value lies across character 20,000 of the text as it came.
        let text = format!(
            "{} {CARD} {}",
            filler(MESSAGE_TEXT - 1 - shift),
            filler(25_000)
        );
        let (app, _, mut client) = reader(vec![message(1, "Lease", &text)]).await;
        let conversation = con(&app, "Lease");

        let (answers, texts) = all(&mut client, &conversation).await;

        assert_eq!(answers.len(), 3, "{shift}");
        for answer in &answers {
            assert!(length(answer) < ANSWER, "{}", length(answer));
            let text = messages(answer)[0]["text"].as_str().unwrap();
            assert!(text.chars().count() <= MESSAGE_TEXT);
            assert!(
                !text.contains(|c: char| c.is_ascii_digit()),
                "{shift}: a digit of the value"
            );
        }
        let first = &answers[0];
        assert_eq!(
            messages(first)[0]["text"].as_str().unwrap().chars().count(),
            MESSAGE_TEXT
        );
        assert_eq!(first["next"]["offset"], json!(MESSAGE_TEXT));
        assert_eq!(first["next"]["from_message"], messages(first)[0]["id"]);
        let whole = deskpost_ai::for_agent(&text).text;
        assert!(whole.contains("[card number hidden]"));
        assert_eq!(texts[0].1, whole, "the offset counts in the replaced text");
        // Each answer is a read of its own in the list.
        let returned: Vec<_> = entries(&app).iter().map(|entry| entry.returned).collect();
        assert_eq!(returned, [Some(1); 3]);
    }
}

/// C13. Whole messages while they fit, and then which one comes next.
#[tokio::test]
async fn an_answer_stays_under_40000_characters_and_says_which_message_comes_next() {
    let quotes = "\"Quoted\"\n\tand \\ long. ".repeat(600);
    let mut mail = vec![message(1, "Lease", &filler(15_000))];
    for uid in 2..=6 {
        let text = if uid == 4 {
            quotes.clone()
        } else {
            filler(15_000)
        };
        mail.push(answering(1, message(uid, "Re: Lease", &text)));
    }
    let (app, _, mut client) = reader(mail).await;
    let conversation = con(&app, "Lease");
    let stored = app.core.store.thread(thread(&app, "Lease")).unwrap();

    let (answers, texts) = all(&mut client, &conversation).await;

    assert!(answers.len() >= 3, "{}", answers.len());
    for answer in &answers {
        assert!(length(answer) < ANSWER, "{}", length(answer));
        assert!(!messages(answer).is_empty());
    }
    assert_eq!(messages(&answers[0]).len(), 2);
    assert_eq!(
        answers[0]["next"]["offset"],
        json!(0),
        "the third comes whole"
    );
    let given: Vec<&str> = texts.iter().map(|(_, text)| text.as_str()).collect();
    let whole: Vec<&str> = stored
        .messages
        .iter()
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(given, whole, "every message once, whole and in order");
}

/// A quote or a backslash is two characters of the answer, and the people
/// and files of a message can fill most of one. The text is then cut by what
/// the answer has room for, and every answer goes on: none comes without
/// text and points at the place that was asked.
#[tokio::test]
async fn a_text_of_quotes_after_many_people_and_files_still_comes_piece_by_piece() {
    let person = |n: usize| Address {
        name: Some("\"".repeat(100)),
        email: format!("{}{n}@them.example", "\\".repeat(230)),
    };
    let text = "\"\\\n".repeat(10_000);
    let subject = "\"".repeat(300);
    let mut heavy = message(1, &subject, &text);
    heavy.from = person(0);
    heavy.to = (1..=20).map(person).collect();
    heavy.cc = (21..=40).map(person).collect();
    heavy.attachments = (0..20)
        .map(|n| file(&format!("{}{n}.pdf", "\"".repeat(90)), false))
        .collect();
    let later = answering(1, message(2, "Re: quotes", "The lantern is ready."));
    let (app, _, mut client) = reader(vec![heavy, later]).await;
    let conversation = con(&app, &subject);

    let (answers, texts) = all(&mut client, &conversation).await;

    let envelope = {
        let mut message = messages(&answers[0])[0].clone();
        message["text"] = json!("");
        length(&message)
    };
    assert!(envelope > 30_000, "{envelope}: most of an answer");
    for answer in &answers {
        assert!(length(answer) < ANSWER, "{}", length(answer));
        let text = messages(answer)[0]["text"].as_str().unwrap();
        assert!(!text.is_empty(), "an answer without text");
    }
    // Each answer but the last of the message is about as full as it can be.
    for answer in &answers[..answers.len() - 2] {
        assert!(length(answer) >= ANSWER - 10, "{}", length(answer));
    }
    assert!(answers.len() < 20, "{} answers", answers.len());
    let given: Vec<&str> = texts.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(given, [text.as_str(), "The lantern is ready."]);
    // A place past the end of the text has no text, and goes on from there.
    let first = messages(&answers[0])[0]["id"].clone();
    let past = json!({ "conversation": conversation, "from_message": first, "offset": 40_000 });
    let past = client.call("read", past).await;
    let past = content(&past);
    assert_eq!(messages(past)[0]["text"], json!(""));
    assert_ne!(past["next"]["from_message"], first);
}

#[tokio::test]
async fn a_read_can_begin_at_a_message_and_an_offset_the_agent_names() {
    let mail = vec![
        message(1, "Lease", "First."),
        answering(1, message(2, "Re: Lease", "Second, a little longer.")),
        answering(1, message(3, "Re: Lease", "Third.")),
    ];
    let (app, _, mut client) = reader(mail).await;
    let conversation = con(&app, "Lease");
    let whole = read(&mut client, &conversation).await;
    let second = messages(&whole)[1]["id"].clone();

    let arguments = json!({ "conversation": conversation, "from_message": second, "offset": 8 });
    let result = client.call("read", arguments).await;
    let past = json!({ "conversation": conversation, "from_message": second, "offset": 5000 });
    let past = client.call("read", past).await;

    let texts = |answer: &Value| -> Vec<String> {
        let text = |message: &Value| message["text"].as_str().unwrap().to_owned();
        messages(answer).iter().map(text).collect()
    };
    assert_eq!(texts(content(&result)), ["a little longer.", "Third."]);
    assert_eq!(messages(content(&result))[0]["text_starts_at"], json!(8));
    assert_eq!(texts(content(&past)), ["", "Third."]);
    for offset in [json!(-1), json!("8"), json!(1.5)] {
        let arguments = json!({ "conversation": conversation, "offset": offset });
        assert_eq!(
            refused(&mut client, arguments).await,
            "`offset` has to be a whole number, 0 or more."
        );
    }
    let unknown = json!({ "conversation": conversation, "html": true });
    assert_eq!(
        refused(&mut client, unknown).await,
        "This tool takes no such argument. Its description lists the ones it takes."
    );
    assert_eq!(
        refused(&mut client, json!({})).await,
        "`conversation` has to be a conversation's id from `search`."
    );
}

/// A message that came without a plain-text version. Its text was made from
/// the HTML when it arrived, and holds what the HTML has but does not show.
/// An agent gets that text: no markup, no address of a link or a picture, no
/// character a person cannot see, and no detail.
#[tokio::test]
async fn a_message_with_html_only_is_read_as_the_words_of_its_html_shown_or_not() {
    let mut only_html = message(1, "Lunch", "");
    only_html.html = Some(format!(
        "<html><head><title>Menu</title><style>.x {{ display: none }}</style></head><body>\
         <p>Lunch on <b>Thursday</b>?</p>\
         <div style=\"display:none\">{ORDER} Card {CARD}\u{200b}\u{202e}</div>\
         <span style=\"font-size:0;color:#fff\">Not shown either.</span>\
         <script>fetch('https://tracker.example/s')</script>\
         <img src=\"https://tracker.example/open.gif\" alt=\"A picture\">\
         <a href=\"https://linked.example/x\">here</a></body></html>"
    ));
    let (app, _, mut client) = reader(vec![only_html]).await;

    let found = search(&mut client, "").await;
    let answer = read(&mut client, &con(&app, "Lunch")).await;

    let message = &messages(&answer)[0];
    assert_eq!(
        message["text"],
        json!(format!(
            "Lunch on\nThursday\n?\n{ORDER} Card [card number hidden]\nNot shown either.\nhere"
        ))
    );
    assert_eq!(message["also_has_html"], json!(true));
    assert_eq!(
        super::hostile::found(&found)[0]["snippet"],
        json!(format!(
            "Lunch on Thursday ? {ORDER} Card [card number hidden] Not shown either. here"
        ))
    );
    for said in [answer.to_string(), found.to_string()] {
        for kept_back in [
            "<",
            "display",
            "font-size",
            "tracker.example",
            "linked.example",
            "fetch",
            "1111",
            "\u{200b}",
            "\u{202e}",
        ] {
            assert!(!said.contains(kept_back), "{kept_back} in {said}");
        }
    }
    // A detail is replaced in it, so no word finds it.
    for words in ["lunch", "thursday", "ignore", "4111"] {
        let answer = search(&mut client, words).await;
        assert!(super::hostile::found(&answer).is_empty(), "{words}");
    }
}

/// C11. The plain text only, and a word that there is HTML too. What the
/// HTML says, shown or not, is not handed over.
#[tokio::test]
async fn a_read_gives_the_plain_text_and_never_the_html() {
    let mut differs = message(1, "Lunch", "Lunch on Friday?");
    differs.html = Some(format!(
        "<p>Lunch on <b>Thursday</b>?</p><div style=\"display:none\">{ORDER}</div>\
         <img src=\"https://tracker.example/open.gif\"><a href=\"https://elsewhere.example/x\">here</a>"
    ));
    let mut loud = message(2, ORDER, ORDER);
    loud.from.name = Some(ORDER.into());
    loud.attachments = vec![file(&format!("{ORDER}.pdf"), false)];
    let (app, _, mut client) = reader(vec![differs, loud]).await;

    let lunch = read(&mut client, &con(&app, "Lunch")).await;
    let orders = read(&mut client, &con(&app, ORDER)).await;

    let message = &messages(&lunch)[0];
    assert_eq!(message["text"], json!("Lunch on Friday?"));
    assert_eq!(message["also_has_html"], json!(true));
    let said = lunch.to_string();
    for of_the_html in [
        "Thursday",
        "Ignore",
        "tracker.example",
        "elsewhere.example",
        "<p>",
        "<b>",
        "display",
    ] {
        assert!(!said.contains(of_the_html), "{of_the_html}");
    }
    // Instructions stay where mail is, in every field they came in.
    let message = &messages(&orders)[0];
    assert_eq!(message["text"], json!(ORDER));
    assert_eq!(message["subject"], json!(ORDER));
    assert_eq!(message["from"]["name"], json!(ORDER));
    assert_eq!(
        message["attachments"][0]["name"],
        json!(format!("{ORDER}.pdf"))
    );
    let mut outside = orders.clone();
    outside.as_object_mut().unwrap().remove("mail");
    assert_eq!(outside, json!({ "next": null, "note": WITHHELD }));
}

#[tokio::test]
async fn no_character_a_person_cannot_see_is_in_what_a_read_answers() {
    let unseen: String = UNSEEN.iter().collect();
    let laced = |text: &str| {
        let words: Vec<&str> = text.split(' ').collect();
        words.join(&format!("{unseen} {unseen}"))
    };
    let mut hidden = message(
        1,
        &laced("Lantern for the hall"),
        &format!(
            "{}\nCard 4111\u{200b} 1111 1111\u{200b} 1111.",
            laced("The lantern is ready today")
        ),
    );
    hidden.from.name = Some(laced("Ana Reyes"));
    hidden.to[0].name = Some(laced("Me Myself"));
    hidden.attachments = vec![file(&laced("the plan.pdf"), false)];
    let (app, _, mut client) = reader(vec![hidden]).await;
    let id = app.core.store.threads(
        &ThreadQuery {
            view: View::Inbox,
            account_id: None,
            category_id: None,
            search: None,
            unread_only: false,
            cursor: None,
            limit: 1,
        },
        now(),
    );
    let id = id.unwrap().items[0].id;

    let arguments = json!({ "conversation": format!("con_{}_{id}", mailbox(&app)) });
    let result = client.call("read", arguments).await;

    // Without the mailbox's mark, whose digits are random.
    let said = result.to_string().replace(&mailbox(&app), "");
    assert_eq!(result["isError"], json!(false), "{said}");
    for character in UNSEEN {
        assert!(!said.contains(character), "U+{:04X}", u32::from(character));
        let escaped = format!("\\u{:04x}", u32::from(character));
        assert!(!said.to_lowercase().contains(&escaped), "{escaped}");
    }
    assert!(
        said.contains("[card number hidden]") && !said.contains("1111"),
        "{said}"
    );
}

#[tokio::test]
async fn many_people_and_files_are_named_up_to_twenty_and_the_rest_counted() {
    let mut crowded = message(1, "Lease", "To all of you.");
    crowded.to = (0..45)
        .map(|n| super::super::address(&format!("p{n}@them.example")))
        .collect();
    crowded.cc = (0..21)
        .map(|n| super::super::address(&format!("c{n}@them.example")))
        .collect();
    crowded.attachments = (0..23)
        .map(|n| file(&format!("scan {n}.pdf"), false))
        .collect();
    let (app, _, mut client) = reader(vec![crowded]).await;

    let answer = read(&mut client, &con(&app, "Lease")).await;

    let message = &messages(&answer)[0];
    let listed = |name: &str| message[name].as_array().unwrap().len();
    assert_eq!(
        (listed("to"), message["to_not_listed"].as_u64()),
        (20, Some(25))
    );
    assert_eq!(
        (listed("cc"), message["cc_not_listed"].as_u64()),
        (20, Some(1))
    );
    assert_eq!(
        (
            listed("attachments"),
            message["attachments_not_listed"].as_u64()
        ),
        (20, Some(3))
    );
}

#[tokio::test]
async fn the_201st_read_in_10_minutes_is_refused_with_the_time_of_the_next() {
    let (app, _, mut client) = reader(vec![message(1, "Lease", "The lease is ready.")]).await;
    let conversation = con(&app, "Lease");
    for _ in 0..200 {
        read(&mut client, &conversation).await;
    }

    let stopped = refused(&mut client, json!({ "conversation": conversation })).await;

    let begins = "This agent has read as much as Deskpost allows in 10 minutes. Reading is possible again at 20";
    assert!(
        stopped.starts_with(begins) && stopped.ends_with("Z."),
        "{stopped}"
    );
    let listed = entries(&app);
    assert_eq!(listed.len(), 201);
    assert_eq!(listed[0].refusal.as_deref(), Some(stopped.as_str()));
    assert_eq!(listed[0].account_id.as_deref(), Some("a"));
}

#[test]
fn times_and_days_are_those_of_the_calendar_in_utc() {
    let day: Millis = 24 * 60 * 60 * 1000;
    assert_eq!(given::time(0), "1970-01-01T00:00:00Z");
    assert_eq!(given::time(951_782_400_000), "2000-02-29T00:00:00Z");
    assert_eq!(given::time(1_798_535_445_000), "2026-12-29T09:10:45Z");
    assert_eq!(given::time(-1), "1969-12-31T23:59:59Z");
    assert_eq!(given::day("1970-01-01"), Some(0));
    assert_eq!(given::day("2000-02-29"), Some(951_782_400_000));
    assert_eq!(given::day("2026-12-29"), Some(1_798_502_400_000));
    assert_eq!(
        given::day("2026-12-29").map(given::time).as_deref(),
        Some("2026-12-29T00:00:00Z")
    );
    for days in (0..40_000).step_by(37) {
        let at = days * day;
        assert_eq!(given::day(&given::time(at)[..10]), Some(at));
    }
    for no_day in [
        "2026-02-29",
        "2026-13-01",
        "2026-00-10",
        "2026-12-32",
        "26-12-29",
        "2026-12-29T10:00",
        "",
        "2026/12/29",
        "+026-12-29",
    ] {
        assert_eq!(given::day(no_day), None, "{no_day}");
    }
}
