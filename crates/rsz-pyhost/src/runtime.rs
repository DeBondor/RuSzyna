// SPDX-License-Identifier: MPL-2.0
//! The interpreter which comes with the player's installation of MaSzyna, and a copy of it the sandbox can read.
//!
//! The process of the screens may read what is granted to it and nothing else. The installation can't be granted,
//! since that would be writing to it, so the interpreter, its library and Pillow are copied once into a folder of
//! ours: some 30 MB, again after an update of the game. The scripts and what they open aren't copied; the game hands
//! them over one by one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::sys::{self, SandboxError};

/// The first version of Python with the functions used here.
const FIRST_MINOR: u32 = 14;
/// Changes with what is copied and how.
const LAYOUT: u32 = 2;

/// Folders of the library which no screen needs: tests, windows, and what loads libraries by their names.
const LEFT_OUT: [&str; 14] = [
    "site-packages",
    "test",
    "idlelib",
    "tkinter",
    "turtledemo",
    "ensurepip",
    "pydoc_data",
    "curses",
    "ctypes",
    "lib2to3",
    "distutils",
    "venv",
    "sqlite3",
    "multiprocessing",
];

/// The modules in C which are taken along.
const MODULES: [&str; 13] = [
    "_bz2.pyd",
    "_decimal.pyd",
    "_elementtree.pyd",
    "_lzma.pyd",
    "_queue.pyd",
    "_socket.pyd",
    "_uuid.pyd",
    "_zoneinfo.pyd",
    "_zstd.pyd",
    "pyexpat.pyd",
    "select.pyd",
    "unicodedata.pyd",
    "zlib.pyd",
];

/// Why there is no interpreter.
#[derive(Debug, thiserror::Error)]
pub enum InterpreterError {
    /// The installation has none, or one which is too old.
    #[error("there is no Python 3.{FIRST_MINOR} or later in {0}")]
    Missing(PathBuf),
    /// A part of it is missing.
    #[error("the Python of the installation has no {0}")]
    Incomplete(PathBuf),
    /// It can't be copied.
    #[error("{path}: {error}")]
    Disk {
        /// The file or folder.
        path: PathBuf,
        /// What the system said.
        error: io::Error,
    },
    /// The copy can't be opened to the sandbox.
    #[error(transparent)]
    Sandbox(#[from] SandboxError),
}

fn disk(path: &Path) -> impl FnOnce(io::Error) -> InterpreterError + '_ {
    move |error| InterpreterError::Disk {
        path: path.to_owned(),
        error,
    }
}

/// The interpreter as it lies in an installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interpreter {
    library: PathBuf,
    home: PathBuf,
    minor: u32,
}

/// The interpreter as the process gets it.
#[derive(Clone, Debug)]
pub(crate) struct Ready {
    pub library: PathBuf,
    pub home: PathBuf,
    /// The folders modules are looked for in.
    pub modules: Vec<PathBuf>,
    /// A file beside it which the process must not be able to read.
    pub canary: PathBuf,
}

/// The minor version in the name of a library of Python 3.
fn minor_of(name: &str) -> Option<u32> {
    let rest = match name.strip_prefix("libpython3.") {
        Some(rest) => rest.split_once(".so")?.0,
        None => name.strip_prefix("python3")?.strip_suffix(".dll")?,
    };
    if rest.is_empty() || !rest.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    rest.parse().ok()
}

fn newest_in(folder: &Path) -> Option<(u32, PathBuf)> {
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_ascii_lowercase();
            Some((
                minor_of(&name).filter(|&minor| minor >= FIRST_MINOR)?,
                entry.path(),
            ))
        })
        .max()
}

