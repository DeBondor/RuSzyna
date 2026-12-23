// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/crashdump.cpp (the parts of crash.json)
//! The report of a crash: all which may help to find its reason, and nothing personal.
//!
//! It is kept on this computer and never sent by any program. The player sees the whole text, and may write it into a file to
//! give to whoever helps: that is the consent. Each report has an id short enough to be said, and a signature which is the same
//! for the same crash, whoever had it.

use std::fmt::Write;

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use super::{CrashNote, RunMark, Scrubber};
use crate::profile::Program;
use crate::store::{read_json, write_json};
use crate::text::{Result, say};

/// The folder of the reports in that of the logs.
const FOLDER: &str = "crashes";
/// How many are kept.
const KEPT: usize = 20;
/// How many lines of the end of the log are in one, as in the original.
const LINES: usize = 200;
/// The most lines with errors.
const ERRORS: usize = 50;
/// Digits and letters nobody mistakes for one another.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A report.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrashReport {
    /// What to call it, as `RSZ-7K3FQ-9QX2M`.
    pub id: String,
    /// The same for the same crash: what a hundred reports are sorted by.
    pub signature: String,
    /// When it was found, in seconds since 1970.
    pub at: u64,
    /// Which game it was.
    pub program: Program,
    /// The mark the run left: its version, how far it got, the graphics card, the scenery, the safe mode.
    pub mark: RunMark,
    /// How long it ran, in seconds, if the launcher saw its end.
    pub seconds: Option<u64>,
    /// The number it ended with. A crash in a driver is known by it alone.
    pub code: Option<i32>,
    /// What the number means, in English.
    pub meaning: String,
    /// What the program itself wrote down.
    pub note: Option<CrashNote>,
    /// The computer, line by line.
    pub hardware: Vec<String>,
    /// The settings which differ from the usual, as they stand in the file.
    pub settings: String,
    /// The lines of the log which tell of errors.
    pub errors: Vec<String>,
    /// The end of the log.
    pub log: Vec<String>,
}

/// Letters of a hash.
fn letters(hash: &blake3::Hash, count: usize) -> String {
    let letter = |byte: &u8| char::from(LETTERS[usize::from(byte % 32)]);
    hash.as_bytes().iter().take(count).map(letter).collect()
}

fn last(lines: &mut Vec<String>, count: usize) {
    let excess = lines.len().saturating_sub(count);
    lines.drain(..excess);
}

/// Where in the program, without the path of whoever built it.
fn place(text: &str) -> &str {
    text.rsplit(['/', '\\']).next().unwrap_or(text)
}

impl CrashReport {
    /// Gives it its names and takes out what is personal: also the name of the player.
    fn finished(mut self, player: &str) -> Self {
        let scrubber = Scrubber::of_this_computer().also(player);
        let clean = |text: &mut String| *text = scrubber.clean(text);
        [&mut self.meaning, &mut self.settings]
            .into_iter()
            .chain([
                &mut self.mark.renderer,
                &mut self.mark.scenery,
                &mut self.mark.build,
            ])
            .chain(&mut self.hardware)
            .chain(&mut self.errors)
            .chain(&mut self.log)
            .for_each(clean);
        if let Some(note) = &mut self.note {
            [
                &mut note.build,
                &mut note.message,
                &mut note.place,
                &mut note.trace,
            ]
            .into_iter()
            .for_each(clean);
        }
        self.errors.truncate(ERRORS);
        last(&mut self.log, LINES);
        let what = match &self.note {
            // names and numbers differ from one crash to the next
            Some(note) => format!("{}\n{}", rsz_check::shape(&note.message), place(&note.place)),
            None => format!("{:?} {:?}", self.code, self.mark.phase),
        };
        self.signature = letters(&blake3::hash(format!("{:?}\n{what}", self.program).as_bytes()), 8);
        let seed = format!(
            "{} {} {} {}",
            self.mark.id, self.mark.started, self.at, self.signature
        );
        let id = letters(&blake3::hash(seed.as_bytes()), 10);
        self.id = format!("RSZ-{}-{}", &id[..5], &id[5..]);
        self
    }

