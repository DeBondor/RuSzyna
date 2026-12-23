// SPDX-License-Identifier: MPL-2.0
//! Files the scripts write: how far a vehicle has gone, the book of a locomotive. They come here instead of into the
//! folder of the game, are read by the scripts from here, and lie in a folder of the player's between two games.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rsz_vfs::{UserDir, VfsPath};

use crate::content::inside;

/// The longest file a script may keep.
pub(crate) const LONGEST: usize = 64 << 10;
/// The most files, those of earlier games included as far as they are read.
const MOST_FILES: usize = 512;
/// What a script may call a file which it writes.
const EXTENSIONS: [&str; 7] = ["cfg", "csv", "dat", "ini", "json", "log", "txt"];
/// The folder the scripts take for that of the player's data (`APPDATA`).
const PLAYER: &str = "player";

#[derive(Debug, Default)]
struct Known {
    /// What there is under a path; nothing when it is known that there is no such file.
    files: HashMap<String, Option<Vec<u8>>>,
    /// Those which aren't on the disk yet.
    changed: Vec<String>,
}

/// What the scripts have written.
#[derive(Debug)]
pub struct KeptFiles {
    folder: Option<UserDir>,
    known: Mutex<Known>,
}

impl KeptFiles {
    /// Keeps them only as long as the game runs.
    pub fn in_memory() -> Self {
        Self {
            folder: None,
            known: Mutex::default(),
        }
    }

