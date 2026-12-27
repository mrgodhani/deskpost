use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sortwren_core::model::{AiProvider, AiResult, AiTask, AppError, Secret};

use super::server::{Answer, Server, answer};
use super::*;
use crate::http::Transport;
use crate::{AiOutcome, models_through, prepare, run_through, validate_through};

/// A successful answer in the provider's own shape, with the extra items that
/// real answers contain.
fn success(provider: AiProvider, text: &str) -> Value {
    match provider {
        AiProvider::Openai => json!({
            "object": "response", "status": "completed", "error": null,
            "output": [
                {"type": "reasoning", "summary": []},
                {"type": "message", "role": "assistant",
                 "content": [{"type": "output_text", "text": text, "annotations": []}]}
            ],
            "usage": {"input_tokens": 120, "output_tokens": 30, "total_tokens": 150}
        }),
        AiProvider::Anthropic => json!({
            "type": "message", "role": "assistant", "stop_reason": "end_turn",
            "content": [{"type": "thinking", "thinking": "hidden"}, {"type": "text", "text": text}],
            "usage": {"input_tokens": 120, "output_tokens": 30}
        }),
        AiProvider::Gemini => json!({
            "object": "interaction", "status": "completed",
            "steps": [
                {"type": "thought", "signature": "abc"},
                {"type": "model_output", "content": [{"type": "text", "text": text}]}
            ],
            "usage": {"total_input_tokens": 120, "total_output_tokens": 20, "total_thought_tokens": 10}
        }),
        AiProvider::Openrouter => json!({
            "choices": [{"finish_reason": "stop",
                         "message": {"role": "assistant", "content": text, "refusal": null}}],
            "usage": {"prompt_tokens": 120, "completion_tokens": 30}
        }),
    }
}

async fn ask(
    provider: AiProvider,
    task: AiTask,
    answers: Vec<Answer>,
) -> (Result<AiOutcome, AppError>, Server) {
    let server = Server::start(answers).await;
    let prepared = prepare(&sample(task), &settings(provider), true, NOW).unwrap();
    let result = run_through(&Transport::local(&server.base), &prepared, &key()).await;
    (result, server)
}

async fn failure(provider: AiProvider, answers: Vec<Answer>) -> (AppError, usize) {
    let (result, server) = ask(provider, AiTask::Summarize, answers).await;
    let error = result.unwrap_err();
    assert!(!error.message.contains(KEY));
    assert!(
        !error.message.contains("secret detail"),
        "{}",
        error.message
    );
    (error, server.received().len())
}

fn text(outcome: Result<AiOutcome, AppError>) -> String {
    match outcome.unwrap().result {
        AiResult::Text { text } => text,
        other => panic!("{other:?}"),
    }
}

async fn sorted(category: &str, reason: &str) -> (Option<String>, String) {
    let reply = json!({"category": category, "reason": reason}).to_string();
    let provider = AiProvider::Anthropic;
    let answers = vec![answer(200, success(provider, &reply))];
    match ask(provider, AiTask::Categorize, answers)
        .await
        .0
        .unwrap()
        .result
    {
        AiResult::Category {
            category_id,
            reason,
        } => (category_id, reason),
        other => panic!("{other:?}"),
    }
}

#[test]
fn live_addresses_are_fixed_and_use_https() {
    for provider in PROVIDERS {
        let transport = Transport::live(provider, Duration::from_secs(1)).unwrap();
        assert_eq!(
            transport.base(),
            format!("https://{}", crate::describe(provider).host)
        );
    }
}

#[tokio::test]
async fn sends_the_prepared_bytes_to_the_right_place() {
    for (provider, line, key_header, key_value) in [
        (
            AiProvider::Openai,
            "POST /v1/responses",
            "authorization",
            format!("Bearer {KEY}"),
        ),
        (
            AiProvider::Anthropic,
            "POST /v1/messages",
            "authorization",
            format!("Bearer {KEY}"),
        ),
        (
            AiProvider::Gemini,
            "POST /v1beta/interactions",
            "x-goog-api-key",
            KEY.to_string(),
        ),
        (
            AiProvider::Openrouter,
            "POST /api/v1/chat/completions",
            "authorization",
            format!("Bearer {KEY}"),
        ),
    ] {
        for task in TASKS {
            let server = Server::start(vec![answer(200, success(provider, "{}"))]).await;
            let prepared = prepare(&sample(task), &settings(provider), true, NOW).unwrap();
            let transport = Transport::local(&server.base);
            let _ = run_through(&transport, &prepared, &key()).await;
            let received = server.received();
            assert_eq!(received.len(), 1);
            assert_eq!(received[0].line, line);
            assert_eq!(received[0].body, prepared.body);
            assert_eq!(received[0].header(key_header), Some(key_value.as_str()));
            assert_eq!(received[0].header("content-type"), Some("application/json"));
            for absent in [
                "user-agent",
                "referer",
                "http-referer",
                "x-openrouter-title",
                "x-title",
                "cookie",
            ] {
                assert_eq!(received[0].header(absent), None, "{absent}");
            }
        }
    }
}

