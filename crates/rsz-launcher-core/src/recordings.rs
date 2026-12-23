// SPDX-License-Identifier: MPL-2.0
//! The recordings of the black box: which there are, and how many of them are kept. The game writes them into
//! [`Folders::recordings`](crate::folders::Folders::recordings) with `rsz_record::blackbox::BlackBox`.

use rsz_record::blackbox::{Keep, LocalTime, prune as prune_folder};
use rsz_record::drive::{DriveLog, read_drive};
use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use crate::settings::Settings;
use crate::text::{Result, io_failure, say};

const EXTENSION: &str = ".blackbox";

/// A recording.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingFile {
    /// The name of its file.
    pub name: String,
    /// The scenery, as far as the name of the file has it.
    pub scenery: String,
    /// When it began, as `2026-12-23 07:15` by the clock of the player.
    pub began: String,
    /// Its size.
    pub bytes: u64,
    /// The drive of the log it belongs to.
    pub drive: Option<String>,
}

/// The recordings there are, and what becomes of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingsView {
    /// The recordings, the newest first.
    pub recordings: Vec<RecordingFile>,
    /// How much room they take together.
    pub bytes: u64,
    /// How many are kept at most.
    pub most: usize,
    /// How much room they may take.
    pub most_bytes: u64,
    /// Drives are recorded at all.
    pub enabled: bool,
}

/// The scenery and the time in the name of a recording. `None` for any other file.
pub(crate) fn read_name(name: &str) -> Option<(&str, LocalTime)> {
    let rest = name.strip_suffix(EXTENSION)?;
    let (rest, time) = rest.rsplit_once('_')?;
    let (scenery, day) = rest.rsplit_once('_')?;
    let parts = |text: &str, lengths: [usize; 3]| -> Option<[u16; 3]> {
        let mut parts = text.split('-').zip(lengths).map(|(part, length)| {
            let is_number = part.len() == length && part.bytes().all(|byte| byte.is_ascii_digit());
            is_number.then(|| part.parse::<u16>().ok()).flatten()
        });
        let found = [parts.next()??, parts.next()??, parts.next()??];
        (text.split('-').count() == 3).then_some(found)
    };
    let small = |number: u16| u8::try_from(number).ok();
    let ([year, month, day], [hour, minute, second]) = (parts(day, [4, 2, 2])?, parts(time, [2, 2, 2])?);
    let time = LocalTime {
        year,
        month: small(month)?,
        day: small(day)?,
        hour: small(hour)?,
        minute: small(minute)?,
        second: small(second)?,
    };
    Some((scenery, time))
}

/// How much is kept by the settings of the player.
pub fn keep(settings: &Settings) -> Keep {
    Keep {
        files: settings.general.recordings_kept as usize,
        bytes: u64::from(settings.general.recordings_size) << 20,
    }
}

/// The recordings of the folder, the newest first.
pub fn list(dir: &UserDir) -> Result<Vec<RecordingFile>> {
    let mut found: Vec<(LocalTime, RecordingFile)> = Vec::new();
    for entry in dir.list("")? {
        if let Some((scenery, time)) = read_name(&entry.name).filter(|_| !entry.is_folder) {
            let LocalTime {
                year,
                month,
                day,
                hour,
                minute,
                ..
            } = time;
            let file = RecordingFile {
                scenery: scenery.to_owned(),
                began: format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}"),
                bytes: entry.size,
                drive: None,
                name: entry.name,
            };
            found.push((time, file));
        }
    }
    let key = |time: &LocalTime| {
        let day = (time.year, time.month, time.day);
        (day, time.hour, time.minute, time.second)
    };
    found.sort_by(|one, other| (key(&other.0).cmp(&key(&one.0))).then_with(|| one.1.name.cmp(&other.1.name)));
    Ok(found.into_iter().map(|(_, file)| file).collect())
}

/// Removes the oldest until the rest is within the limits, and gives the names of those which are gone. The newest one always
/// stays, and so does every file which isn't a recording.
pub fn prune(dir: &UserDir, keep: Keep) -> Result<Vec<String>> {
    let gone = prune_folder(dir.root(), keep).map_err(io_failure(dir.root()))?;
    let names = gone.iter().filter_map(|path| path.file_name());
    Ok(names.map(|name| name.to_string_lossy().into_owned()).collect())
}

/// A name which is that of a recording here, so that no other file is ever touched.
fn known<'n>(dir: &UserDir, name: &'n str) -> Result<&'n str> {
    let is_plain = !name.contains(['/', '\\']);
    if is_plain && read_name(name).is_some() && dir.exists(name) {
        Ok(name)
    } else {
        Err(say!("recordings.none", name = name).into())
    }
}

/// Removes a recording.
pub fn remove(dir: &UserDir, name: &str) -> Result<()> {
    Ok(dir.remove_file(known(dir, name)?)?)
}

/// What the player did in a recording. Of a long one this takes some seconds.
pub fn read(dir: &UserDir, name: &str) -> Result<DriveLog> {
    let path = dir.disk_path(known(dir, name)?)?;
    let log = read_drive(&path);
    Ok(log.map_err(|fault| say!("recordings.broken", name = name, reason = fault.to_string()))?)
}

