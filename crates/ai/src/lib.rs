//! Builds, prices and sends AI requests to the provider the user chose.
//!
//! `prepare` works offline and returns the exact bytes together with a full
//! preview. `run` sends those bytes unchanged. See docs/architecture.md.

mod describe;
mod http;
mod price;
mod prompt;
mod redact;
mod sensitive;
mod unseen;
mod verdict;
mod wire;

#[cfg(test)]
mod tests;

use std::time::Duration;

use deskpost_core::model::{
    Address, AiPreview, AiProvider, AiProviderSettings, AiResult, AiTask, AppError, Category,
    CategoryId, CheckResult, Millis, Secret, ThreadDetail,
};
use serde_json::Value;

pub use describe::{ProviderInfo, describe};
pub use unseen::visible;
pub use verdict::{Verdict, lets_someone_in};

use http::{Failure, Transport};
use redact::Redactor;

/// How long the user has to send a preview.
const PREVIEW_LIFETIME: Millis = 10 * 60 * 1_000;
const MAX_REASON: usize = 160;

/// The number of the rules by which a conversation is judged for agents: what
/// `Verdict` tells. It is noted in the mailbox with this number, and a mailbox
/// with another number has all its mail looked at again.
///
/// RAISE THIS BY ONE with every change that can make any mail be told
/// otherwise. All that decides is in four files: `verdict.rs`, `sensitive.rs`,
/// `redact.rs` and `unseen.rs`. Without a new number, mail that was looked at
/// before keeps what the old rules said of it, and an agent's search goes by
/// that. A test in `tests/agent.rs` fails when one of the four changes, and
/// asks for this.
pub const RECOGNISERS: u32 = 1;

/// What the user asked for, and the conversation it is about.
#[derive(Debug, Clone)]
pub struct AskContext {
    pub task: AiTask,
    /// The user's own words about a reply. Used by `DraftReply` only.
    pub instruction: Option<String>,
    /// Messages may be in any order.
    pub thread: ThreadDetail,
    /// Used by `Categorize` only.
    pub categories: Vec<Category>,
    /// May be empty. Left out when sorting, which does not need it.
    pub user_name: String,
}

/// What a new message should say, and what is known about it.
#[derive(Debug, Clone)]
pub struct MessageContext {
    /// The user's own words. Nothing can be written without them.
    pub instruction: String,
    /// Only the names are used.
    pub to: Vec<Address>,
    pub subject: String,
    /// May be empty.
    pub user_name: String,
    /// Whether the user's signature stands under the message. The draft then
    /// leaves the name to it.
    pub signed: bool,
}

/// Text of a mail as an agent may have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentText {
    pub text: String,
    /// In how many places a detail was replaced.
    pub replaced: u32,
}

/// How long an agent's snippet is, in characters. The same as a stored one.
const AGENT_SNIPPET: usize = 200;

impl AgentText {
    /// The first readable line or two, without quoted text. It is cut from
    /// the replaced text, so a detail that lies across its end is not in it.
    pub fn snippet(&self) -> String {
        let words = self
            .text
            .lines()
            .filter(|line| !line.trim_start().starts_with('>'))
            .flat_map(str::split_whitespace);
        let mut snippet = String::new();
        for word in words {
            if !snippet.is_empty() {
                snippet.push(' ');
            }
            snippet.push_str(word);
            // A character has at most four bytes.
            if snippet.len() > 4 * AGENT_SNIPPET {
                break;
            }
        }
        prompt::shorten(&snippet, AGENT_SNIPPET)
    }
}

/// Prepares a body, a subject, a name or an attachment's name for an agent:
/// removes characters a person cannot see, then replaces card numbers,
/// passwords and the like with placeholders that have no number. Nothing is
/// kept, so nothing can be put back.
///
/// Give it the whole text and cut the result, never the other way round: a
/// detail that lies across a cut would otherwise not be recognised.
pub fn for_agent(text: &str) -> AgentText {
    let (text, replaced) = redact::for_agent(&visible(text));
    AgentText { text, replaced }
}