#[tokio::test]
async fn sends_each_providers_own_headers() {
    for (provider, name, value) in [
        (AiProvider::Anthropic, "anthropic-version", "2026-10-21"),
        (
            AiProvider::Openrouter,
            "x-openrouter-app-visibility",
            "hidden",
        ),
    ] {
        let answers = vec![answer(200, success(provider, "ok"))];
        let (_, server) = ask(provider, AiTask::Summarize, answers).await;
        let received = server.received();
        assert_eq!(received[0].header(name), Some(value));
        assert_eq!(received[0].header("x-api-key"), None);
    }
}

#[tokio::test]
async fn reads_the_answer_and_restores_hidden_details() {
    for provider in PROVIDERS {
        let reply = "  Write to [email 1] or ring [phone 1].\u{200b} [add a date] [email 99]\n";
        let answers = vec![answer(200, success(provider, reply))];
        let outcome = ask(provider, AiTask::DraftReply, answers).await.0;
        let usage = outcome.as_ref().unwrap();
        assert_eq!(
            (usage.input_tokens, usage.output_tokens),
            (Some(120), Some(30))
        );
        assert_eq!(
            text(outcome),
            "Write to ana@reyes.example or ring +44 7700 900123. [add a date] [email 99]"
        );
    }
}

#[tokio::test]
async fn sorts_into_a_real_category() {
    for provider in PROVIDERS {
        let reply = r#"{"category": "c2", "reason": "It asks you to pay an invoice."}"#;
        let answers = vec![answer(200, success(provider, reply))];
        let outcome = ask(provider, AiTask::Categorize, answers).await.0.unwrap();
        let AiResult::Category {
            category_id,
            reason,
        } = outcome.result
        else {
            panic!()
        };
        assert_eq!(category_id.as_deref(), Some("cat-money-82"));
        assert_eq!(reason, "it asks you to pay an invoice");
    }
    assert_eq!(
        sorted("clients", "x").await.0.as_deref(),
        Some("cat-clients-81")
    );
}

#[tokio::test]
async fn an_unknown_category_means_none() {
    for choice in ["none", "c0", "c3", "Spam", "", "c1; c2"] {
        let (id, reason) = sorted(choice, "it says so").await;
        assert_eq!(id, None, "{choice}");
        assert_eq!(reason, "none of your categories clearly fits");
    }
}

#[tokio::test]
async fn reasons_read_well_after_because() {
    for (reason, expected) in [
        (
            "Because it is from [email 1].",
            "it is from ana@reyes.example",
        ),
        ("You asked for\nthis quote", "you asked for this quote"),
        ("Ana Reyes sent an invoice", "Ana Reyes sent an invoice"),
        ("", "it matches your description of this category"),
    ] {
        assert_eq!(sorted("c1", reason).await.1, expected);
    }
    assert!(sorted("c1", &"long ".repeat(200)).await.1.chars().count() <= 161);
}

#[tokio::test]
async fn an_unreadable_category_answer_is_an_error() {
    for reply in [
        "Clients",
        "{not json}",
        r#"{"reason": "x"}"#,
        r#"{"category": 2}"#,
        "} {",
    ] {
        let provider = AiProvider::Openai;
        let answers = vec![answer(200, success(provider, reply))];
        let error = ask(provider, AiTask::Categorize, answers)
            .await
            .0
            .unwrap_err();
        assert_eq!(error.code, "ai_bad_response", "{reply}");
    }
}

