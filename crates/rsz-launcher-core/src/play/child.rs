// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): starter/eu07_starter.cpp
//! A game which runs, and what became of it.

use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::Prepared;
use crate::classic::explain_exit;
use crate::folders::Folders;
use crate::run::{CrashNote, SafeMode, last_crash, review, safe_mode};
use crate::text::{Level, Message, Notice, Result, say};

/// A game which ends sooner than this hasn't started at all, whatever it says.
const TOO_SOON: Duration = Duration::from_secs(10);
/// How often the game is looked at.
const PAUSE: Duration = Duration::from_millis(200);

/// Which game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Game {
    Ruszyna,
    Classic,
}

/// A game which was started. Dropping it leaves the game alone.
#[derive(Debug)]
pub struct Running {
    child: Child,
    game: Game,
    began: u64,
    since: Instant,
}

/// What became of a game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ended {
    /// When it began, in seconds since 1970.
    pub began: u64,
    /// How long it ran.
    pub seconds: u64,
    /// The number it ended with, if any. 0 says that all went well.
    pub code: Option<i32>,
    /// It didn't end as it should.
    pub failed: bool,
    /// What happened and what can be done about it, in order of importance.
    pub notices: Vec<Notice>,
    /// What the game itself wrote down about its crash.
    pub crash: Option<CrashNote>,
    /// The safe mode to offer for the next start.
    pub safe_mode: SafeMode,
}

fn start(program: &Path, folder: Option<&Path>, prepared: &Prepared, game: Game) -> Result<Running> {
    let is_windows_program = program
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    let mut command = if is_windows_program && !cfg!(windows) {
        let mut wine = Command::new("wine");
        wine.arg(program);
        wine
    } else {
        Command::new(program)
    };
    command
        .args(&prepared.args)
        .envs(prepared.variables.iter().map(|(name, value)| (name, value)));
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    if game == Game::Ruszyna {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // one built for tests would open a terminal, and whoever closes that ends the game
        command.creation_flags(CREATE_NO_WINDOW);
    }
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    let child = command.spawn().map_err(|error| {
        if is_windows_program && !cfg!(windows) && error.kind() == std::io::ErrorKind::NotFound {
            say!("play.no_wine")
        } else {
            say!("play.not_started", path = program.display(), reason = error)
        }
    })?;
    Ok(Running {
        child,
        game,
        began: crate::date::now(),
        since: Instant::now(),
    })
}

/// Starts RuSzyna.
pub fn start_ruszyna(program: &Path, prepared: &Prepared) -> Result<Running> {
    start(program, None, prepared, Game::Ruszyna)
}

/// Starts the original. It looks for its files in the folder it is started in.
pub fn start_classic(game: &Path, prepared: &Prepared) -> Result<Running> {
    let program = prepared
        .program
        .as_deref()
        .ok_or_else(|| say!("play.no_classic", path = game.display()))?;
    start(program, Some(game), prepared, Game::Classic)
}

impl Running {
    /// The number of its process.
    pub fn process(&self) -> u32 {
        self.child.id()
    }

    /// Waits for the end of the game. `go_on` is asked all the time; when it says no, the game runs on and nobody waits.
    pub fn wait(
        mut self,
        folders: &Folders,
        classic: Option<&Path>,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Result<Option<Ended>> {
        loop {
            let status = self
                .child
                .try_wait()
                .map_err(|error| say!("play.lost", reason = error))?;
            if let Some(status) = status {
                return self.ended(status, folders, classic).map(Some);
            }
            if !go_on() {
                return Ok(None);
            }
            std::thread::sleep(PAUSE);
        }
    }

    fn ended(self, status: ExitStatus, folders: &Folders, classic: Option<&Path>) -> Result<Ended> {
        let ran = self.since.elapsed();
        let logs = folders.logs()?;
        // the mark tells of a failure also when the number doesn't
        let left = if self.game == Game::Ruszyna {
            review(&logs)?.is_some()
        } else {
            false
        };
        let wrong = judge(status.code(), left, self.game == Game::Classic && ran < TOO_SOON);
        let mut ended = Ended {
            began: self.began,
            seconds: ran.as_secs(),
            code: status.code(),
            failed: wrong.is_some(),
            safe_mode: if self.game == Game::Ruszyna {
                safe_mode(&logs)
            } else {
                SafeMode::Off
            },
            ..Ended::default()
        };
        let Some(message) = wrong else {
            return Ok(ended);
        };
        ended.notices.push(Notice {
            level: Level::Fault,
            message,
        });
        // the clocks of the disk and of the system may differ a little
        ended.crash = last_crash(&logs, classic, self.began.saturating_sub(2))?;
        if self.game == Game::Classic && ran < TOO_SOON {
            ended.safe_mode = SafeMode::Low;
        }
        if ended.safe_mode != SafeMode::Off {
            ended.notices.push(Notice {
                level: Level::Note,
                message: say!("play.try_safe_mode"),
            });
        }
        Ok(ended)
    }
}

/// What went wrong with a game which ended with this number, if anything did. `left` says that it left its mark behind,
/// `too_soon` that it hardly ran at all.
fn judge(code: Option<i32>, left: bool, too_soon: bool) -> Option<Message> {
    let explained = match code {
        Some(code) => explain_exit(code),
        // on Linux a program ended by a signal has no number
        None => Some(say!("exit.killed")),
    };
    explained
        .or_else(|| left.then(|| say!("play.died")))
        .or_else(|| too_soon.then(|| say!("play.too_soon")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_became_of_it() {
        let key = |code, left, too_soon| judge(code, left, too_soon).map(|message| message.key);
        assert_eq!(key(Some(0), false, false), None);
        assert_eq!(key(Some(0), false, true).as_deref(), Some("play.too_soon"));
        assert_eq!(key(Some(0), true, false).as_deref(), Some("play.died"));
        assert_eq!(
            key(Some(0xC000_0135_u32 as i32), true, true).as_deref(),
            Some("exit.library_missing")
        );
        // somebody closed it with Ctrl+C
        assert_eq!(key(Some(130), false, false), None);
        assert_eq!(key(None, false, false).as_deref(), Some("exit.killed"));
    }
}
