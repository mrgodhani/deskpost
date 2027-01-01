//! Saves attachments the way a browser saves downloads: marked as coming from
//! somewhere else, so that the system checks them before they are opened.

use std::io;
use std::path::{Component, Path};

use deskpost_core::model::AppError;

/// Writes the file. `Ok(false)` means it was saved, but could not be marked.
pub fn save(path: &Path, data: &[u8]) -> Result<bool, AppError> {
    std::fs::write(path, data).map_err(|_| {
        AppError::retryable(
            "save_failed",
            "The file could not be saved there. Check the free space and permissions, or choose another folder.",
        )
    })?;
    Ok(mark(path).is_ok())
}

/// Where the file went, in words that help. In a snap the desktop hands over a
/// stand-in such as /run/user/1000/doc/1a2b3c/invoice.pdf. The real place is not
/// known then, only the name.
pub fn shown(path: &Path) -> String {
    let parts: Vec<_> = path.components().map(Component::as_os_str).collect();
    match parts.as_slice() {
        [root, run, user, _, doc, _, .., name]
            if *root == "/" && *run == "run" && *user == "user" && *doc == "doc" =>
        {
            name.to_string_lossy().into_owned()
        }
        _ => path.display().to_string(),
    }
}

/// Read by Gatekeeper. The fields are flags for a download that has not been
/// approved yet, the time in hexadecimal, and the app that saved it.
#[cfg(target_os = "macos")]
fn mark(path: &Path) -> io::Result<()> {
    let seconds = crate::state::now() / 1000;
    let value = format!("0081;{seconds:08x};Deskpost;");
    // Follows a symbolic link, as writing the file does.
    xattr::set_deref(path, "com.apple.quarantine", value.as_bytes())
}

/// Read by SmartScreen and Office. Zone 3 is the internet.
#[cfg(windows)]
fn mark(path: &Path) -> io::Result<()> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n")
}

/// Linux has no such mark. Its files are not executable unless made so.
#[cfg(not(any(target_os = "macos", windows)))]
fn mark(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_attachments_are_marked_as_downloads() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("invoice.command");
        assert!(save(&path, b"echo hi").unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), b"echo hi");
        #[cfg(target_os = "macos")]
        {
            let mark = xattr::get(&path, "com.apple.quarantine").unwrap().unwrap();
            let mark = String::from_utf8(mark).unwrap();
            assert!(
                mark.starts_with("0081;") && mark.contains(";Deskpost;"),
                "{mark}"
            );
        }
        #[cfg(windows)]
        {
            let mut stream = path.clone().into_os_string();
            stream.push(":Zone.Identifier");
            assert!(
                std::fs::read_to_string(stream)
                    .unwrap()
                    .contains("ZoneId=3")
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_behind_a_link_is_marked_too() {
        let folder = tempfile::tempdir().unwrap();
        let (file, link) = (folder.path().join("file"), folder.path().join("link"));
        std::fs::write(&file, "old").unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(save(&link, b"new").unwrap());
        assert!(xattr::get(&file, "com.apple.quarantine").unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_stand_in_from_the_desktop_is_not_shown() {
        for (path, text) in [
            ("/run/user/1000/doc/1a2b3c/invoice.pdf", "invoice.pdf"),
            ("/home/ada/doc/invoice.pdf", "/home/ada/doc/invoice.pdf"),
            ("/run/user/1000/invoice.pdf", "/run/user/1000/invoice.pdf"),
        ] {
            assert_eq!(shown(Path::new(path)), text);
        }
    }

    #[test]
    fn a_file_that_cannot_be_written_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let error = save(&folder.path().join("missing/a.txt"), b"x").unwrap_err();
        assert_eq!(error.code, "save_failed");
    }
}