#[tokio::test]
async fn explains_each_kind_of_provider_error() {
    use AiProvider::{Anthropic, Gemini, Openai, Openrouter};
    let detail = "secret detail";
    let cases = [
        (
            Openai,
            401,
            json!({"error": {"message": detail, "type": "invalid_request_error", "code": "invalid_api_key"}}),
            "ai_bad_key",
        ),
        (
            Openai,
            429,
            json!({"error": {"message": detail, "type": "insufficient_quota", "code": "credit_balance_exhausted"}}),
            "ai_no_credit",
        ),
        (
            Openai,
            429,
            json!({"error": {"message": detail, "code": "project_spend_limit_exceeded"}}),
            "ai_no_credit",
        ),
        (
            Openai,
            404,
            json!({"error": {"message": detail, "code": "model_not_found"}}),
            "ai_model_unavailable",
        ),
        (
            Openai,
            400,
            json!({"error": {"message": detail, "param": null, "code": null}}),
            "ai_rejected",
        ),
        (
            Openai,
            400,
            json!({"error": {"message": detail, "code": "context_length_exceeded"}}),
            "ai_too_long",
        ),
        (
            Openai,
            403,
            json!({"error": {"message": detail}}),
            "ai_not_allowed",
        ),
        (Openai, 500, json!("secret detail"), "ai_provider_fault"),
        (
            Anthropic,
            401,
            json!({"type": "error", "error": {"type": "authentication_error", "message": detail}}),
            "ai_bad_key",
        ),
        (
            Anthropic,
            402,
            json!({"type": "error", "error": {"type": "billing_error", "message": detail}}),
            "ai_no_credit",
        ),
        (
            Anthropic,
            429,
            json!({"type": "error", "error": {"type": "rate_limit_error", "message": detail, "details": {"error_code": "enforced_spend_limit_reached"}}}),
            "ai_no_credit",
        ),
        (
            Anthropic,
            413,
            json!({"type": "error", "error": {"type": "request_too_large", "message": detail}}),
            "ai_too_long",
        ),
        (
            Anthropic,
            504,
            json!({"type": "error", "error": {"type": "timeout_error", "message": detail}}),
            "ai_timeout",
        ),
        (
            Gemini,
            400,
            json!([{"error": {"code": 400, "message": detail, "status": "INVALID_ARGUMENT", "details": [{"reason": "API_KEY_INVALID"}]}}]),
            "ai_bad_key",
        ),
        (
            Gemini,
            400,
            json!({"error": {"code": 400, "message": detail, "status": "INVALID_ARGUMENT", "details": [{"reason": "API_KEY_INVALID"}]}}),
            "ai_bad_key",
        ),
        (
            Gemini,
            401,
            json!({"error": {"code": "authentication", "message": detail}}),
            "ai_bad_key",
        ),
        (
            Gemini,
            402,
            json!({"error": {"code": "payment_required", "message": detail}}),
            "ai_no_credit",
        ),
        (
            Gemini,
            429,
            json!({"error": {"code": "quota_exceeded", "message": detail}}),
            "ai_quota_used",
        ),
        (
            Gemini,
            400,
            json!({"error": {"code": "spii", "message": detail}}),
            "ai_refused",
        ),
        (
            Openrouter,
            401,
            json!({"error": {"code": 401, "message": detail}}),
            "ai_bad_key",
        ),
        (
            Openrouter,
            402,
            json!({"error": {"code": 402, "message": detail}}),
            "ai_no_credit",
        ),
        (
            Openrouter,
            403,
            json!({"error": {"code": 403, "message": detail, "metadata": {"limit_source": "openrouter_key_limit"}}}),
            "ai_no_credit",
        ),
        (
            Openrouter,
            403,
            json!({"error": {"code": 403, "message": detail, "metadata": {"error_type": "content_policy_violation"}}}),
            "ai_refused",
        ),
        (
            Openrouter,
            503,
            json!({"error": {"code": 503, "message": detail}}),
            "ai_no_private_route",
        ),
    ];
    for (provider, status, body, code) in cases {
        let (error, requests) = failure(provider, vec![answer(status, &body)]).await;
        assert_eq!(error.code, code, "{provider:?} {status} {body}");
        assert_eq!(requests, 1, "{provider:?} {status} must not be repeated");
        assert!(error.message.ends_with('.'));
    }
}

