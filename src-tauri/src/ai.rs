//! The consent gate in front of the AI providers. A request is prepared, shown,
//! and sent once. Automatic sorting is the one exception, and needs its own
//! opt-in for each account.

use sortwren_ai::{
    AiOutcome, AskContext, MessageContext, Prepared, describe, lets_someone_in, prepare,
    prepare_message, run, validate_key,
};
use sortwren_core::model::{
    AiAsk, AiLogEntry, AiMessageAsk, AiPreview, AiProvider, AiProviderSettings, AiProviderState,
    AiResult, AiTask, AppError, CheckResult, Secret, ThreadDetail, ThreadId,
};

use crate::auth::AI_PROVIDERS;
use crate::state::{Core, Event, Request, lock, now};
use crate::vault::ai_key;

/// Previews hold mail in memory, so only a few are kept.
const MAX_PREVIEWS: usize = 8;
/// One round of new mail never sends more than this many conversations.
const MAX_AUTOMATIC: usize = 25;

impl Core {
    pub fn ai_settings(&self, provider: AiProvider) -> Result<AiProviderSettings, AppError> {
        Ok(match self.store.ai_settings(provider)? {
            Some(settings) => settings,
            None => {
                let info = describe(provider);
                AiProviderSettings {
                    provider,
                    fast_model: info.default_fast_model,
                    writing_model: info.default_writing_model,
                    conditions_confirmed: false,
                }
            }
        })
    }

    pub async fn ai_state(&self, provider: AiProvider) -> Result<AiProviderState, AppError> {
        let settings = self.ai_settings(provider)?;
        let key = self.vault.get(ai_key(provider)).await?;
        let info = describe(provider);
        let blocked = key.is_some() && !settings.conditions_confirmed;
        Ok(AiProviderState {
            blocked_reason: blocked
                .then(|| format!("Confirm {}'s conditions for this key.", info.name)),
            name: info.name,
            has_key: key.is_some(),
            ready: key.is_some() && !blocked,
            conditions: info.conditions,
            conditions_url: info.conditions_url,
            retention: info.retention,
            enforced: info.enforced,
            limits: info.limits,
            policy_url: info.policy_url,
            keys_url: info.keys_url,
            settings,
        })
    }

    pub async fn ai_states(&self) -> Result<Vec<AiProviderState>, AppError> {
        let mut states = Vec::with_capacity(AI_PROVIDERS.len());
        for provider in AI_PROVIDERS {
            states.push(self.ai_state(provider).await?);
        }
        Ok(states)
    }

    /// Saves a key only after the provider has accepted it.
    pub async fn set_ai_key(
        &self,
        provider: AiProvider,
        key: Secret,
    ) -> Result<CheckResult, AppError> {
        let key = Secret(key.0.trim().to_owned());
        let asked = self.erasures();
        let checked = validate_key(provider, &key).await;
        if checked.ok {
            self.keep_ai_key(provider, key, asked).await?;
        }
        Ok(checked)
    }

    /// `asked` is what `erasures` said when the user entered the key. The
    /// provider's answer can take long enough to erase everything meanwhile.
    pub(crate) async fn keep_ai_key(
        &self,
        provider: AiProvider,
        key: Secret,
        asked: u32,
    ) -> Result<(), AppError> {
        if self.erasures() != asked {
            return Err(AppError::new(
                "erased_meanwhile",
                "The key was not saved, because everything was erased while it was checked. Enter it again if you want to use it.",
            ));
        }
        // Also when no old key is found: it may have vanished from the
        // credential store, and nobody was asked about this one.
        let old = self.vault.get(ai_key(provider)).await?;
        if old.is_none_or(|old| old.0 != key.0) {
            self.withdraw_confirmation(provider)?;
        }
        self.vault.set(ai_key(provider), key).await?;
        // An erasure that is not complete would otherwise delete this one.
        self.store.secret_done(&ai_key(provider))
    }

    /// The user confirmed the conditions for one key. Another may be from an
    /// account where the provider trains on what is sent.
    fn withdraw_confirmation(&self, provider: AiProvider) -> Result<(), AppError> {
        let settings = self.ai_settings(provider)?;
        if settings.conditions_confirmed {
            self.save_ai_settings(&AiProviderSettings {
                conditions_confirmed: false,
                ..settings
            })?;
        }
        Ok(())
    }

