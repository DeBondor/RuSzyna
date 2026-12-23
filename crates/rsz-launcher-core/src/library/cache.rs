// SPDX-License-Identifier: MPL-2.0
//! What was read of a file is kept until the file changes, so that the second start reads next to nothing.

use std::collections::HashMap;
use std::path::PathBuf;

use rayon::prelude::*;
use rsz_vfs::{FileStamp, UserDir, VfsFile};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The largest cache read.
const LIMIT: u64 = 512 << 20;

/// What was read of one file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Kept<T> {
    /// Where the file is on the disk. The path of the game wouldn't do: another layer may have the same one.
    place: PathBuf,
    stamp: FileStampCopy,
    pub value: T,
}

impl<T> Kept<T> {
    /// Where the file is on the disk.
    pub fn place(&self) -> &std::path::Path {
        &self.place
    }
}

/// [`FileStamp`] in a form which can be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FileStampCopy {
    size: u64,
    /// Nanoseconds since 1970.
    modified: Option<u64>,
}

impl From<FileStamp> for FileStampCopy {
    fn from(stamp: FileStamp) -> Self {
        let since = stamp
            .modified
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
        Self {
            size: stamp.size,
            modified: since.and_then(|since| u64::try_from(since.as_nanos()).ok()),
        }
    }
}

/// How much had to be read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Work {
    pub files: usize,
    pub read: usize,
    pub gone: usize,
}

impl Work {
    pub fn add(&mut self, other: Work) {
        self.files += other.files;
        self.read += other.read;
        self.gone += other.gone;
    }

    pub fn changed(self) -> bool {
        self.read > 0 || self.gone > 0
    }
}

/// Gives the value of every file, by the lowercase path in the game: the kept one while the file is the same, and a new one
/// from `read` otherwise. Files which can't be opened are left out. Works on all processors.
pub(super) fn bring_up_to_date<T: Send + Sync>(
    kept: Vec<Kept<T>>,
    files: &[VfsFile],
    read: impl Fn(&VfsFile) -> Option<T> + Sync,
) -> (HashMap<String, Kept<T>>, Work) {
    let kept: HashMap<PathBuf, Kept<T>> = kept.into_iter().map(|one| (one.place.clone(), one)).collect();
    // each one is taken out by its own file only, so that nothing is copied
    let kept: HashMap<PathBuf, std::sync::Mutex<Option<Kept<T>>>> = kept
        .into_iter()
        .map(|(place, one)| (place, std::sync::Mutex::new(Some(one))))
        .collect();
    let found: Vec<(String, Kept<T>, bool)> = files
        .par_iter()
        .filter_map(|file| {
            let place = file.disk_path();
            let stamp = FileStampCopy::from(file.stamp().ok()?);
            let old = kept.get(&place).and_then(|one| one.lock().ok()?.take());
            let key = file.path().key().to_owned();
            match old {
                Some(old) if old.stamp == stamp && stamp.modified.is_some() => Some((key, old, false)),
                _ => Some((
                    key,
                    Kept {
                        value: read(file)?,
                        place,
                        stamp,
                    },
                    true,
                )),
            }
        })
        .collect();
    let read = found.iter().filter(|(_, _, read)| *read).count();
    let work = Work {
        files: found.len(),
        read,
        gone: kept
            .values()
            .filter(|one| one.lock().is_ok_and(|one| one.is_some()))
            .count(),
    };
    (found.into_iter().map(|(key, one, _)| (key, one)).collect(), work)
}

/// Reads a cache. One which is broken, foreign or of another version counts as none.
pub(super) fn load<T: DeserializeOwned>(dir: &UserDir, name: &str, magic: &str) -> Option<T> {
    let bytes = dir.read(name, LIMIT).ok()?;
    let rest = bytes.strip_prefix(magic.as_bytes())?;
    let (hash, rest) = rest.split_at_checked(32)?;
    // postcard trusts what it reads to be of the right type, so it gets only what was written here
    (blake3::hash(rest).as_bytes() == hash).then(|| postcard::from_bytes(rest).ok())?
}

/// Writes a cache. When it can't be written the next start is slower and nothing more, so nobody is told.
pub(super) fn store<T: Serialize>(dir: &UserDir, name: &str, magic: &str, value: &T) -> bool {
    let Ok(bytes) = postcard::to_stdvec(value) else {
        return false;
    };
    let hash = blake3::hash(&bytes);
    let whole = [magic.as_bytes(), hash.as_bytes(), &bytes].concat();
    dir.write(name, &whole).is_ok()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use rsz_vfs::{Layer, LayerSource, Vfs};

    use super::*;

    #[test]
    fn only_what_changed_is_read() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c"] {
            fs::write(folder.path().join(name), name).unwrap();
        }
        let view = || {
            let layer = Layer::scan(LayerSource::installation(folder.path())).unwrap();
            Vfs::new(vec![Arc::new(layer)]).unwrap()
        };
        let files = |vfs: &Vfs| vfs.files_in("").unwrap().collect::<Vec<_>>();
        let read = |file: &VfsFile| Some(String::from_utf8(file.read().unwrap()).unwrap());
        let (first, work) = bring_up_to_date(Vec::new(), &files(&view()), read);
        assert_eq!(
            work,
            Work {
                files: 3,
                read: 3,
                gone: 0
            }
        );
        fs::write(folder.path().join("b"), "longer").unwrap();
        fs::remove_file(folder.path().join("c")).unwrap();
        let (second, work) = bring_up_to_date(first.into_values().collect(), &files(&view()), read);
        assert_eq!(
            work,
            Work {
                files: 2,
                read: 1,
                gone: 1
            }
        );
        assert_eq!(second["b"].value, "longer");
        let (_, work) = bring_up_to_date(second.into_values().collect(), &files(&view()), read);
        assert!(!work.changed());
    }

    #[test]
    fn a_broken_cache_is_none() {
        let folder = tempfile::tempdir().unwrap();
        let dir = UserDir::open(folder.path(), &[]).unwrap();
        assert!(store(&dir, "x", "M1", &vec![1_u32, 2, 3]));
        assert_eq!(load::<Vec<u32>>(&dir, "x", "M1"), Some(vec![1, 2, 3]));
        assert_eq!(load::<Vec<u32>>(&dir, "x", "M2"), None);
        let mut bytes = fs::read(folder.path().join("x")).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(folder.path().join("x"), &bytes).unwrap();
        assert_eq!(load::<Vec<u32>>(&dir, "x", "M1"), None);
        fs::write(folder.path().join("x"), "M1").unwrap();
        assert_eq!(load::<Vec<u32>>(&dir, "x", "M1"), None);
    }
}
