// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/sessionstate.cpp, utilities/sessionstate.h
//! The mark of a run: written when a game starts, rewritten at each phase, removed when it ends as it should.
//!
//! A mark whose process is gone tells of a run which crashed or was killed, and how far it had got. When it never came to its
//! first picture, the next start is offered in the safe mode, a stronger one after each failure.
//!
//! The original removes its mark at the first picture. Here it stays to the end, so a crash later on is noticed as well; the
//! phase tells one from the other.

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use crate::store::{read_json, write_json};
use crate::text::Result;

const MARK: &str = "run.json";
const FAILED: &str = "failed_runs.json";
const RENDERER: &str = "renderer.txt";
/// How many failed runs are remembered.
const REMEMBERED: usize = 20;

/// How far a run has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// The program begins.
    #[default]
    Startup,
    /// The graphics card is made ready.
    Graphics,
    /// The scenery is read.
    Loading,
    /// The first picture is drawn.
    FirstFrame,
    /// The player plays.
    Running,
}

/// What of the game is left out so that it starts at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafeMode {
    /// Nothing.
    #[default]
    Off,
    /// Low settings.
    Low,
    /// The lowest settings, and everything prepared for the graphics card is made again.
    Lowest,
    /// As before, and without add-ons.
    WithoutAddons,
}

impl SafeMode {
    const ALL: [Self; 4] = [Self::Off, Self::Low, Self::Lowest, Self::WithoutAddons];

    /// The word for it on the command line.
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Lowest => "lowest",
            Self::WithoutAddons => "without_addons",
        }
    }
}

impl std::str::FromStr for SafeMode {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let found = Self::ALL.into_iter().find(|level| level.word() == text);
        found.ok_or_else(|| format!("expected off, low, lowest or without_addons, found `{text}`"))
    }
}

/// The mark of a run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunMark {
    /// Tells the run from others.
    pub id: String,
    /// The number of the process.
    pub process: u32,
    /// When it began, in seconds since 1970.
    pub started: u64,
    /// The version of the program.
    pub build: String,
    /// How far it has got.
    pub phase: Phase,
    /// The graphics card and what draws with it.
    pub renderer: String,
    /// What was loaded.
    pub scenery: String,
    /// What was left out.
    pub safe_mode: SafeMode,
}

impl RunMark {
    /// Marks the beginning of a run of this process. `logs` is [`Folders::logs`](crate::folders::Folders::logs).
    pub fn begin(logs: &UserDir, build: &str, scenery: &str, safe_mode: SafeMode) -> Result<Self> {
        // a mark left behind would be lost with the new one
        review(logs)?;
        let (process, started) = (std::process::id(), crate::date::now());
        let seed = format!("{process} {started} {:?}", std::time::Instant::now());
        let mark = Self {
            id: blake3::hash(seed.as_bytes())
                .to_hex()
                .as_str()
                .chars()
                .take(12)
                .collect(),
            process,
            started,
            build: build.to_owned(),
            scenery: scenery.to_owned(),
            safe_mode,
            ..Self::default()
        };
        write_json(logs, MARK, &mark)?;
        Ok(mark)
    }

    /// Notes that the run has got further. After the first picture the failures before are forgotten.
    pub fn enter(&mut self, logs: &UserDir, phase: Phase) -> Result<()> {
        // back from a menu the first picture was drawn long ago
        if phase <= self.phase {
            return Ok(());
        }
        self.phase = phase;
        if phase >= Phase::FirstFrame {
            forget_failures(logs)?;
        }
        write_json(logs, MARK, self)
    }

    /// Notes what draws the pictures. It is remembered beyond the run: see [`last_renderer`].
    pub fn set_renderer(&mut self, logs: &UserDir, renderer: &str) -> Result<()> {
        self.renderer = renderer.to_owned();
        logs.write(RENDERER, renderer.as_bytes())?;
        write_json(logs, MARK, self)
    }

    /// The run ends as it should.
    pub fn end(self, logs: &UserDir) -> Result<()> {
        if logs.exists(MARK) {
            logs.remove_file(MARK)?;
        }
        Ok(())
    }
}

/// A run which didn't end as it should.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FailedRun {
    /// The mark it left.
    pub mark: RunMark,
    /// When it was found, in seconds since 1970.
    pub found: u64,
}

impl FailedRun {
    /// Whether it never came to its first picture.
    pub fn failed_to_start(&self) -> bool {
        self.mark.phase < Phase::FirstFrame
    }
}