/// A request that is ready to send. The bytes cannot be changed after the
/// preview is made.
#[derive(Clone)]
pub struct Prepared {
    pub preview: AiPreview,
    body: Vec<u8>,
    redactor: Redactor,
    /// Key in the request, real id, and name.
    categories: Vec<(String, CategoryId, String)>,
}

impl std::fmt::Debug for Prepared {
    /// Leaves out the token and the message content.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prepared")
            .field("provider", &self.preview.provider)
            .field("model", &self.preview.model)
            .field("task", &self.preview.task)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct AiOutcome {
    pub result: AiResult,
    /// None when the provider did not say.
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
}

/// Builds a request and its preview without using the network.
///
/// Sorting and summaries use the fast model, replies the writing model. An
/// empty model name means the default.
pub fn prepare(
    context: &AskContext,
    settings: &AiProviderSettings,
    redact: bool,
    now: Millis,
) -> Result<Prepared, AppError> {
    confirmed(settings)?;
    if context.task == AiTask::DraftMessage {
        return Err(not_built()); // It has no conversation: see `prepare_message`.
    }
    if context.thread.messages.is_empty() {
        return Err(AppError::new(
            "ai_nothing_to_read",
            "This conversation has no messages on this computer yet. Wait for it to sync, then try again.",
        ));
    }
    if context.task == AiTask::Categorize && context.categories.is_empty() {
        return Err(AppError::new(
            "ai_no_categories",
            "There are no categories to sort into. Add one in Settings, then try again.",
        ));
    }
    if context.task == AiTask::DraftReply
        && let Some(instruction) = &context.instruction
    {
        short_enough(instruction)?;
    }

    let mut redactor = Redactor::new(redact);
    let prompt = prompt::build(context, &mut redactor, now);
    let categories = if context.task == AiTask::Categorize {
        prompt::keyed_categories(context)
            .map(|(key, c)| (key, c.id.clone(), c.name.clone()))
            .collect()
    } else {
        Vec::new()
    };
    seal(context.task, settings, prompt, redactor, categories, now)
}

/// Builds the request for the text of a new message, and its preview, without
/// using the network. It uses the writing model.
pub fn prepare_message(
    context: &MessageContext,
    settings: &AiProviderSettings,
    redact: bool,
    now: Millis,
) -> Result<Prepared, AppError> {
    confirmed(settings)?;
    if visible(&context.instruction).trim().is_empty() {
        return Err(AppError::new(
            "ai_no_instruction",
            "Say what the message should be about, then try again.",
        ));
    }
    short_enough(&context.instruction)?;
    let mut redactor = Redactor::new(redact);
    let prompt = prompt::build_message(context, &mut redactor, now);
    let task = AiTask::DraftMessage;
    seal(task, settings, prompt, redactor, Vec::new(), now)
}

fn confirmed(settings: &AiProviderSettings) -> Result<(), AppError> {
    if settings.conditions_confirmed {
        return Ok(());
    }
    Err(AppError::new(
        "ai_unconfirmed",
        format!(
            "Nothing was sent. In Settings, under AI, confirm {}'s conditions, or choose another provider.",
            describe::name(settings.provider)
        ),
    ))
}

fn short_enough(instruction: &str) -> Result<(), AppError> {
    if instruction.chars().count() <= prompt::MAX_INSTRUCTION {
        return Ok(());
    }
    Err(AppError::new(
        "ai_instruction_too_long",
        format!(
            "Your instruction is too long. Shorten it to {} characters or fewer.",
            prompt::MAX_INSTRUCTION
        ),
    ))
}

fn not_built() -> AppError {
    AppError::new(
        "ai_internal",
        "Deskpost could not build the request, so nothing was sent. Try again.",
    )
}

/// Turns the finished texts into the bytes to send and their preview. After
/// this nothing in the request changes.
fn seal(
    task: AiTask,
    settings: &AiProviderSettings,
    prompt: prompt::Prompt,
    mut redactor: Redactor,
    categories: Vec<(String, CategoryId, String)>,
    now: Millis,
) -> Result<Prepared, AppError> {
    let provider = settings.provider;
    let info = describe(provider);
    let (chosen, default) = match task {
        AiTask::Categorize | AiTask::Summarize => (&settings.fast_model, &info.default_fast_model),
        AiTask::DraftReply | AiTask::DraftMessage => {
            (&settings.writing_model, &info.default_writing_model)
        }
    };
    let model = match chosen.trim() {
        "" => default.as_str(),
        model => model,
    };
    if !valid_model(model) {
        return Err(AppError::new(
            "ai_invalid_model",
            format!(
                "The model name set for {} cannot be used. Choose a model from the list in Settings, under AI.",
                info.name
            ),
        ));
    }

    let body = wire::body(provider, model, task, &prompt.system, &prompt.input)?;
    let hidden = redactor.hidden(&prompt.input);
    redactor.finish();
    let payload = format!(
        "INSTRUCTIONS TO THE MODEL\n\n{}\n\nREQUEST AND EMAIL\n\n{}\n\nSETTINGS SENT WITH THE REQUEST\n\n{}\n\nYour {} key is sent too, in a request header.\n",
        prompt.system, prompt.input, body.settings, info.name
    );
    let estimated_input_tokens = price::estimate_tokens(&prompt.system)
        .saturating_add(price::estimate_tokens(&prompt.input));

    Ok(Prepared {
        preview: AiPreview {
            token: token()?,
            task,
            provider,
            provider_name: info.name,
            host: info.host,
            model: model.to_string(),
            message_count: prompt.message_count,
            word_count: prompt.word_count,
            hidden,
            payload,
            estimated_input_tokens,
            estimated_cost_usd: price::estimate_cost(provider, model, task, estimated_input_tokens),
            retention: info.retention,
            expires_at: now.saturating_add(PREVIEW_LIFETIME),
        },
        body: body.bytes,
        redactor,
        categories,
    })
}

/// Sends a prepared request. The caller must check the preview's token and
/// expiry first, and must use each `Prepared` once.
pub async fn run(prepared: &Prepared, key: &Secret) -> Result<AiOutcome, AppError> {
    let provider = prepared.preview.provider;
    let timeout = match prepared.preview.task {
        AiTask::Categorize => Duration::from_secs(60),
        AiTask::Summarize => Duration::from_secs(120),
        AiTask::DraftReply | AiTask::DraftMessage => Duration::from_secs(180),
    };
    let transport = Transport::live(provider, timeout).map_err(|f| f.into_error(provider))?;
    run_through(&transport, prepared, key).await
}

/// Asks the provider whether it accepts a key, without generating anything.
pub async fn validate_key(provider: AiProvider, key: &Secret) -> CheckResult {
    match Transport::live(provider, Duration::from_secs(30)) {
        Ok(transport) => validate_through(&transport, provider, key).await,
        Err(failure) => rejected(provider, failure),
    }
}

/// Text models this key can use, in alphabetical order.
pub async fn models(provider: AiProvider, key: &Secret) -> Result<Vec<String>, AppError> {
    let transport =
        Transport::live(provider, Duration::from_secs(30)).map_err(|f| f.into_error(provider))?;
    models_through(&transport, provider, key).await
}

async fn run_through(
    transport: &Transport,
    prepared: &Prepared,
    key: &Secret,
) -> Result<AiOutcome, AppError> {
    let provider = prepared.preview.provider;
    let path = wire::paths(provider).generate;
    let outcome = async {
        let response = transport.post(provider, path, key, &prepared.body).await?;
        let reply = wire::reply(provider, &response)?;
        let result = match prepared.preview.task {
            AiTask::Categorize => prepared.category(&reply.text)?,
            AiTask::Summarize | AiTask::DraftReply | AiTask::DraftMessage => {
                let text = visible(&reply.text);
                AiResult::Text {
                    text: prepared.redactor.restore(text.trim()),
                }
            }
        };
        Ok(AiOutcome {
            result,
            input_tokens: reply.input_tokens,
            output_tokens: reply.output_tokens,
        })
    };
    outcome
        .await
        .map_err(|failure: Failure| failure.into_error(provider))
}

async fn validate_through(
    transport: &Transport,
    provider: AiProvider,
    key: &Secret,
) -> CheckResult {
    let response = match transport
        .get(provider, wire::paths(provider).check, key)
        .await
    {
        Ok(response) => response,
        Err(failure) => return rejected(provider, failure),
    };
    let name = describe::name(provider);
    let mut message = format!(
        "{name} accepted this key. This check does not show whether the account has credit."
    );
    if response["data"]["data_policy"]["paid_model_training_disabled"] == false {
        message.push_str(" Your OpenRouter account allows companies that may train on your data. Deskpost asks for companies that do not collect data on every request, and you can also turn this off in your OpenRouter privacy settings.");
    }
    CheckResult { ok: true, message }
}

fn rejected(provider: AiProvider, failure: Failure) -> CheckResult {
    CheckResult {
        ok: false,
        message: failure.into_error(provider).message,
    }
}

async fn models_through(
    transport: &Transport,
    provider: AiProvider,
    key: &Secret,
) -> Result<Vec<String>, AppError> {
    transport
        .get(provider, wire::paths(provider).models, key)
        .await
        .and_then(|response| wire::model_ids(provider, &response))
        .map_err(|failure| failure.into_error(provider))
}

impl Prepared {
    /// Checks the answer against the user's real categories. An unknown one
    /// counts as no category.
    fn category(&self, answer: &str) -> Result<AiResult, Failure> {
        let json = answer
            .find('{')
            .zip(answer.rfind('}'))
            .and_then(|(start, end)| answer.get(start..=end))
            .ok_or(Failure::BadResponse)?;
        let answer: Value = serde_json::from_str(json).map_err(|_| Failure::BadResponse)?;
        let choice = answer["category"]
            .as_str()
            .ok_or(Failure::BadResponse)?
            .trim();
        let found = self
            .categories
            .iter()
            .find(|(key, ..)| key.eq_ignore_ascii_case(choice))
            .or_else(|| {
                self.categories.iter().find(|(_, id, name)| {
                    id == choice || name.to_lowercase() == choice.to_lowercase()
                })
            });
        let Some((_, id, _)) = found else {
            return Ok(AiResult::Category {
                category_id: None,
                reason: "none of your categories clearly fits".into(),
            });
        };
        let reason = clause(answer["reason"].as_str().unwrap_or_default());
        let reason = if reason.is_empty() {
            "it matches your description of this category".to_string()
        } else {
            prompt::shorten(&self.redactor.restore(&reason), MAX_REASON)
        };
        Ok(AiResult::Category {
            category_id: Some(id.clone()),
            reason,
        })
    }
}

/// Makes a reason read well after "In Clients because ...".
fn clause(reason: &str) -> String {
    const OPENERS: [&str; 18] = [
        "The", "This", "It", "It's", "You", "You're", "You've", "Your", "They", "There", "A", "An",
        "Someone", "Because", "Its", "These", "That", "He",
    ];
    let mut text = prompt::flatten(&visible(reason));
    if text
        .get(..8)
        .is_some_and(|start| start.eq_ignore_ascii_case("because "))
    {
        text.drain(..8);
    }
    let first = text.split(' ').next().unwrap_or_default();
    // Other capitals may belong to a name.
    if OPENERS.contains(&first) {
        text = text[..1].to_lowercase() + &text[1..];
    }
    text.trim_end_matches(['.', ' ']).to_string()
}

/// Letters, digits and the few marks that model names use. An OpenRouter
/// ":online" suffix adds a web search, which would pass mail to another
/// service.
fn valid_model(model: &str) -> bool {
    model.len() <= 200
        && !model.is_empty()
        && !model.to_ascii_lowercase().contains(":online")
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:/~".contains(&b))
}

fn token() -> Result<String, AppError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| {
        AppError::new(
            "ai_internal",
            "Deskpost could not get a random number from this computer, so nothing was sent. Restart Deskpost, then try again.",
        )
    })?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
