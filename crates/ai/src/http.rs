//! Sends requests, and turns everything that can go wrong into an error a
//! person can act on. Provider messages are never passed on, because they can
//! repeat part of a key or of the request.

use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::{Client, StatusCode, redirect};
use serde_json::Value;
use sortwren_core::model::{AiProvider, AppError, Secret};

use crate::describe;
use crate::wire;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Answers are short text. Anything near this size is a fault.
const MAX_RESPONSE: usize = 16 * 1024 * 1024;
const MAX_RETRIES: u32 = 2;
/// A longer wait is reported to the user instead of leaving them watching.
const LONGEST_WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    NoKey,
    BadKey,
    NotAllowed,
    NoCredit,
    RateLimited(Option<Duration>),
    QuotaUsed,
    Overloaded(Option<Duration>),
    /// OpenRouter has no service that meets the privacy rules in the request.
    NoRoute,
    Refused,
    Truncated,
    TooLong,
    ModelMissing,
    BadRequest,
    Timeout,
    Offline,
    /// The connection broke after the request may have been read.
    Interrupted,
    Redirected,
    ProviderFault,
    BadResponse,
    Setup,
}

impl Failure {
    pub fn into_error(self, provider: AiProvider) -> AppError {
        let name = describe::name(provider);
        let host = describe::host(provider);
        let wait = |after: Option<Duration>| match after.map(|d| d.as_secs().max(1)) {
            Some(1) => "Try again in 1 second.".to_string(),
            Some(s) if s < 120 => format!("Try again in {s} seconds."),
            Some(s) if s < 7_200 => format!("Try again in {} minutes.", s.div_ceil(60)),
            Some(s) => format!("Try again in {} hours.", s.div_ceil(3_600)),
            None => "Wait a minute, then try again.".to_string(),
        };
        let fixed = |code, message: String| AppError::new(code, message);
        let passing = |code, message: String| AppError::retryable(code, message);
        match self {
            Self::NoKey => fixed(
                "ai_no_key",
                format!("There is no usable {name} key. Add your key in Settings, under AI."),
            ),
            Self::BadKey if provider == AiProvider::Gemini => fixed(
                "ai_bad_key",
                format!("{name} did not accept this key. A new key can take a minute to work. If it still fails, copy the key again or create a new one."),
            ),
            Self::BadKey => fixed(
                "ai_bad_key",
                format!("{name} did not accept this key. Copy the key again, or create a new one on the {name} website."),
            ),
            Self::NotAllowed => fixed(
                "ai_not_allowed",
                format!("{name} does not allow this key to do that. Check the key's permissions and the account's settings on the {name} website, or choose another model."),
            ),
            Self::NoCredit => fixed(
                "ai_no_credit",
                format!("Your {name} account has no credit left, has reached a spending limit, or needs billing set up. Fix this on the {name} website, then try again."),
            ),
            Self::RateLimited(after) => passing(
                "ai_rate_limited",
                format!("{name} is limiting how often this key can be used. {}", wait(after)),
            ),
            Self::QuotaUsed => passing(
                "ai_quota_used",
                format!("This key has used its {name} quota for now. Try again when the quota resets, or raise it on the {name} website."),
            ),
            Self::Overloaded(after) => passing(
                "ai_overloaded",
                format!("{name} is too busy to answer. {}", wait(after)),
            ),
            Self::NoRoute => fixed(
                "ai_no_private_route",
                format!("{name} has no service for this model that meets Sortwren's privacy rules. Choose another model in Settings, or try again later."),
            ),
            Self::Refused => fixed(
                "ai_refused",
                format!("{name} declined to answer this request. Your mail is unchanged. Do this one yourself, or choose another provider."),
            ),
            Self::Truncated => fixed(
                "ai_truncated",
                format!("The answer from {name} was cut off, so Sortwren did not use it. Try again, or choose another model in Settings."),
            ),
            Self::TooLong => fixed(
                "ai_too_long",
                "This conversation is too long for the chosen model. Choose another model in Settings.".to_string(),
            ),
            Self::ModelMissing if provider == AiProvider::Openrouter => fixed(
                "ai_model_unavailable",
                "OpenRouter does not offer this model under Sortwren's privacy rules and your account's settings. Choose another model in Settings.".to_string(),
            ),
            Self::ModelMissing => fixed(
                "ai_model_unavailable",
                format!("{name} does not offer this model to your key. Choose another model in Settings."),
            ),
            Self::BadRequest if provider == AiProvider::Anthropic => fixed(
                "ai_rejected",
                "Anthropic did not accept the request. The chosen model may not support it, or the account may have reached a spending limit. Check your limits on the Anthropic website, or choose another model in Settings.".to_string(),
            ),
            Self::BadRequest => fixed(
                "ai_rejected",
                format!("{name} did not accept the request. The chosen model may not support it. Choose another model in Settings."),
            ),
            Self::Timeout => passing(
                "ai_timeout",
                format!("{name} took too long to answer. {name} may still charge for the request. Try again."),
            ),
            Self::Offline => passing(
                "ai_offline",
                format!("Sortwren could not connect to {host}, so nothing was sent. Check your internet connection and any firewall, then try again."),
            ),
            Self::Interrupted => passing(
                "ai_interrupted",
                format!("The connection to {name} was lost before the answer arrived. {name} may still charge for the request. Check your internet connection, then try again."),
            ),
            Self::Redirected => fixed(
                "ai_redirected",
                format!("{host} tried to send the request to another address, so Sortwren stopped. Check whether your network needs you to sign in, then try again."),
            ),
            Self::ProviderFault => passing(
                "ai_provider_fault",
                format!("{name} had a problem and could not answer. Try again in a few minutes."),
            ),
            Self::BadResponse => passing(
                "ai_bad_response",
                format!("Sortwren could not read the answer from {name}, so it did not use it. Try again, or choose another model in Settings."),
            ),
            Self::Setup => fixed(
                "ai_setup",
                "Sortwren could not set up a secure connection, so nothing was sent. Restart Sortwren, then try again.".to_string(),
            ),
        }
    }

