// SPDX-License-Identifier: MPL-2.0
//! The console of the game, on Windows.
//!
//! The game for players has none of its own (`main.rs`), but it joins the terminal it is started from, for what it says there. One built
//! for tests always has one. Whoever closes it ends the game at once: no message, no record of a crash, only a log which stops, which looks just like a crash of
//! the driver. So the log says it.

/// Lets the words of the game be seen in the terminal it was started from. Without one, or when they go to a file or another program,
/// nothing changes. The first thing of all, before anything is said.
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "Windows has no other way to the terminal of another program"
)]
pub fn join() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };

    // SAFETY: neither takes anything but a number, and no other thread runs yet
    unsafe {
        let output = GetStdHandle(STD_OUTPUT_HANDLE);
        if output.is_null() || output == INVALID_HANDLE_VALUE {
            // it fails when whoever started the game has no terminal, and that is well
            let _is_joined = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Every program is in its terminal already.
#[cfg(not(windows))]
pub fn join() {}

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