    /// Keeps them in a folder of the player's.
    pub fn in_folder(folder: UserDir) -> Self {
        Self {
            folder: Some(folder),
            known: Mutex::default(),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a script may have a file or folder there.
    pub(crate) fn is_place(path: &VfsPath) -> bool {
        let key = path.key();
        key == PLAYER
            || key
                .split_once('/')
                .is_some_and(|(top, _)| matches!(top, PLAYER | "dynamic" | "scripts" | "python"))
    }

    fn is_file(path: &VfsPath) -> bool {
        Self::is_place(path)
            && path
                .extension()
                .is_some_and(|extension| EXTENSIONS.contains(&extension))
    }

    /// Takes a file of a script. An error says why not.
    pub(crate) fn keep(&self, path: &str, content: Vec<u8>) -> Result<(), &'static str> {
        let path = inside(path)
            .filter(Self::is_file)
            .ok_or("a screen must not write there")?;
        if content.len() > LONGEST {
            return Err("it is too long");
        }
        let mut known = self.known();
        if !known.files.contains_key(path.key()) && known.files.len() >= MOST_FILES {
            return Err("there are too many files");
        }
        let old = known.files.insert(path.key().to_owned(), Some(content));
        if old.is_none_or(|old| known.files.get(path.key()) != Some(&old))
            && !known.changed.iter().any(|name| name == path.key())
        {
            known.changed.push(path.key().to_owned());
        }
        Ok(())
    }

    fn with<R>(&self, path: &VfsPath, take: impl FnOnce(&Vec<u8>) -> R) -> Option<R> {
        if !Self::is_file(path) {
            return None;
        }
        let mut known = self.known();
        if !known.files.contains_key(path.key()) {
            let folder = self.folder.as_ref()?;
            if known.files.len() >= MOST_FILES {
                return None;
            }
            let content = folder.read(path.key(), LONGEST as u64).ok();
            known.files.insert(path.key().to_owned(), content);
        }
        known.files.get(path.key())?.as_ref().map(take)
    }

    pub(crate) fn read(&self, path: &VfsPath) -> Option<Vec<u8>> {
        self.with(path, Clone::clone)
    }

    pub(crate) fn size(&self, path: &VfsPath) -> Option<u64> {
        self.with(path, |content| content.len() as u64)
    }

    /// The names of what is kept in a folder.
    pub(crate) fn names(&self, folder: &VfsPath) -> Vec<String> {
        if !Self::is_place(folder) {
            return Vec::new();
        }
        let mut names: Vec<String> = match &self.folder {
            Some(disk) => disk
                .list(folder.key())
                .into_iter()
                .flatten()
                .map(|entry| entry.name)
                .collect(),
            None => Vec::new(),
        };
        let known = self.known();
        let within = known
            .files
            .iter()
            .filter(|(_, content)| content.is_some())
            .filter_map(|(path, _)| {
                path.strip_prefix(folder.key())?
                    .strip_prefix('/')?
                    .split('/')
                    .next()
                    .map(str::to_owned)
            });
        names.extend(within);
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Writes what has changed to the disk. An error of the disk is told once, and the file stays in memory.
    pub(crate) fn save(&self) -> Vec<String> {
        let Some(folder) = &self.folder else {
            return Vec::new();
        };
        let changed = {
            let mut known = self.known();
            let changed = std::mem::take(&mut known.changed);
            changed
                .into_iter()
                .filter_map(|path| Some((known.files.get(&path)?.clone()?, path)))
                .collect::<Vec<_>>()
        };
        changed
            .into_iter()
            .filter_map(|(content, path)| folder.write(&path, &content).err().map(|error| error.to_string()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> VfsPath {
        inside(text).unwrap()
    }

    #[test]
    fn files_come_back_in_the_next_game() {
        let folder = crate::tests::folder();
        let open = || KeptFiles::in_folder(UserDir::open(folder.path(), &[]).unwrap());
        let kept = open();
        kept.keep("./dynamic/PKP/ep09/kilometry/a_przebieg.txt", b"7".to_vec())
            .unwrap();
        kept.keep("player/MaSzyna/book.json", b"{}".to_vec()).unwrap();
        assert_eq!(kept.save(), Vec::<String>::new());

        let kept = open();
        assert_eq!(
            kept.read(&path("dynamic/pkp/ep09/kilometry/a_przebieg.txt"))
                .as_deref(),
            Some(b"7".as_slice())
        );
        assert_eq!(
            kept.names(&path("dynamic/pkp/ep09/kilometry")),
            ["a_przebieg.txt"]
        );
        assert_eq!(kept.names(&path("player")), ["maszyna"]);
        assert_eq!(kept.read(&path("player/maszyna/other.json")), None);
    }

    #[test]
    fn programs_and_foreign_places_are_not_kept() {
        let kept = KeptFiles::in_memory();
        for name in [
            "scripts/led_util.py",
            "dynamic/a/run.bat",
            "dynamic/a/none",
            "eu07.ini",
            "../x.txt",
            "textures/x.txt",
            "C:/x.txt",
            "player.txt",
        ] {
            assert!(kept.keep(name, vec![1]).is_err(), "{name}");
        }
    }

    #[test]
    fn a_script_can_not_fill_the_memory() {
        let kept = KeptFiles::in_memory();
        assert!(kept.keep("dynamic/a.txt", vec![0; LONGEST + 1]).is_err());
        for number in 0..MOST_FILES {
            kept.keep(&format!("dynamic/{number}.txt"), vec![1]).unwrap();
        }
        assert!(kept.keep("dynamic/more.txt", vec![1]).is_err());
        kept.keep("dynamic/7.txt", vec![2]).unwrap();
        assert_eq!(kept.read(&path("dynamic/7.txt")), Some(vec![2]));
    }

    #[test]
    fn only_what_has_changed_goes_to_the_disk() {
        let folder = crate::tests::folder();
        let kept = KeptFiles::in_folder(UserDir::open(folder.path(), &[]).unwrap());
        kept.keep("dynamic/a.txt", b"1".to_vec()).unwrap();
        kept.save();
        let place = folder.path().join("dynamic/a.txt");
        std::fs::remove_file(&place).unwrap();
        kept.keep("dynamic/a.txt", b"1".to_vec()).unwrap();
        kept.save();
        assert!(!place.exists());
        kept.keep("dynamic/a.txt", b"2".to_vec()).unwrap();
        kept.save();
        assert_eq!(std::fs::read(&place).unwrap(), b"2");
    }
}
