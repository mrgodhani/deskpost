//! Nothing may reach an AI provider without a key and the user's agreement.
//! No test here gets as far as a request: each one is refused before that.

use sortwren_core::model::*;

use super::{App, app, receive};
use crate::state::lock;
use crate::vault::ai_key;

fn ask(thread_id: ThreadId, provider: Option<AiProvider>) -> AiAsk {
    AiAsk {
        task: AiTask::Summarize,
        thread_id,
        instruction: None,
        provider,
    }
}

async fn with_key(provider: AiProvider) -> (App, ThreadId) {
    let app = app();
    let key = Secret("sk-0123456789abcdef".into());
    app.core.vault.set(ai_key(provider), key).await.unwrap();
    let thread = receive(&app.core, 1, "Lunch", None);
    (app, thread)
}

fn requests(app: &App) -> usize {
    app.core.store.ai_log(None, 100).unwrap().len()
}

#[tokio::test]
async fn needs_a_key_of_your_own() {
    let app = app();
    let thread = receive(&app.core, 1, "Lunch", None);
    let error = app.core.prepare_ai(ask(thread, None)).await.unwrap_err();
    assert_eq!(error.code, "ai_not_ready");
    let states = app.core.ai_states().await.unwrap();
    assert_eq!(states.len(), 4);
    assert!(states.iter().all(|state| !state.ready && !state.has_key));
}

#[tokio::test]
async fn the_state_of_a_provider_shows_no_part_of_its_key() {
    let (app, _) = with_key(AiProvider::Openai).await;
    let states = app.core.ai_states().await.unwrap();
    assert!(states.iter().any(|state| state.has_key && state.ready));
    // What the interface receives. Not even the end of the key belongs in it.
    let sent = serde_json::to_string(&states).unwrap();
    let key = "sk-0123456789abcdef";
    for part in key.as_bytes().windows(4) {
        let part = std::str::from_utf8(part).unwrap();
        assert!(!sent.contains(part), "{part} is part of the key");
    }
}

#[tokio::test]
async fn preparing_shows_the_request_and_sends_nothing() {
    let (app, thread) = with_key(AiProvider::Anthropic).await;
    let preview = app.core.prepare_ai(ask(thread, None)).await.unwrap();
    assert!(preview.payload.contains("Tuesday"));
    assert!(!preview.payload.contains("them@them.example"), "redacted");
    assert_eq!(requests(&app), 0);
}

#[tokio::test]
async fn an_unknown_or_expired_request_is_refused() {
    let (app, thread) = with_key(AiProvider::Openai).await;
    assert_eq!(
        app.core.run_ai("made-up").await.unwrap_err().code,
        "ai_expired"
    );
    let preview = app.core.prepare_ai(ask(thread, None)).await.unwrap();
    lock(&app.core.previews)
        .get_mut(&preview.token)
        .unwrap()
        .prepared
        .preview
        .expires_at = 1;
    for _ in 0..2 {
        assert_eq!(
            app.core.run_ai(&preview.token).await.unwrap_err().code,
            "ai_expired"
        );
    }
    assert_eq!(requests(&app), 0);
}

#[tokio::test]
async fn removing_the_key_stops_a_request_already_shown() {
    let (app, thread) = with_key(AiProvider::Openai).await;
    let preview = app.core.prepare_ai(ask(thread, None)).await.unwrap();
    app.core
        .vault
        .delete(ai_key(AiProvider::Openai))
        .await
        .unwrap();
    assert_eq!(
        app.core.run_ai(&preview.token).await.unwrap_err().code,
        "ai_not_ready"
    );
    assert_eq!(
        app.core.run_ai(&preview.token).await.unwrap_err().code,
        "ai_expired",
        "each request works once"
    );
    assert_eq!(requests(&app), 0);
}

#[tokio::test]
async fn gemini_waits_until_billing_is_confirmed() {
    let (app, thread) = with_key(AiProvider::Gemini).await;
    let gemini = Some(AiProvider::Gemini);
    let state = app.core.ai_state(AiProvider::Gemini).await.unwrap();
    assert!(state.has_key && !state.ready && state.blocked_reason.is_some());
    for provider in [None, gemini] {
        let error = app.core.prepare_ai(ask(thread, provider)).await;
        assert_eq!(error.unwrap_err().code, "ai_not_ready");
    }
    app.core
        .store
        .save_ai_settings(&AiProviderSettings {
            billing_confirmed: true,
            ..state.settings
        })
        .unwrap();
    assert!(app.core.prepare_ai(ask(thread, gemini)).await.is_ok());
}

