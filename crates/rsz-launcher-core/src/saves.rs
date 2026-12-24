// SPDX-License-Identifier: MPL-2.0
//! Saved drives. The game writes them, and both the game and the launcher list them, go on with them and delete them.
//!
//! Each drive has a folder of its own in [`Folders::saves`](crate::folders::Folders::saves):
//!
//! | File | |
//! |---|---|
//! | `drive.json` | the [`SaveHeader`], which can be read without the scenery |
//! | `state.bin` | the state, bytes of the game which mean nothing to the launcher |
//! | `picture.png` | a small picture, if there is one |
//! | `overlay/` | the scenario, if the launcher had changed it: its copy in the cache doesn't last |
//!
//! The header is written last. A folder without one is what an interrupted save has left: it is never listed, and goes with the next
//! save. The header knows the size and the sum of the state, so a state which was cut off or spoilt is refused before anybody
//! goes on with it.

use std::path::PathBuf;

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use crate::date::Date;
use crate::play::ClockTime;
use crate::profile::Vehicle;
use crate::store::{files_below, read_json, write_json};
use crate::text::{Level, Notice, Result, say};

/// The format of the header this version writes. A later one with another number is listed and not gone on with.
pub const SAVE_FORMAT: u32 = 1;
const HEADER: &str = "drive.json";
const STATE: &str = "state.bin";
const PICTURE: &str = "picture.png";
const OVERLAY: &str = "overlay";
/// The largest state which is read, as in `rsz-sim`.
const MOST_STATE: u64 = 512 << 20;
/// The largest file of a changed scenario which is copied, as in [`prepare`](crate::play::prepare).
const MOST_SCENARIO: u64 = 256 << 20;
const LONGEST_NAME: usize = 80;

/// How a drive came to be saved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveKind {
    /// The player asked for it. It stays until they delete it.
    #[default]
    ByHand,
    /// The game did it by itself. The oldest go when there are more than the settings allow.
    Automatic,
}

/// What a list shows of a saved drive, and what the game is started with to go on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveHeader {
    /// [`SAVE_FORMAT`] of the version which wrote it. Filled in by [`Saves::write`].
    pub format: u32,
    /// What the player calls it. Empty for one they gave no name.
    pub name: String,
    /// How it came to be saved.
    pub kind: SaveKind,
    /// When it was saved, in seconds since 1970. Without a number [`Saves::write`] takes the time of now.
    pub saved: u64,
    /// The version of the game, for the player.
    pub version: String,
    /// The file of the scenery, as `td.scn`; as `$td.scn` when the launcher had changed it.
    pub scenery: String,
    /// The train, by its timetable or its number.
    pub train: String,
    /// The vehicle the player was in. Nothing on foot.
    pub vehicle: Option<Vehicle>,
    /// The name of that vehicle in the scenery.
    pub vehicle_name: Option<String>,
    /// The time in the drive.
    pub time: Option<ClockTime>,
    /// The day in the drive.
    pub date: Option<Date>,
    /// How long the drive has lasted, in seconds.
    pub seconds: u64,
    /// How far the player has driven.
    pub kilometres: f64,
    /// It was a session with others, whose host the player was.
    pub hosted: bool,
    /// The size of the state in bytes. Filled in by [`Saves::write`].
    pub bytes: u64,
    /// The BLAKE3 sum of the state. Filled in by [`Saves::write`].
    pub sum: String,
}

/// A saved drive in a list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedDrive {
    /// What tells it from others: the name of its folder.
    pub id: String,
    /// What is known of it.
    #[serde(flatten)]
    pub header: SaveHeader,
    /// Its picture.
    pub picture: Option<PathBuf>,
    /// Why one can't go on with it, if so.
    pub fault: Option<Notice>,
}

/// What the game goes on from.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedState {
    /// The header.
    pub header: SaveHeader,
    /// The state, as it was given to [`Saves::write`].
    pub state: Vec<u8>,
    /// The folder to be laid over the game and the add-ons, for a scenario the launcher had changed.
    pub overlay: Option<PathBuf>,
}

/// The saved drives of the player.
#[derive(Clone, Debug)]
pub struct Saves {
    dir: UserDir,
}