    /// Only when the provider turned the request away without working on it,
    /// so that a repeat cannot be charged twice.
    fn wait_before_retry(self, attempt: u32, backoff: Duration) -> Option<Duration> {
        let (Self::RateLimited(after) | Self::Overloaded(after)) = self else {
            return None;
        };
        let wait = after.unwrap_or(backoff * 3_u32.pow(attempt));
        (attempt < MAX_RETRIES && wait <= LONGEST_WAIT).then_some(wait)
    }
}

pub(crate) struct Transport {
    client: Client,
    base: String,
    backoff: Duration,
    timeout: Duration,
}

impl Transport {
    /// The provider's own address over HTTPS. There is no setting for it.
    pub fn live(provider: AiProvider, timeout: Duration) -> Result<Self, Failure> {
        static CLIENT: OnceLock<Client> = OnceLock::new();
        let client = match CLIENT.get() {
            Some(client) => client.clone(),
            None => {
                let client = builder()
                    .https_only(true)
                    .build()
                    .map_err(|_| Failure::Setup)?;
                CLIENT.get_or_init(|| client).clone()
            }
        };
        Ok(Self {
            client,
            base: format!("https://{}", describe::host(provider)),
            backoff: Duration::from_secs(1),
            timeout,
        })
    }

    #[cfg(test)]
    pub fn local(base: &str) -> Self {
        Self {
            client: builder().no_proxy().build().unwrap(),
            base: base.to_string(),
            backoff: Duration::from_millis(5),
            timeout: Duration::from_millis(400),
        }
    }

    /// As long as the app waits for a connection. Windows tries a refused one
    /// again for longer than the short time that `local` allows.
    #[cfg(test)]
    pub fn patient(self) -> Self {
        Self {
            timeout: CONNECT_TIMEOUT,
            ..self
        }
    }