    /// Keeps the report in the folder of logs. `player` is the name of the profile, which is taken out of it.
    pub fn keep(self, logs: &UserDir, player: &str) -> Result<Self> {
        let report = self.finished(player);
        let folder = logs.subfolder(FOLDER)?;
        write_json(&folder, &format!("{}.json", report.id), &report)?;
        for old in crash_reports(logs)?.iter().skip(KEPT) {
            folder.remove_file(&format!("{}.json", old.id))?;
        }
        Ok(report)
    }

    /// The whole of it as a text, for the player to read and to give on.
    pub fn text(&self) -> String {
        let mut out = String::new();
        // writing into a text doesn't fail
        let _ = writeln!(out, "Crash report {} (signature {})", self.id, self.signature);
        let game = match self.program {
            Program::Ruszyna => "RuSzyna",
            Program::Classic => "MaSzyna",
        };
        let build = match &self.note {
            Some(note) if self.mark.build.is_empty() => &note.build,
            _ => &self.mark.build,
        };
        let _ = writeln!(out, "{game} {build}, found {} UTC", crate::date::stamp(self.at));
        let mark = &self.mark;
        if self.program == Program::Ruszyna {
            let _ = writeln!(
                out,
                "begun {} UTC, reached {:?}, safe mode {}",
                crate::date::stamp(mark.started),
                mark.phase,
                mark.safe_mode.word()
            );
        }
        for (name, value) in [("scenery", &mark.scenery), ("renderer", &mark.renderer)] {
            if !value.is_empty() {
                let _ = writeln!(out, "{name}: {value}");
            }
        }
        if let Some(seconds) = self.seconds {
            let _ = writeln!(out, "ran for {seconds} s");
        }
        if let Some(code) = self.code {
            let _ = writeln!(out, "ended with {code} (0x{:08X}) {}", code as u32, self.meaning);
        }
        if let Some(note) = &self.note {
            let _ = writeln!(
                out,
                "\n== Crash ==\n{}\nat {}\n{}",
                note.message, note.place, note.trace
            );
        }
        let _ = writeln!(out, "\n== Computer ==\n{}", self.hardware.join("\n"));
        if !self.settings.trim().is_empty() {
            let _ = writeln!(
                out,
                "\n== Settings which differ from the usual ==\n{}",
                self.settings.trim_end()
            );
        }
        if !self.errors.is_empty() {
            let _ = writeln!(out, "\n== Errors in the log ==\n{}", self.errors.join("\n"));
        }
        if !self.log.is_empty() {
            let _ = writeln!(out, "\n== The end of the log ==\n{}", self.log.join("\n"));
        }
        out
    }
}

/// The reports which are kept, the newest first.
pub fn crash_reports(logs: &UserDir) -> Result<Vec<CrashReport>> {
    let folder = logs.subfolder(FOLDER)?;
    let mut reports: Vec<CrashReport> = folder
        .list("")?
        .into_iter()
        .filter(|entry| !entry.is_folder)
        // one which can't be read is no use to anybody, and one under another name isn't ours
        .filter_map(|entry| {
            let report: CrashReport = read_json(&folder, &entry.name).ok()??;
            (entry.name == format!("{}.json", report.id)).then_some(report)
        })
        .collect();
    reports.sort_by(|one, other| other.at.cmp(&one.at).then_with(|| one.id.cmp(&other.id)));
    Ok(reports)
}

/// A report by its id.
pub fn crash_report(logs: &UserDir, id: &str) -> Result<CrashReport> {
    let found = crash_reports(logs)?
        .into_iter()
        .find(|report| report.id.eq_ignore_ascii_case(id.trim()));
    Ok(found.ok_or_else(|| say!("crash.none", id = id))?)
}

