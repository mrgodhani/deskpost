//! What agents may have of the mail. Nothing here reaches a network.

mod drafts;
mod life;
mod listener;
mod marking;

/// For the tests of a restart, which only a Mac has.
#[cfg(target_os = "macos")]
pub(super) use life::told;
