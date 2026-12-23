// SPDX-License-Identifier: MPL-2.0
//! What the scripts may read: the files of the game, which are handed to them one by one, and what they have written
//! before.
//!
//! The process of the screens can open nothing itself. Its `open` ends here, in the game, so the rule on what is read
//! is kept by code no script can reach.

use std::sync::Arc;

use rsz_vfs::{Vfs, VfsPath};

use crate::kept::KeptFiles;
pub use crate::protocol::{Kind, Refusal};

/// The largest file a script gets: the largest font of the game has 24 MiB.
const LARGEST_FILE: u64 = 32 << 20;
/// The longest list of names.
const MOST_NAMES: usize = 20_000;
/// The longest path which is looked at.
const LONGEST_PATH: usize = 1024;

/// The folders of the game which are content. What lies beside them (settings, logs, programs, saved pictures of the
/// player's screen) isn't for scripts of strangers, even without a way to send it anywhere.
const READABLE: [&str; 14] = [
    "data",
    "dynamic",
    "fonts",
    "inne",
    "lang",
    "materials",
    "models",
    "python",
    "scenery",
    "scripts",
    "shaders",
    "sounds",
    "terrain",
    "textures",
];

/// Where the files of the game come from. Paths are relative to its folder, with `/` between their parts and already
/// checked. Called by the threads of the hosts, never by that of the game.
pub trait Content: Send + Sync {
    /// The whole file, refused when it is larger than `limit` bytes.
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, Refusal>;
    /// What there is.
    fn look(&self, path: &str) -> Option<Kind>;
    /// The names of the files and folders in a folder.
    fn names(&self, folder: &str) -> Result<Vec<String>, Refusal>;
}

impl Content for Vfs {
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, Refusal> {
        let file = self.find(path).ok_or(Refusal::Missing)?;
        if file.indexed_size() > limit {
            return Err(Refusal::TooLarge);
        }
        file.read_limited(limit).map_err(|error| {
            if error.is_missing() {
                Refusal::Missing
            } else {
                Refusal::Unreadable
            }
        })
    }

    fn look(&self, path: &str) -> Option<Kind> {
        match self.find(path) {
            Some(file) => Some(Kind::File(file.indexed_size())),
            None => self.is_folder(path).then_some(Kind::Folder),
        }
    }

    fn names(&self, folder: &str) -> Result<Vec<String>, Refusal> {
        let missing = |_| Refusal::Missing;
        let files = self
            .files_in(folder)
            .map_err(missing)?
            .map(|file| file.path().file_name().to_owned());
        let folders = self
            .folders_in(folder)
            .map_err(missing)?
            .map(|path| path.file_name().to_owned());
        Ok(files.chain(folders).collect())
    }
}

/// A path as a script gives it, made relative to the folder of the game. Nothing when it leads out of it.
pub(crate) fn inside(path: &str) -> Option<VfsPath> {
    if path.len() > LONGEST_PATH || path.starts_with(['/', '\\']) {
        return None;
    }
    VfsPath::default().resolve(path).ok()
}

/// The rule: what of the content a script may see.
fn is_readable(path: &VfsPath) -> bool {
    match path.key().split_once('/') {
        Some((top, _)) => READABLE.contains(&top),
        // a file at the root isn't content, but a script may ask what kind of thing `dynamic` is
        None => READABLE.contains(&path.key()),
    }
}

/// Answers the questions of the processes.
#[derive(Clone)]
pub(crate) struct Library {
    pub content: Arc<dyn Content>,
    pub kept: Arc<KeptFiles>,
}

impl Library {
    pub fn read(&self, path: &str) -> Result<Vec<u8>, Refusal> {
        let path = inside(path).ok_or(Refusal::Forbidden)?;
        if let Some(written) = self.kept.read(&path) {
            return Ok(written);
        }
        if !is_readable(&path) {
            // in a folder of its own a script is to hear that its file isn't there yet, and make it
            return Err(if KeptFiles::is_place(&path) {
                Refusal::Missing
            } else {
                Refusal::Forbidden
            });
        }
        self.content.read(path.as_str(), LARGEST_FILE)
    }

    pub fn look(&self, path: &str) -> Option<Kind> {
        let path = inside(path)?;
        if let Some(size) = self.kept.size(&path) {
            return Some(Kind::File(size));
        }
        if path.as_str().is_empty() {
            return Some(Kind::Folder);
        }
        is_readable(&path)
            .then(|| self.content.look(path.as_str()))
            .flatten()
    }

