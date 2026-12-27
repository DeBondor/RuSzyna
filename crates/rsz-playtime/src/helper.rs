// SPDX-License-Identifier: MPL-2.0
//! The process which speaks to Steam. It has no window, reads nothing of the player and sends nothing: it is only there.
#![allow(
    unsafe_code,
    reason = "the library of Steam can only be called as C, and is kept out of the game for it"
)]

use std::ffi::{c_int, c_void};
use std::io::Read;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use libloading::Library;

use crate::place;

/// It ended because its standard input did.
pub const ENDED: u8 = 0;
/// Steam didn't take it: nobody is signed in, or the game isn't theirs.
pub const REFUSED: u8 = 3;
/// Steam is being closed.
pub const CLOSED: u8 = 4;

/// So often is listened to Steam.
const LISTEN: Duration = Duration::from_secs(1);
/// What Steam says when it is being closed (`SteamShutdown_t`).
const SHUTDOWN: c_int = 704;

/// Tells Steam that the game named by `SteamAppId` in the environment is played, until the standard input ends. Gives the code to
/// leave with: [`ENDED`], [`REFUSED`] or [`CLOSED`].
pub fn run() -> u8 {
    let Some(steam) = place::running() else {
        return REFUSED;
    };
    let Some(line) = Line::open(&steam.library) else {
        return REFUSED;
    };
    let (ends, ended) = channel::<()>();
    std::thread::spawn(move || {
        let mut piece = [0_u8; 64];
        while std::io::stdin().read(&mut piece).is_ok_and(|read| read > 0) {}
        drop(ends);
    });
    line.hold(&ended)
}

/// A word from Steam, as it writes it. Linux packs it more tightly, and writes less.
#[repr(C)]
struct Word {
    user: c_int,
    kind: c_int,
    data: *const c_void,
    length: c_int,
}

type CreatePipe = unsafe extern "C" fn() -> c_int;
type Connect = unsafe extern "C" fn(c_int) -> c_int;
type Listen = unsafe extern "C" fn(c_int, *mut Word) -> bool;
type Forget = unsafe extern "C" fn(c_int);
type ReleaseUser = unsafe extern "C" fn(c_int, c_int);
type ReleasePipe = unsafe extern "C" fn(c_int) -> bool;

/// The line to Steam.
struct Line {
    pipe: c_int,
    user: c_int,
    listen: Listen,
    forget: Forget,
    release_user: ReleaseUser,
    release_pipe: ReleasePipe,
}

impl Line {
    fn open(path: &Path) -> Option<Self> {
        // it has threads of its own, which outlive every line, so it is never let go of
        let library: &'static Library = Box::leak(Box::new(load(path)?));
        // SAFETY: these are the functions the library has exported by these names for its games for many years, with these arguments. It
        // stays loaded until the process ends.
        let line = unsafe {
            let create_pipe = *library.get::<CreatePipe>(b"Steam_CreateSteamPipe\0").ok()?;
            let connect = *library.get::<Connect>(b"Steam_ConnectToGlobalUser\0").ok()?;
            let listen = *library.get::<Listen>(b"Steam_BGetCallback\0").ok()?;
            let forget = *library.get::<Forget>(b"Steam_FreeLastCallback\0").ok()?;
            let release_user = *library.get::<ReleaseUser>(b"Steam_ReleaseUser\0").ok()?;
            let release_pipe = *library.get::<ReleasePipe>(b"Steam_BReleaseSteamPipe\0").ok()?;
            let pipe = create_pipe();
            if pipe == 0 {
                return None;
            }
            Self {
                pipe,
                user: connect(pipe),
                listen,
                forget,
                release_user,
                release_pipe,
            }
        };
        (line.user != 0).then_some(line)
    }

    /// Stays until told to leave, or until Steam closes.
    fn hold(&self, ended: &Receiver<()>) -> u8 {
        loop {
            // what Steam says is thrown away, or it would gather there for hours
            while let Some(kind) = self.next() {
                if kind == SHUTDOWN {
                    return CLOSED;
                }
            }
            match ended.recv_timeout(LISTEN) {
                Err(RecvTimeoutError::Timeout) => {}
                _ => return ENDED,
            }
        }
    }

    /// The kind of the next word from Steam.
    fn next(&self) -> Option<c_int> {
        let mut word = Word {
            user: 0,
            kind: 0,
            data: std::ptr::null(),
            length: 0,
        };
        // SAFETY: the pipe is open, `word` has the form Steam writes and lives through the call. What it points to is never read, and Steam
        // gets it back at once.
        unsafe {
            if !(self.listen)(self.pipe, &raw mut word) {
                return None;
            }
            (self.forget)(self.pipe);
        }
        Some(word.kind)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        // SAFETY: both are open, and nothing uses them after this
        unsafe {
            if self.user != 0 {
                (self.release_user)(self.pipe, self.user);
            }
            (self.release_pipe)(self.pipe);
        }
    }
}

#[cfg(windows)]
fn load(path: &Path) -> Option<Library> {
    use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library as Loaded};
    // SAFETY: it is the library Steam names for its games. It looks for its own ones in its folder, not in ours.
    let loaded = unsafe { Loaded::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH) };
    loaded.ok().map(Library::from)
}

#[cfg(not(windows))]
fn load(path: &Path) -> Option<Library> {
    // SAFETY: it is the library Steam puts there for its games
    unsafe { Library::new(path) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_no_library_of_steam_is_refused() {
        assert!(Line::open(Path::new("there-is-none")).is_none());
        // a library, but none of Steam
        #[cfg(windows)]
        assert!(Line::open(Path::new(r"C:\Windows\System32\version.dll")).is_none());
    }
}