    #[cfg(test)]
    pub fn base(&self) -> &str {
        &self.base
    }

    pub async fn get(
        &self,
        provider: AiProvider,
        path: &str,
        key: &Secret,
    ) -> Result<Value, Failure> {
        self.request(provider, path, key, None).await
    }

    pub async fn post(
        &self,
        provider: AiProvider,
        path: &str,
        key: &Secret,
        body: &[u8],
    ) -> Result<Value, Failure> {
        self.request(provider, path, key, Some(body)).await
    }

    async fn request(
        &self,
        provider: AiProvider,
        path: &str,
        key: &Secret,
        body: Option<&[u8]>,
    ) -> Result<Value, Failure> {
        let headers = headers(provider, key)?;
        let url = format!("{}{path}", self.base);
        let mut attempt = 0;
        loop {
            let request = match body {
                Some(body) => self
                    .client
                    .post(&url)
                    .header(CONTENT_TYPE, "application/json")
                    .body(body.to_vec()),
                None => self.client.get(&url),
            };
            let request = request.headers(headers.clone()).timeout(self.timeout);
            let (failure, may_retry) = match exchange(provider, request).await {
                Ok(value) => return Ok(value),
                Err(failed) => failed,
            };
            match failure.wait_before_retry(attempt, self.backoff) {
                Some(wait) if may_retry => tokio::time::sleep(wait).await,
                _ => return Err(failure),
            }
            attempt += 1;
        }
    }
}

fn builder() -> reqwest::ClientBuilder {
    Client::builder()
        .redirect(redirect::Policy::none())
        .referer(false)
        .retry(reqwest::retry::never())
        .connect_timeout(CONNECT_TIMEOUT)
}

