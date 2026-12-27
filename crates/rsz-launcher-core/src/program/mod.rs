// SPDX-License-Identifier: MPL-2.0
//! RuSzyna itself as a program of this computer: put into a folder of the player's, made known to the system, updated from a file, taken
//! back to the version before, and removed without a trace. All of it without rights of an administrator.
//!
//! A package is what `cargo xtask dist` makes: a folder, or the same as a zip, with `package.json`, the list of its files with their
//! sums. Only files of that list are ever replaced or deleted; whatever else lies in the folder stays.
//!
//! An update is first unpacked and checked beside the program (`.new`). Then the files change places by renaming, which also works for a
//! program which runs, and the old ones stay in `.old` for the way back. A note (`.moving.json`) says that this is going on, so that a
//! change which was cut short is undone at the next start.
//!
//! Nobody signs packages yet, so the sums tell a damaged file but not a forged one. The player is told so before an update.

#[cfg(any(windows, test))]
mod lnk;
mod package;
mod system;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use package::{Package, PackageFile};

use crate::system::{free_space, size};
use crate::text::{Level, Notice, Result, io_failure, say};

/// An unpacked package for tests elsewhere.
#[cfg(test)]
pub(crate) fn tests_package(at: &Path, version: &str) -> PathBuf {
    package::tests::folder(at, version, &[("a.txt", version)])
}

/// The window, which shortcuts and links open.
const LAUNCHER: &str = "ruszyna-launcher";
/// The beginning of the scheme by which Discord opens a game.
const DISCORD: &str = "discord-";
/// What was decided at the installation. It also says that a folder is an installed RuSzyna and no unpacked package.
const INSTALLED: &str = ".installed.json";
const MOVING: &str = ".moving.json";
const NEW: &str = ".new";
const OLD: &str = ".old";
/// Room which stays free on the disk.
const SPARE: u64 = 200 << 20;

/// Where an installed program is, and where the system is told of it. Tests and pictures use places of their own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    /// The folder for the program, unless the player wants another one.
    pub folder: Option<PathBuf>,
    /// The key of the player's registry which stands for `Software`. Nothing is registered without it. Windows only.
    pub registry: Option<String>,
    /// The folder of the shortcuts in the menu of the system.
    pub menu: Option<PathBuf>,
    /// The desktop.
    pub desktop: Option<PathBuf>,
}

impl Places {
    /// Those of the player on this computer.
    pub fn of_this_computer() -> Self {
        system::places()
    }
}

/// How RuSzyna is on this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramState {
    /// Built from its sources, or of a system on which it isn't installed this way.
    #[default]
    Loose,
    /// An unpacked package, which can be used as it is or be installed.
    Portable,
    /// Installed.
    Installed,
}

/// RuSzyna on this computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProgramView {
    /// How it is here.
    pub state: ProgramState,
    /// Its version.
    pub version: String,
    /// The commit it was made from, if known.
    pub commit: String,
    /// Where it is.
    pub folder: PathBuf,
    /// Its size in bytes, 0 if unknown.
    pub bytes: u64,
    /// The version one can go back to.
    pub previous: Option<String>,
    /// `ruszyna://` opens it.
    pub link: bool,
    /// It is in the menu of the system.
    pub menu: bool,
    /// It is on the desktop.
    pub desktop: bool,
    /// Where an installation would go to. Nothing where there is none.
    pub target: Option<PathBuf>,
    /// What the player should know.
    pub notices: Vec<Notice>,
}

/// What a file would bring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateRelation {
    /// A newer version.
    #[default]
    Newer,
    /// The version which is here.
    Same,
    /// An older one.
    Older,
}

/// A package the player looks at before taking it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateView {
    /// Its version.
    pub version: String,
    /// The commit it was made from.
    pub commit: String,
    /// Its size in bytes.
    pub bytes: u64,
    /// Against the version which is here.
    pub relation: UpdateRelation,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Installed {
    /// The player wanted a shortcut on the desktop.
    desktop: bool,
    /// Seconds since 1970.
    at: u64,
}

/// The files which change places.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Moving {
    out: Vec<String>,
    into: Vec<String>,
}

/// A program of ours in a folder.
fn program(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(value).unwrap_or_default()).map_err(io_failure(path))
}

/// The installed program, or the package this program was started from.
#[derive(Clone, Debug)]
pub struct Program {
    folder: PathBuf,
    places: Places,
}

impl Program {
    /// The one in this folder.
    pub fn at(folder: &Path, places: Places) -> Self {
        Self {
            folder: folder.to_owned(),
            places,
        }
    }

