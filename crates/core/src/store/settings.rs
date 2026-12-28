//! Preferences, AI provider settings, the AI log and small non-secret values.

use rusqlite::{Connection, params};

use super::{Store, collect, enum_from, enum_text, exists, first, run};
use crate::error::Result;
use crate::model::{AiLogEntry, AiProvider, AiProviderSettings, AppError, Settings};

fn load(connection: &Connection) -> Result<Settings> {
    let saved = first(
        connection,
        "SELECT content FROM settings WHERE id = 1",
        [],
        |row| Ok(serde_json::from_str(&row.get::<_, String>(0)?)?),
    )?;
    Ok(saved.unwrap_or_default())
}

fn save(connection: &Connection, settings: &Settings) -> Result<()> {
    run(
        connection,
        "INSERT INTO settings (id, content) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET content = excluded.content",
        [serde_json::to_string(settings)?],
    )
    .map(drop)
}

fn load_ai(connection: &Connection, provider: AiProvider) -> Result<Option<AiProviderSettings>> {
    first(
        connection,
        "SELECT content FROM ai_settings WHERE provider = ?1",
        [enum_text(&provider)?],
        |row| Ok(serde_json::from_str(&row.get::<_, String>(0)?)?),
    )
}

/// How the names of secrets begin that still have to be deleted.
const TO_DELETE: &str = "delete:";

pub(super) fn note_secret(connection: &Connection, name: &str) -> Result<()> {
    run(
        connection,
        "INSERT OR IGNORE INTO kv (key, value) VALUES (?1, '')",
        [format!("{TO_DELETE}{name}")],
    )
    .map(drop)
}

pub(super) fn noted_secrets(connection: &Connection) -> Result<Vec<String>> {
    collect(
        connection,
        "SELECT substr(key, length(?1) + 1) FROM kv
         WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key",
        [TO_DELETE],
        |row| Ok(row.get(0)?),
    )
}

impl Store {
    /// The names of secrets that an erased mailbox had, and that are not known
    /// to be deleted yet.
    pub fn secrets_to_delete(&self) -> Result<Vec<String>> {
        self.read(noted_secrets)
    }

    /// Adds to them.
    pub fn note_secrets(&self, names: &[String]) -> Result<()> {
        self.write(|tx| names.iter().try_for_each(|name| note_secret(tx, name)))
    }

    /// This secret is deleted, or its name is in use again.
    pub fn secret_done(&self, name: &str) -> Result<()> {
        self.write(|tx| {
            run(
                tx,
                "DELETE FROM kv WHERE key = ?1",
                [format!("{TO_DELETE}{name}")],
            )
            .map(drop)
        })
    }

    pub fn settings(&self) -> Result<Settings> {
        self.read(load)
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        if settings.undo_send_seconds > 120 {
            return Err(AppError::new(
                "invalid_settings",
                "The time to undo sending can be at most 120 seconds. Choose a shorter time.",
            ));
        }
        self.write(|tx| save(tx, settings))
    }

    pub fn ai_settings(&self, provider: AiProvider) -> Result<Option<AiProviderSettings>> {
        self.read(|c| load_ai(c, provider))
    }

    pub fn save_ai_settings(&self, settings: &AiProviderSettings) -> Result<()> {
        let values = [
            enum_text(&settings.provider)?,
            serde_json::to_string(settings)?,
        ];
        self.write(|tx| {
            run(
                tx,
                "INSERT INTO ai_settings (provider, content) VALUES (?1, ?2)
                 ON CONFLICT (provider) DO UPDATE SET content = excluded.content",
                values,
            )
            .map(drop)
        })
    }

    /// The provider can no longer be used, so it stops being the default, and
    /// automatic sorting that was agreed to for it is switched off.
    pub fn forget_ai_provider(&self, provider: AiProvider) -> Result<()> {
        self.write(|tx| {
            let settings = load(tx)?;
            if settings.default_ai_provider == Some(provider) {
                save(
                    tx,
                    &Settings {
                        default_ai_provider: None,
                        ..settings
                    },
                )?;
            }
            run(
                tx,
                "UPDATE accounts SET ai_auto_sort = 0, ai_auto_sort_provider = NULL
                 WHERE ai_auto_sort_provider = ?1",
                [enum_text(&provider)?],
            )
            .map(drop)
        })
    }

