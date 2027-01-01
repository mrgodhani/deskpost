//! Turns storage failures into errors a person can act on. SQLite's own message
//! is left out because it can quote stored content.

use rusqlite::ErrorCode;
use rusqlite::ffi::{SQLITE_IOERR_CORRUPTFS, SQLITE_IOERR_READ};

use crate::model::AppError;

pub(crate) type Result<T> = std::result::Result<T, AppError>;

impl From<rusqlite::Error> for AppError {
    fn from(error: rusqlite::Error) -> Self {
        let Some(code) = error.sqlite_error_code() else {
            return AppError::new(
                "database",
                "Sortwren could not read part of its mail database. Your mail on the server is safe. Restart Sortwren, and if this happens again remove and re-add the account.",
            );
        };
        let extended = error
            .sqlite_error()
            .map_or(0, |error| error.extended_code.get());
        match code {
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => AppError::retryable(
                "database_busy",
                "The mail database is in use by another process. Close other copies of Sortwren and try again.",
            ),
            ErrorCode::DiskFull => disk_full(),
            ErrorCode::ReadOnly | ErrorCode::PermissionDenied | ErrorCode::CannotOpen => {
                AppError::new(
                    "database_access",
                    "Sortwren cannot open or write to its mail database. Check that you have permission to use its folder, then restart Sortwren.",
                )
            }
            ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase => damaged(),
            ErrorCode::SystemIoFailure => match extended {
                // The disk has lost what was written, as with a bad sector. For
                // the user that is the same.
                SQLITE_IOERR_CORRUPTFS => damaged(),
                SQLITE_IOERR_READ => unread(),
                _ => refused(extended),
            },
            _ => refused(extended),
        }
    }
}

fn refused(code: i32) -> AppError {
    AppError::new(
        "database",
        format!(
            "The mail database refused the change, so nothing was saved (SQLite code {code}). Try again, and restart Sortwren if it keeps happening."
        ),
    )
}

impl From<serde_json::Error> for AppError {
    fn from(_: serde_json::Error) -> Self {
        AppError::new(
            "stored_data",
            "A saved record could not be read. It may come from a newer version of Sortwren. Update Sortwren and try again.",
        )
    }
}

pub(crate) fn disk_full() -> AppError {
    AppError::retryable(
        "disk_full",
        "There is no disk space left, so the change was not saved. Free some space and try again.",
    )
}

pub(crate) fn damaged() -> AppError {
    AppError::new(
        "database_corrupt",
        "The mail database is damaged. Your mail on the server is safe. Restart Sortwren to see what you can do.",
    )
}

/// The file may be sound, so nothing may be done about it that cannot be undone.
pub(crate) fn unread() -> AppError {
    AppError::retryable(
        "database_unread",
        "Your mail file could not be read just now. If it is on a network or external drive, check the connection. Then try again.",
    )
}

pub(crate) fn not_found(what: &str) -> AppError {
    AppError::new(
        "not_found",
        format!("That {what} no longer exists. Refresh the list and try again."),
    )
}

#[cfg(test)]
mod tests {
    use rusqlite::ffi::{Error, SQLITE_IOERR_WRITE};

    use super::*;

    #[test]
    fn only_what_the_disk_has_lost_is_damaged() {
        let code = |extended| {
            let error = rusqlite::Error::SqliteFailure(Error::new(extended), None);
            AppError::from(error).code
        };
        assert_eq!(code(SQLITE_IOERR_CORRUPTFS), "database_corrupt");
        assert_eq!(code(SQLITE_IOERR_READ), "database_unread");
        assert_eq!(code(SQLITE_IOERR_WRITE), "database");
    }
}