/// What drew the pictures of the last run, as [`RunMark::set_renderer`] was told.
pub fn last_renderer(logs: &UserDir) -> Option<String> {
    let text = crate::store::read_text(logs, RENDERER).ok()??;
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// Looks for the mark of a run which is gone. It is put to the failed ones and given. Nothing while the game still runs.
pub fn review(logs: &UserDir) -> Result<Option<FailedRun>> {
    let mark: RunMark = match read_json(logs, MARK) {
        Ok(None) => return Ok(None),
        Ok(Some(mark)) => mark,
        // cut short by the crash: that much is known
        Err(_) => RunMark::default(),
    };
    if mark.process != 0 && crate::system::is_running(mark.process, mark.started) {
        return Ok(None);
    }
    let failed = FailedRun {
        mark,
        found: crate::date::now(),
    };
    let mut all = failed_runs(logs);
    all.push(failed.clone());
    let excess = all.len().saturating_sub(REMEMBERED);
    all.drain(..excess);
    write_json(logs, FAILED, &all)?;
    logs.remove_file(MARK)?;
    Ok(Some(failed))
}

/// Whether a game of this player runs now.
pub fn is_playing(logs: &UserDir) -> bool {
    let mark = read_json::<RunMark>(logs, MARK).ok().flatten();
    mark.is_some_and(|mark| crate::system::is_running(mark.process, mark.started))
}

/// The failed runs since the last good start, the oldest first.
pub fn failed_runs(logs: &UserDir) -> Vec<FailedRun> {
    read_json(logs, FAILED).ok().flatten().unwrap_or_default()
}

/// Begins to count from nothing.
pub fn forget_failures(logs: &UserDir) -> Result<()> {
    if logs.exists(FAILED) {
        logs.remove_file(FAILED)?;
    }
    Ok(())
}

/// The safe mode to offer for the next start: a stronger one after each start which failed.
pub fn safe_mode(logs: &UserDir) -> SafeMode {
    match failed_runs(logs)
        .iter()
        .rev()
        .take_while(|run| run.failed_to_start())
        .count()
    {
        0 => SafeMode::Off,
        1 => SafeMode::Low,
        2 => SafeMode::Lowest,
        _ => SafeMode::WithoutAddons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logs() -> (tempfile::TempDir, UserDir) {
        let folder = tempfile::tempdir().unwrap();
        let logs = UserDir::open(&folder.path().join("logs"), &[]).unwrap();
        (folder, logs)
    }

    /// tests/unit/test_sessionstate.cpp
    #[test]
    fn a_run_which_ends_well_leaves_nothing() {
        let (_folder, logs) = logs();
        let mut mark = RunMark::begin(&logs, "0.1", "td.scn", SafeMode::Low).unwrap();
        let read = || read_json::<RunMark>(&logs, MARK).unwrap();
        assert_eq!(read(), Some(mark.clone()));
        mark.enter(&logs, Phase::Loading).unwrap();
        assert_eq!(read().unwrap().phase, Phase::Loading);
        assert_eq!(last_renderer(&logs), None);
        mark.set_renderer(&logs, "a card (Vulkan)").unwrap();
        mark.enter(&logs, Phase::Running).unwrap();
        mark.enter(&logs, Phase::FirstFrame).unwrap();
        assert_eq!(read().unwrap().phase, Phase::Running);
        // it still runs: this very process
        assert_eq!(review(&logs).unwrap(), None);
        mark.end(&logs).unwrap();
        assert_eq!((read(), review(&logs).unwrap()), (None, None));
        assert_eq!(last_renderer(&logs).as_deref(), Some("a card (Vulkan)"));
        assert_eq!(safe_mode(&logs), SafeMode::Off);
    }

    #[test]
    fn a_failed_start_asks_for_the_safe_mode() {
        let (_folder, logs) = logs();
        let gone = |phase| {
            // the number of this process, but of long ago: somebody else had it
            let mark = RunMark {
                process: std::process::id(),
                started: 1000,
                phase,
                ..RunMark::default()
            };
            write_json(&logs, MARK, &mark).unwrap();
            review(&logs).unwrap().unwrap()
        };
        assert!(gone(Phase::Graphics).failed_to_start());
        assert_eq!(safe_mode(&logs), SafeMode::Low);
        gone(Phase::Startup);
        gone(Phase::Loading);
        gone(Phase::Loading);
        assert_eq!(
            (safe_mode(&logs), failed_runs(&logs).len()),
            (SafeMode::WithoutAddons, 4)
        );
        // a crash in the middle of a drive has nothing to do with the start
        assert!(!gone(Phase::Running).failed_to_start());
        assert_eq!(safe_mode(&logs), SafeMode::Off);
        let mut mark = RunMark::begin(&logs, "", "", SafeMode::Off).unwrap();
        mark.enter(&logs, Phase::FirstFrame).unwrap();
        assert!(failed_runs(&logs).is_empty());
        // half a mark
        logs.write(MARK, b"{\"id\":").unwrap();
        assert!(review(&logs).unwrap().unwrap().failed_to_start());
    }
}
