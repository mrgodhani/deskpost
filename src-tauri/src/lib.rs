//! The desktop shell: commands for the interface, the credential store,
//! background sync, the outbox, and the consent gate in front of AI.

mod agents;
mod ai;
mod auth;
mod commands;
mod downloads;
mod erasing;
#[cfg(target_os = "linux")]
mod keyfile;
mod mailview;
mod opening;
mod outbox;
mod state;
mod sync;
#[cfg(test)]
mod tests;
mod updates;
mod vault;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use deskpost_core::model::AppError;
use tauri::menu::MenuItem;
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{App, AppHandle, LogicalSize, Manager, RunEvent, Runtime, Url, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

use crate::agents::listener::Place;
use crate::commands::{open, tell};
use crate::mailview::{Destination, destination};
use crate::opening::Mailbox;
use crate::state::{Core, Event};
use crate::updates::Updates;
use crate::vault::{Keychain, Vault};

/// How long closing waits for a message that is still going out.
const LAST_SEND: Duration = Duration::from_secs(45);

pub fn run() {
    let app = tauri::Builder::default()
        // First, so a second copy hands over before it opens the database.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| focus(app)))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .register_asynchronous_uri_scheme_protocol(mailview::SCHEME, |context, request, answer| {
            let core = core(context.app_handle());
            tauri::async_runtime::spawn(async move {
                answer.respond(match core {
                    Some(core) => mailview::serve(core, request).await,
                    None => mailview::nothing(),
                });
            });
        })
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            commands::mail_open,
            commands::mail_start_over,
            commands::accounts_list,
            commands::account_presets,
            commands::account_preset_for,
            commands::account_test,
            commands::account_add,
            commands::account_update,
            commands::account_remove,
            commands::sync_now,
            commands::sync_states,
            commands::counts,
            commands::threads_list,
            commands::threads_listed,
            commands::thread_get,
            commands::message_frame,
            commands::attachment_save,
            commands::threads_apply,
            commands::undo,
            commands::unsubscribe,
            commands::categories_list,
            commands::category_save,
            commands::category_delete,
            commands::rules_list,
            commands::rule_save,
            commands::rule_delete,
            commands::resort,
            commands::drafts_list,
            commands::draft_save,
            commands::draft_open,
            commands::draft_delete,
            commands::reply_start,
            commands::draft_send,
            commands::outbox_list,
            commands::outbox_cancel,
            commands::attachments_pick,
            commands::contacts_search,
            commands::ai_providers,
            commands::ai_key_set,
            commands::ai_key_clear,
            commands::ai_settings_save,
            commands::ai_models,
            commands::ai_prepare,
            commands::ai_prepare_message,
            commands::ai_run,
            commands::ai_log,
            commands::ai_log_clear,
            commands::agents_state,
            commands::agents_allow,
            commands::agents_list,
            commands::agent_add,
            commands::agent_pause,
            commands::agent_key_renew,
            commands::agent_remove,
            commands::agent_level_set,
            commands::agent_log,
            commands::agent_log_undo,
            commands::agent_log_clear,
            commands::agent_log_handed_over,
            commands::update_state,
            commands::update_check,
            commands::update_restart,
            commands::update_cancel,
            commands::update_page,
            commands::settings_get,
            commands::settings_save,
            commands::data_info,
            commands::data_erase,
            commands::open_external,
        ])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(on_run),
        // There is no window to show this in, so it goes to the terminal.
        Err(error) => {
            eprintln!("Deskpost could not start: {error}");
            std::process::exit(1);
        }
    }
}

fn on_run<R: Runtime>(app: &AppHandle<R>, event: RunEvent) {
    match event {
        RunEvent::ExitRequested {
            api, code: None, ..
        } if core(app).is_some_and(|core| outbox::has_unsent(&core)) => {
            api.prevent_exit();
            quit(app);
        }
        // Quitting, closing the window, a restart and the system all end here.
        RunEvent::Exit => app.state::<Arc<Updates>>().exit(core(app).as_deref()),
        _ => {}
    }
}

/// Decided by where the app runs, never by what happens to answer.
#[cfg_attr(not(target_os = "linux"), expect(unused_variables))]
fn vault(database: &Path) -> Vault {
    #[cfg(target_os = "linux")]
    if vault::in_snap() {
        return Vault::new(keyfile::KeyFile::new(keyfile::beside(database)));
    }
    Vault::new(Keychain)
}

fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let path = data_folder(app)?.join("mail.db");
    let vault = vault(&path);
    app.manage(Mailbox::new(path, vault).for_agents(updates::here(), Place::here()));
    // Only for our own code. The interface has no permission for it.
    #[cfg(target_os = "macos")]
    app.handle()
        .plugin(tauri_plugin_updater::Builder::new().build())?;
    app.manage(updates(app)?);
    #[cfg(target_os = "macos")]
    menu(app)?;
    window(app)
}

fn updates(app: &App) -> Result<Arc<Updates>, &'static str> {
    let handle = app.handle().clone();
    let version = app.package_info().version.to_string();
    let releases = updates::releases(app.config())
        .ok_or("the address of the updates is missing from tauri.conf.json")?;
    Ok(Arc::new(Updates::new(
        updates::here(),
        version,
        releases,
        #[cfg(target_os = "macos")]
        updates::install::Plugin::new(app.handle().clone(), updates::program()),
        move |event| on_update(&handle, event),
    )))
}

fn on_update<R: Runtime>(app: &AppHandle<R>, event: updates::Event) {
    match event {
        updates::Event::State(state) => tell(app, "update-state", state),
        updates::Event::Asked => tell(app, "update-asked", ()),
        #[cfg(target_os = "macos")]
        updates::Event::Restart => app.request_restart(),
    }
}

/// The window comes first and asks for the mail. Until this is done, and after
/// it failed, there is no `Core`.
pub(crate) async fn open_mail(app: &AppHandle) -> Result<(), AppError> {
    let handle = app.clone();
    let emit = move |event| on_event(&handle, event);
    begin(app, app.state::<Mailbox>().open(emit).await)
}

/// For mail that is lost to this computer. The user has agreed to it.
pub(crate) async fn start_over(app: &AppHandle) -> Result<(), AppError> {
    let handle = app.clone();
    let emit = move |event| on_event(&handle, event);
    begin(app, app.state::<Mailbox>().start_over(emit).await)
}

/// Asked for again by a window that was loaded again. Then only what is new is
/// started.
fn begin<R: Runtime>(
    app: &AppHandle<R>,
    opened: Result<Arc<Core>, AppError>,
) -> Result<(), AppError> {
    let begun = opened.and_then(|core| {
        app.manage(core.clone());
        core.start()?;
        app.state::<Arc<Updates>>().mail_opened(&core);
        Ok(())
    });
    allow_asking(app);
    begun
}

/// The mailbox, once it is open.
fn core<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<Core>> {
    app.try_state::<Arc<Core>>()
        .map(|core| core.inner().clone())
}

fn data_folder(app: &App) -> Result<PathBuf, tauri::Error> {
    #[cfg(debug_assertions)]
    if let Some(folder) = throwaway_folder(|name| std::env::var_os(name)) {
        return Ok(folder);
    }
    app.path().app_local_data_dir()
}

/// Lets a developer run against throwaway data. Not in released builds.
#[cfg(debug_assertions)]
fn throwaway_folder(set: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    // A script with the name of before would otherwise open the real mailbox.
    assert!(
        set("SORTWREN_DATA_DIR").is_none(),
        "SORTWREN_DATA_DIR is called DESKPOST_DATA_DIR now"
    );
    set("DESKPOST_DATA_DIR").map(PathBuf::from)
}

/// Built here, not from the configuration, because only code can catch links.
fn window(app: &App) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .first()
        .ok_or("the window is missing from tauri.conf.json")?;
    let handle = app.handle().clone();
    let follow = move |url: &Url| match destination(url) {
        Destination::Inside => true,
        Destination::Outside => {
            follow_link(&handle, url);
            false
        }
        Destination::Refuse => false,
    };
    let clicked = follow.clone();
    let window = WebviewWindowBuilder::from_config(app, config)?
        .on_navigation(follow)
        .on_new_window(move |url, _| {
            clicked(&url);
            NewWindowResponse::Deny
        })
        .on_page_load(|window, load| on_load(window.app_handle(), load.event()))
        .build()?;
    // Building also restores the size of the last run, and macOS lets that be
    // smaller than the minimum. Setting the minimum again corrects the window.
    if let (Some(width), Some(height)) = (config.min_width, config.min_height) {
        window.set_min_size(Some(LogicalSize::new(width, height)))?;
    }
    Ok(())
}

fn on_load<R: Runtime>(app: &AppHandle<R>, event: PageLoadEvent) {
    if event == PageLoadEvent::Started {
        app.state::<Arc<Updates>>().window_loads();
    }
}

