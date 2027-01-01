mod agent;
mod lets_in;
mod requests;
mod responses;
mod sample;
mod server;
mod verdict;

use sortwren_core::model::{
    Address, AiProvider, AiProviderSettings, AiTask, Attachment, Category, Message, Secret,
    ThreadCan, ThreadDetail, ThreadSummary,
};

use crate::{AskContext, MessageContext, Prepared, prepare, prepare_message};

/// Sat 26 Dec 2026 09:00 UTC.
const NOW: i64 = 1_798_275_600_000;
const HOUR: i64 = 3_600_000;
const KEY: &str = "test-key-not-real-7f3a";

const PROVIDERS: [AiProvider; 4] = [
    AiProvider::Openai,
    AiProvider::Anthropic,
    AiProvider::Gemini,
    AiProvider::Openrouter,
];
const TASKS: [AiTask; 4] = [
    AiTask::Summarize,
    AiTask::DraftReply,
    AiTask::DraftMessage,
    AiTask::Categorize,
];
/// The ones about mail that is there already.
const CONVERSATION_TASKS: [AiTask; 3] = [AiTask::Summarize, AiTask::DraftReply, AiTask::Categorize];

fn key() -> Secret {
    Secret(KEY.into())
}

fn settings(provider: AiProvider) -> AiProviderSettings {
    AiProviderSettings {
        provider,
        fast_model: String::new(),
        writing_model: String::new(),
        conditions_confirmed: true,
    }
}

fn address(name: &str, email: &str) -> Address {
    Address {
        name: (!name.is_empty()).then(|| name.to_string()),
        email: email.into(),
    }
}

fn message(id: i64, from: Address, text: &str) -> Message {
    Message {
        id,
        thread_id: 1,
        from,
        reply_to: vec![],
        to: vec![address("Sam Okafor", "sam@okafor.example")],
        cc: vec![],
        date: NOW - 10 * HOUR + id * HOUR,
        subject: "Invoice for December".into(),
        text: text.into(),
        has_html: false,
        unread: true,
        attachments: vec![],
        can_unsubscribe: false,
    }
}

fn thread(messages: Vec<Message>) -> ThreadDetail {
    ThreadDetail {
        summary: ThreadSummary {
            id: 1,
            account_id: "account-1".into(),
            subject: messages
                .first()
                .map(|m| m.subject.clone())
                .unwrap_or_default(),
            participants: vec![],
            snippet: String::new(),
            last_date: NOW,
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

fn category(id: &str, name: &str, description: &str) -> Category {
    Category {
        id: id.into(),
        name: name.into(),
        color: "violet".into(),
        description: description.into(),
        position: 0,
    }
}

/// Two messages with an address and a phone number in every place they can be.
fn sample(task: AiTask) -> AskContext {
    let mut first = message(
        1,
        address("Ana Reyes (ana@reyes.example)", "ana@reyes.example"),
        "Hello Sam,\n\nThe December invoice is 1,250.00 EUR, due on 2027-01-15.\nOrder number: 0123456789\n\n-- \nAna Reyes\nTel: 020 7946 0958\nana@reyes.example",
    );
    first.subject = "Invoice for ana@reyes.example, ring 020 7946 0958".into();
    first.cc = vec![address("", "accounts@reyes.example")];
    first.attachments = vec![Attachment {
        id: 1,
        filename: "ana@reyes.example invoice.pdf".into(),
        mime_type: "application/pdf".into(),
        size: 1_000,
        inline: false,
    }];
    let second = message(
        2,
        address("Ana Reyes", "ana@reyes.example"),
        "Can you confirm by 10:30 on Monday? My mobile is +44 7700 900123.",
    );
    AskContext {
        task,
        instruction: Some("Say yes, and copy in bo@okafor.example or call 202-555-0143.".into()),
        thread: thread(vec![first, second]),
        categories: vec![
            category(
                "cat-clients-81",
                "Clients",
                "Work from sam@okafor.example's clients",
            ),
            category("cat-money-82", "Money", "Invoices, receipts and bank mail"),
        ],
        user_name: "Sam Okafor".into(),
    }
}

/// A new message with an address and a phone number in every place they can be.
fn new_message() -> MessageContext {
    MessageContext {
        instruction: "Ask her to pay 1,250.00 EUR for order 0123456789 by 2027-01-15, 10:30. Copy in bo@okafor.example or call 202-555-0143.".into(),
        to: vec![
            address("Ana Reyes (ana@reyes.example)", "ana@reyes.example"),
            address("", "accounts@reyes.example"),
        ],
        subject: "Invoice for ana@reyes.example, ring 020 7946 0958 or +44 7700 900123".into(),
        user_name: "Sam Okafor".into(),
        signed: false,
    }
}

/// The sample request for any task, whichever way it is prepared.
fn prepared(provider: AiProvider, task: AiTask, redact: bool) -> Prepared {
    let settings = settings(provider);
    match task {
        AiTask::DraftMessage => prepare_message(&new_message(), &settings, redact, NOW),
        _ => prepare(&sample(task), &settings, redact, NOW),
    }
    .unwrap()
}
