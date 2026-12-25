// SPDX-License-Identifier: MPL-2.0
//! The console window of the game, on Windows.
//!
//! Whoever closes it ends the game at once: no message, no record of a crash, only a log which stops, which looks just like a crash of
//! the driver. So the log says it.

/// From now on the log tells when the console is closed under the game. Once, at the start.
#[cfg(windows)]
#[allow(unsafe_code, reason = "Windows tells this only to a function given to it")]
pub fn watch() {
    use windows_sys::Win32::System::Console::{CTRL_CLOSE_EVENT, SetConsoleCtrlHandler};
    use windows_sys::core::BOOL;

    // on a thread of its own, made by Windows; the process ends when it returns
    unsafe extern "system" fn told(event: u32) -> BOOL {
        let what = match event {
            CTRL_CLOSE_EVENT => "the console window of the game was closed",
            _ => "the game was stopped from its console",
        };
        tracing::warn!(event, "{what}, which ends it at once");
        // not dealt with: it goes on as without this function
        0
    }

    // SAFETY: `told` is a function of the kind asked for, and it is there as long as the process.
    if unsafe { SetConsoleCtrlHandler(Some(told), 1) } == 0 {
        tracing::warn!(
            "the end of the console can't be watched: {}",
            std::io::Error::last_os_error()
        );
    }
}

/// Elsewhere the end of a terminal is a signal, which leaves its own trace.
#[cfg(not(windows))]
pub fn watch() {}
