//! What agents on this computer may have of the mail.

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "`Core` starts and stops it, in the next step")
)]
pub(crate) mod listener;
pub(crate) mod marking;