#[tokio::test]
async fn finds_openrouter_errors_inside_a_success() {
    for (body, code) in [
        (
            json!({"id": "gen-1", "error": {"code": 502, "message": "secret detail"}}),
            "ai_provider_fault",
        ),
        (
            json!({"error": {"code": 429, "message": "secret detail"}}),
            "ai_rate_limited",
        ),
        (
            json!({"error": {"code": 401, "message": "secret detail"}}),
            "ai_bad_key",
        ),
        (
            json!({"choices": [{"finish_reason": "error", "message": {"content": "Half an"},
                "error": {"code": 502, "message": "secret detail"}}]}),
            "ai_provider_fault",
        ),
    ] {
        let (error, requests) = failure(AiProvider::Openrouter, vec![answer(200, &body)]).await;
        assert_eq!(error.code, code, "{body}");
        assert_eq!(requests, 1);
    }
}

#[tokio::test]
async fn refusals_and_cut_answers_are_not_used() {
    let (refused, cut) = ("ai_refused", "ai_truncated");
    for (provider, change, code) in [
        (
            AiProvider::Openai,
            json!({"output": [{"type": "message", "content": [{"type": "refusal", "refusal": "secret detail"}]}]}),
            refused,
        ),
        (
            AiProvider::Openai,
            json!({"status": "incomplete", "incomplete_details": {"reason": "max_output_tokens"}}),
            cut,
        ),
        (
            AiProvider::Openai,
            json!({"status": "incomplete", "incomplete_details": {"reason": "content_filter"}}),
            refused,
        ),
        (
            AiProvider::Openai,
            json!({"status": "failed", "error": {"code": "server_error", "message": "secret detail"}}),
            "ai_provider_fault",
        ),
        (
            AiProvider::Anthropic,
            json!({"stop_reason": "refusal"}),
            refused,
        ),
        (
            AiProvider::Anthropic,
            json!({"stop_reason": "max_tokens"}),
            cut,
        ),
        (
            AiProvider::Anthropic,
            json!({"stop_reason": "model_context_window_exceeded"}),
            cut,
        ),
        (
            AiProvider::Anthropic,
            json!({"stop_reason": "schema_enforcement_failed"}),
            "ai_bad_response",
        ),
        (AiProvider::Gemini, json!({"status": "incomplete"}), cut),
        (
            AiProvider::Gemini,
            json!({"status": "failed"}),
            "ai_bad_response",
        ),
        (
            AiProvider::Openrouter,
            json!({"choices": [{"finish_reason": "length", "message": {"content": "Half"}}]}),
            cut,
        ),
        (
            AiProvider::Openrouter,
            json!({"choices": [{"finish_reason": "stop", "message": {"content": "", "refusal": "secret detail"}}]}),
            refused,
        ),
        (
            AiProvider::Openrouter,
            json!({"choices": []}),
            "ai_bad_response",
        ),
    ] {
        let mut body = success(provider, "Half an answer");
        for (field, value) in change.as_object().unwrap() {
            body[field] = value.clone();
        }
        let (error, requests) = failure(provider, vec![answer(200, &body)]).await;
        assert_eq!(error.code, code, "{provider:?} {change}");
        assert_eq!(requests, 1);
    }
}

#[tokio::test]
async fn odd_answers_are_errors() {
    for provider in PROVIDERS {
        for body in ["", "<html>secret detail</html>", "[]", "{}", "null"] {
            let (error, _) = failure(provider, vec![answer(200, body)]).await;
            assert_eq!(error.code, "ai_bad_response", "{provider:?} {body}");
        }
        let (error, _) = failure(provider, vec![answer(200, success(provider, "  "))]).await;
        assert_eq!(error.code, "ai_bad_response");
    }
}

#[tokio::test]
async fn repeats_a_request_the_provider_turned_away() {
    for (provider, status) in [
        (AiProvider::Openai, 429),
        (AiProvider::Openai, 503),
        (AiProvider::Anthropic, 529),
        (AiProvider::Gemini, 503),
        (AiProvider::Openrouter, 429),
    ] {
        let busy = answer(status, "{}");
        let answers = vec![busy.clone(), busy, answer(200, success(provider, "Done"))];
        let (result, server) = ask(provider, AiTask::Summarize, answers).await;
        assert_eq!(text(result), "Done");
        let received = server.received();
        assert_eq!(received.len(), 3);
        assert!(received.iter().all(|r| r.body == received[0].body));
    }
}