impl Saves {
    /// Those in [`Folders::saves`](crate::folders::Folders::saves).
    pub fn open(dir: UserDir) -> Self {
        Self { dir }
    }

    /// All of them, the newest first. One which can't be gone on with says why.
    pub fn list(&self) -> Result<Vec<SavedDrive>> {
        let mut found = Vec::new();
        for entry in self.dir.list("")? {
            if entry.is_folder && self.dir.exists(&format!("{}/{HEADER}", entry.name)) {
                found.push(self.look_at(&entry.name));
            }
        }
        found.sort_by(|one, other| {
            let newest = other.header.saved.cmp(&one.header.saved);
            newest.then_with(|| other.id.cmp(&one.id))
        });
        Ok(found)
    }

    /// One of them.
    pub fn get(&self, id: &str) -> Result<SavedDrive> {
        self.known(id)?;
        Ok(self.look_at(id))
    }

    fn look_at(&self, id: &str) -> SavedDrive {
        let header = read_json::<SaveHeader>(&self.dir, &format!("{id}/{HEADER}"));
        let (header, fault) = match header {
            Ok(Some(header)) => {
                let fault = self.fault(id, &header);
                (header, fault)
            }
            // gone meanwhile
            Ok(None) => (SaveHeader::default(), Some(say!("saves.none", id = id))),
            Err(failure) => (SaveHeader::default(), Some(failure.message)),
        };
        let picture = format!("{id}/{PICTURE}");
        SavedDrive {
            id: id.to_owned(),
            header,
            picture: Some(&picture)
                .filter(|picture| self.dir.exists(picture))
                .and_then(|picture| self.dir.disk_path(picture).ok()),
            fault: fault.map(|message| Notice {
                level: Level::Fault,
                message,
            }),
        }
    }

