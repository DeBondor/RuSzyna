// SPDX-License-Identifier: MPL-2.0
//! The log of the drives. The game adds a line at the end of each drive, the launcher reads them.

use std::io::Write;

use rsz_record::drive::DriveLog;
use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use crate::store::{read_json, read_text};
use crate::text::{Result, io_failure, say};

const FILE: &str = "drives.jsonl";
/// The folder of the whole logs of the drives, each in a file by the id of its drive.
const LOGS: &str = "drives";

/// Which game it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Program {
    /// RuSzyna.
    #[default]
    Ruszyna,
    /// The original, of which only the time is known.
    Classic,
}

/// With whom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// With nobody.
    #[default]
    Alone,
    /// Others came here.
    Host,
    /// At somebody else's.
    Guest,
}

/// The vehicle which was driven.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vehicle {
    /// Its folder in `dynamic/`.
    pub folder: String,
    /// Its definition.
    pub model: String,
    /// Its skin.
    pub skin: Option<String>,
    /// What qualifications are counted by, as `EP07`: see [`Library::series`](crate::library::Library::series).
    pub series: String,
}

/// A stop of the timetable.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stop {
    /// The station.
    pub station: String,
    /// How late the train came, in seconds; less than 0 when it was early.
    pub late: i32,
}

/// What a driver shouldn't do.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mistakes {
    /// Signals at danger which were passed.
    pub signals_passed: u32,
    /// How long the train was too fast, in seconds.
    pub speeding: f64,
    /// Emergency brakings, of the driver or of the train.
    pub emergency_brakings: u32,
    /// Couplings with a hard knock.
    pub hard_couplings: u32,
    /// The train left the rails or was broken.
    pub crashed: bool,
}

/// Mistakes which are known of drives the black box has watched. Those of older logs are 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FurtherMistakes {
    /// Brakings of the train protection, for it wasn't acknowledged in time. The emergency brakings of the other mistakes are
    /// without these.
    pub protection_brakings: u32,
    /// Jolts, which passengers feel.
    pub jolts: u32,
    /// Hard brakings.
    pub hard_brakings: u32,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// A drive.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drive {
    /// Tells it from others. Given when it is added.
    pub id: String,
    /// When it began, in seconds since 1970.
    pub began: u64,
    /// How long it was, in seconds.
    pub seconds: u64,
    /// Which game it was.
    pub program: Program,
    /// With whom.
    pub mode: Mode,
    /// The file of the scenery.
    pub scenery: String,
    /// The train, by its timetable or its number.
    pub train: String,
    /// The vehicle, if there was one.
    pub vehicle: Option<Vehicle>,
    /// How far. Nothing when it isn't known.
    pub kilometres: Option<f64>,
    /// The stops.
    pub stops: Vec<Stop>,
    /// What went wrong.
    pub mistakes: Mistakes,
    /// What else went wrong.
    #[serde(skip_serializing_if = "is_default")]
    pub further: FurtherMistakes,
    /// The file of its recording, which may be gone by now: see [`recordings`](crate::recordings).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording: Option<String>,
}

/// All drives, the oldest first.
#[derive(Clone, Debug)]
pub struct Drives {
    dir: UserDir,
}

impl Drives {
    /// The log in the folder of the profile.
    pub fn open(dir: UserDir) -> Self {
        Self { dir }
    }

    /// Reads them all. Lines which can't be read are passed over.
    pub fn list(&self) -> Result<Vec<Drive>> {
        let text = read_text(&self.dir, FILE)?.unwrap_or_default();
        Ok(text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .map(sane)
            .collect())
    }

    /// Adds a drive and gives its id.
    pub fn add(&self, drive: &Drive) -> Result<String> {
        let seed = serde_json::to_string(drive).unwrap_or_default();
        let hash = blake3::hash(format!("{seed}{:?}", std::time::Instant::now()).as_bytes()).to_hex();
        let id = hash.get(..12).unwrap_or_default().to_owned();
        let line = serde_json::to_string(&Drive {
            id: id.clone(),
            ..sane(drive.clone())
        })
        .unwrap_or_default();
        // a line cut short by a loss of power mustn't take this one with it
        let cut = read_text(&self.dir, FILE)?.is_some_and(|text| !text.is_empty() && !text.ends_with('\n'));
        let mut file = self.dir.append(FILE)?;
        let text = format!("{}{line}\n", if cut { "\n" } else { "" });
        let place = self.dir.disk_path(FILE)?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_data())
            .map_err(io_failure(&place))?;
        Ok(id)
    }

    /// Adds a drive with its whole log, from which a report can be made later on, also when its recording is gone.
    /// See [`Drive::of_log`].
    pub fn add_watched(&self, drive: &Drive, log: &DriveLog) -> Result<String> {
        let id = self.add(drive)?;
        let text = serde_json::to_vec(log).unwrap_or_default();
        self.dir.subfolder(LOGS)?.write(&format!("{id}.json"), &text)?;
        Ok(id)
    }

    /// The whole log of a drive, if it was kept.
    pub fn log(&self, id: &str) -> Result<Option<DriveLog>> {
        // the ids are given here, so anything else can only lead astray
        if id.is_empty() || !id.bytes().all(|letter| letter.is_ascii_alphanumeric()) {
            return Ok(None);
        }
        read_json(&self.dir.subfolder(LOGS)?, &format!("{id}.json"))
    }

    /// Forgets one drive, or with `None` all of them.
    pub fn remove(&self, id: Option<&str>) -> Result<()> {
        let logs = self.dir.subfolder(LOGS)?;
        for entry in logs.list("")? {
            if id.is_none_or(|id| entry.name.strip_suffix(".json") == Some(id)) && !entry.is_folder {
                logs.remove_file(&entry.name)?;
            }
        }
        let Some(text) = read_text(&self.dir, FILE)? else {
            return Ok(());
        };
        let Some(id) = id else {
            return Ok(self.dir.remove_file(FILE)?);
        };
        let is_it = |line: &&str| serde_json::from_str::<Drive>(line).is_ok_and(|drive| drive.id == id);
        if !text.lines().any(|line| is_it(&line)) {
            return Err(say!("profile.no_drive", id = id).into());
        }
        let left: String = text
            .lines()
            .filter(|line| !is_it(line))
            .flat_map(|line| [line, "\n"])
            .collect();
        Ok(self.dir.write(FILE, left.as_bytes())?)
    }
}

/// Numbers from a file which make no sense would spoil every sum.
fn sane(mut drive: Drive) -> Drive {
    drive.kilometres = drive
        .kilometres
        .filter(|length| length.is_finite() && (0.0..100_000.0).contains(length));
    if !drive.mistakes.speeding.is_finite() || drive.mistakes.speeding < 0.0 {
        drive.mistakes.speeding = 0.0;
    }
    drive.seconds = drive.seconds.min(100 * 86_400);
    drive
}
