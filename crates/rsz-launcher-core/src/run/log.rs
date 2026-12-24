// SPDX-License-Identifier: MPL-2.0
//! The log of a run: written by the game, read by the launcher.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use rsz_text::decode;
use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use super::Scrubber;
use crate::system::Hardware;
use crate::system::drivers::{Asked, DriverList};
use crate::text::Result;

const LOG: &str = "game.log";
/// How many logs of earlier runs are kept.
const KEPT: usize = 4;
/// The most a run may write: a fault repeated in every step mustn't fill the disk.
const MOST: u64 = 64 << 20;
/// The most of the end of a log which is read.
const END: u64 = 1 << 20;
/// The most lines given.
const LINES: usize = 5000;

/// The log of the run which goes on. The logs of the runs before are kept as `game.1.log` and so on.
#[derive(Debug)]
pub struct LogFile {
    file: File,
    left: u64,
}

impl LogFile {
    /// Begins a log in the folder of logs. The computer is described in it, and what the list of bad drivers says of its cards.
    pub fn begin(logs: &UserDir) -> Result<Self> {
        let log = Self::empty(logs)?;
        // the system takes some tenths of a second to tell, which the start of the game needn't wait for. All goes to the end of the file
        // in whole blocks, whoever writes; a log without it is still a log
        let logs = logs.clone();
        std::thread::spawn(move || {
            let text = about_the_computer();
            logs.append(LOG)
                .ok()
                .map(|mut file| file.write_all(text.as_bytes()))
        });
        Ok(log)
    }

    fn empty(logs: &UserDir) -> Result<Self> {
        let name = |number: usize| {
            if number == 0 {
                LOG.to_owned()
            } else {
                format!("game.{number}.log")
            }
        };
        for number in (0..KEPT).rev() {
            if logs.exists(&name(number)) {
                let (from, to) = (logs.disk_path(&name(number))?, logs.disk_path(&name(number + 1))?);
                // a log somebody holds open stays where it is, and the new one goes behind it
                let _ = std::fs::rename(from, to);
            }
        }
        Ok(Self {
            file: logs.append(LOG)?,
            left: MOST,
        })
    }
}

/// The computer, and what the list of bad drivers says of its cards.
fn about_the_computer() -> String {
    let hardware = Hardware::of_this_computer();
    let list = DriverList::own();
    let of_cards = hardware
        .cards
        .iter()
        .flat_map(|card| list.lines(&card.name, Asked::of(card)));
    let lines = hardware.lines().into_iter().chain(of_cards);
    lines.map(|line| line + "\n").collect()
}

/// What is over the limit is thrown away, and said once.
impl Write for LogFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Ok(bytes.len());
        }
        self.file.write_all(bytes)?;
        self.left = self.left.saturating_sub(bytes.len() as u64);
        if self.left == 0 {
            self.file
                .write_all(b"\nThe log is full. Nothing more is written.\n")?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// The end of a log, without personal data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastLog {
    /// When it was written last, in seconds since 1970.
    pub at: u64,
    /// The lines, the last ones if there are many.
    pub lines: Vec<String>,
    /// The lines which tell of errors.
    pub errors: Vec<String>,
}

fn read_end(path: &Path) -> Option<(u64, Vec<String>)> {
    let mut file = File::open(path).ok()?;
    let data = file.metadata().ok()?;
    let from = data.len().saturating_sub(END);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(END).read_to_end(&mut bytes).ok()?;
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => decode(error.as_bytes()).into(),
    };
    let scrubber = Scrubber::of_this_computer();
    let mut lines: Vec<&str> = text.lines().skip(usize::from(from > 0)).collect();
    let excess = lines.len().saturating_sub(LINES);
    lines.drain(..excess);
    Some((
        data.modified().map(crate::date::seconds).unwrap_or(0),
        lines.iter().map(|line| scrubber.clean(line)).collect(),
    ))
}

/// The log of the last run of RuSzyna.
pub fn last_log(logs: &UserDir) -> Option<LastLog> {
    let (at, lines) = read_end(&logs.disk_path(LOG).ok()?)?;
    // as the usual writers of logs in Rust mark them
    let is_error = |line: &&String| {
        line.split_whitespace().take(3).any(|word| word == "ERROR") || line.contains("panicked at")
    };
    Some(LastLog {
        at,
        errors: lines.iter().filter(is_error).cloned().collect(),
        lines,
    })
}

/// The log of the last run of the original, which writes its errors into a file of their own.
pub fn last_classic_log(game: &Path) -> Option<LastLog> {
    let (at, lines) = read_end(&game.join("log.txt"))?;
    let errors = read_end(&game.join("errors.txt")).filter(|(written, _)| written.abs_diff(at) < 24 * 3600);
    Some(LastLog {
        at,
        lines,
        errors: errors.map(|(_, lines)| lines).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_of_a_few_runs_are_kept() {
        let folder = tempfile::tempdir().unwrap();
        let logs = UserDir::open(&folder.path().join("logs"), &[]).unwrap();
        assert_eq!(last_log(&logs), None);
        for run in 0..KEPT + 3 {
            let mut log = LogFile::empty(&logs).unwrap();
            writeln!(
                log,
                "2026-12-22T10:00:00Z ERROR run {run}\nno ERRORS here to speak of"
            )
            .unwrap();
        }
        assert_eq!(logs.list("").unwrap().len(), KEPT + 1);
        let last = last_log(&logs).unwrap();
        assert_eq!(last.lines.len(), 2);
        assert_eq!(
            last.errors,
            [format!("2026-12-22T10:00:00Z ERROR run {}", KEPT + 2)]
        );
    }

    #[test]
    fn a_full_log_ends() {
        let folder = tempfile::tempdir().unwrap();
        let logs = UserDir::open(&folder.path().join("logs"), &[]).unwrap();
        let mut log = LogFile::empty(&logs).unwrap();
        log.left = 10;
        for _ in 0..100 {
            log.write_all(b"12345678").unwrap();
        }
        let last = last_log(&logs).unwrap();
        assert_eq!(
            last.lines,
            ["1234567812345678", "The log is full. Nothing more is written."]
        );
    }

    #[test]
    fn the_log_of_the_original() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(last_classic_log(folder.path()), None);
        std::fs::write(
            folder.path().join("log.txt"),
            rsz_text::encode_1250("Wczytywanie\r\nGotowe, żółw\r\n"),
        )
        .unwrap();
        std::fs::write(folder.path().join("errors.txt"), "Bad file: x.t3d\n").unwrap();
        let last = last_classic_log(folder.path()).unwrap();
        assert_eq!(
            (last.lines[1].as_str(), last.errors[0].as_str()),
            ("Gotowe, żółw", "Bad file: x.t3d")
        );
    }

    #[test]
    fn the_computer_is_in_it() {
        let folder = tempfile::tempdir().unwrap();
        let logs = UserDir::open(&folder.path().join("logs"), &[]).unwrap();
        let mut log = LogFile::begin(&logs).unwrap();
        writeln!(log, "INFO begun").unwrap();
        let read = || std::fs::read_to_string(logs.disk_path(LOG).unwrap()).unwrap();
        let since = std::time::Instant::now();
        while !read().contains("hardware: cpu: ") {
            assert!(since.elapsed().as_secs() < 60, "{}", read());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // no line broke into another
        let lines = read();
        assert!(
            lines
                .lines()
                .all(|line| line.starts_with("hardware: ") || line == "INFO begun"),
            "{lines}"
        );
    }
}