#[tokio::test]
async fn only_a_few_previews_are_kept_in_memory() {
    let (app, thread) = with_key(AiProvider::Openai).await;
    for _ in 0..12 {
        app.core.prepare_ai(ask(thread, None)).await.unwrap();
    }
    assert!(lock(&app.core.previews).len() <= 8);
}

#[tokio::test]
async fn automatic_sorting_is_off_until_the_account_opts_in() {
    let (app, thread) = with_key(AiProvider::Openai).await;
    app.core.auto_sort("a", &[thread]).await.unwrap();
    assert_eq!(requests(&app), 0);
}

fn agree(app: &App, provider: AiProvider) {
    let patch = AccountPatch {
        ai_auto_sort: Some(true),
        ai_auto_sort_provider: Some(provider),
        ..AccountPatch::default()
    };
    app.core.store.patch_account("a", &patch).unwrap();
}

#[tokio::test]
async fn automatic_sorting_never_falls_back_to_another_provider() {
    let (app, thread) = with_key(AiProvider::Openai).await;
    agree(&app, AiProvider::Anthropic);
    app.core
        .store
        .save_settings(&Settings {
            default_ai_provider: Some(AiProvider::Openai),
            ..Settings::default()
        })
        .unwrap();
    let error = app.core.auto_sort("a", &[thread]).await.unwrap_err();
    assert_eq!(error.code, "ai_not_ready");
    assert_eq!(requests(&app), 0);
}

#[tokio::test]
async fn removing_a_key_ends_the_automatic_sorting_that_used_it() {
    let (app, thread) = with_key(AiProvider::Openai).await;
    agree(&app, AiProvider::Openai);
    app.core.clear_ai_key(AiProvider::Openai).await.unwrap();
    let key = Secret("sk-another-0123456789".into());
    app.core
        .vault
        .set(ai_key(AiProvider::Openai), key)
        .await
        .unwrap();
    app.core.auto_sort("a", &[thread]).await.unwrap();
    assert!(!app.core.store.account("a").unwrap().ai_auto_sort);
    assert_eq!(requests(&app), 0);
}

#[tokio::test]
async fn withdrawing_the_billing_confirmation_ends_automatic_sorting() {
    let app = app();
    let mut settings = app
        .core
        .ai_state(AiProvider::Gemini)
        .await
        .unwrap()
        .settings;
    settings.billing_confirmed = true;
    app.core.save_ai_settings(&settings).unwrap();
    agree(&app, AiProvider::Gemini);
    app.core.save_ai_settings(&settings).unwrap();
    assert!(app.core.store.account("a").unwrap().ai_auto_sort);
    settings.billing_confirmed = false;
    app.core.save_ai_settings(&settings).unwrap();
    assert!(!app.core.store.account("a").unwrap().ai_auto_sort);
}

async fn confirm_billing(app: &App, confirmed: bool) {
    let state = app.core.ai_state(AiProvider::Gemini).await.unwrap();
    app.core
        .save_ai_settings(&AiProviderSettings {
            billing_confirmed: confirmed,
            ..state.settings
        })
        .unwrap();
}

/// Makes `change` while the credential store hands out the key for a request
/// to Gemini, and returns why the request was refused. It must not be sent.
async fn refused_after(
    automatic: bool,
    change: impl FnOnce(&crate::state::Core) + Send + 'static,
) -> String {
    let (app, thread) = with_key(AiProvider::Gemini).await;
    confirm_billing(&app, true).await;
    agree(&app, AiProvider::Gemini);
    let preview = app.core.prepare_ai(ask(thread, None)).await.unwrap();
    let request = lock(&app.core.previews).remove(&preview.token).unwrap();
    let core = app.core.clone();
    // The first read asks whether there is a key, the second fetches it.
    *lock(&app.secrets.during_read) = Some((1, Box::new(move || change(&core))));
    let result = app
        .core
        .send_ai_with(request, automatic, async |_, _| panic!("sent"))
        .await;
    assert!(
        lock(&app.secrets.during_read).is_none(),
        "the change was made"
    );
    assert_eq!(requests(&app), 0);
    result.unwrap_err().code
}

#[tokio::test]
async fn agreement_withdrawn_at_the_last_moment_counts() {
    let switched_off = refused_after(true, |core| {
        let patch = AccountPatch {
            ai_auto_sort: Some(false),
            ..AccountPatch::default()
        };
        core.store.patch_account("a", &patch).unwrap();
    });
    assert_eq!(switched_off.await, "ai_withdrawn");
    let no_billing = refused_after(false, |core| {
        let mut settings = core.store.ai_settings(AiProvider::Gemini).unwrap().unwrap();
        settings.billing_confirmed = false;
        core.save_ai_settings(&settings).unwrap();
    });
    assert_eq!(no_billing.await, "ai_withdrawn");
}

