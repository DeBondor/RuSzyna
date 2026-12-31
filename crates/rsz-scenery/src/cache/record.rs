// SPDX-License-Identifier: MPL-2.0
//! Remembers which files a scenery is read from.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hasher;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_text::{FileBytes, Files};
use serde::{Deserialize, Serialize};
use twox_hash::XxHash3_64;

use super::{CacheError, hash};
use crate::sources::{LargeFile, LargeFiles, Sources};
use crate::world::{FileState, Listing, Packages, When};

/// How much of a file is read at once to compare it.
const BLOCK: usize = 8 * 1024 * 1024;

/// A file which was read, or looked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Source {
    pub path: String,
    /// Its size and its time; `None` if it wasn't there.
    pub state: Option<(u64, Option<u64>)>,
    /// The hash of its content, if it was read whole.
    pub hash: Option<u64>,
}

#[derive(Default)]
struct Seen {
    files: HashMap<String, Source>,
    folders: BTreeMap<String, u64>,
}

type Notes = Arc<Mutex<Seen>>;

fn lock(notes: &Notes) -> MutexGuard<'_, Seen> {
    notes.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Notes what is asked for.
#[derive(Clone)]
struct Notebook<'a> {
    listing: &'a dyn Listing,
    notes: Notes,
}

impl Notebook<'_> {
    fn note(&self, path: &str, hash: Option<u64>) {
        let known = |source: &Source| source.hash.is_some() || hash.is_none();
        let key = path.to_lowercase();
        if lock(&self.notes).files.get(&key).is_some_and(known) {
            return;
        }
        let state = self.listing.state(path).map(|state| (state.size, state.time));
        let source = Source {
            path: path.to_owned(),
            state,
            hash,
        };
        lock(&self.notes).files.insert(key, source);
    }

    fn note_folder(&self, key: String, names: &[String]) {
        lock(&self.notes).folders.insert(key, hash_of_names(names));
    }
}

/// Files which are noted as they are opened.
struct NotedFiles<'a>(&'a dyn Files, Notebook<'a>);

/// The same for files read in parts.
struct NotedLargeFiles<'a>(&'a dyn LargeFiles, Notebook<'a>);

/// Hands on what is asked for, and notes it.
pub(crate) struct Recorder<'a> {
    files: NotedFiles<'a>,
    large: Option<NotedLargeFiles<'a>>,
    packages: Option<When>,
    notebook: Notebook<'a>,
}

impl<'a> Recorder<'a> {
    pub fn new(sources: &Sources<'a>, listing: &'a dyn Listing) -> Self {
        let notebook = Notebook {
            // the packages are looked for in a listing of their own
            listing: sources.packages.map_or(listing, |packages| packages.listing),
            notes: Notes::default(),
        };
        Self {
            files: NotedFiles(sources.files, notebook.clone()),
            large: (sources.large).map(|files| NotedLargeFiles(files, notebook.clone())),
            packages: sources.packages.map(|packages| packages.when),
            notebook,
        }
    }

    /// The same sources, through this.
    pub fn sources(&self) -> Sources<'_> {
        Sources {
            files: &self.files,
            large: self.large.as_ref().map(|files| files as &dyn LargeFiles),
            packages: self.packages.map(|when| Packages {
                listing: &self.notebook,
                when,
            }),
        }
    }

    /// The listing, through this.
    pub fn listing(&self) -> &dyn Listing {
        &self.notebook
    }

    /// Everything noted: the files, and the folders with the hashes of what is in them.
    pub fn take(self) -> (Vec<Source>, Vec<(String, u64)>) {
        let seen = std::mem::take(&mut *lock(&self.notebook.notes));
        let mut files: Vec<Source> = seen.files.into_values().collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        (files, seen.folders.into_iter().collect())
    }
}

fn hash_of_names(names: &[String]) -> u64 {
    let mut names: Vec<&str> = names.iter().map(String::as_str).collect();
    names.sort_unstable();
    hash(names.join("\n").as_bytes())
}

impl Files for NotedFiles<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        let opened = self.0.open(path);
        self.1
            .note(path, opened.as_ref().ok().map(|bytes| hash(bytes.as_slice())));
        opened
    }
}

