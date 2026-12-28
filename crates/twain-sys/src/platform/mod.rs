//! What a driver's window needs from the operating system, and the memory
//! handles TWAIN passes capabilities in.
//!
//! Each platform module provides the same items:
//! - `LIBRARIES`: where the data source manager is, in the order to try;
//! - `Platform`: created when the manager opens, it gives the parent window
//!   and waits for messages from the source;
//! - `Container`: an owned `TW_HANDLE` that can be read and written.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub(crate) use macos::{Container, LIBRARIES, Platform};
#[cfg(windows)]
pub(crate) use windows::{Container, LIBRARIES, Platform};

/// The deadline `timeout` from now, or `None` if it is too far away to count.
pub(crate) fn deadline(timeout: std::time::Duration) -> Option<std::time::Instant> {
    std::time::Instant::now().checked_add(timeout)
}

/// Time left before `deadline`; `None` means no limit.
pub(crate) fn remaining(deadline: Option<std::time::Instant>) -> std::time::Duration {
    deadline.map_or(std::time::Duration::MAX, |deadline| {
        deadline.saturating_duration_since(std::time::Instant::now())
    })
}