/// Records a drive of so many seconds at 72 km/h, and gives the name of the file.
#[cfg(test)]
pub(crate) fn write_one(dir: &UserDir, seconds: u32) -> String {
    use rsz_core::VehicleId;
    use rsz_core::glam::DVec3;
    use rsz_record::blackbox::{
        BlackBox, CabSample, Driver, Limits, Map, Player, SeenVehicle, Start, Surroundings, TimeOfDay,
    };
    let loco = VehicleId(1);
    let vehicles = [SeenVehicle {
        id: loco,
        name: "loco",
        kind: "fox",
        train: "11",
        length: 16.0,
        width: 3.0,
        category: 1,
        position: DVec3::ZERO,
        heading: 0.0,
        speed_kmh: 72.0,
        driver: Driver::Human,
        couplers: [None; 2],
        coupler_positions: [DVec3::ZERO; 2],
        derailed: None,
        off_track: None,
    }];
    let now = Surroundings {
        time: TimeOfDay::default(),
        player: Player {
            vehicle: Some(loco),
            in_cab: true,
            cab: 1,
        },
        timetable: None,
        vehicles: &vehicles,
        switches: &[],
        signals: &[],
    };
    let start = Start {
        scenery: "td.scn".to_owned(),
        vehicle: "loco".to_owned(),
        version: String::new(),
    };
    let time = LocalTime {
        year: 2026,
        month: 12,
        day: 23,
        hour: 7,
        minute: 15,
        second: 9,
    };
    let mut black_box =
        BlackBox::create(dir.root(), Limits::default(), &start, time, &Map::default(), &now).unwrap();
    for _ in 0..seconds * 10 {
        let due = black_box.advance(0.1);
        if due.cab {
            let sample = CabSample {
                speed_kmh: 72.0,
                driver: Driver::Human,
                ..CabSample::default()
            };
            black_box.recorder().cab(loco, sample);
        }
        if due.look {
            black_box.recorder().look(&now);
        }
    }
    let name = black_box
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    black_box.finish();
    name
}

#[cfg(test)]
mod tests {
    use rsz_record::blackbox::file_name;

    use super::*;

    const TIME: LocalTime = LocalTime {
        year: 2026,
        month: 12,
        day: 23,
        hour: 7,
        minute: 15,
        second: 9,
    };

    fn dir() -> (tempfile::TempDir, UserDir) {
        let folder = tempfile::tempdir().unwrap();
        let dir = UserDir::open(&folder.path().join("recordings"), &[]).unwrap();
        (folder, dir)
    }

    #[test]
    fn names_of_recordings() {
        let name = file_name("td_2/$long_way.scn", TIME);
        assert_eq!(read_name(&name), Some(("long_way", TIME)));
        for wrong in [
            "a.blackbox",
            "a_2026-12-23_07-15.blackbox",
            "a_2026-12-23_07-15-9.blackbox",
            "a_2026-12-23_07-15-09-1.blackbox",
            "a_2026-12-23_07-15-09.txt",
            "2026-12-23_07-15-09.blackbox",
            "a_2026-1x-23_07-15-09.blackbox",
        ] {
            assert_eq!(read_name(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn they_are_listed_and_the_oldest_go() {
        let (_folder, dir) = dir();
        let names: Vec<String> = (1..=4)
            .map(|day| file_name("td.scn", LocalTime { day, ..TIME }))
            .collect();
        for name in &names {
            dir.write(name, &[0; 1000]).unwrap();
        }
        dir.write("notes.txt", b"mine").unwrap();
        let listed = list(&dir).unwrap();
        assert_eq!(listed.len(), 4);
        assert_eq!(
            (&listed[0].name, &*listed[0].began),
            (&names[3], "2026-12-04 07:15")
        );
        assert_eq!((&*listed[0].scenery, listed[0].bytes), ("td", 1000));
        let keep = |files, bytes| Keep { files, bytes };
        assert_eq!(prune(&dir, keep(3, 1 << 20)).unwrap(), [names[0].clone()]);
        assert_eq!(prune(&dir, keep(3, 1500)).unwrap().len(), 2);
        // the last one stays whatever the limits
        assert!(prune(&dir, keep(0, 0)).unwrap().is_empty());
        for wrong in ["notes.txt", "../recordings/notes.txt", &names[0]] {
            assert_eq!(remove(&dir, wrong).unwrap_err().message.key, "recordings.none");
        }
        remove(&dir, &names[3]).unwrap();
        assert!(list(&dir).unwrap().is_empty() && dir.exists("notes.txt"));
    }

    #[test]
    fn one_is_read() {
        let (_folder, dir) = dir();
        let name = write_one(&dir, 60);
        let log = read(&dir, &name).unwrap();
        assert_eq!(log.scenery, "td.scn");
        assert!((log.kilometres - 1.2).abs() < 0.05, "{}", log.kilometres);
        dir.write(&name, b"something else").unwrap();
        assert_eq!(read(&dir, &name).unwrap_err().message.key, "recordings.broken");
    }
}
