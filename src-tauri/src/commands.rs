//! What the interface may ask for. Mirrors src/lib/desktop.ts. Commands stay
//! thin: the work is in `Core`, where it can be tested without a window.

use std::path::PathBuf;
use std::sync::Arc;

use sortwren_core::model::*;
use sortwren_core::{Reply, ReplyKind};
use tauri::{AppHandle, Emitter, Runtime, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::auth::preset_for_address;
use crate::mailview::check_external;
use crate::opening::Mailbox;
use crate::state::{Core, Event, lock, now};
use crate::updates::Updates;
use crate::{downloads, outbox, sync};

type Shared<'a> = State<'a, Arc<Core>>;
type Answer<T> = Result<T, AppError>;

// ---------- Starting ----------

/// Comes before the other commands. They fail until this has succeeded, except
/// `data_info`, `account_presets` and those for updates.
#[tauri::command]
pub async fn mail_open(app: AppHandle) -> Answer<()> {
    crate::open_mail(&app).await
}

/// Sets aside a mailbox that cannot be opened any more, and makes an empty one.
#[tauri::command]
pub async fn mail_start_over(app: AppHandle) -> Answer<()> {
    crate::start_over(&app).await
}

// ---------- Accounts ----------

#[tauri::command(async)]
pub fn accounts_list(core: Shared<'_>) -> Answer<Vec<Account>> {
    core.store.accounts()
}

#[tauri::command(async)]
pub fn account_presets() -> Vec<ProviderPreset> {
    sortwren_mail::presets()
}

#[tauri::command(async)]
pub fn account_preset_for(email: String, provider: Option<MailProvider>) -> Answer<ProviderPreset> {
    preset_for_address(&email, provider)
}

#[tauri::command]
pub async fn account_test(core: Shared<'_>, input: AccountInput) -> Answer<ConnectionReport> {
    core.test_account(&input).await
}

#[tauri::command]
pub async fn account_add(app: AppHandle, core: Shared<'_>, input: AccountInput) -> Answer<Account> {
    let account = core.add_account(input).await?;
    // The first run is over.
    crate::allow_asking(&app);
    Ok(account)
}

#[tauri::command(async)]
pub fn account_update(core: Shared<'_>, id: String, patch: AccountPatch) -> Answer<Account> {
    core.store.patch_account(&id, &patch)
}

#[tauri::command]
pub async fn account_remove(core: Shared<'_>, id: String) -> Answer<()> {
    core.remove_account(&id).await?;
    core.emit(Event::MailChanged);
    core.emit(Event::OutboxChanged);
    Ok(())
}

#[tauri::command(async)]
pub fn sync_now(core: Shared<'_>, account_id: Option<String>) {
    sync::nudge(&core, account_id.as_deref(), true);
}

#[tauri::command(async)]
pub fn sync_states(core: Shared<'_>) -> Vec<SyncState> {
    core.sync_states()
}

// ---------- Mail ----------

#[tauri::command(async)]
pub fn counts(core: Shared<'_>, account_id: Option<String>) -> Answer<Counts> {
    core.store.counts(account_id.as_deref(), now())
}

#[tauri::command(async)]
pub fn threads_list(core: Shared<'_>, query: ThreadQuery) -> Answer<ThreadPage> {
    core.store.threads(&query, now())
}

/// Which of these conversations are in this list now.
#[tauri::command(async)]
pub fn threads_listed(
    core: Shared<'_>,
    list: ThreadList,
    ids: Vec<ThreadId>,
) -> Answer<Vec<ThreadId>> {
    core.store.listed(&list, &ids, now())
}

#[tauri::command(async)]
pub fn thread_get(core: Shared<'_>, id: ThreadId) -> Answer<ThreadDetail> {
    core.store.thread(id)
}

#[tauri::command(async)]
pub fn message_frame(core: Shared<'_>, id: MessageId, allow_remote: bool) -> Answer<MessageFrame> {
    core.message_frame(id, allow_remote)
}

/// Returns where the file went, to show it, or nothing if the user cancelled.
#[tauri::command(async)]
pub fn attachment_save(app: AppHandle, core: Shared<'_>, id: i64) -> Answer<Option<String>> {
    let (file, data) = core.store.attachment(id)?;
    let chosen = app
        .dialog()
        .file()
        .set_file_name(file.filename)
        .blocking_save_file();
    let Some(path) = chosen.and_then(|path| path.into_path().ok()) else {
        return Ok(None);
    };
    if !downloads::save(&path, &data)? {
        core.emit(Event::Notice(
            "The file was saved, but your system could not be told that it came from an email. It may open without the usual warning, so be sure you trust the sender.".to_owned(),
        ));
    }
    Ok(Some(downloads::shown(&path)))
}

#[tauri::command(async)]
pub fn threads_apply(
    core: Shared<'_>,
    ids: Vec<ThreadId>,
    action: ThreadAction,
) -> Answer<Applied> {
    let applied = core.store.apply(&ids, &action, now())?;
    sync::nudge(&core, None, false);
    Ok(applied)
}

#[tauri::command(async)]
pub fn undo(core: Shared<'_>, token: String) -> Answer<()> {
    core.store.undo(&token, now())?;
    sync::nudge(&core, None, false);
    Ok(())
}

#[tauri::command]
pub async fn unsubscribe(
    app: AppHandle,
    core: Shared<'_>,
    message_id: MessageId,
) -> Answer<UnsubscribeOutcome> {
    let target = core.store.unsubscribe_target(message_id)?.ok_or_else(|| {
        AppError::new(
            "no_unsubscribe",
            "This message has no unsubscribe address. Mark it as junk instead.",
        )
    })?;
    match (target.url, target.mailto) {
        (Some(url), _) if target.one_click => {
            sortwren_mail::unsubscribe_one_click(&url).await?;
            Ok(UnsubscribeOutcome::Done)
        }
        (Some(url), _) => {
            open(&app, &url)?;
            Ok(UnsubscribeOutcome::Opened)
        }
        (None, Some(mailto)) => {
            // The composer opens, so the user sees the message before it goes.
            tell(&app, "link-clicked", check_external(&mailto)?.to_string());
            Ok(UnsubscribeOutcome::Draft)
        }
        (None, None) => Err(AppError::new(
            "no_unsubscribe",
            "This message has no unsubscribe address. Mark it as junk instead.",
        )),
    }
}

// ---------- Sorting ----------

#[tauri::command(async)]
pub fn categories_list(core: Shared<'_>) -> Answer<Vec<Category>> {
    core.store.categories()
}

#[tauri::command(async)]
pub fn category_save(core: Shared<'_>, category: Category) -> Answer<Category> {
    core.store.save_category(category)
}

#[tauri::command(async)]
pub fn category_delete(core: Shared<'_>, id: String) -> Answer<()> {
    core.store.delete_category(&id)
}

#[tauri::command(async)]
pub fn rules_list(core: Shared<'_>) -> Answer<Vec<Rule>> {
    core.store.rules()
}

#[tauri::command(async)]
pub fn rule_save(core: Shared<'_>, rule: Rule) -> Answer<Rule> {
    core.store.save_rule(rule)
}

#[tauri::command(async)]
pub fn rule_delete(core: Shared<'_>, id: i64) -> Answer<()> {
    core.store.delete_rule(id)
}

#[tauri::command(async)]
pub fn resort(core: Shared<'_>) -> Answer<u32> {
    core.store.resort_inbox(now())
}

// ---------- Writing ----------

#[tauri::command(async)]
pub fn drafts_list(core: Shared<'_>) -> Answer<Vec<Draft>> {
    core.store.drafts()
}

#[tauri::command(async)]
pub fn draft_save(core: Shared<'_>, draft: Draft) -> Answer<Draft> {
    core.store.save_draft(draft, now())
}

/// A draft an agent wrote, for the composer. From here on it is the user's,
/// and the agent can no longer change it.
#[tauri::command(async)]
pub fn draft_open(core: Shared<'_>, id: i64) -> Answer<Draft> {
    core.store.open_draft(id, now())
}

#[tauri::command(async)]
pub fn draft_delete(core: Shared<'_>, id: i64) -> Answer<()> {
    core.store.delete_draft(id)
}

/// What a reply to a message starts with. The composer shows it and the
/// person changes it from there.
#[tauri::command(async)]
pub fn reply_start(
    core: Shared<'_>,
    message_id: MessageId,
    kind: ReplyKind,
    body: String,
) -> Answer<Reply> {
    core.store.reply(message_id, kind, &body)
}

#[tauri::command(async)]
pub fn draft_send(core: Shared<'_>, draft: Draft, send_at: Option<Millis>) -> Answer<OutboxItem> {
    core.queue_draft(draft, send_at)
}

#[tauri::command(async)]
pub fn outbox_list(core: Shared<'_>) -> Answer<Vec<OutboxItem>> {
    core.store.outbox()
}

#[tauri::command(async)]
pub fn outbox_cancel(core: Shared<'_>, id: i64) -> Answer<Draft> {
    core.take_back(id)
}

#[tauri::command(async)]
pub fn attachments_pick(app: AppHandle) -> Answer<Vec<DraftAttachment>> {
    let chosen = app
        .dialog()
        .file()
        .blocking_pick_files()
        .unwrap_or_default();
    chosen
        .into_iter()
        .filter_map(|path| path.into_path().ok())
        .map(describe_file)
        .collect()
}

fn describe_file(path: PathBuf) -> Answer<DraftAttachment> {
    let filename = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let size = std::fs::metadata(&path)
        .map_err(|_| {
            AppError::new(
                "attachment_unreadable",
                format!("{filename} could not be read, so nothing was attached. Check that you may open it."),
            )
        })?
        .len();
    Ok(DraftAttachment {
        path: path.to_string_lossy().into_owned(),
        filename,
        size: i64::try_from(size).unwrap_or(i64::MAX),
    })
}

#[tauri::command(async)]
pub fn contacts_search(core: Shared<'_>, prefix: String) -> Answer<Vec<Address>> {
    core.store.contacts(&prefix, 6)
}

// ---------- AI ----------

#[tauri::command]
pub async fn ai_providers(core: Shared<'_>) -> Answer<Vec<AiProviderState>> {
    core.ai_states().await
}

#[tauri::command]
pub async fn ai_key_set(
    core: Shared<'_>,
    provider: AiProvider,
    key: Secret,
) -> Answer<CheckResult> {
    core.set_ai_key(provider, key).await
}

#[tauri::command]
pub async fn ai_key_clear(core: Shared<'_>, provider: AiProvider) -> Answer<()> {
    core.clear_ai_key(provider).await
}

#[tauri::command(async)]
pub fn ai_settings_save(core: Shared<'_>, settings: AiProviderSettings) -> Answer<()> {
    core.save_ai_settings(&settings)
}

#[tauri::command]
pub async fn ai_models(core: Shared<'_>, provider: AiProvider) -> Answer<Vec<String>> {
    match core.vault.get(crate::vault::ai_key(provider)).await? {
        Some(key) => sortwren_ai::models(provider, &key).await,
        None => Ok(Vec::new()),
    }
}

#[tauri::command]
pub async fn ai_prepare(core: Shared<'_>, ask: AiAsk) -> Answer<AiPreview> {
    core.prepare_ai(ask).await
}

#[tauri::command]
pub async fn ai_prepare_message(core: Shared<'_>, ask: AiMessageAsk) -> Answer<AiPreview> {
    core.prepare_ai_message(ask).await
}

#[tauri::command]
pub async fn ai_run(core: Shared<'_>, token: String) -> Answer<AiResult> {
    core.run_ai(&token).await
}

#[tauri::command(async)]
/// One page of the log, newest first. `before` is the last entry already shown.
pub fn ai_log(core: Shared<'_>, before: Option<i64>) -> Answer<Vec<AiLogEntry>> {
    core.store.ai_log(before, 50)
}

#[tauri::command(async)]
pub fn ai_log_clear(core: Shared<'_>) -> Answer<()> {
    core.store.clear_ai_log()
}

// ---------- Agents ----------

#[tauri::command(async)]
pub fn agents_state(core: Shared<'_>) -> Answer<AgentsState> {
    core.agents_state()
}

/// The switch. Refused where this package does not offer agent access.
#[tauri::command(async)]
pub fn agents_allow(core: Shared<'_>, allowed: bool) -> Answer<()> {
    core.allow_agents(allowed)
}

#[tauri::command(async)]
pub fn agents_list(core: Shared<'_>) -> Answer<Vec<AgentStatus>> {
    core.agents()
}

/// The one answer that holds the new agent's key.
#[tauri::command(async)]
pub fn agent_add(core: Shared<'_>, name: String) -> Answer<AddedAgent> {
    core.add_agent(&name)
}

#[tauri::command(async)]
pub fn agent_pause(core: Shared<'_>, id: AgentId, paused: bool) -> Answer<()> {
    core.pause_agent(id, paused)
}

/// The one answer that holds the agent's new key. The old one has ended.
#[tauri::command(async)]
pub fn agent_key_renew(core: Shared<'_>, id: AgentId) -> Answer<AgentKey> {
    core.renew_agent_key(id)
}

#[tauri::command(async)]
pub fn agent_remove(core: Shared<'_>, id: AgentId) -> Answer<()> {
    core.remove_agent(id)
}

/// `consent`: the user was asked and agreed, for this agent in this account.
#[tauri::command(async)]
pub fn agent_level_set(
    core: Shared<'_>,
    id: AgentId,
    account_id: String,
    level: AgentLevel,
    consent: bool,
) -> Answer<()> {
    core.set_agent_level(id, &account_id, level, consent)
}

/// One page of what agents did, newest first. `before` is the last entry
/// already shown. The first page counts as the user's look at the list.
#[tauri::command(async)]
pub fn agent_log(core: Shared<'_>, before: Option<i64>) -> Answer<Vec<AgentLogEntry>> {
    core.agent_log(before)
}

/// The user's own Undo of an agent's change. `change` is the entry's `call`.
#[tauri::command(async)]
pub fn agent_log_undo(core: Shared<'_>, change: i64) -> Answer<AgentUndoOutcome> {
    core.undo_agent_change(change)
}

#[tauri::command(async)]
pub fn agent_log_clear(core: Shared<'_>) -> Answer<()> {
    core.clear_agent_log()
}

/// What the read of this entry handed over, built again.
#[tauri::command(async)]
pub fn agent_log_handed_over(core: Shared<'_>, id: i64) -> Answer<AgentHandedOver> {
    core.agent_handed_over(id)
}

// ---------- Updates ----------
// They work without an open mailbox. All but `update_state` fail with
// `updates_elsewhere` where a store or nobody updates this copy.

#[tauri::command(async)]
pub fn update_state(updates: State<'_, Arc<Updates>>) -> UpdateState {
    updates.state()
}

/// Comes back when the check is over. How it went is in the state.
#[tauri::command]
pub async fn update_check(updates: State<'_, Arc<Updates>>) -> Answer<()> {
    updates.check().await
}

/// See `UpdateRestart` for the two calls.
#[tauri::command]
pub async fn update_restart(
    app: AppHandle,
    updates: State<'_, Arc<Updates>>,
    saved: bool,
) -> Answer<UpdateRestart> {
    updates.restart(|| crate::core(&app), saved).await
}

#[tauri::command(async)]
pub fn update_cancel(updates: State<'_, Arc<Updates>>) -> Answer<()> {
    updates.cancel()
}

/// Opens the release page of the version on offer, or of this one.
#[tauri::command(async)]
pub fn update_page(app: AppHandle, updates: State<'_, Arc<Updates>>) -> Answer<()> {
    open(&app, &updates.page()?)
}

// ---------- App ----------

#[tauri::command(async)]
pub fn settings_get(core: Shared<'_>) -> Answer<Settings> {
    core.store.settings()
}

#[tauri::command(async)]
pub fn settings_save(core: Shared<'_>, settings: Settings) -> Answer<()> {
    let before = core.store.settings()?;
    core.store.save_settings(&settings)?;
    if settings.sync_days > before.sync_days {
        sync::nudge(&core, None, true);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn data_info(app: AppHandle, mailbox: State<'_, Mailbox>) -> DataInfo {
    let size = |suffix: &str| {
        let mut file = mailbox.path.clone().into_os_string();
        file.push(suffix);
        std::fs::metadata(file).map_or(0, |meta| meta.len())
    };
    DataInfo {
        path: mailbox.path.display().to_string(),
        bytes: size("") + size("-wal"),
        version: app.package_info().version.to_string(),
    }
}

#[tauri::command]
pub async fn data_erase(core: Shared<'_>) -> Answer<()> {
    core.erase_all().await
}

#[tauri::command(async)]
pub fn open_external(app: AppHandle, url: String) -> Answer<()> {
    open(&app, &url)
}

/// Opens a page or address in the user's own browser or mail program.
pub(crate) fn open(app: &AppHandle, url: &str) -> Answer<()> {
    let url = check_external(url)?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|_| {
            AppError::retryable(
                "browser",
                "Your browser could not be opened. Check that you have a default browser, then try again.",
            )
        })
}

/// A window that is closing cannot be told anything, and that is fine.
pub(crate) fn tell<R: Runtime>(
    app: &AppHandle<R>,
    event: &str,
    payload: impl serde::Serialize + Clone,
) {
    if let Err(error) = app.emit(event, payload) {
        eprintln!("Could not tell the window about {event}: {error}");
    }
}

impl Core {
    pub fn queue_draft(&self, draft: Draft, send_at: Option<Millis>) -> Answer<OutboxItem> {
        let delay = Millis::from(self.store.settings()?.undo_send_seconds) * 1000;
        let item = self
            .store
            .enqueue(draft, send_at.unwrap_or_else(|| now() + delay))?;
        self.outbox.notify_one();
        self.emit(Event::OutboxChanged);
        Ok(item)
    }

    /// Makes a message in the outbox a draft again.
    pub fn take_back(&self, id: i64) -> Answer<Draft> {
        // Held until it is noted. Nobody can see it gone and not know why.
        let mut taken_back = lock(&self.taken_back);
        let draft = self.store.cancel_send(id, now())?;
        taken_back.insert(id);
        drop(taken_back);
        self.emit(Event::OutboxChanged);
        Ok(draft)
    }

    /// The title and text of a new mail notification, unless switched off.
    pub fn notification(&self, threads: &[ThreadId]) -> Answer<Option<(String, String)>> {
        if !self.store.settings()?.notifications {
            return Ok(None);
        }
        let mut unread = Vec::new();
        for id in threads {
            // Read or deleted elsewhere since it arrived.
            match self.store.thread(*id) {
                Ok(thread) if thread.summary.unread => unread.push(thread.summary),
                Ok(_) => {}
                Err(error) if error.code == "not_found" => {}
                Err(error) => return Err(error),
            }
        }
        Ok(match &unread[..] {
            [] => None,
            [one] => {
                let sender = one.participants.first();
                let name = sender.map_or("New mail".to_owned(), |person| {
                    person.name.clone().unwrap_or_else(|| person.email.clone())
                });
                Some((name, outbox::title(&one.subject).to_owned()))
            }
            many => Some((
                "New mail".to_owned(),
                format!("{} new conversations", many.len()),
            )),
        })
    }

    /// True when a clicked link should be shown before it opens.
    pub(crate) fn asks_before_links(&self, url: &tauri::Url) -> bool {
        // Email addresses go to Sortwren's own composer, never to another program.
        url.scheme() == "mailto"
            || self
                .store
                .settings()
                .map_or(true, |settings| settings.confirm_links)
    }

    pub(crate) fn forget_previews(&self) {
        lock(&self.previews).clear();
    }
}