#[tokio::test]
async fn gives_up_after_two_repeats() {
    let (error, requests) = failure(AiProvider::Anthropic, vec![answer(529, "{}")]).await;
    assert_eq!((error.code.as_str(), requests), ("ai_overloaded", 3));
    assert!(error.retryable);
}

#[tokio::test]
async fn never_repeats_when_work_may_have_been_done_or_the_provider_says_no() {
    for answers in [
        vec![answer(500, "{}")],
        vec![answer(502, "{}")],
        vec![answer(429, "{}").header("x-should-retry", "false")],
        vec![answer(200, success(AiProvider::Openai, "x")).broken()],
    ] {
        let (error, requests) = failure(AiProvider::Openai, answers).await;
        assert_eq!(requests, 1, "{}", error.code);
        assert!(error.retryable);
    }
}

#[tokio::test]
async fn a_long_wait_is_reported_instead_of_served() {
    for (header, expected) in [
        ("30", "Try again in 30 seconds."),
        ("300", "Try again in 5 minutes."),
        ("86400", "Try again in 24 hours."),
    ] {
        let busy = answer(429, "{}").header("retry-after", header);
        let (error, requests) = failure(AiProvider::Openai, vec![busy]).await;
        assert_eq!(error.code, "ai_rate_limited");
        assert_eq!(requests, 1);
        assert!(error.message.ends_with(expected), "{}", error.message);
    }
    let at = std::time::SystemTime::now() + Duration::from_secs(600);
    let busy = answer(429, "{}").header("retry-after", &httpdate::fmt_http_date(at));
    let (error, _) = failure(AiProvider::Openai, vec![busy]).await;
    assert!(error.message.contains("10 minutes"), "{}", error.message);
}

#[tokio::test]
async fn a_short_wait_is_respected() {
    let provider = AiProvider::Openai;
    let busy = answer(429, "{}").header("retry-after", "1");
    let start = Instant::now();
    let answers = vec![busy, answer(200, success(provider, "Done"))];
    let (result, _) = ask(provider, AiTask::Summarize, answers).await;
    assert_eq!(text(result), "Done");
    assert!(start.elapsed() >= Duration::from_secs(1));
}

#[tokio::test]
async fn redirects_are_refused() {
    let elsewhere = Server::start(vec![answer(200, success(AiProvider::Openai, "x"))]).await;
    for status in [301, 302, 307, 308] {
        let redirect = answer(status, "").header("location", &elsewhere.base);
        let (error, _) = failure(AiProvider::Openai, vec![redirect]).await;
        assert_eq!(error.code, "ai_redirected");
    }
    assert!(elsewhere.received().is_empty());
}

#[tokio::test]
async fn a_slow_provider_times_out_without_a_repeat() {
    let slow = answer(200, "{}").after(Duration::from_secs(5));
    let (error, requests) = failure(AiProvider::Openai, vec![slow]).await;
    assert_eq!((error.code.as_str(), requests), ("ai_timeout", 1));
}

#[tokio::test]
async fn a_closed_port_reads_as_offline() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let context = sample(AiTask::Summarize);
    let prepared = prepare(&context, &settings(AiProvider::Openai), true, NOW).unwrap();
    let error = run_through(&Transport::local(&base).patient(), &prepared, &key())
        .await
        .unwrap_err();
    assert_eq!(error.code, "ai_offline");
    assert!(error.retryable && error.message.contains("nothing was sent"));
}

#[tokio::test]
async fn unusable_keys_are_caught_before_sending() {
    let server = Server::start(vec![answer(200, "{}")]).await;
    let transport = Transport::local(&server.base);
    for (key, expected) in [("  ", "no usable"), ("line\nbreak", "did not accept")] {
        for provider in PROVIDERS {
            let check = validate_through(&transport, provider, &Secret(key.into())).await;
            assert!(
                !check.ok && check.message.contains(expected),
                "{}",
                check.message
            );
        }
    }
    assert!(server.received().is_empty());
}

