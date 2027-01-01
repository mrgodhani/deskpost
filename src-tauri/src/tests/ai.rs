//! Nothing may reach an AI provider without a key and the user's agreement.
//! No test here gets as far as a request: each one is refused before that.

use deskpost_core::model::*;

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

const PROVIDERS: [AiProvider; 4] = [
    AiProvider::Openai,
    AiProvider::Anthropic,
    AiProvider::Gemini,
    AiProvider::Openrouter,
];

/// A provider that is ready: it has a key, and its conditions are confirmed.
async fn with_key(provider: AiProvider) -> (App, ThreadId) {
    let (app, thread) = with_unconfirmed_key(provider).await;
    confirm(&app, provider, true).await;
    (app, thread)
}

async fn confirm(app: &App, provider: AiProvider, confirmed: bool) {
    let state = app.core.ai_state(provider).await.unwrap();
    app.core
        .save_ai_settings(&AiProviderSettings {
            conditions_confirmed: confirmed,
            ..state.settings
        })
        .unwrap();
}

async fn with_unconfirmed_key(provider: AiProvider) -> (App, ThreadId) {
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
async fn every_provider_waits_until_its_conditions_are_confirmed() {
    for provider in PROVIDERS {
        let (app, thread) = with_unconfirmed_key(provider).await;
        let state = app.core.ai_state(provider).await.unwrap();
        assert!(state.has_key && !state.ready && !state.conditions.is_empty());
        let reason = state.blocked_reason.unwrap();
        assert!(reason.contains(&state.name), "{reason}");
        for asked in [None, Some(provider)] {
            let error = app.core.prepare_ai(ask(thread, asked)).await.unwrap_err();
            assert_eq!(error.code, "ai_not_ready");
            assert_eq!(error.message, reason, "says what is missing");
        }
        // An opt-in alone is not enough either.
        agree(&app, provider);
        let error = app.core.auto_sort("a", &[thread]).await.unwrap_err();
        assert_eq!(error.code, "ai_not_ready");
        assert_eq!(requests(&app), 0);

        confirm(&app, provider, true).await;
        assert!(app.core.ai_state(provider).await.unwrap().ready);
        assert!(
            app.core
                .prepare_ai(ask(thread, Some(provider)))
                .await
                .is_ok()
        );
    }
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
async fn taking_the_confirmation_back_ends_what_relied_on_it() {
    for provider in PROVIDERS {
        let (app, _) = with_key(provider).await;
        let default = Settings {
            default_ai_provider: Some(provider),
            ..Settings::default()
        };
        app.core.store.save_settings(&default).unwrap();
        agree(&app, provider);
        confirm(&app, provider, true).await;
        assert!(app.core.store.account("a").unwrap().ai_auto_sort);
        confirm(&app, provider, false).await;
        assert!(!app.core.store.account("a").unwrap().ai_auto_sort);
        assert_eq!(app.core.store.settings().unwrap().default_ai_provider, None);
    }
}

/// Makes `change` while the credential store hands out the key for a request,
/// and returns why the request was refused. It must not be sent.
async fn refused_after(
    provider: AiProvider,
    automatic: bool,
    change: impl FnOnce(&crate::state::Core) + Send + 'static,
) -> String {
    let (app, thread) = with_key(provider).await;
    agree(&app, provider);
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
    for provider in PROVIDERS {
        let switched_off = refused_after(provider, true, |core| {
            let patch = AccountPatch {
                ai_auto_sort: Some(false),
                ..AccountPatch::default()
            };
            core.store.patch_account("a", &patch).unwrap();
        });
        assert_eq!(switched_off.await, "ai_withdrawn");
        let unconfirmed = refused_after(provider, false, move |core| {
            let mut settings = core.store.ai_settings(provider).unwrap().unwrap();
            settings.conditions_confirmed = false;
            core.save_ai_settings(&settings).unwrap();
        });
        assert_eq!(unconfirmed.await, "ai_withdrawn");
    }
}

#[tokio::test]
async fn mail_that_lets_someone_in_is_never_sorted_automatically() {
    let (app, first) = with_key(AiProvider::Openai).await;
    let html = |text: &str| Some(format!("<p>{text}</p>"));
    // The code in the second one is written in a way that is not recognised.
    let threads = [
        first,
        receive(&app.core, 2, "Your verification code is 481920", None),
        receive(&app.core, 3, "Sign-in code: four eight one nine", None),
        receive(&app.core, 4, "Reset your password", None),
        receive(&app.core, 5, "The Wi-Fi password is Winter-2026!", None),
        receive(&app.core, 6, "Lunch again", html("Same place?").as_deref()),
    ];
    agree(&app, AiProvider::Openai);
    let sent = std::sync::Mutex::new(Vec::new());
    let answer = app.core.auto_sort_with("a", &threads, async |prepared, _| {
        lock(&sent).push(prepared.preview.payload.clone());
        Ok(deskpost_ai::AiOutcome {
            result: AiResult::Category {
                category_id: None,
                reason: String::new(),
            },
            input_tokens: None,
            output_tokens: None,
        })
    });
    answer.await.unwrap();
    let sent = lock(&sent).clone();
    assert_eq!(sent.len(), 2, "{sent:#?}");
    assert!(sent[1].contains("Lunch again"));
    // Nothing was sent about the others, so the log does not name them.
    assert_eq!(requests(&app), 2);

    // The user can still ask by hand, and sees it without the code.
    let preview = app.core.prepare_ai(ask(threads[1], None)).await.unwrap();
    assert!(preview.payload.contains("[sign-in code 1]"));
    assert!(!preview.payload.contains("481920"));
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
        Ok(deskpost_ai::AiOutcome {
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
async fn the_conditions_are_confirmed_for_one_key_only() {
    for provider in PROVIDERS {
        let (app, _) = with_key(provider).await;
        let ready = async || app.core.ai_state(provider).await.unwrap().ready;
        let keep = async |text: &str| {
            let key = Secret(text.into());
            app.core
                .keep_ai_key(provider, key, app.core.erasures())
                .await
                .unwrap();
        };
        agree(&app, provider);
        keep("sk-0123456789abcdef").await;
        assert!(ready().await, "the same key again");
        assert!(app.core.store.account("a").unwrap().ai_auto_sort);

        keep("another-key-123456").await;
        assert!(!ready().await, "replaced");
        assert!(!app.core.store.account("a").unwrap().ai_auto_sort);

        confirm(&app, provider, true).await;
        app.core.clear_ai_key(provider).await.unwrap();
        keep("a-third-key-123456").await;
        assert!(!ready().await, "removed and added");

        // Gone without the app knowing. The new key may be from an account
        // that nobody was asked about.
        confirm(&app, provider, true).await;
        app.core.vault.delete(ai_key(provider)).await.unwrap();
        keep("a-fourth-key-123456").await;
        assert!(!ready().await, "the old key had vanished");
    }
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

fn ask_for_message(account_id: &str) -> AiMessageAsk {
    AiMessageAsk {
        account_id: account_id.into(),
        to: vec![Address {
            name: Some("Ana Reyes".into()),
            email: "ana@reyes.example".into(),
        }],
        subject: "Ring 020 7946 0958".into(),
        instruction: "Invite her to lunch".into(),
        signed: false,
        provider: None,
    }
}

#[tokio::test]
async fn a_new_message_goes_through_the_same_gate() {
    let locked = app();
    let error = locked.core.prepare_ai_message(ask_for_message("a")).await;
    assert_eq!(error.unwrap_err().code, "ai_not_ready");
    let (unconfirmed, _) = with_unconfirmed_key(AiProvider::Openai).await;
    let error = unconfirmed
        .core
        .prepare_ai_message(ask_for_message("a"))
        .await;
    assert_eq!(error.unwrap_err().code, "ai_not_ready");

    let (app, _) = with_key(AiProvider::Openai).await;
    let preview = app
        .core
        .prepare_ai_message(ask_for_message("a"))
        .await
        .unwrap();
    assert_eq!(preview.task, AiTask::DraftMessage);
    assert!(preview.payload.contains("> Invite her to lunch"));
    assert!(preview.payload.contains("Ana Reyes"));
    assert!(!preview.payload.contains("ana@reyes.example"));
    // No stored mail is in it.
    assert!(!preview.payload.contains("Tuesday"));
    assert_eq!(requests(&app), 0, "nothing was sent");

    let request = lock(&app.core.previews).remove(&preview.token).unwrap();
    let _ = app
        .core
        .send_ai_with(request, false, async |_, _| {
            Err(AppError::new("ai_refused", "Refused."))
        })
        .await;
    let log = app.core.store.ai_log(None, 10).unwrap();
    assert_eq!(log[0].task, AiTask::DraftMessage);
    assert_eq!(log[0].thread_subject, "Ring 020 7946 0958");
    assert_eq!(log[0].payload, preview.payload);

    // What waits and what was logged go with the account it was written from.
    app.core
        .prepare_ai_message(ask_for_message("a"))
        .await
        .unwrap();
    app.core.remove_account("a").await.unwrap();
    assert!(lock(&app.core.previews).is_empty());
    assert_eq!(requests(&app), 0);
    let gone = app.core.prepare_ai_message(ask_for_message("a")).await;
    assert!(gone.is_err());
}

#[tokio::test]
async fn a_new_message_is_told_of_the_signature_in_it_and_not_of_the_account() {
    let (app, _) = with_key(AiProvider::Openai).await;
    let patch = AccountPatch {
        signature: Some("Sam\nOkafor Design".into()),
        ..AccountPatch::default()
    };
    app.core.store.patch_account("a", &patch).unwrap();
    for signed in [false, true] {
        let ask = AiMessageAsk {
            signed,
            ..ask_for_message("a")
        };
        let preview = app.core.prepare_ai_message(ask).await.unwrap();
        let says = "\nThe user's signature stands under the message already.\n";
        assert_eq!(preview.payload.contains(says), signed);
        assert!(!preview.payload.contains("Okafor Design"));
    }
}
