//! Where agents connect, for the app that listens there and for the helper
//! that an agent starts. This file needs only the standard library, so the
//! helper has it without the rest of the app.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const FOLDER: &str = "sortwren-agents";
const SOCKET: &str = "agents.sock";

/// The folder of this user's Sortwren. The application's own folder has too
/// long a path on a Mac.
pub(crate) fn folder() -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|_| cfg!(target_os = "linux"));
    folder_under(runtime.as_deref(), &std::env::temp_dir())
}

/// The runtime folder is the user's alone and is emptied when they log out.
/// Without one, and on a Mac, it is the temporary folder.
pub(crate) fn folder_under(runtime: Option<&OsStr>, temporary: &Path) -> PathBuf {
    let parent = runtime
        .map(Path::new)
        .filter(|folder| folder.is_absolute())
        .unwrap_or(temporary);
    parent.join(FOLDER)
}

pub(crate) fn socket(folder: &Path) -> PathBuf {
    folder.join(SOCKET)
}
