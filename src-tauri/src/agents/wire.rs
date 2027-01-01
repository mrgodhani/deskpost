//! Where agents connect, for the app that listens there and for the helper
//! that an agent starts. This file needs only the standard library, so the
//! helper has it without the rest of the app.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const FOLDER: &str = "deskpost-agents";
const SOCKET: &str = "agents.sock";

/// The folder of the Deskpost of the user with the id `me`, as far as the
/// environment of this program says. The application's own folder has too
/// long a path on a Mac.
pub(crate) fn folder(me: u32) -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|_| cfg!(target_os = "linux"));
    folder_under(runtime.as_deref(), &std::env::temp_dir(), me)
}

/// The runtime folder is the user's alone and is emptied when they log out.
/// Without one, and on a Mac, it is the temporary folder. That one can be the
/// same for every user of the computer, so the name says whose folder it is,
/// and one user's Deskpost is never in the way of another's.
pub(crate) fn folder_under(runtime: Option<&OsStr>, temporary: &Path, me: u32) -> PathBuf {
    match runtime.map(Path::new).filter(|folder| folder.is_absolute()) {
        Some(runtime) => runtime.join(FOLDER),
        None => temporary.join(format!("{FOLDER}-{me}")),
    }
}

pub(crate) fn socket(folder: &Path) -> PathBuf {
    folder.join(SOCKET)
}