#[tokio::test]
async fn checks_a_key_without_generating() {
    for (provider, line) in [
        (AiProvider::Openai, "GET /v1/models"),
        (AiProvider::Anthropic, "GET /v1/models?limit=1"),
        (AiProvider::Gemini, "GET /v1beta/models?pageSize=1"),
        (AiProvider::Openrouter, "GET /api/v1/key"),
    ] {
        let server = Server::start(vec![answer(200, json!({"data": []}))]).await;
        let transport = Transport::local(&server.base);
        let check = validate_through(&transport, provider, &Secret(format!(" {KEY}\n"))).await;
        assert!(check.ok, "{}", check.message);
        let received = server.received();
        assert_eq!(received[0].line, line);
        assert!(received[0].body.is_empty());
        assert!(!received[0].line.contains(KEY));
    }
}

#[tokio::test]
async fn a_rejected_key_says_what_to_do() {
    let body = json!({"error": {"code": 400, "message": "secret detail", "details": [{"reason": "API_KEY_INVALID"}]}});
    let server = Server::start(vec![answer(400, body)]).await;
    let check = validate_through(&Transport::local(&server.base), AiProvider::Gemini, &key()).await;
    assert!(!check.ok);
    assert!(check.message.contains("copy the key again"));
    assert!(!check.message.contains("secret detail") && !check.message.contains(KEY));
}

#[tokio::test]
async fn warns_when_an_openrouter_account_allows_training() {
    for (disabled, warns) in [(false, true), (true, false)] {
        let body = json!({"data": {"data_policy": {"paid_model_training_disabled": disabled}}});
        let server = Server::start(vec![answer(200, body)]).await;
        let transport = Transport::local(&server.base);
        let check = validate_through(&transport, AiProvider::Openrouter, &key()).await;
        assert!(check.ok);
        assert_eq!(check.message.contains("may train"), warns);
    }
}

#[tokio::test]
async fn lists_only_models_that_can_do_the_work() {
    let able = json!({"effort": {"supported": true}, "structured_outputs": {"supported": true}});
    let unable = json!({"effort": {"supported": false}, "structured_outputs": {"supported": true}});
    for (provider, line, body, expected) in [
        (
            AiProvider::Openai,
            "GET /v1/models",
            json!({"data": [{"id": "gpt-6.1-terra"}, {"id": "gpt-6-luna"}, {"id": "gpt-realtime-2"}, {"id": "text-embedding-3"}, {"id": "gpt-image-2"}]}),
            vec!["gpt-6-luna", "gpt-6.1-terra"],
        ),
        (
            AiProvider::Anthropic,
            "GET /v1/models?limit=1000",
            json!({"data": [{"id": "claude-sonnet-5-6", "capabilities": able}, {"id": "claude-old", "capabilities": unable}]}),
            vec!["claude-sonnet-5-6"],
        ),
        (
            AiProvider::Gemini,
            "GET /v1beta/models?pageSize=1000",
            json!({"models": [
                {"name": "models/gemini-helium", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/gemini-embedding-2", "supportedGenerationMethods": ["embedContent"]},
                {"name": "models/gemini-live-1", "supportedGenerationMethods": ["generateContent"]}]}),
            vec!["gemini-helium"],
        ),
        (
            AiProvider::Openrouter,
            "GET /api/v1/models/user",
            json!({"data": [
                {"id": "anthropic/claude-haiku-5.5", "supported_parameters": ["reasoning", "structured_outputs"]},
                {"id": "small/plain", "supported_parameters": ["max_tokens"]}]}),
            vec!["anthropic/claude-haiku-5.5"],
        ),
    ] {
        let server = Server::start(vec![answer(200, body)]).await;
        let list = models_through(&Transport::local(&server.base), provider, &key())
            .await
            .unwrap();
        assert_eq!(list, expected);
        assert_eq!(server.received()[0].line, line);
    }
}

#[tokio::test]
async fn a_model_list_without_models_is_an_error() {
    let server = Server::start(vec![answer(200, json!({"data": "secret detail"}))]).await;
    let error = models_through(&Transport::local(&server.base), AiProvider::Openai, &key())
        .await
        .unwrap_err();
    assert_eq!(error.code, "ai_bad_response");
}

#[test]
fn the_network_functions_can_run_on_any_thread() {
    fn send<T: Send>(_: T) {}
    let prepared = prepare(
        &sample(AiTask::Summarize),
        &settings(AiProvider::Openai),
        true,
        NOW,
    )
    .unwrap();
    let key = key();
    send(crate::run(&prepared, &key));
    send(crate::validate_key(AiProvider::Openai, &key));
    send(crate::models(AiProvider::Openai, &key));
}
