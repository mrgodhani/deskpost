//! The desktop shell: commands for the interface, the credential store,
//! background sync, the outbox, and the consent gate in front of AI.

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

use sortwren_core::model::AppError;
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{App, AppHandle, LogicalSize, Manager, RunEvent, Url, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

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
            commands::draft_delete,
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
            commands::ai_run,
            commands::ai_log,
            commands::ai_log_clear,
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
        Ok(app) => app.run(|app, event| match event {
            RunEvent::ExitRequested {
                api, code: None, ..
            } if core(app).is_some_and(|core| outbox::has_unsent(&core)) => {
                api.prevent_exit();
                quit(app);
            }
            // Leaves one file. Otherwise the newest mail would be in a log beside
            // it, which is easily forgotten when the file is copied or renamed.
            RunEvent::Exit => {
                if let Some(Err(error)) = core(app).map(|core| core.close()) {
                    eprintln!("The mail database was not closed: {}", error.message);
                }
            }
            _ => {}
        }),
        // There is no window to show this in, so it goes to the terminal.
        Err(error) => {
            eprintln!("Sortwren could not start: {error}");
            std::process::exit(1);
        }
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
    app.manage(Mailbox::new(path, vault));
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
    let emit = move |event| match event {
        updates::Event::State(state) => tell(&handle, "update-state", state),
        updates::Event::Asked => tell(&handle, "update-asked", ()),
        #[cfg(target_os = "macos")]
        updates::Event::Restart => handle.request_restart(),
    };
    Ok(Arc::new(Updates::new(
        updates::here(),
        version,
        releases,
        #[cfg(target_os = "macos")]
        updates::install::Plugin::new(app.handle().clone(), updates::program()),
        emit,
    )))
}

/// Sortwren stays as it is, and the update stays ready.
fn end_restart(app: &AppHandle) {
    // Refused where there is never one.
    let _ = app.state::<Arc<Updates>>().cancel();
}

/// The window comes first and asks for the mail. Until this is done, and after
/// it failed, there is no `Core`.
pub(crate) async fn open_mail(app: &AppHandle) -> Result<(), AppError> {
    let handle = app.clone();
    let emit = move |event| on_event(&handle, event);
    begin(app, app.state::<Mailbox>().open(emit).await?)
}

/// For mail that is lost to this computer. The user has agreed to it.
pub(crate) async fn start_over(app: &AppHandle) -> Result<(), AppError> {
    let handle = app.clone();
    let emit = move |event| on_event(&handle, event);
    begin(app, app.state::<Mailbox>().start_over(emit).await?)
}

/// Asked for again by a window that was loaded again. Then only what is new is
/// started.
fn begin(app: &AppHandle, core: Arc<Core>) -> Result<(), AppError> {
    app.manage(core.clone());
    core.start()
}

/// The mailbox, once it is open.
fn core(app: &AppHandle) -> Option<Arc<Core>> {
    app.try_state::<Arc<Core>>()
        .map(|core| core.inner().clone())
}

fn data_folder(app: &App) -> Result<PathBuf, tauri::Error> {
    // Lets a developer run against throwaway data. Not in released builds.
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os("SORTWREN_DATA_DIR") {
        return Ok(folder.into());
    }
    app.path().app_local_data_dir()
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
        // A window that is loaded again knows nothing of a restart.
        .on_page_load(|window, load| {
            if load.event() == PageLoadEvent::Started {
                end_restart(window.app_handle());
            }
        })
        .build()?;
    // Building also restores the size of the last run, and macOS lets that be
    // smaller than the minimum. Setting the minimum again corrects the window.
    if let (Some(width), Some(height)) = (config.min_width, config.min_height) {
        window.set_min_size(Some(LogicalSize::new(width, height)))?;
    }
    Ok(())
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

fn focus(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        // The window may already be gone while the app is closing.
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Sends what the user already sent, then closes.
fn quit(app: &AppHandle) {
    // Or it would open again.
    end_restart(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(core) = core(&app) {
            core.forget_previews();
            if outbox::has_unsent(&core)
                && !matches!(
                    tokio::time::timeout(LAST_SEND, outbox::flush(&core)).await,
                    Ok(Ok(()))
                )
            {
                eprintln!("A message could not be sent before closing. It is in the outbox.");
            }
        }
        app.exit(0);
    });
}

/// The standard Mac menu, with a Quit that waits for the last message. The
/// built-in one ends the app at once.
#[cfg(target_os = "macos")]
fn menu(app: &App) -> tauri::Result<()> {
    use tauri::menu::{AboutMetadata, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let quit_item = MenuItemBuilder::with_id("quit", "Quit Sortwren")
        .accelerator("Cmd+Q")
        .build(app)?;
    let name = SubmenuBuilder::new(app, "Sortwren")
        .about(Some(AboutMetadata::default()))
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
    app.on_menu_event(|app, event| {
        if event.id() == "quit" {
            quit(app);
        }
    });
    Ok(())
}
