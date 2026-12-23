// SPDX-License-Identifier: MPL-2.0
//! What a crash leaves behind, in words.

use std::path::Path;

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::Scrubber;
use crate::store::read_json;
use crate::text::Result;

const NOTE: &str = "crash.json";
/// The most of the message and of the trace which is kept.
const LONGEST: usize = 100_000;
/// The largest file of a crash of the original read.
const LIMIT: u64 = 4 << 20;

/// A crash. Nothing personal is in it, so it can be shown and given on as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrashNote {
    /// When, in seconds since 1970; 0 if unknown.
    pub at: u64,
    /// The version of the program.
    pub build: String,
    /// What the program said of it.
    pub message: String,
    /// Where in the program.
    pub place: String,
    /// The way there.
    pub trace: String,
}

fn short(text: &str) -> String {
    text.chars().take(LONGEST).collect()
}

/// From now on a panic of this process is written down in the folder of logs before it goes its usual way. For the game, once
/// at its start.
pub fn install_crash_hook(logs: UserDir, build: String) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let text = payload.downcast_ref::<&str>().map(|text| (*text).to_owned());
        let message = text
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let place = info.location().map(ToString::to_string).unwrap_or_default();
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        note(&logs, &build, &message, &place, &trace);
        before(info);
    }));
}

/// Writes a crash down. If even that fails, there is nobody left to tell.
fn note(logs: &UserDir, build: &str, message: &str, place: &str, trace: &str) {
    let scrubber = Scrubber::of_this_computer();
    let note = CrashNote {
        at: crate::date::now(),
        build: build.to_owned(),
        message: scrubber.clean(&short(message)),
        place: scrubber.clean(place),
        trace: scrubber.clean(&short(trace)),
    };
    let _ = crate::store::write_json(logs, NOTE, &note);
}

/// The last crash since a moment: of RuSzyna from the folder of logs, or of the original from its folder.
pub fn last_crash(logs: &UserDir, classic: Option<&Path>, since: u64) -> Result<Option<CrashNote>> {
    // a damaged note is as good as none
    let own: Option<CrashNote> = read_json(logs, NOTE).ok().flatten();
    let newest = own
        .into_iter()
        .chain(classic.and_then(of_classic))
        .filter(|note| note.at >= since);
    Ok(newest.max_by_key(|note| note.at))
}

/// The newest report the original has made: `crashdumps/crash_<day>_<time>_<id>/crash.json` (eu07.crash/1).
fn of_classic(game: &Path) -> Option<CrashNote> {
    let folders = std::fs::read_dir(game.join("crashdumps")).ok()?.flatten();
    let file = folders
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("crash_"))
        // the names begin with the moment
        .max_by_key(std::fs::DirEntry::file_name)?
        .path()
        .join("crash.json");
    let data = std::fs::metadata(&file).ok().filter(|data| data.len() <= LIMIT)?;
    let json: Json = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
    let text = |place: &str| match json.pointer(place) {
        Some(Json::String(text)) => short(text),
        Some(Json::Null) | None => String::new(),
        Some(other) => short(&other.to_string()),
    };
    let scrubber = Scrubber::of_this_computer();
    let joined = |parts: &[String]| {
        parts
            .iter()
            .filter(|part| !part.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some(CrashNote {
        at: data.modified().map(crate::date::seconds).unwrap_or(0),
        build: joined(&[text("/build/git_sha"), text("/build/version")]),
        message: scrubber.clean(&joined(&[text("/exception/name"), text("/exception/code")])),
        place: scrubber.clean(&joined(&[text("/exception/module"), text("/exception/offset")])),
        trace: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crashes_of_both_games() {
        let folder = tempfile::tempdir().unwrap();
        let logs = UserDir::open(&folder.path().join("logs"), &[]).unwrap();
        let game = folder.path().join("game");
        assert_eq!(last_crash(&logs, Some(&game), 0).unwrap(), None);
        for (name, code) in [
            ("crash_2026-01-02_10-00-00_a", "0xC0000005"),
            ("crash_2025-01-02_10-00-00_b", "0x1"),
        ] {
            let place = game.join("crashdumps").join(name);
            std::fs::create_dir_all(&place).unwrap();
            let text = format!(
                r#"{{"schema":"eu07.crash/1","build":{{"git_sha":"d289"}},
                "exception":{{"code":"{code}","name":"access violation","module":"driver.dll","offset":16}}}}"#
            );
            std::fs::write(place.join("crash.json"), text).unwrap();
        }
        let crash = last_crash(&logs, Some(&game), 0).unwrap().unwrap();
        assert_eq!(
            (crash.message.as_str(), crash.place.as_str()),
            ("access violation 0xC0000005", "driver.dll 16")
        );
        assert_eq!(last_crash(&logs, Some(&game), u64::MAX).unwrap(), None);

        let home = std::env::var("USERPROFILE")
            .or(std::env::var("HOME"))
            .unwrap_or_default();
        note(&logs, "0.1", &format!("no file {home}/x"), "a.rs:1", "");
        let crash = last_crash(&logs, None, 0).unwrap().unwrap();
        assert_eq!(
            (crash.message.as_str(), crash.place.as_str()),
            ("no file %HOME%/x", "a.rs:1")
        );
        logs.write(NOTE, b"{").unwrap();
        assert_eq!(last_crash(&logs, None, 0).unwrap(), None);
    }
}