fn follow_link(app: &AppHandle, url: &Url) {
    // Links are in mail, so there is none before it is open.
    let Some(core) = core(app) else { return };
    if core.asks_before_links(url) {
        tell(app, "link-clicked", url.as_str());
    } else if let Err(error) = open(app, url.as_str()) {
        tell(app, "notice", error.message);
    }
}

fn on_event(app: &AppHandle, event: Event) {
    match event {
        Event::MailChanged => tell(app, "mail-changed", ()),
        Event::OutboxChanged => tell(app, "outbox-changed", ()),
        Event::DraftsChanged => tell(app, "drafts-changed", ()),
        #[cfg(any(unix, test))]
        Event::AgentContact(agent) => tell(app, "agent-contact", agent),
        #[cfg(any(unix, test))]
        Event::AgentsChanged => tell(app, "agents-changed", ()),
        #[cfg(any(unix, test))]
        Event::AgentActivity => tell(app, "agent-activity", ()),
        Event::Sync(state) => tell(app, "sync-state", state),
        Event::Notice(message) => tell(app, "notice", message),
        Event::NewMail(threads) => {
            let Some(core) = core(app) else { return };
            match core.notification(&threads) {
                Ok(Some((title, body))) => {
                    let shown = app.notification().builder().title(title).body(body).show();
                    if let Err(error) = shown {
                        eprintln!("Could not show a notification: {error}");
                    }
                }
                Ok(None) => {}
                Err(error) => tell(app, "notice", error.message),
            }
        }
    }
}

fn focus<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        // The window may already be gone while the app is closing.
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Sends what the user already sent, then closes.
fn quit<R: Runtime>(app: &AppHandle<R>) {
    let updates = app.state::<Arc<Updates>>().inner().clone();
    // Or it would open again.
    updates.close();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(core) = core(&app) {
            core.forget_previews();
            // At once, not after the last message, and for good.
            core.keep_agents_out();
            send_last(&core, &updates).await;
        }
        app.exit(0);
    });
}

async fn send_last(core: &Arc<Core>, updates: &Updates) {
    // A restart has seen to the messages before it installs. It keeps the
    // outbox locked, so waiting for that would take the whole time.
    if updates.installs() || !outbox::has_unsent(core) {
        return;
    }
    let sent = tokio::time::timeout(LAST_SEND, outbox::flush(core)).await;
    if !matches!(sent, Ok(Ok(()))) {
        eprintln!("A message could not be sent before closing. It is in the outbox.");
    }
}

/// Switches "Check for Updates…" on, the one menu item that changes. Only the
/// first run has no place that shows an update. Other systems have no menu.
pub(crate) fn allow_asking<R: Runtime>(app: &AppHandle<R>) {
    if let Some(item) = app.try_state::<MenuItem<R>>()
        && let Err(error) = item.set_enabled(!first_run(core(app).as_deref()))
    {
        eprintln!("Could not change the menu: {error}");
    }
}

/// Not when the mail cannot be opened. An update may help then.
fn first_run(core: Option<&Core>) -> bool {
    let accounts = core.map(|core| core.store.accounts());
    matches!(accounts, Some(Ok(accounts)) if accounts.is_empty())
}

/// The standard Mac menu, with a Quit that waits for the last message. The
/// built-in one ends the app at once.
#[cfg(target_os = "macos")]
fn menu(app: &App) -> tauri::Result<()> {
    use tauri::menu::{AboutMetadata, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let ask_item = MenuItemBuilder::with_id("updates", "Check for Updates…")
        // Until it is known whether this is the first run.
        .enabled(false)
        .build(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "Quit Deskpost")
        .accelerator("Cmd+Q")
        .build(app)?;
    let mut name = SubmenuBuilder::new(app, "Deskpost").about(Some(AboutMetadata::default()));
    // Not in a build that nobody updates.
    if app.state::<Arc<Updates>>().state().place.updates_here() {
        name = name.item(&ask_item);
        app.manage(ask_item);
    }
    let name = name
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&quit_item)
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .fullscreen()
        .close_window()
        .build()?;
    let menu = MenuBuilder::new(app)
        .items(&[&name, &edit, &window])
        .build()?;
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| on_menu(app, event.id().as_ref()));
    Ok(())
}

#[cfg(target_os = "macos")]
fn on_menu<R: Runtime>(app: &AppHandle<R>, item: &str) {
    match item {
        "quit" => quit(app),
        "updates" => {
            // The answer comes in the window, which may be in the Dock.
            focus(app);
            app.state::<Arc<Updates>>().asked();
        }
        _ => {}
    }
}
