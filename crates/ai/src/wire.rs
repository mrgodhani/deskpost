//! Request and response shapes for each provider.
//!
//! The privacy controls are constants inside `body`. No argument, setting or
//! default can remove them, and the snapshots in `src/snapshots` record every
//! body in full. `temperature`, `top_p` and `top_k` are never sent.

use serde::Serialize;
use serde_json::Value;
use sortwren_core::model::{AiProvider, AiTask, AppError};

use crate::http::Failure;

/// The same schema for everyone, with no category names in it: a provider may
/// cache schemas apart from the request.
#[derive(Serialize)]
struct CategorySchema {
    r#type: &'static str,
    properties: CategoryProperties,
    required: [&'static str; 2],
    #[serde(rename = "additionalProperties")]
    additional_properties: bool,
}

#[derive(Serialize)]
struct CategoryProperties {
    category: StringField,
    reason: StringField,
}

#[derive(Serialize)]
struct StringField {
    r#type: &'static str,
}

const SCHEMA: CategorySchema = CategorySchema {
    r#type: "object",
    properties: CategoryProperties {
        category: StringField { r#type: "string" },
        reason: StringField { r#type: "string" },
    },
    required: ["category", "reason"],
    additional_properties: false,
};
const SCHEMA_NAME: &str = "email_category";

#[derive(Serialize)]
struct Effort {
    effort: &'static str,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Serialize)]
struct OpenAiBody<'a> {
    model: &'a str,
    store: bool,
    reasoning: Effort,
    max_output_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<OpenAiText>,
    instructions: &'a str,
    input: &'a str,
}

#[derive(Serialize)]
struct OpenAiText {
    format: OpenAiFormat,
}

#[derive(Serialize)]
struct OpenAiFormat {
    r#type: &'static str,
    name: &'static str,
    strict: bool,
    schema: CategorySchema,
}

#[derive(Serialize)]
struct AnthropicBody<'a> {
    model: &'a str,
    max_tokens: u32,
    output_config: AnthropicOutput,
    system: &'a str,
    messages: [ChatMessage<'a>; 1],
}

#[derive(Serialize)]
struct AnthropicOutput {
    effort: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<AnthropicFormat>,
}

#[derive(Serialize)]
struct AnthropicFormat {
    r#type: &'static str,
    schema: CategorySchema,
}

#[derive(Serialize)]
struct GeminiBody<'a> {
    model: &'a str,
    store: bool,
    generation_config: GeminiConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<GeminiFormat>,
    system_instruction: &'a str,
    input: &'a str,
}

#[derive(Serialize)]
struct GeminiConfig {
    thinking_level: &'static str,
    max_output_tokens: u32,
}

#[derive(Serialize)]
struct GeminiFormat {
    r#type: &'static str,
    mime_type: &'static str,
    schema: CategorySchema,
}

#[derive(Serialize)]
struct OpenRouterBody<'a> {
    model: &'a str,
    provider: Routing,
    reasoning: OpenRouterReasoning,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<OpenRouterFormat>,
    messages: [ChatMessage<'a>; 2],
}

#[derive(Serialize)]
struct Routing {
    data_collection: &'static str,
    zdr: bool,
    require_parameters: bool,
}

#[derive(Serialize)]
struct OpenRouterReasoning {
    effort: &'static str,
    exclude: bool,
}

#[derive(Serialize)]
struct OpenRouterFormat {
    r#type: &'static str,
    json_schema: OpenRouterSchema,
}

#[derive(Serialize)]
struct OpenRouterSchema {
    name: &'static str,
    strict: bool,
    schema: CategorySchema,
}

/// Room for the answer and for the model's own reasoning, which counts too.
const fn max_output(task: AiTask) -> u32 {
    match task {
        AiTask::Categorize => 2_048,
        AiTask::Summarize => 4_096,
        AiTask::DraftReply => 8_192,
    }
}

const fn effort(task: AiTask) -> &'static str {
    match task {
        AiTask::Categorize | AiTask::Summarize => "low",
        AiTask::DraftReply => "medium",
    }
}

pub(crate) struct Body {
    /// Sent unchanged.
    pub bytes: Vec<u8>,
    /// Everything in the body except the two texts, for the preview.
    pub settings: String,
}

#[derive(Serialize)]
#[serde(untagged)]
enum AnyBody<'a> {
    OpenAi(OpenAiBody<'a>),
    Anthropic(AnthropicBody<'a>),
    Gemini(GeminiBody<'a>),
    OpenRouter(OpenRouterBody<'a>),
}

pub(crate) fn body(
    provider: AiProvider,
    model: &str,
    task: AiTask,
    system: &str,
    input: &str,
) -> Result<Body, AppError> {
    let failed = |_| {
        AppError::new(
            "ai_internal",
            "Sortwren could not build the request, so nothing was sent. Try again.",
        )
    };
    let bytes = serde_json::to_vec(&shape(provider, model, task, system, input)).map_err(failed)?;
    let settings = serde_json::to_string_pretty(&shape(
        provider,
        model,
        task,
        "(the instructions above)",
        "(the request and email above)",
    ))
    .map_err(failed)?;
    Ok(Body { bytes, settings })
}

fn shape<'a>(
    provider: AiProvider,
    model: &'a str,
    task: AiTask,
    system: &'a str,
    input: &'a str,
) -> AnyBody<'a> {
    let sorting = task == AiTask::Categorize;
    match provider {
        AiProvider::Openai => AnyBody::OpenAi(OpenAiBody {
            model,
            store: false,
            reasoning: Effort {
                effort: effort(task),
            },
            max_output_tokens: max_output(task),
            text: sorting.then_some(OpenAiText {
                format: OpenAiFormat {
                    r#type: "json_schema",
                    name: SCHEMA_NAME,
                    strict: true,
                    schema: SCHEMA,
                },
            }),
            instructions: system,
            input,
        }),
        AiProvider::Anthropic => AnyBody::Anthropic(AnthropicBody {
            model,
            max_tokens: max_output(task),
            output_config: AnthropicOutput {
                effort: effort(task),
                format: sorting.then_some(AnthropicFormat {
                    r#type: "json_schema",
                    schema: SCHEMA,
                }),
            },
            system,
            messages: [ChatMessage {
                role: "user",
                content: input,
            }],
        }),
        AiProvider::Gemini => AnyBody::Gemini(GeminiBody {
            model,
            store: false,
            generation_config: GeminiConfig {
                thinking_level: effort(task),
                max_output_tokens: max_output(task),
            },
            response_format: sorting.then_some(GeminiFormat {
                r#type: "text",
                mime_type: "application/json",
                schema: SCHEMA,
            }),
            system_instruction: system,
            input,
        }),
        AiProvider::Openrouter => AnyBody::OpenRouter(OpenRouterBody {
            model,
            provider: Routing {
                data_collection: "deny",
                zdr: true,
                require_parameters: true,
            },
            reasoning: OpenRouterReasoning {
                effort: effort(task),
                exclude: true,
            },
            max_tokens: max_output(task),
            response_format: sorting.then_some(OpenRouterFormat {
                r#type: "json_schema",
                json_schema: OpenRouterSchema {
                    name: SCHEMA_NAME,
                    strict: true,
                    schema: SCHEMA,
                },
            }),
            messages: [
                ChatMessage {
                    role: "system",
                    content: system,
                },
                ChatMessage {
                    role: "user",
                    content: input,
                },
            ],
        }),
    }
}

pub(crate) struct Paths {
    pub generate: &'static str,
    /// Checks a key without generating anything.
    pub check: &'static str,
    pub models: &'static str,
}

pub(crate) const fn paths(provider: AiProvider) -> Paths {
    match provider {
        AiProvider::Openai => Paths {
            generate: "/v1/responses",
            check: "/v1/models",
            models: "/v1/models",
        },
        AiProvider::Anthropic => Paths {
            generate: "/v1/messages",
            check: "/v1/models?limit=1",
            models: "/v1/models?limit=1000",
        },
        AiProvider::Gemini => Paths {
            generate: "/v1beta/interactions",
            check: "/v1beta/models?pageSize=1",
            models: "/v1beta/models?pageSize=1000",
        },
        // The plain model list answers without a valid key, so it proves
        // nothing. The "user" list applies the account's privacy settings.
        AiProvider::Openrouter => Paths {
            generate: "/api/v1/chat/completions",
            check: "/api/v1/key",
            models: "/api/v1/models/user",
        },
    }
}

/// Header that carries the key, and the prefix before it.
pub(crate) const fn key_header(provider: AiProvider) -> (&'static str, &'static str) {
    match provider {
        AiProvider::Gemini => ("x-goog-api-key", ""),
        _ => ("authorization", "Bearer "),
    }
}

/// Fixed headers without secrets.
pub(crate) const fn headers(provider: AiProvider) -> &'static [(&'static str, &'static str)] {
    match provider {
        AiProvider::Openai => &[],
        AiProvider::Anthropic => &[("anthropic-version", "2026-10-21")],
        AiProvider::Gemini => &[("api-revision", "2026-05-20")],
        AiProvider::Openrouter => &[("x-openrouter-app-visibility", "hidden")],
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reply {
    pub text: String,
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
}

/// Reads the answer from a successful response. Providers can add item types,
/// so items are picked by type and the rest are skipped.
pub(crate) fn reply(provider: AiProvider, response: &Value) -> Result<Reply, Failure> {
    let (text, usage) = match provider {
        AiProvider::Openai => openai_text(response)?,
        AiProvider::Anthropic => anthropic_text(response)?,
        AiProvider::Gemini => gemini_text(response)?,
        AiProvider::Openrouter => openrouter_text(response)?,
    };
    if text.trim().is_empty() {
        return Err(Failure::BadResponse);
    }
    Ok(Reply {
        text,
        input_tokens: usage.0,
        output_tokens: usage.1,
    })
}

type Usage = (Option<u32>, Option<u32>);

fn tokens(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|n| u32::try_from(n).ok())
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn typed<'a>(value: &'a Value, kind: &'static str) -> impl Iterator<Item = &'a Value> {
    items(value).filter(move |item| item["type"] == kind)
}

fn joined<'a>(parts: impl Iterator<Item = &'a Value>) -> String {
    parts.filter_map(|part| part["text"].as_str()).collect()
}

fn openai_text(response: &Value) -> Result<(String, Usage), Failure> {
    let parts = || typed(&response["output"], "message").flat_map(|item| items(&item["content"]));
    if parts().any(|part| part["type"] == "refusal") {
        return Err(Failure::Refused);
    }
    match response["status"].as_str() {
        Some("completed") => {}
        Some("incomplete") if response["incomplete_details"]["reason"] == "content_filter" => {
            return Err(Failure::Refused);
        }
        Some("incomplete") => return Err(Failure::Truncated),
        _ => return Err(Failure::BadResponse),
    }
    let usage = &response["usage"];
    Ok((
        joined(parts().filter(|part| part["type"] == "output_text")),
        (
            tokens(&usage["input_tokens"]),
            tokens(&usage["output_tokens"]),
        ),
    ))
}

fn anthropic_text(response: &Value) -> Result<(String, Usage), Failure> {
    match response["stop_reason"].as_str() {
        Some("end_turn" | "stop_sequence") => {}
        Some("refusal") => return Err(Failure::Refused),
        Some("max_tokens" | "model_context_window_exceeded") => return Err(Failure::Truncated),
        _ => return Err(Failure::BadResponse),
    }
    let usage = &response["usage"];
    Ok((
        joined(typed(&response["content"], "text")),
        (
            tokens(&usage["input_tokens"]),
            tokens(&usage["output_tokens"]),
        ),
    ))
}

fn gemini_text(response: &Value) -> Result<(String, Usage), Failure> {
    match response["status"].as_str() {
        Some("completed") => {}
        Some("incomplete") => return Err(Failure::Truncated),
        _ => return Err(Failure::BadResponse),
    }
    let usage = &response["usage"];
    // Thinking is billed as output but counted apart.
    let output = tokens(&usage["total_output_tokens"])
        .map(|n| n.saturating_add(tokens(&usage["total_thought_tokens"]).unwrap_or(0)));
    Ok((
        joined(
            typed(&response["steps"], "model_output")
                .flat_map(|step| typed(&step["content"], "text")),
        ),
        (tokens(&usage["total_input_tokens"]), output),
    ))
}

fn openrouter_text(response: &Value) -> Result<(String, Usage), Failure> {
    let choice = &response["choices"][0];
    let message = &choice["message"];
    if message["refusal"].as_str().is_some_and(|r| !r.is_empty()) {
        return Err(Failure::Refused);
    }
    match choice["finish_reason"].as_str() {
        Some("stop") => {}
        Some("length") => return Err(Failure::Truncated),
        Some("content_filter") => return Err(Failure::Refused),
        _ => return Err(Failure::BadResponse),
    }
    let usage = &response["usage"];
    Ok((
        message["content"].as_str().unwrap_or_default().to_string(),
        (
            tokens(&usage["prompt_tokens"]),
            tokens(&usage["completion_tokens"]),
        ),
    ))
}

/// Models that can do Sortwren's tasks, from a provider's model list.
pub(crate) fn model_ids(provider: AiProvider, response: &Value) -> Result<Vec<String>, Failure> {
    let list = match provider {
        AiProvider::Gemini => &response["models"],
        _ => &response["data"],
    };
    if !list.is_array() {
        return Err(Failure::BadResponse);
    }
    let mut ids: Vec<String> = items(list).filter_map(|m| model_id(provider, m)).collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

fn model_id(provider: AiProvider, model: &Value) -> Option<String> {
    // Lists name every kind of model. These cannot read and write text.
    const OTHER_KINDS: [&str; 12] = [
        "audio",
        "realtime",
        "transcribe",
        "tts",
        "image",
        "embedding",
        "moderation",
        "search",
        "live",
        "translate",
        "robotics",
        "instruct",
    ];
    let text_only = |id: &str| !OTHER_KINDS.iter().any(|kind| id.contains(kind));
    let lists = |field: &str, wanted: &str| items(&model[field]).any(|v| v == wanted);
    match provider {
        AiProvider::Openai => {
            let id = model["id"].as_str()?;
            (id.starts_with("gpt-") && text_only(id)).then(|| id.to_string())
        }
        AiProvider::Anthropic => {
            let id = model["id"].as_str()?;
            let able = &model["capabilities"];
            let lacks = |name: &str| able[name]["supported"] == false;
            (!lacks("effort") && !lacks("structured_outputs")).then(|| id.to_string())
        }
        AiProvider::Gemini => {
            let id = model["name"].as_str()?;
            let id = id.strip_prefix("models/").unwrap_or(id);
            (id.starts_with("gemini-")
                && text_only(id)
                && lists("supportedGenerationMethods", "generateContent"))
            .then(|| id.to_string())
        }
        AiProvider::Openrouter => {
            let id = model["id"].as_str()?;
            (crate::valid_model(id)
                && lists("supported_parameters", "structured_outputs")
                && lists("supported_parameters", "reasoning"))
            .then(|| id.to_string())
        }
    }
}