#[tokio::test]
async fn settings_changed_during_a_round_count_for_the_rest() {
    let (app, first) = with_key(AiProvider::Openai).await;
    let threads = [
        first,
        receive(&app.core, 2, "Lunch again", None),
        receive(&app.core, 3, "And again", None),
    ];
    agree(&app, AiProvider::Openai);
    let redact = |on| {
        let settings = Settings {
            redact_before_ai: on,
            ..Settings::default()
        };
        app.core.store.save_settings(&settings).unwrap();
    };
    redact(false);
    let sent = std::sync::Mutex::new(Vec::new());
    let answer = app.core.auto_sort_with("a", &threads, async |prepared, _| {
        let mut sent = lock(&sent);
        sent.push(prepared.preview.payload.contains("them@them.example"));
        match sent.len() {
            1 => redact(true),
            _ => {
                let off = AccountPatch {
                    ai_auto_sort: Some(false),
                    ..AccountPatch::default()
                };
                app.core.store.patch_account("a", &off).unwrap();
            }
        }
        Ok(sortwren_ai::AiOutcome {
            result: AiResult::Category {
                category_id: None,
                reason: String::new(),
            },
            input_tokens: None,
            output_tokens: None,
        })
    });
    answer.await.unwrap();
    // The second one was redacted, and the third never sent.
    assert_eq!(*lock(&sent), [true, false]);
}

#[tokio::test]
async fn billing_is_confirmed_for_one_key_only() {
    let key = |text: &str| Secret(text.into());
    let (app, _) = with_key(AiProvider::Gemini).await;
    let gemini = AiProvider::Gemini;
    let ready = async || app.core.ai_state(gemini).await.unwrap().ready;
    confirm_billing(&app, true).await;
    agree(&app, gemini);
    app.core
        .keep_ai_key(gemini, key("sk-0123456789abcdef"))
        .await
        .unwrap();
    assert!(ready().await, "the same key again");
    assert!(app.core.store.account("a").unwrap().ai_auto_sort);

    app.core
        .keep_ai_key(gemini, key("another-key-123456"))
        .await
        .unwrap();
    assert!(!ready().await, "replaced");
    assert!(!app.core.store.account("a").unwrap().ai_auto_sort);

    confirm_billing(&app, true).await;
    app.core.clear_ai_key(gemini).await.unwrap();
    app.core
        .keep_ai_key(gemini, key("a-third-key-123456"))
        .await
        .unwrap();
    assert!(!ready().await, "removed and added");

    // Ticked before there was any key: that is about the key to come.
    app.core.clear_ai_key(gemini).await.unwrap();
    confirm_billing(&app, true).await;
    app.core
        .keep_ai_key(gemini, key("a-third-key-123456"))
        .await
        .unwrap();
    assert!(ready().await);
}

#[tokio::test]
async fn a_request_is_in_the_log_before_it_leaves() {
    let (app, thread) = with_key(AiProvider::Openai).await;
    let preview = app.core.prepare_ai(ask(thread, None)).await.unwrap();
    let request = lock(&app.core.previews).remove(&preview.token).unwrap();
    let core = app.core.clone();
    let refused = app
        .core
        .send_ai_with(request, false, async |_, _| {
            let sent = core.store.ai_log(None, 10).unwrap();
            assert_eq!(sent.len(), 1);
            assert!(!sent[0].ok && sent[0].error.is_some());
            assert_eq!(sent[0].payload, preview.payload);
            Err(AppError::new("ai_refused", "Refused."))
        })
        .await;
    assert_eq!(refused.unwrap_err().code, "ai_refused");
    let log = app.core.store.ai_log(None, 10).unwrap();
    assert_eq!(log[0].error.as_deref(), Some("Refused."));
}

#[tokio::test]
async fn removing_an_account_drops_its_waiting_requests_and_log() {
    let (app, thread) = with_key(AiProvider::Openai).await;
    let sent = app.core.prepare_ai(ask(thread, None)).await.unwrap();
    let request = lock(&app.core.previews).remove(&sent.token).unwrap();
    let _ = app
        .core
        .send_ai_with(request, false, async |_, _| {
            Err(AppError::new("ai_refused", "Refused."))
        })
        .await;
    app.core.prepare_ai(ask(thread, None)).await.unwrap();
    assert_eq!(requests(&app), 1);
    app.core.remove_account("a").await.unwrap();
    assert!(lock(&app.core.previews).is_empty());
    assert_eq!(requests(&app), 0);
}