    /// The one this program belongs to.
    pub fn of_this_one(places: Places) -> Result<Self> {
        let own = std::env::current_exe().map_err(io_failure(Path::new("RuSzyna")))?;
        Ok(Self::at(own.parent().unwrap_or(Path::new("")), places))
    }

    fn is_installed(&self) -> bool {
        self.folder.join(INSTALLED).is_file()
    }

    /// The list of its files, of an installed one.
    fn installed(&self) -> Result<Package> {
        let package = Package::of_folder(&self.folder)?.filter(|_| self.is_installed());
        Ok(package.ok_or_else(|| say!("program.not_installed"))?)
    }

    /// How it is. A change which was cut short is undone first.
    pub fn view(&self) -> Result<ProgramView> {
        let mut notices = Vec::new();
        if self.is_installed() && self.undo_cut_short()? {
            notices.push(Notice {
                level: Level::Warning,
                message: say!("program.cut_short"),
            });
        }
        let package = Package::of_folder(&self.folder)?;
        let can_install = self.places.folder.is_some();
        let state = match &package {
            Some(_) if self.is_installed() => ProgramState::Installed,
            Some(_) if can_install => ProgramState::Portable,
            _ => ProgramState::Loose,
        };
        let known = match state {
            ProgramState::Installed => system::known(&self.places, &self.folder),
            _ => system::Known::default(),
        };
        let previous = Package::of_folder(&self.folder.join(OLD)).unwrap_or_default();
        Ok(ProgramView {
            state,
            version: package
                .as_ref()
                .map_or(env!("CARGO_PKG_VERSION"), |package| &package.version)
                .to_owned(),
            commit: package
                .as_ref()
                .map(|package| package.commit.clone())
                .unwrap_or_default(),
            bytes: package.as_ref().map_or(0, Package::bytes),
            previous: previous
                .filter(|_| state == ProgramState::Installed)
                .map(|old| old.version),
            folder: self.folder.clone(),
            link: known.link,
            menu: known.menu,
            desktop: known.desktop,
            target: self
                .places
                .folder
                .clone()
                .filter(|_| state == ProgramState::Portable),
            notices,
        })
    }

    /// Installs the package of this program, or the one `from`, into the usual folder or into `to`, and gives where it is.
    pub fn install(
        &self,
        from: Option<&Path>,
        to: Option<&Path>,
        desktop: bool,
        go_on: &mut dyn FnMut(u64, u64, &str) -> bool,
    ) -> Result<Self> {
        let (package, mut source) = package::open(from.unwrap_or(&self.folder))?;
        package.fits_this_computer()?;
        let target = to
            .or(self.places.folder.as_deref())
            .ok_or_else(|| say!("program.no_place"))?;
        let target = std::path::absolute(target).map_err(io_failure(target))?;
        let new = Self::at(&target, self.places.clone());
        if new.is_installed() {
            // a later start of a package over an installed one is an update of it
            new.change(&package, &mut source, go_on)?;
            return Ok(new);
        }
        let taken = fs::read_dir(&target).is_ok_and(|mut entries| entries.next().is_some());
        if taken {
            return Err(say!("program.folder_taken", path = target.display()).into());
        }
        enough_room(&target, package.bytes())?;
        fs::create_dir_all(&target).map_err(io_failure(&target))?;
        let total = package.bytes();
        let done = package::unpack(&package, &mut source, &target, &mut |done, file| {
            go_on(done, total, file)
        });
        let done = done.and_then(|()| {
            let at = crate::date::now();
            write_json(&target.join(INSTALLED), &Installed { desktop, at })?;
            system::register(&self.places, &target, &package.version, total, desktop)
        });
        if let Err(failure) = done {
            // the folder was empty or not there, so all in it is ours
            let _ = system::forget(&self.places, &target);
            let _ = fs::remove_dir_all(&target);
            return Err(failure);
        }
        Ok(new)
    }

    /// Looks at a package before an update.
    pub fn look_at(&self, path: &Path) -> Result<UpdateView> {
        let (package, _) = package::open(path)?;
        package.fits_this_computer()?;
        let here = Package::of_folder(&self.folder)?;
        let here = here
            .as_ref()
            .map_or(env!("CARGO_PKG_VERSION"), |here| &here.version);
        Ok(UpdateView {
            relation: match crate::system::drivers::compare_versions(&package.version, here) {
                std::cmp::Ordering::Greater => UpdateRelation::Newer,
                std::cmp::Ordering::Equal => UpdateRelation::Same,
                std::cmp::Ordering::Less => UpdateRelation::Older,
            },
            bytes: package.bytes(),
            version: package.version,
            commit: package.commit,
        })
    }