/// Deletes a report, or with `None` all of them.
pub fn remove_crash_reports(logs: &UserDir, id: Option<&str>) -> Result<()> {
    let folder = logs.subfolder(FOLDER)?;
    let gone = match id {
        Some(id) => vec![crash_report(logs, id)?],
        None => crash_reports(logs)?,
    };
    for report in gone {
        folder.remove_file(&format!("{}.json", report.id))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::Phase;

    fn logs() -> (tempfile::TempDir, UserDir) {
        let folder = tempfile::tempdir().unwrap();
        let logs = UserDir::open(&folder.path().join("logs"), &[]).unwrap();
        (folder, logs)
    }

    fn crash(at: u64, message: &str) -> CrashReport {
        CrashReport {
            at,
            mark: RunMark {
                phase: Phase::Loading,
                scenery: "td.scn".to_owned(),
                ..RunMark::default()
            },
            note: Some(CrashNote {
                message: message.to_owned(),
                place: r"C:\Users\builder\src\a.rs:7:1".to_owned(),
                ..CrashNote::default()
            }),
            ..CrashReport::default()
        }
    }

    #[test]
    fn a_report_is_kept_found_and_forgotten() {
        let (_folder, logs) = logs();
        let first = crash(10, "index 7 of \"td\"").keep(&logs, "").unwrap();
        let second = crash(20, "index 12 of \"l053\"").keep(&logs, "").unwrap();
        let other = crash(30, "no texture").keep(&logs, "").unwrap();
        assert!(
            first.id.starts_with("RSZ-") && first.id.len() == 15,
            "{}",
            first.id
        );
        // the same crash with other numbers
        assert_eq!(first.signature, second.signature);
        assert_ne!(first.signature, other.signature);
        assert_ne!(first.id, second.id);
        let ids: Vec<String> = crash_reports(&logs)
            .unwrap()
            .into_iter()
            .map(|one| one.id)
            .collect();
        assert_eq!(ids, [&*other.id, &second.id, &first.id]);
        assert_eq!(crash_report(&logs, &first.id.to_lowercase()).unwrap(), first);
        remove_crash_reports(&logs, Some(&first.id)).unwrap();
        for id in [&*first.id, "../run", ""] {
            assert_eq!(crash_report(&logs, id).unwrap_err().message.key, "crash.none");
        }
        remove_crash_reports(&logs, None).unwrap();
        assert!(crash_reports(&logs).unwrap().is_empty());
    }

    #[test]
    fn only_the_last_ones_stay() {
        let (_folder, logs) = logs();
        for at in 0..KEPT as u64 + 3 {
            crash(at, "x").keep(&logs, "").unwrap();
        }
        let all = crash_reports(&logs).unwrap();
        assert_eq!((all.len(), all[0].at), (KEPT, KEPT as u64 + 2));
    }

    #[test]
    fn a_crash_of_a_driver_has_only_its_number() {
        let (_folder, logs) = logs();
        let report = CrashReport {
            code: Some(0xC000_0005_u32 as i32),
            meaning: "wrong memory".to_owned(),
            note: None,
            ..crash(1, "")
        };
        let text = report.keep(&logs, "").unwrap().text();
        assert!(
            text.contains("(0xC0000005) wrong memory") && text.contains("reached Loading"),
            "{text}"
        );
    }

    #[test]
    fn nothing_personal_is_in_it() {
        let (_folder, logs) = logs();
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| "/home/somebody".to_owned());
        let personal = format!("open {home}/x for Maszynista_7 from 192.0.2.7");
        let mut report = crash(1, &personal);
        report.log = (0..1000).map(|number| format!("{number} {personal}")).collect();
        report.errors = vec![personal.clone()];
        report.settings = personal.clone();
        report.mark.scenery = personal.clone();
        report.hardware = vec![personal];
        let report = report.keep(&logs, "Maszynista_7").unwrap();
        let kept = serde_json::to_string(&report).unwrap() + &report.text();
        for gone in [&*home, "Maszynista_7", "192.0.2.7", "builder"] {
            assert!(!kept.contains(gone), "{gone} is in {kept}");
        }
        assert_eq!((report.log.len(), &report.log[LINES - 1][..4]), (LINES, "999 "));
    }
}
