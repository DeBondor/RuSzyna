// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/blackboxrecorder.cpp (scenery_stem, open)
//! The names of the recordings, and how many of them are kept.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// The local time of the player, which only the system knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    /// The year.
    pub year: u16,
    /// 1 to 12.
    pub month: u8,
    /// 1 to 31.
    pub day: u8,
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
    /// 0 to 60.
    pub second: u8,
}

impl LocalTime {
    /// The local time of this computer right now.
    pub fn now() -> Self {
        use chrono::{Datelike, Timelike};
        let now = chrono::Local::now();
        Self {
            year: now.year().clamp(0, i32::from(u16::MAX)) as u16,
            month: now.month() as u8,
            day: now.day() as u8,
            hour: now.hour() as u8,
            minute: now.minute() as u8,
            second: now.second() as u8,
        }
    }
}

/// As the information at the beginning of a recording has it.
impl fmt::Display for LocalTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } = self;
        write!(
            f,
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}"
        )
    }
}

const EXTENSION: &str = ".blackbox";
/// `_YYYY-MM-DD_HH-MM-SS`, with `0` for any digit.
const STAMP: &str = "_0000-00-00_00-00-00";

/// The file of the scenario without the `$` of the starter, the folders and the extension, fit for the name of a file.
pub fn scenery_stem(scenery: &str) -> String {
    let name = scenery.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = match name.rfind('.') {
        Some(dot) if dot > 0 => name.get(..dot).unwrap_or(name),
        _ => name,
    };
    let stem = stem.strip_prefix('$').unwrap_or(stem);
    if stem.is_empty() {
        return "scenery".to_owned();
    }
    // the original replaces each byte which is no letter of ASCII; a letter of two bytes is one sign here
    stem.chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || letter == '-' {
                letter
            } else {
                '_'
            }
        })
        .take(100)
        .collect()
}

/// The name of a recording, as today's tools look for it.
pub fn file_name(scenery: &str, started: LocalTime) -> String {
    let LocalTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    } = started;
    format!(
        "{}_{year:04}-{month:02}-{day:02}_{hour:02}-{minute:02}-{second:02}{EXTENSION}",
        scenery_stem(scenery)
    )
}

/// The time in the name of a recording, by which they are put in order.
fn stamp(name: &str) -> Option<&str> {
    let rest = name.strip_suffix(EXTENSION)?;
    let stamp = rest.get(rest.len().checked_sub(STAMP.len())?..)?;
    let fits = |(letter, pattern): (char, char)| {
        if pattern == '0' {
            letter.is_ascii_digit()
        } else {
            letter == pattern
        }
    };
    stamp.chars().zip(STAMP.chars()).all(fits).then_some(stamp)
}

/// How many recordings are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keep {
    /// No more than so many.
    pub files: usize,
    /// No more bytes than this together.
    pub bytes: u64,
}

impl Default for Keep {
    /// The last fifty, and two gigabytes at most.
    fn default() -> Self {
        Self {
            files: 50,
            bytes: 2 << 30,
        }
    }
}

/// Removes the oldest recordings of the folder until the rest is within the limits, and gives those it removed. Only files
/// with the name of a recording are touched, and the newest one always stays. The folder has to be one of RuSzyna's own.
pub fn prune(folder: &Path, keep: Keep) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(stamp) = name.to_str().and_then(stamp) else {
            continue;
        };
        let about = entry.metadata()?;
        if about.is_file() {
            found.push((stamp.to_owned(), entry.path(), about.len()));
        }
    }
    found.sort();
    let mut bytes = 0_u64;
    let mut removed = Vec::new();
    for (place, (_, path, size)) in found.into_iter().rev().enumerate() {
        bytes = bytes.saturating_add(size);
        if place > 0 && (place >= keep.files || bytes > keep.bytes) {
            std::fs::remove_file(&path)?;
            removed.push(path);
        }
    }
    Ok(removed)
}