    /// Puts another version in the place of this one.
    pub fn update(&self, from: &Path, go_on: &mut dyn FnMut(u64, u64, &str) -> bool) -> Result<()> {
        self.installed()?;
        let (package, mut source) = package::open(from)?;
        package.fits_this_computer()?;
        self.change(&package, &mut source, go_on)
    }

    fn change(
        &self,
        package: &Package,
        source: &mut package::Source,
        go_on: &mut dyn FnMut(u64, u64, &str) -> bool,
    ) -> Result<()> {
        self.undo_cut_short()?;
        let old = self.installed()?;
        enough_room(&self.folder, package.bytes())?;
        let new = self.folder.join(NEW);
        clear(&new)?;
        fs::create_dir_all(&new).map_err(io_failure(&new))?;
        let total = package.bytes();
        let unpacked = package::unpack(package, source, &new, &mut |done, file| go_on(done, total, file));
        if let Err(failure) = unpacked {
            let _ = clear(&new);
            return Err(failure);
        }
        self.swap(&old, package)
    }

    /// Goes back to the version before the last update. That one stays, so that one can go forth again.
    pub fn roll_back(&self) -> Result<()> {
        self.undo_cut_short()?;
        let here = self.installed()?;
        let (old, new) = (self.folder.join(OLD), self.folder.join(NEW));
        let before = Package::of_folder(&old)?.ok_or_else(|| say!("program.no_previous"))?;
        clear(&new)?;
        fs::rename(&old, &new).map_err(io_failure(&old))?;
        self.swap(&here, &before)
    }

    /// Moves the files of `here` to `.old` and those of `next` from `.new` to their places. Either all of it happens or nothing.
    fn swap(&self, here: &Package, next: &Package) -> Result<()> {
        let old = self.folder.join(OLD);
        clear(&old)?;
        // the programs last, and the list behind them: for as short a time as can be there is none to start
        let names = |package: &Package| {
            let mut files: Vec<_> = package.files.iter().collect();
            files.sort_by_key(|file| file.program);
            let names = files.into_iter().map(|file| file.path.clone());
            names.chain([package::MANIFEST.to_owned()]).collect::<Vec<_>>()
        };
        let moving = Moving {
            out: names(here),
            into: names(next),
        };
        let note = self.folder.join(MOVING);
        write_json(&note, &moving)?;
        let moved = self.move_all(&moving);
        if let Err(failure) = moved {
            self.undo(&moving)?;
            return Err(failure);
        }
        fs::remove_file(&note).map_err(io_failure(&note))?;
        // from here on the new version is in its place, and what is left behind does no harm
        let _ = clear(&self.folder.join(NEW));
        self.tidy(&moving.out);
        let installed: Installed = read_json(&self.folder.join(INSTALLED)).unwrap_or_default();
        system::register(
            &self.places,
            &self.folder,
            &next.version,
            next.bytes(),
            installed.desktop,
        )
    }

    fn move_all(&self, moving: &Moving) -> Result<()> {
        let (old, new) = (self.folder.join(OLD), self.folder.join(NEW));
        for name in &moving.out {
            let from = self.folder.join(name);
            // one the player has deleted is no reason to stop
            if from.exists() {
                rename(&from, &old.join(name))?;
            }
        }
        for name in &moving.into {
            let to = self.folder.join(name);
            if to.exists() {
                return Err(say!("program.in_the_way", path = to.display()).into());
            }
            rename(&new.join(name), &to)?;
        }
        Ok(())
    }

    fn undo(&self, moving: &Moving) -> Result<()> {
        let (old, new) = (self.folder.join(OLD), self.folder.join(NEW));
        for name in &moving.into {
            let (here, there) = (self.folder.join(name), new.join(name));
            // while the new one is still there, the one in the place is the old one or a stranger
            if here.exists() && !there.exists() && !self.is_waiting(moving, name) {
                rename(&here, &there)?;
            }
        }
        for name in &moving.out {
            let (here, there) = (self.folder.join(name), old.join(name));
            if there.exists() && !here.exists() {
                rename(&there, &here)?;
            }
        }
        let note = self.folder.join(MOVING);
        fs::remove_file(&note).map_err(io_failure(&note))?;
        self.tidy(&moving.into);
        // what is left of the new version can be unpacked again
        let _ = clear(&new);
        Ok(())
    }

    /// Whether a file in its place is still the old one, whose new version was lost with `.new`.
    fn is_waiting(&self, moving: &Moving, name: &String) -> bool {
        moving.out.contains(name) && !self.folder.join(OLD).join(name).exists()
    }