impl LargeFiles for NotedLargeFiles<'_> {
    fn open_large(&self, path: &str) -> io::Result<Box<dyn LargeFile>> {
        self.1.note(path, None);
        let file = self.0.open_large(path)?;
        Ok(Box::new(Followed {
            size: file.size(),
            file,
            hasher: XxHash3_64::new(),
            read: 0,
            key: path.to_lowercase(),
            notes: Arc::clone(&self.1.notes),
        }))
    }
}

impl Listing for Notebook<'_> {
    fn folders(&self, folder: &str) -> Vec<String> {
        let names = self.listing.folders(folder);
        self.note_folder(format!("{folder}*"), &names);
        names
    }

    fn files(&self, folder: &str) -> Vec<String> {
        let names = self.listing.files(folder);
        self.note_folder(folder.to_owned(), &names);
        names
    }

    fn state(&self, path: &str) -> Option<FileState> {
        self.note(path, None);
        self.listing.state(path)
    }
}

/// A file whose content is hashed as it is read from the start to the end.
struct Followed {
    file: Box<dyn LargeFile>,
    size: u64,
    hasher: XxHash3_64,
    /// How much of it was hashed.
    read: u64,
    key: String,
    notes: Notes,
}

impl LargeFile for Followed {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&mut self, offset: u64, size: usize) -> io::Result<Vec<u8>> {
        let bytes = self.file.read_at(offset, size)?;
        let end = offset + bytes.len() as u64;
        if offset <= self.read && end > self.read {
            let new = bytes.get((self.read - offset) as usize..).unwrap_or_default();
            self.hasher.write(new);
            self.read = end;
        }
        Ok(bytes)
    }
}

impl Drop for Followed {
    fn drop(&mut self) {
        if self.read == self.size
            && let Some(source) = lock(&self.notes).files.get_mut(&self.key)
        {
            source.hash = source.hash.or(Some(self.hasher.finish()));
        }
    }
}

/// Whether the files are as they were.
pub(crate) fn check(
    files: &[Source],
    folders: &[(String, u64)],
    sources: &Sources<'_>,
    listing: &dyn Listing,
) -> Result<(), CacheError> {
    use rayon::prelude::*;
    let old = |path: &str| CacheError::Old(path.to_owned());
    // asking the system about a file takes 0.1 ms, and there are thousands of them
    let states: Vec<_> = files
        .par_iter()
        .map(|source| listing.state(&source.path).map(|state| (state.size, state.time)))
        .collect();
    let mut doubtful = Vec::new();
    for (source, now) in files.iter().zip(states) {
        match (source.state, now) {
            (None, None) => {}
            (Some((size, _)), Some((size_now, _))) if size != size_now => return Err(old(&source.path)),
            (Some((_, Some(time))), Some((_, Some(time_now)))) if time == time_now => {}
            (Some(_), Some(_)) if source.hash.is_some() => doubtful.push(source),
            _ => return Err(old(&source.path)),
        }
    }
    for (folder, hash) in folders {
        let names = match folder.strip_suffix('*') {
            Some(folder) => listing.folders(folder),
            None => listing.files(folder),
        };
        if hash_of_names(&names) != *hash {
            return Err(old(folder));
        }
    }
    // the last, for it takes reading them
    for source in doubtful {
        if hash_of_file(sources, &source.path).ok() != source.hash {
            return Err(old(&source.path));
        }
    }
    Ok(())
}

fn hash_of_file(sources: &Sources<'_>, path: &str) -> io::Result<u64> {
    let Some(files) = sources.large else {
        return Ok(hash(sources.files.open(path)?.as_slice()));
    };
    let mut file = files.open_large(path)?;
    let (mut hasher, mut offset) = (XxHash3_64::new(), 0);
    while offset < file.size() {
        let size = usize::try_from(file.size() - offset).unwrap_or(BLOCK).min(BLOCK);
        hasher.write(&file.read_at(offset, size)?);
        offset += size as u64;
    }
    Ok(hasher.finish())
}