    pub fn names(&self, folder: &str) -> Result<Vec<String>, Refusal> {
        let folder = inside(folder).ok_or(Refusal::Forbidden)?;
        let mut names = self.kept.names(&folder);
        if is_readable(&folder) {
            match self.content.names(folder.as_str()) {
                Ok(more) => names.extend(more),
                Err(_) if !names.is_empty() => {}
                Err(refusal) => return Err(refusal),
            }
        } else if names.is_empty() {
            return Err(if KeptFiles::is_place(&folder) {
                Refusal::Missing
            } else {
                Refusal::Forbidden
            });
        }
        names.sort_unstable();
        names.dedup();
        if names.len() > MOST_NAMES {
            Err(Refusal::TooLarge)
        } else {
            Ok(names)
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use proptest::prelude::*;

    use super::*;

    /// Files in memory, by their paths in lower case.
    pub(crate) struct Memory(pub BTreeMap<String, Vec<u8>>);

    impl Memory {
        pub fn new(files: &[(&str, &str)]) -> Self {
            Self(
                files
                    .iter()
                    .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
                    .collect(),
            )
        }
    }

    impl Content for Memory {
        fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, Refusal> {
            let file = self.0.get(&path.to_lowercase()).ok_or(Refusal::Missing)?;
            if file.len() as u64 > limit {
                Err(Refusal::TooLarge)
            } else {
                Ok(file.clone())
            }
        }

        fn look(&self, path: &str) -> Option<Kind> {
            let folder = format!("{}/", path.to_lowercase());
            match self.0.get(&path.to_lowercase()) {
                Some(file) => Some(Kind::File(file.len() as u64)),
                None => self
                    .0
                    .keys()
                    .any(|file| file.starts_with(&folder))
                    .then_some(Kind::Folder),
            }
        }

        fn names(&self, folder: &str) -> Result<Vec<String>, Refusal> {
            let folder = format!("{}/", folder.to_lowercase());
            let names: Vec<_> = self
                .0
                .keys()
                .filter_map(|file| file.strip_prefix(&folder))
                .collect();
            if names.is_empty() {
                return Err(Refusal::Missing);
            }
            Ok(names
                .iter()
                .map(|name| name.split('/').next().unwrap_or_default().to_owned())
                .collect())
        }
    }

    fn library() -> Library {
        let files = [
            ("dynamic/pkp/a/screen.py", "x"),
            ("fonts/f.ttf", "font"),
            ("eu07.ini", "secret"),
            ("logs/a.txt", "secret"),
        ];
        Library {
            content: Arc::new(Memory::new(&files)),
            kept: Arc::new(KeptFiles::in_memory()),
        }
    }

    #[test]
    fn content_is_read_however_a_script_writes_the_path() {
        let library = library();
        for path in [
            "fonts/f.ttf",
            "./fonts/f.ttf",
            ".\\Fonts\\F.ttf",
            "dynamic/pkp/../../fonts//f.ttf",
        ] {
            assert_eq!(library.read(path).as_deref(), Ok(b"font".as_slice()), "{path}");
            assert_eq!(library.look(path), Some(Kind::File(4)), "{path}");
        }
        assert_eq!(library.look("dynamic/pkp"), Some(Kind::Folder));
        assert_eq!(library.look("dynamic"), Some(Kind::Folder));
        assert_eq!(library.names("dynamic/pkp/a"), Ok(vec!["screen.py".to_owned()]));
        assert_eq!(library.read("fonts/none.ttf"), Err(Refusal::Missing));
    }

    #[test]
    fn what_is_not_content_is_refused() {
        let library = library();
        for path in [
            "eu07.ini",
            "logs/a.txt",
            "dynamic/../eu07.ini",
            "../secret",
            "dynamic/../../secret",
            "C:/Windows/win.ini",
            "c:secret",
            "/etc/passwd",
            "\\\\server\\share\\x",
            "\\\\.\\pipe\\x",
            "fonts/f.ttf:stream",
        ] {
            assert_eq!(library.read(path), Err(Refusal::Forbidden), "{path}");
            assert_eq!(library.look(path), None, "{path}");
        }
        assert_eq!(library.names("logs"), Err(Refusal::Forbidden));
    }

    #[test]
    fn a_script_finds_what_it_has_written_and_never_a_changed_file_of_the_game() {
        let library = library();
        let path = "dynamic/pkp/a/kilometry/ep09-001_przebieg.txt";
        assert_eq!(library.read(path), Err(Refusal::Missing));
        library.kept.keep(path, b"12.5".to_vec()).unwrap();
        assert_eq!(library.read(path).as_deref(), Ok(b"12.5".as_slice()));
        assert_eq!(library.look(path), Some(Kind::File(4)));
        assert_eq!(
            library.names("dynamic/pkp/a/kilometry"),
            Ok(vec!["ep09-001_przebieg.txt".to_owned()])
        );
        assert!(
            library
                .kept
                .keep("dynamic/pkp/a/screen.py", b"other".to_vec())
                .is_err()
        );
        assert_eq!(
            library.read("dynamic/pkp/a/screen.py").as_deref(),
            Ok(b"x".as_slice())
        );
        assert_eq!(library.read("player/MaSzyna/book.json"), Err(Refusal::Missing));
    }

    proptest! {
        #[test]
        fn no_path_leads_out(path in "[a-z./\\\\: ]{0,40}") {
            if let Some(path) = inside(&path) {
                prop_assert!(path.as_str().split('/').all(|part| part != ".."));
                prop_assert!(!path.as_str().contains([':', '\\']) && !path.as_str().starts_with('/'));
            }
        }
    }
}