    /// Whether there was a change to undo.
    fn undo_cut_short(&self) -> Result<bool> {
        let note = self.folder.join(MOVING);
        if !note.exists() {
            return Ok(false);
        }
        match read_json::<Moving>(&note) {
            Some(moving)
                if moving
                    .out
                    .iter()
                    .chain(&moving.into)
                    .all(|name| package::is_plain(name)) =>
            {
                self.undo(&moving)?;
            }
            // cut short while the note itself was written: nothing was moved yet
            _ => fs::remove_file(&note).map_err(io_failure(&note))?,
        }
        Ok(true)
    }

    /// Removes the folders these files were in, as far as nothing is in them.
    fn tidy(&self, names: &[String]) {
        let folders: BTreeSet<&Path> = (names.iter())
            .flat_map(|name| Path::new(name).ancestors().skip(1))
            .filter(|folder| !folder.as_os_str().is_empty())
            .collect();
        // the deepest first
        for folder in folders.into_iter().rev() {
            let _ = fs::remove_dir(self.folder.join(folder));
        }
    }

    /// Lets Discord open the launcher when the player goes to somebody there and RuSzyna doesn't run, or stops it. Discord opens
    /// `discord-<number of the application>://` then, and tells the launcher where to once it is there. The package which was started
    /// last answers to it. One built from its sources doesn't.
    pub fn opens_from_discord(&self, application: &str, opens: bool) -> Result<()> {
        let is_number =
            (15..=22).contains(&application.len()) && application.bytes().all(|byte| byte.is_ascii_digit());
        if !is_number {
            return Err(say!("program.no_application").into());
        }
        if Package::of_folder(&self.folder)?.is_none() {
            return Ok(());
        }
        system::answer(
            &self.places,
            &self.folder,
            &format!("{DISCORD}{application}"),
            opens,
        )
    }

    /// Removes the program and all the system knows of it. Files which aren't ours stay, and their folder with them: the answer says
    /// how many there are.
    pub fn remove(&self) -> Result<usize> {
        self.undo_cut_short()?;
        let package = self.installed()?;
        system::forget(&self.places, &self.folder)?;
        clear(&self.folder.join(NEW))?;
        clear(&self.folder.join(OLD))?;
        let mut names: Vec<String> = package.files.into_iter().map(|file| file.path).collect();
        names.extend([package::MANIFEST, INSTALLED].map(str::to_owned));
        for name in &names {
            let path = self.folder.join(name);
            if path.exists() {
                remove_file(&path)?;
            }
        }
        self.tidy(&names);
        // Windows keeps a folder which a program is in
        if std::env::current_dir().is_ok_and(|here| here.starts_with(&self.folder)) {
            let _ = std::env::set_current_dir(std::env::temp_dir());
        }
        let left = fs::read_dir(&self.folder).map_or(0, Iterator::count);
        if left == 0 {
            let _ = fs::remove_dir(&self.folder);
        }
        Ok(left)
    }
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(io_failure(folder))?;
    }
    fs::rename(from, to).map_err(io_failure(from))
}

/// Deletes a file. Windows doesn't delete a program which runs, but lets it be moved away, where the system clears it one day.
fn remove_file(path: &Path) -> Result<()> {
    let Err(error) = fs::remove_file(path) else {
        return Ok(());
    };
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let away = (0..100)
        .map(|number| std::env::temp_dir().join(format!("removed-{}-{number}-{name}", std::process::id())));
    let moved = away
        .into_iter()
        .find(|to| !to.exists())
        .is_some_and(|to| fs::rename(path, to).is_ok());
    if moved {
        Ok(())
    } else {
        Err(io_failure(path)(error))
    }
}

/// Deletes one of our own folders with all it has.
fn clear(folder: &Path) -> Result<()> {
    if !folder.exists() || fs::remove_dir_all(folder).is_ok() {
        return Ok(());
    }
    // a program in it still runs
    let mut folders = vec![folder.to_owned()];
    while let Some(at) = folders.pop() {
        for entry in fs::read_dir(&at).map_err(io_failure(&at))?.flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                _ => remove_file(&entry.path())?,
            }
        }
    }
    fs::remove_dir_all(folder).map_err(io_failure(folder))
}

fn enough_room(folder: &Path, bytes: u64) -> Result<()> {
    let there = folder.ancestors().find(|folder| folder.is_dir());
    match there.and_then(free_space) {
        Some(free) if free < bytes + SPARE => {
            let (path, needed) = (folder.display(), size(bytes + SPARE));
            Err(say!("program.no_room", path = path, needed = needed, free = size(free)).into())
        }
        _ => Ok(()),
    }
}