fn headers(provider: AiProvider, key: &Secret) -> Result<HeaderMap, Failure> {
    let key = key.0.trim();
    if key.is_empty() {
        return Err(Failure::NoKey);
    }
    let (name, prefix) = wire::key_header(provider);
    let mut value =
        HeaderValue::from_str(&format!("{prefix}{key}")).map_err(|_| Failure::BadKey)?;
    value.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(HeaderName::from_static(name), value);
    for (name, value) in wire::headers(provider) {
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
    Ok(headers)
}

/// One request and its answer. The flag says whether a repeat is allowed.
async fn exchange(
    provider: AiProvider,
    request: reqwest::RequestBuilder,
) -> Result<Value, (Failure, bool)> {
    let network = |error: reqwest::Error| {
        let failure = if error.is_connect() {
            Failure::Offline
        } else if error.is_timeout() {
            Failure::Timeout
        } else {
            Failure::Interrupted
        };
        (failure, false)
    };
    let mut response = request.send().await.map_err(network)?;
    let status = response.status();
    let may_retry = response
        .headers()
        .get("x-should-retry")
        .is_none_or(|v| v != "false");
    let after = retry_after(response.headers());
    if status.is_redirection() {
        return Err((Failure::Redirected, false));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        if bytes.len() + chunk.len() > MAX_RESPONSE {
            return Err((Failure::BadResponse, false));
        }
        bytes.extend_from_slice(&chunk);
    }
    let value: Option<Value> = serde_json::from_slice(&bytes).ok();
    if !status.is_success() {
        let value = value.unwrap_or_default();
        return Err((classify(provider, status, after, &value), may_retry));
    }
    let value = value.ok_or((Failure::BadResponse, false))?;
    // OpenRouter reports a failure during generation inside a 200, at the top
    // or on the choice. OpenAI does the same for a failed response.
    let failed = !error_of(&value).is_null();
    if failed {
        // Work may have started, so a repeat could be charged twice.
        return Err((
            classify(provider, StatusCode::BAD_GATEWAY, after, &value),
            false,
        ));
    }
    Ok(value)
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(seconds) = value.parse::<f64>() {
        return Duration::try_from_secs_f64(seconds).ok();
    }
    let at = httpdate::parse_http_date(value).ok()?;
    Some(at.duration_since(SystemTime::now()).unwrap_or_default())
}

/// Gemini wraps some errors in an array, OpenRouter can put one on a choice.
fn error_of(value: &Value) -> &Value {
    let value = if value.is_array() { &value[0] } else { value };
    match &value["error"] {
        Value::Null => &value["choices"][0]["error"],
        error => error,
    }
}

fn classify(
    provider: AiProvider,
    status: StatusCode,
    after: Option<Duration>,
    value: &Value,
) -> Failure {
    let error = error_of(value);
    let mut codes: Vec<String> = [
        &error["code"],
        &error["type"],
        &error["status"],
        &error["details"]["error_code"],
        &error["metadata"]["error_type"],
        &error["metadata"]["limit_source"],
        &value["error_type"],
    ]
    .into_iter()
    .chain(
        error["details"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|d| &d["reason"]),
    )
    .filter_map(Value::as_str)
    .map(str::to_ascii_lowercase)
    .collect();
    codes.dedup();
    let any = |known: &[&str]| codes.iter().any(|c| known.contains(&c.as_str()));
    // A failure inside a 200 has its real status in the body.
    let status = match error["code"].as_u64().and_then(|c| u16::try_from(c).ok()) {
        Some(code) if status == StatusCode::BAD_GATEWAY => code,
        _ => status.as_u16(),
    };

    if any(&["openrouter_in_flight_budget"]) {
        return Failure::RateLimited(after);
    }
    if status == 401
        || any(&[
            "api_key_invalid",
            "invalid_api_key",
            "authentication",
            "authentication_error",
        ])
    {
        return Failure::BadKey;
    }
    if status == 402
        || any(&[
            "credit_balance_exhausted",
            "insufficient_quota",
            "billing_not_active",
            "organization_spend_limit_exceeded",
            "project_spend_limit_exceeded",
            "api_key_spend_limit_exceeded",
            "organization_usage_limit_exceeded",
            "enforced_spend_limit_reached",
            "billing_error",
            "payment_required",
            "failed_precondition",
            "openrouter_guardrail_budget",
            "openrouter_workspace_budget",
            "openrouter_key_limit",
        ])
    {
        return Failure::NoCredit;
    }
    if any(&[
        "content_policy_violation",
        "refusal",
        "misalignment_policy_violation",
        "safety",
        "recitation",
        "language",
        "prohibited_content",
        "spii",
        "blocklist",
        "content_blocked",
    ]) {
        return Failure::Refused;
    }
    if status == 413
        || any(&[
            "context_length_exceeded",
            "string_too_long",
            "request_too_large",
            "payload_too_large",
            "token_limit_exceeded",
        ])
    {
        return Failure::TooLong;
    }
    if any(&["max_tokens_exceeded"]) {
        return Failure::Truncated;
    }
    if status == 404 || any(&["model_not_found", "not_found_error", "not_found"]) {
        return Failure::ModelMissing;
    }
    if any(&["quota_exceeded"]) {
        return Failure::QuotaUsed;
    }
    if status == 429
        || any(&[
            "rate_limit_exceeded",
            "rate_limit_error",
            "too_many_requests",
        ])
    {
        return Failure::RateLimited(after);
    }
    if status == 503
        && provider == AiProvider::Openrouter
        && !any(&["provider_overloaded", "provider_unavailable"])
    {
        return Failure::NoRoute;
    }
    if matches!(status, 503 | 529)
        || any(&[
            "overloaded_error",
            "server_is_overloaded",
            "service_unavailable",
            "provider_overloaded",
        ])
    {
        return Failure::Overloaded(after);
    }
    match status {
        403 => Failure::NotAllowed,
        408 | 504 => Failure::Timeout,
        500.. => Failure::ProviderFault,
        _ => Failure::BadRequest,
    }
}
