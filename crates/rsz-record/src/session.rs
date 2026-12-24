// SPDX-License-Identifier: MPL-2.0
//! What one drive needs on disk: where its black box goes, the local time it began at, pruning old files, and exporting the
//! training report.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::blackbox::{Keep, LocalTime, prune, scenery_stem};
use crate::drive::DriveLog;
use crate::report::Report;
use crate::text::Language;

/// What a drive keeps in the player's folder: its recording folder, the local time it began at, and its retention limit.
///
/// The game creates one when a drive starts (passing [`Self::folder`] and [`Self::local_time`] into the simulation's
/// recorder), calls [`Self::write_report`] if the player exports a training report, and calls [`Self::finish`] when the drive
/// ends to prune old recordings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveSession {
    folder: Option<PathBuf>,
    keep: Keep,
    local: LocalTime,
    began_unix: u64,
}

impl DriveSession {
    /// Starts a drive right now, using the computer's local clock.
    ///
    /// Pass `None` for `folder` to keep only the in-memory driving log without writing a `.blackbox` file.
    pub fn start(folder: Option<PathBuf>, keep: Keep) -> Self {
        let began_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        Self::at(folder, keep, LocalTime::now(), began_unix)
    }

    /// Starts a drive at an explicit time (for tests).
    pub fn at(folder: Option<PathBuf>, keep: Keep, local: LocalTime, began_unix: u64) -> Self {
        Self {
            folder,
            keep,
            local,
            began_unix,
        }
    }

    /// The folder the black box file goes into, if recording to disk is enabled.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// The local time when the drive began.
    pub fn local_time(&self) -> LocalTime {
        self.local
    }

    /// Seconds since 1970-01-01 00:00 UTC when the drive began.
    pub fn began_unix(&self) -> u64 {
        self.began_unix
    }

    /// Retention limits applied by [`Self::finish`].
    pub fn keep(&self) -> Keep {
        self.keep
    }

    /// Prunes old recordings in the player's recordings folder after a drive ends.
    ///
    /// Returns the paths removed, or an empty list if recording to disk was off or the folder does not exist yet.
    pub fn finish(&self) -> io::Result<Vec<PathBuf>> {
        let Some(folder) = &self.folder else {
            return Ok(Vec::new());
        };
        if !folder.exists() {
            return Ok(Vec::new());
        }
        prune(folder, self.keep)
    }

    /// Default file name for an exported training report HTML file, with no personal data.
    pub fn default_report_name(&self, scenery: &str) -> String {
        let LocalTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } = self.local;
        format!(
            "{}_{year:04}-{month:02}-{day:02}_{hour:02}-{minute:02}-{second:02}.html",
            scenery_stem(scenery)
        )
    }

    /// Renders and writes the training report as a standalone HTML file with no personal data.
    pub fn write_report(
        &self,
        log: &DriveLog,
        to: &Path,
        language: Language,
        signature_lines: bool,
    ) -> io::Result<()> {
        if let Some(parent) = to.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let html = Report {
            log,
            date: Some(self.local),
            language,
            signature_lines,
        }
        .html();
        fs::write(to, html)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blackbox::file_name;

    #[test]
    fn local_time_now_is_sane() {
        let now = LocalTime::now();
        assert!((2020..=2200).contains(&now.year), "{now:?}");
        assert!((1..=12).contains(&now.month), "{now:?}");
        assert!((1..=31).contains(&now.day), "{now:?}");
        assert!(now.hour < 24 && now.minute < 60 && now.second <= 60, "{now:?}");
    }

    #[test]
    fn session_prunes_and_writes_report() {
        let dir = tempfile::tempdir().unwrap();
        let recordings = dir.path().join("recordings");
        fs::create_dir_all(&recordings).unwrap();
        let time = LocalTime {
            year: 2026,
            month: 12,
            day: 24,
            hour: 19,
            minute: 30,
            second: 0,
        };
        for day in 1..=4 {
            let name = file_name("td.scn", LocalTime { day, ..time });
            fs::write(recordings.join(name), [0_u8; 64]).unwrap();
        }
        let session = DriveSession::at(
            Some(recordings.clone()),
            Keep {
                files: 2,
                bytes: 1 << 20,
            },
            time,
            1_798_000_000,
        );
        assert_eq!(
            session.default_report_name("scenery/$td.scn"),
            "td_2026-12-24_19-30-00.html"
        );
        let removed = session.finish().unwrap();
        assert_eq!(removed.len(), 2);

        let report_path = dir
            .path()
            .join("reports")
            .join(session.default_report_name("td.scn"));
        let log = DriveLog {
            scenery: "td.scn".to_owned(),
            ..DriveLog::default()
        };
        session
            .write_report(&log, &report_path, Language::Polish, true)
            .unwrap();
        let html = fs::read_to_string(&report_path).unwrap();
        assert!(html.contains("<html lang=\"pl\">") && html.contains("2026-12-24"));
        assert!(html.contains("Szkolony") && !html.contains("19:30"));

        // memory-only session prunes nothing
        let memory = DriveSession::start(None, Keep::default());
        assert!(memory.finish().unwrap().is_empty());
    }
}