    /// What a look at the header and the size of the state tells. The sum is only looked at in [`Self::read`].
    fn fault(&self, id: &str, header: &SaveHeader) -> Option<crate::text::Message> {
        if header.format != SAVE_FORMAT {
            return Some(say!("saves.format", version = &header.version));
        }
        let state = self.dir.disk_path(&format!("{id}/{STATE}")).ok();
        let size = state
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|data| data.len());
        (size != Some(header.bytes)).then(|| say!("saves.damaged"))
    }

    /// Saves a drive and gives its id. `picture` is a small PNG, `overlay` the folder the game was started with by `--overlay`.
    pub fn write(
        &self,
        header: SaveHeader,
        state: &[u8],
        picture: Option<&[u8]>,
        overlay: Option<&std::path::Path>,
    ) -> Result<String> {
        self.sweep();
        let saved = match header.saved {
            0 => crate::date::now(),
            saved => saved,
        };
        let id = self.free_id(saved)?;
        let written = self.write_as(&id, SaveHeader { saved, ..header }, state, picture, overlay);
        if written.is_err() {
            // half a drive is of no use, and takes room a full disk hasn't got
            let _ = self.dir.remove_folder(&id);
        }
        written.map(|()| id)
    }

    fn free_id(&self, saved: u64) -> Result<String> {
        let stamp: String = crate::date::stamp(saved)
            .chars()
            .map(|letter| if letter.is_ascii_digit() { letter } else { '-' })
            .collect();
        let names = std::iter::once(stamp.clone()).chain((2..1000).map(|number| format!("{stamp}-{number}")));
        let id = names.into_iter().find(|name| !self.dir.exists(name));
        Ok(id.ok_or_else(|| say!("error.busy"))?)
    }

    fn write_as(
        &self,
        id: &str,
        header: SaveHeader,
        state: &[u8],
        picture: Option<&[u8]>,
        overlay: Option<&std::path::Path>,
    ) -> Result<()> {
        self.dir.write(&format!("{id}/{STATE}"), state)?;
        if let Some(picture) = picture {
            self.dir.write(&format!("{id}/{PICTURE}"), picture)?;
        }
        if let Some(overlay) = overlay {
            let from = UserDir::open(overlay, &[])?;
            for file in files_below(from.root()) {
                let content = from.read(&file, MOST_SCENARIO)?;
                self.dir.write(&format!("{id}/{OVERLAY}/{file}"), &content)?;
            }
        }
        let name: String = header
            .name
            .trim()
            .chars()
            .filter(|letter| !letter.is_control())
            .collect();
        let header = SaveHeader {
            format: SAVE_FORMAT,
            name: name.chars().take(LONGEST_NAME).collect(),
            bytes: state.len() as u64,
            sum: blake3::hash(state).to_hex().to_string(),
            ..header
        };
        write_json(&self.dir, &format!("{id}/{HEADER}"), &header)
    }

    /// Reads all of a drive to go on with it.
    pub fn read(&self, id: &str) -> Result<SavedState> {
        let found = self.get(id)?;
        if let Some(fault) = found.fault {
            return Err(fault.message.into());
        }
        let state = self.dir.read(&format!("{id}/{STATE}"), MOST_STATE)?;
        if blake3::hash(&state).to_hex().as_str() != found.header.sum {
            return Err(say!("saves.damaged").into());
        }
        Ok(SavedState {
            overlay: self.overlay(id)?,
            header: found.header,
            state,
        })
    }

    /// The folder to be laid over the game for this drive, if it has one.
    pub fn overlay(&self, id: &str) -> Result<Option<PathBuf>> {
        self.known(id)?;
        let place = format!("{id}/{OVERLAY}");
        Ok(match self.dir.exists(&place) {
            true => Some(self.dir.disk_path(&place)?),
            false => None,
        })
    }

    /// Gives a drive another name. One which was saved by the game itself is kept from then on.
    pub fn rename(&self, id: &str, name: &str) -> Result<()> {
        let mut found = self.get(id)?;
        if let Some(fault) = found.fault {
            return Err(fault.message.into());
        }
        let name: String = name
            .trim()
            .chars()
            .filter(|letter| !letter.is_control())
            .collect();
        found.header.name = name.chars().take(LONGEST_NAME).collect();
        found.header.kind = SaveKind::ByHand;
        write_json(&self.dir, &format!("{id}/{HEADER}"), &found.header)
    }

    /// Deletes a drive.
    pub fn remove(&self, id: &str) -> Result<()> {
        self.known(id)?;
        // first the header, so that one which is only half gone isn't listed any more
        self.dir.remove_file(&format!("{id}/{HEADER}"))?;
        Ok(self.dir.remove_folder(id)?)
    }

    /// Deletes the oldest automatic ones until `keep` are left, and gives their ids. Those saved by hand stay.
    pub fn prune(&self, keep: usize) -> Result<Vec<String>> {
        let automatic = self.list()?.into_iter().filter(|save| {
            // of one nobody can read it isn't known whose it is
            save.header.kind == SaveKind::Automatic
        });
        let mut gone = Vec::new();
        for save in automatic.skip(keep) {
            self.remove(&save.id)?;
            gone.push(save.id);
        }
        Ok(gone)
    }

    /// Removes what saves which were interrupted have left, but not one another program may be at right now.
    fn sweep(&self) {
        const OLD: std::time::Duration = std::time::Duration::from_secs(3600);
        for entry in self.dir.list("").unwrap_or_default() {
            let old = entry
                .modified
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age > OLD);
            let left = entry.is_folder
                && is_id(&entry.name)
                && !self.dir.exists(&format!("{}/{HEADER}", entry.name));
            if old && left {
                let _ = self.dir.remove_folder(&entry.name);
            }
        }
    }

    /// That there is such a drive. An id is the name of a folder here, and nothing which leads elsewhere.
    fn known(&self, id: &str) -> Result<()> {
        if is_id(id) && self.dir.exists(&format!("{id}/{HEADER}")) {
            Ok(())
        } else {
            Err(say!("saves.none", id = id).into())
        }
    }
}