impl Interpreter {
    /// Looks for it in the folder of the game. On Windows the library lies beside the game and its modules in
    /// `python64`; on Linux both are in `linuxpython64`.
    pub fn find(installation: &Path) -> Result<Self, InterpreterError> {
        let home = installation.join(if cfg!(windows) {
            "python64"
        } else {
            "linuxpython64"
        });
        let (minor, library) = [installation.to_owned(), home.join("lib")]
            .iter()
            .find_map(|folder| newest_in(folder))
            .ok_or_else(|| InterpreterError::Missing(installation.to_owned()))?;
        let interpreter = Self { library, home, minor };
        for folder in [interpreter.standard(), interpreter.packages().join("PIL")] {
            if !folder.is_dir() {
                return Err(InterpreterError::Incomplete(folder));
            }
        }
        Ok(interpreter)
    }

    /// Its version, as `3.14`.
    pub fn version(&self) -> String {
        format!("3.{}", self.minor)
    }

    fn standard(&self) -> PathBuf {
        if cfg!(windows) {
            self.home.join("Lib")
        } else {
            self.home.join(format!("lib/python3.{}", self.minor))
        }
    }

    fn packages(&self) -> PathBuf {
        self.standard().join("site-packages")
    }

    /// What is copied: the file, and its place in the copy.
    fn parts(&self) -> Result<Vec<(PathBuf, PathBuf, String)>, InterpreterError> {
        let mut parts = Vec::new();
        let beside = self.library.parent().unwrap_or(&self.home);
        let library = self
            .library
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        for name in [library.as_str(), "vcruntime140.dll", "vcruntime140_1.dll"] {
            let path = beside.join(name);
            // the runtime of C may be that of the system
            if path.is_file() || name == library {
                parts.push((path, name.into()));
            }
        }
        for name in MODULES {
            let path = self.home.join("DLLs").join(name);
            if path.is_file() {
                parts.push((path, Path::new("DLLs").join(name)));
            }
        }
        let suffix = format!(".cpython-3{}.pyc", self.minor);
        let is_module = |name: &str| name.ends_with(".py") || name.ends_with(&suffix);
        gather(&self.standard(), "Lib".as_ref(), 0, &mut parts, &|depth, name| {
            if name.contains('.') {
                is_module(name)
            } else {
                depth > 0 || !LEFT_OUT.contains(&name)
            }
        })?;
        gather(
            &self.packages().join("PIL"),
            "packages/PIL".as_ref(),
            0,
            &mut parts,
            &|_, name| {
                // the first is large and for a format the game doesn't have, the second for windows
                let is_wanted = !name.starts_with("_avif.") && !name.starts_with("_imagingtk.");
                !name.contains('.') || is_module(name) || name.ends_with(".pyd") && is_wanted
            },
        )?;
        parts
            .into_iter()
            .map(|(from, to)| {
                let data = fs::metadata(&from).map_err(disk(&from))?;
                let time = data
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
                let mark = format!("{}|{}|{:?}", to.display(), data.len(), time.unwrap_or_default());
                Ok((from, to, mark))
            })
            .collect()
    }

    /// Makes the copy the sandbox can read in the folder `cache`, unless it is there already.
    pub(crate) fn prepare(&self, cache: &Path) -> Result<Ready, InterpreterError> {
        fs::create_dir_all(cache).map_err(disk(cache))?;
        let canary = cache.join("not for the screens.txt");
        fs::write(
            &canary,
            "The process of the screens checks at its start that it can't read this file.\n",
        )
        .map_err(disk(&canary))?;
        if cfg!(not(windows)) {
            // there the sandbox takes folders as they are
            let modules = vec![
                self.standard(),
                self.standard().join("lib-dynload"),
                self.packages(),
            ];
            return Ok(Ready {
                library: self.library.clone(),
                home: self.home.clone(),
                modules,
                canary,
            });
        }

        let parts = self.parts()?;
        let mut stamp = blake3::Hasher::new();
        stamp.update(&LAYOUT.to_le_bytes());
        for (_, _, mark) in &parts {
            stamp.update(mark.as_bytes());
        }
        let name = format!("{PREFIX}{}", &stamp.finalize().to_hex()[..16]);
        let home = cache.join(&name);
        if !home.is_dir() {
            // another game may be doing the same, and so may another thread of this one
            let time = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let unfinished = cache.join(format!("{name}.{}.{time}", std::process::id()));
            let made = copy(&parts, &unfinished);
            // the other may have been faster
            if made.is_err() || fs::rename(&unfinished, &home).is_err() {
                let _ = fs::remove_dir_all(&unfinished);
            }
            made?;
            if !home.is_dir() {
                return Err(InterpreterError::Incomplete(home));
            }
            forget_old(cache, &name);
        }
        let library = home.join(self.library.file_name().unwrap_or_default());
        let modules = ["Lib", "DLLs", "packages"]
            .iter()
            .map(|folder| home.join(folder))
            .collect();
        Ok(Ready {
            library,
            home,
            modules,
            canary,
        })
    }
}