    /// Adds an entry about mail in `account_id` and returns its id. The id in
    /// `entry` is ignored. This is the last step before a request leaves, so it
    /// refuses with `ai_withdrawn` when the user has meanwhile taken back what
    /// the request relies on.
    pub fn log_ai(&self, account_id: &str, entry: AiLogEntry) -> Result<i64> {
        self.write(|tx| {
            let provider = enum_text(&entry.provider)?;
            let agreed = !entry.automatic
                || exists(
                    tx,
                    "SELECT 1 FROM accounts WHERE id = ?1 AND ai_auto_sort = 1 AND ai_auto_sort_provider = ?2",
                    [account_id, &provider],
                )?;
            let confirmed = load_ai(tx, entry.provider)?
                .is_some_and(|settings| settings.conditions_confirmed);
            if !agreed || !confirmed {
                return Err(AppError::new(
                    "ai_withdrawn",
                    "Nothing was sent, because the AI settings changed in the meantime.",
                ));
            }
            run(
                tx,
                "INSERT INTO ai_log (at, provider, model, task, thread_subject, automatic, payload,
                   input_tokens, output_tokens, ok, error, account_id)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![
                    entry.at,
                    provider,
                    entry.model,
                    enum_text(&entry.task)?,
                    entry.thread_subject,
                    entry.automatic,
                    entry.payload,
                    entry.input_tokens,
                    entry.output_tokens,
                    entry.ok,
                    entry.error,
                    account_id,
                ],
            )?;
            Ok(tx.last_insert_rowid())
        })
    }

    /// Adds how a logged request ended. Does nothing if the entry is gone, so a
    /// late answer brings nothing back after the log was cleared.
    pub fn finish_ai_log(
        &self,
        id: i64,
        tokens: (Option<u32>, Option<u32>),
        error: Option<&str>,
    ) -> Result<()> {
        self.write(|tx| {
            run(
                tx,
                "UPDATE ai_log SET input_tokens = ?2, output_tokens = ?3, ok = ?4, error = ?5 WHERE id = ?1",
                params![id, tokens.0, tokens.1, error.is_none(), error],
            )
            .map(drop)
        })
    }

    /// The newest entries first, or those older than the entry `before`.
    pub fn ai_log(&self, before: Option<i64>, limit: u32) -> Result<Vec<AiLogEntry>> {
        self.read(|c| {
            collect(
                c,
                "SELECT id, at, provider, model, task, thread_subject, automatic, payload, input_tokens,
                   output_tokens, ok, error FROM ai_log WHERE ?1 IS NULL OR id < ?1 ORDER BY id DESC LIMIT ?2",
                params![before, limit],
                |row| {
                    Ok(AiLogEntry {
                        id: row.get(0)?,
                        at: row.get(1)?,
                        provider: enum_from(row.get(2)?)?,
                        model: row.get(3)?,
                        task: enum_from(row.get(4)?)?,
                        thread_subject: row.get(5)?,
                        automatic: row.get(6)?,
                        payload: row.get(7)?,
                        input_tokens: row.get(8)?,
                        output_tokens: row.get(9)?,
                        ok: row.get(10)?,
                        error: row.get(11)?,
                    })
                },
            )
        })
    }

    pub fn clear_ai_log(&self) -> Result<()> {
        self.write(|tx| run(tx, "DELETE FROM ai_log", []).map(drop))
    }

    pub fn kv_get(&self, key: &str) -> Result<Option<String>> {
        self.read(|c| {
            first(c, "SELECT value FROM kv WHERE key = ?1", [key], |row| {
                Ok(row.get(0)?)
            })
        })
    }

    /// For values that are not secret. Passwords, tokens and API keys belong in
    /// the operating system's credential store.
    pub fn kv_set(&self, key: &str, value: &str) -> Result<()> {
        self.write(|tx| {
            run(
                tx,
                "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [key, value],
            )
            .map(drop)
        })
    }

    pub fn kv_delete(&self, key: &str) -> Result<()> {
        self.write(|tx| run(tx, "DELETE FROM kv WHERE key = ?1", [key]).map(drop))
    }
}