    /// Whatever relied on the key ends with it, so that a new key added later
    /// does not bring automatic sorting back by itself. That comes first: if
    /// the key cannot be deleted, it is at least no longer used unasked.
    pub async fn clear_ai_key(&self, provider: AiProvider) -> Result<(), AppError> {
        self.store.forget_ai_provider(provider)?;
        self.withdraw_confirmation(provider)?;
        self.vault.delete(ai_key(provider)).await
    }

    pub fn save_ai_settings(&self, settings: &AiProviderSettings) -> Result<(), AppError> {
        self.store.save_ai_settings(settings)?;
        if !settings.conditions_confirmed {
            self.store.forget_ai_provider(settings.provider)?;
        }
        Ok(())
    }

    /// The chosen provider, else the user's default, else the first ready one.
    async fn choose(&self, asked: Option<AiProvider>) -> Result<AiProvider, AppError> {
        if let Some(provider) = asked.or(self.store.settings()?.default_ai_provider) {
            let state = self.ai_state(provider).await?;
            if state.ready {
                return Ok(provider);
            }
            if asked.is_some() {
                return Err(not_ready(state.blocked_reason));
            }
        }
        let states = self.ai_states().await?;
        match states.iter().find(|state| state.ready) {
            Some(state) => Ok(state.settings.provider),
            None => Err(not_ready(
                states.into_iter().find_map(|state| state.blocked_reason),
            )),
        }
    }

    fn context(
        &self,
        task: AiTask,
        thread: ThreadDetail,
        instruction: Option<String>,
    ) -> Result<AskContext, AppError> {
        let account = self.store.account(&thread.summary.account_id)?;
        Ok(AskContext {
            task,
            instruction,
            thread,
            categories: self.store.categories()?,
            user_name: account.display_name,
        })
    }

    /// Builds a request for the user to read. Nothing leaves the computer.
    pub async fn prepare_ai(&self, ask: AiAsk) -> Result<AiPreview, AppError> {
        let provider = self.choose(ask.provider).await?;
        let thread = self.store.thread(ask.thread_id)?;
        let subject = thread.summary.subject.clone();
        let account_id = thread.summary.account_id.clone();
        let context = self.context(ask.task, thread, ask.instruction)?;
        let redact = self.store.settings()?.redact_before_ai;
        let prepared = prepare(&context, &self.ai_settings(provider)?, redact, now())?;
        Ok(self.show(Request {
            prepared,
            account_id,
            subject,
        }))
    }

    /// The same for the text of a new message, which has no conversation.
    pub async fn prepare_ai_message(&self, ask: AiMessageAsk) -> Result<AiPreview, AppError> {
        let provider = self.choose(ask.provider).await?;
        let account = self.store.account(&ask.account_id)?;
        let context = MessageContext {
            instruction: ask.instruction,
            to: ask.to,
            subject: ask.subject,
            user_name: account.display_name,
            signed: !account.signature.trim().is_empty(),
        };
        let redact = self.store.settings()?.redact_before_ai;
        let prepared = prepare_message(&context, &self.ai_settings(provider)?, redact, now())?;
        Ok(self.show(Request {
            prepared,
            account_id: account.id,
            subject: context.subject,
        }))
    }

    /// Keeps a request until the user has read and sent it, or it expires.
    fn show(&self, request: Request) -> AiPreview {
        let preview = request.prepared.preview.clone();
        let time = now();
        let mut previews = lock(&self.previews);
        previews.retain(|_, waiting| waiting.prepared.preview.expires_at > time);
        while previews.len() >= MAX_PREVIEWS {
            let oldest = previews
                .iter()
                .min_by_key(|(_, waiting)| waiting.prepared.preview.expires_at)
                .map(|(token, _)| token.clone());
            match oldest {
                Some(token) => previews.remove(&token),
                None => break,
            };
        }
        previews.insert(preview.token.clone(), request);
        preview
    }

    /// Sends a request the user has seen. Each token works once.
    pub async fn run_ai(&self, token: &str) -> Result<AiResult, AppError> {
        let expired = || {
            AppError::new(
                "ai_expired",
                "This request has expired or was already sent. Prepare it again.",
            )
        };
        let request = lock(&self.previews).remove(token).ok_or_else(expired)?;
        if request.prepared.preview.expires_at <= now() {
            return Err(expired());
        }
        self.send_ai_with(request, false, async |prepared, key| {
            run(prepared, key).await
        })
        .await
    }

