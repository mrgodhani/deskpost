/// The interface may call these and nothing else. Each one also needs an
/// `allow-<name>` line in capabilities/main.json.
const COMMANDS: &[&str] = &[
    "accounts_list",
    "account_presets",
    "account_preset_for",
    "account_test",
    "account_add",
    "account_add_oauth",
    "account_oauth_cancel",
    "account_update",
    "account_remove",
    "oauth_status",
    "oauth_client_set",
    "sync_now",
    "sync_states",
    "counts",
    "threads_list",
    "thread_get",
    "message_frame",
    "attachment_save",
    "threads_apply",
    "undo",
    "unsubscribe",
    "categories_list",
    "category_save",
    "category_delete",
    "rules_list",
    "rule_save",
    "rule_delete",
    "resort",
    "drafts_list",
    "draft_save",
    "draft_delete",
    "draft_send",
    "outbox_list",
    "outbox_cancel",
    "attachments_pick",
    "contacts_search",
    "ai_providers",
    "ai_key_set",
    "ai_key_clear",
    "ai_settings_save",
    "ai_models",
    "ai_prepare",
    "ai_run",
    "ai_log",
    "ai_log_clear",
    "settings_get",
    "settings_save",
    "data_info",
    "data_erase",
    "open_external",
];

fn main() {
    // Read by option_env! in src/auth.rs.
    for name in [
        "SORTWREN_GOOGLE_CLIENT_ID",
        "SORTWREN_GOOGLE_CLIENT_SECRET",
        "SORTWREN_MICROSOFT_CLIENT_ID",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("the Tauri build step failed: {error:#}");
    }
}