/// What the names of the copies start with.
const PREFIX: &str = "python-";

impl Ready {
    /// Throws a copy away which turned out not to work, so that the next one is made anew.
    pub fn discard(&self) {
        let is_copy = self
            .home
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(PREFIX));
        if is_copy {
            let _ = fs::remove_dir_all(&self.home);
        }
    }
}

fn gather(
    folder: &Path,
    to: &Path,
    depth: usize,
    parts: &mut Vec<(PathBuf, PathBuf)>,
    wanted: &dyn Fn(usize, &str) -> bool,
) -> Result<(), InterpreterError> {
    if depth > 8 {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(folder)
        .map_err(disk(folder))?
        .collect::<Result<_, _>>()
        .map_err(disk(folder))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| wanted(depth, name)) else {
            continue;
        };
        let kind = entry.file_type().map_err(disk(folder))?;
        if kind.is_dir() {
            gather(&entry.path(), &to.join(name), depth + 1, parts, wanted)?;
        } else if kind.is_file() {
            parts.push((entry.path(), to.join(name)));
        }
    }
    Ok(())
}

fn copy(parts: &[(PathBuf, PathBuf, String)], target: &Path) -> Result<(), InterpreterError> {
    fs::create_dir_all(target).map_err(disk(target))?;
    // first the rights, which the files then inherit
    sys::open_to_sandbox(target)?;
    let mut last = PathBuf::new();
    for (from, to, _) in parts {
        let to = target.join(to);
        if let Some(folder) = to.parent().filter(|folder| *folder != last) {
            fs::create_dir_all(folder).map_err(disk(folder))?;
            last = folder.to_owned();
        }
        // keeps the time, by which Python knows whether a compiled module belongs to its source
        fs::copy(from, &to).map_err(disk(from))?;
    }
    Ok(())
}

/// Removes the copies of earlier versions of the game, and those which nobody has finished. One in use stays as far
/// as its files can't be removed; its game has read what it needs.
fn forget_old(cache: &Path, current: &str) {
    for entry in fs::read_dir(cache).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // a copy takes a second or a few
        let is_abandoned = || {
            let time = entry.metadata().and_then(|data| data.modified()).ok();
            time.and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age > Duration::from_secs(3600))
        };
        let is_old = if name.starts_with(current) {
            name != current && is_abandoned()
        } else {
            name.starts_with(PREFIX)
        };
        if is_old {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_library_counts_and_an_old_one_does_not() {
        assert_eq!(minor_of("python314.dll"), Some(14));
        assert_eq!(minor_of("libpython3.15.so.1.0"), Some(15));
        for name in [
            "python3.dll",
            "python27.dll",
            "python314.pdb",
            "libpython3.so",
            "python3x4.dll",
            "python3+4.dll",
        ] {
            assert_eq!(minor_of(name), None, "{name}");
        }

        let folder = crate::tests::folder();
        for name in ["python27.dll", "python39.dll", "python3.dll"] {
            fs::write(folder.path().join(name), "").unwrap();
        }
        assert!(matches!(
            Interpreter::find(folder.path()),
            Err(InterpreterError::Missing(_))
        ));
        for name in ["python314.dll", "python315.dll"] {
            fs::write(folder.path().join(name), "").unwrap();
        }
        assert_eq!(newest_in(folder.path()).unwrap().0, 15);
    }
}