    /// The only place that sends mail to an AI provider. Every request is in
    /// the log before it leaves, so one cut off halfway is listed as well.
    pub(crate) async fn send_ai_with(
        &self,
        request: Request,
        automatic: bool,
        send: impl AsyncFnOnce(&Prepared, &Secret) -> Result<AiOutcome, AppError>,
    ) -> Result<AiResult, AppError> {
        let preview = &request.prepared.preview;
        // Checked again here, as the answer may have changed since the preview.
        let state = self.ai_state(preview.provider).await?;
        if !state.ready {
            return Err(not_ready(state.blocked_reason));
        }
        let key = self
            .vault
            .get(ai_key(preview.provider))
            .await?
            .ok_or_else(|| not_ready(None))?;
        // The credential store can keep us waiting while the user changes their
        // mind, so this also checks what they agreed to. Nothing waits after it.
        let entry = self.store.log_ai(
            &request.account_id,
            AiLogEntry {
                id: 0,
                at: now(),
                provider: preview.provider,
                model: preview.model.clone(),
                task: preview.task,
                thread_subject: request.subject,
                automatic,
                payload: preview.payload.clone(),
                input_tokens: None,
                output_tokens: None,
                ok: false,
                error: Some("Sent, but no answer has arrived.".to_owned()),
            },
        )?;
        let outcome = send(&request.prepared, &key).await;
        let (tokens, error) = match &outcome {
            Ok(answer) => ((answer.input_tokens, answer.output_tokens), None),
            Err(error) => ((None, None), Some(error.message.as_str())),
        };
        self.store.finish_ai_log(entry, tokens, error)?;
        outcome.map(|answer| answer.result)
    }

    /// Asks AI to sort new mail that nothing else has sorted. Does nothing
    /// unless this account opted in.
    pub(crate) async fn auto_sort(
        &self,
        account_id: &str,
        new_threads: &[ThreadId],
    ) -> Result<(), AppError> {
        self.auto_sort_with(account_id, new_threads, async |prepared, key| {
            run(prepared, key).await
        })
        .await
    }

    pub(crate) async fn auto_sort_with(
        &self,
        account_id: &str,
        new_threads: &[ThreadId],
        send: impl AsyncFn(&Prepared, &Secret) -> Result<AiOutcome, AppError>,
    ) -> Result<(), AppError> {
        // Nobody sees these requests first, so they only ever go to the
        // provider the user agreed to for this account.
        let agreed = || -> Result<Option<AiProvider>, AppError> {
            let account = self.store.account(account_id)?;
            Ok(account
                .ai_auto_sort_provider
                .filter(|_| account.ai_auto_sort))
        };
        if new_threads.is_empty() {
            return Ok(());
        }
        let Some(provider) = agreed()? else {
            return Ok(());
        };
        let state = self.ai_state(provider).await?;
        if !state.ready {
            return Err(not_ready(Some(state.blocked_reason.unwrap_or_else(|| {
                format!(
                    "The key for {} is missing. Add it again in Settings, or turn automatic sorting off.",
                    state.name
                )
            }))));
        }
        let unsorted = self.store.unsorted_inbox(account_id, 500)?;
        for thread_id in new_threads
            .iter()
            .filter(|id| unsorted.contains(id))
            .take(MAX_AUTOMATIC)
        {
            // Read again each time: switching it off stops the rest at once.
            if agreed()? != Some(provider) {
                return Ok(());
            }
            let thread = self.store.thread(*thread_id)?;
            // Narrower than what is kept from agents: see `lets_someone_in`.
            if lets_someone_in(&thread) {
                continue;
            }
            let subject = thread.summary.subject.clone();
            let context = self.context(AiTask::Categorize, thread, None)?;
            let prepared = match prepare(
                &context,
                &self.ai_settings(provider)?,
                self.store.settings()?.redact_before_ai,
                now(),
            ) {
                Ok(prepared) => prepared,
                // An empty message is not a reason to skip the others.
                Err(error) if error.code == "ai_nothing_to_read" => continue,
                Err(error) => return Err(error),
            };
            let answer = self
                .send_ai_with(
                    Request {
                        prepared,
                        account_id: account_id.to_owned(),
                        subject,
                    },
                    true,
                    &send,
                )
                .await;
            let answer = match answer {
                Err(error) if error.code == "ai_withdrawn" => return Ok(()),
                other => other?,
            };
            if let AiResult::Category {
                category_id,
                reason,
            } = answer
            {
                self.store
                    .set_ai_category(*thread_id, category_id.as_deref(), &reason)?;
                self.emit(Event::MailChanged);
            }
        }
        Ok(())
    }
}

fn not_ready(reason: Option<String>) -> AppError {
    AppError::new(
        "ai_not_ready",
        reason.unwrap_or_else(|| "Add an AI provider in Settings first.".to_owned()),
    )
}