/// Whether [`Saves::write`] could have given this id.
fn is_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saves() -> (tempfile::TempDir, Saves) {
        let folder = tempfile::tempdir().unwrap();
        let dir = UserDir::open(&folder.path().join("saves"), &[]).unwrap();
        (folder, Saves::open(dir))
    }

    fn header(saved: u64, kind: SaveKind) -> SaveHeader {
        SaveHeader {
            saved,
            kind,
            name: " Before\nthe pass ".to_owned(),
            scenery: "td.scn".to_owned(),
            kilometres: 12.5,
            ..SaveHeader::default()
        }
    }

    #[test]
    fn a_drive_comes_back_as_it_was_saved() {
        let (folder, saves) = saves();
        let overlay = folder.path().join("over");
        std::fs::create_dir_all(overlay.join("scenery")).unwrap();
        std::fs::write(overlay.join("scenery/$td.scn"), "trainset").unwrap();
        let id = saves
            .write(
                header(1_797_990_559, SaveKind::ByHand),
                b"state",
                Some(b"png"),
                Some(&overlay),
            )
            .unwrap();
        let listed = saves.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!((&listed[0].id, &listed[0].fault), (&id, &None));
        assert_eq!(listed[0].header.name, "Beforethe pass");
        assert!(listed[0].picture.as_ref().unwrap().is_file());
        let read = saves.read(&id).unwrap();
        assert_eq!((&*read.state, read.header.kilometres), (&b"state"[..], 12.5));
        let kept = read.overlay.unwrap().join("scenery/$td.scn");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), "trainset");
        saves.remove(&id).unwrap();
        assert!(saves.list().unwrap().is_empty());
        assert_eq!(saves.read(&id).unwrap_err().message.key, "saves.none");
    }

    #[test]
    fn the_newest_is_first_and_only_automatic_ones_go() {
        let (_folder, saves) = saves();
        let mut ids = Vec::new();
        for (saved, kind) in [
            (100, SaveKind::ByHand),
            (200, SaveKind::Automatic),
            (300, SaveKind::Automatic),
            // the same second as the one before
            (300, SaveKind::Automatic),
        ] {
            ids.push(saves.write(header(saved, kind), b"s", None, None).unwrap());
        }
        let listed: Vec<String> = saves.list().unwrap().into_iter().map(|save| save.id).collect();
        assert_eq!(
            listed,
            [ids[3].clone(), ids[2].clone(), ids[1].clone(), ids[0].clone()]
        );
        assert_eq!(saves.prune(1).unwrap(), [ids[2].clone(), ids[1].clone()]);
        // one with a name is no longer the game's to delete
        saves.rename(&ids[3], "Mine").unwrap();
        assert!(saves.prune(0).unwrap().is_empty());
        assert_eq!(saves.list().unwrap().len(), 2);
        assert_eq!(saves.get(&ids[3]).unwrap().header.name, "Mine");
    }

    #[test]
    fn a_damaged_one_says_so() {
        let (_folder, saves) = saves();
        let id = saves
            .write(header(5, SaveKind::ByHand), b"state", None, None)
            .unwrap();
        let key = |saves: &Saves| saves.get(&id).unwrap().fault.map(|fault| fault.message.key);
        // of the same length: only the sum tells
        saves.dir.write(&format!("{id}/{STATE}"), b"stale").unwrap();
        assert_eq!(key(&saves), None);
        assert_eq!(saves.read(&id).unwrap_err().message.key, "saves.damaged");
        saves.dir.write(&format!("{id}/{STATE}"), b"st").unwrap();
        assert_eq!(key(&saves).as_deref(), Some("saves.damaged"));
        saves
            .dir
            .write(&format!("{id}/{HEADER}"), br#"{"format":99,"version":"9.0"}"#)
            .unwrap();
        assert_eq!(key(&saves).as_deref(), Some("saves.format"));
        saves.dir.write(&format!("{id}/{HEADER}"), b"{").unwrap();
        assert_eq!(key(&saves).as_deref(), Some("error.bad_file"));
        // and can still be deleted
        saves.remove(&id).unwrap();
    }

    #[test]
    fn no_id_leads_out_of_the_folder() {
        let (folder, saves) = saves();
        std::fs::write(folder.path().join(HEADER), "{}").unwrap();
        for wrong in ["..", ".", "", "../saves", "a/b", "C:", "2026\\1"] {
            assert_eq!(
                saves.remove(wrong).unwrap_err().message.key,
                "saves.none",
                "{wrong}"
            );
        }
        assert!(folder.path().join(HEADER).is_file());
    }

    #[test]
    fn half_a_save_is_not_listed() {
        let (_folder, saves) = saves();
        saves.dir.write("2026-01-01/state.bin", b"half").unwrap();
        saves.dir.write("notes/drive.txt", b"mine").unwrap();
        assert!(saves.list().unwrap().is_empty());
    }
}
