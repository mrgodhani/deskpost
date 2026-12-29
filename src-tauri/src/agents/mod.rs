//! What agents on this computer may have of the mail.

// Nothing listens on Windows yet, so only the tests ask these there.
#[cfg(any(unix, test))]
pub(crate) mod gate;
pub(crate) mod listener;
pub(crate) mod marking;
#[cfg(any(unix, test))]
pub(crate) mod protocol;
pub(crate) mod settings;
#[cfg(any(unix, test))]
pub(crate) mod tools;
/// The helper has this file too.
#[cfg(unix)]
pub(crate) mod wire;
