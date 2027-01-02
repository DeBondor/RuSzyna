// SPDX-License-Identifier: MPL-2.0
//! RuSzyna itself as a program of this computer: put into a folder of the player's, made known to the system, updated from a file, taken
//! back to the version before, and removed without a trace. All of it without rights of an administrator.
//!
//! A package is what `cargo xtask dist` makes: a folder, or the same as a zip, with `package.json`, the list of its files with their
//! sums. Only files of that list are ever replaced or deleted; whatever else lies in the folder stays.
//!
//! An update is first unpacked and checked beside the program (`.new`). Then the files change places by renaming, which also works for a
//! program which runs, and the old ones stay in `.old` for the way back. A note (`.moving.json`) says that this is going on, so that a
//! change which was cut short is undone at the next start. Going back is the same with the version from `.old`, which gets its place there
//! again if anything fails.
//!
//! An unpacked package is updated and taken back in the same way where it lies; only the system isn't told of it.
//!
//! Nobody signs packages yet, so the sums tell a damaged file but not a forged one. The player is told so before an update from a file.

#[cfg(test)]
mod fault;
#[cfg(any(windows, test))]
mod lnk;
mod package;
#[cfg(windows)]
mod registry;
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

/// The same as a zip.
#[cfg(test)]
pub(crate) fn tests_zip(at: &Path, version: &str) -> PathBuf {
    package::tests::zipped(&tests_package(at, version))
}

/// The window, which shortcuts and links open.
const LAUNCHER: &str = "ruszyna-launcher";
/// The beginning of the scheme by which Discord opens a game.
const DISCORD: &str = "discord-";
/// What was decided at the installation. It also says that a folder is an installed RuSzyna and no unpacked package.
const INSTALLED: &str = ".installed.json";
const MOVING: &str = ".moving.json";
/// The note while it is written.
const MOVING_PART: &str = ".moving.json.part";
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
    /// What is in `.new` was taken from `.old`, where it has to be again when this is undone. An unpacked update isn't kept.
    #[serde(default)]
    back: bool,
}

/// What [`Program::remove`] has left behind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Removed {
    /// How many files and folders in the folder of the program aren't of RuSzyna. They stay, and the folder with them.
    pub left: usize,
    /// Programs which still run and couldn't go to the temporary files, since these are on another disk. The player has to delete them.
    pub aside: Vec<PathBuf>,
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
    #[cfg(test)]
    faults: fault::Faults,
}

impl Program {
    /// The one in this folder.
    pub fn at(folder: &Path, places: Places) -> Self {
        Self {
            folder: folder.to_owned(),
            places,
            #[cfg(test)]
            faults: fault::Faults::default(),
        }
    }

    /// The one this program belongs to.
    pub fn of_this_one(places: Places) -> Result<Self> {
        let own = std::env::current_exe().map_err(io_failure(Path::new("RuSzyna")))?;
        Ok(Self::at(own.parent().unwrap_or(Path::new("")), places))
    }

    /// Called before each step of a change, for the tests to let it fail.
    fn step(&self, _what: &'static str) -> Result<()> {
        #[cfg(test)]
        self.faults.step(_what)?;
        Ok(())
    }

    /// Where Windows clears one day what we can't delete.
    fn temporary(&self) -> PathBuf {
        #[cfg(test)]
        if let Some(folder) = self.faults.temporary() {
            return folder;
        }
        std::env::temp_dir()
    }

    fn is_installed(&self) -> bool {
        self.folder.join(INSTALLED).is_file()
    }

    /// The list of its files, of an installed one.
    fn installed(&self) -> Result<Package> {
        let package = Package::of_folder(&self.folder)?.filter(|_| self.is_installed());
        Ok(package.ok_or_else(|| say!("program.not_installed"))?)
    }

    /// The list of its files, of an installed one and of an unpacked package: both can be updated where they are.
    fn released(&self) -> Result<Package> {
        let package = Package::of_folder(&self.folder)?;
        let package = package.filter(|_| self.is_installed() || self.places.folder.is_some());
        Ok(package.ok_or_else(|| say!("program.not_released"))?)
    }

    /// How it is. A change which was cut short is undone first.
    pub fn view(&self) -> Result<ProgramView> {
        let was_cut_short = self.undo_cut_short()?;
        let mut view = self.seen()?;
        if was_cut_short {
            view.notices.push(Notice {
                level: Level::Warning,
                message: say!("program.cut_short"),
            });
        }
        Ok(view)
    }

    /// How it is, without touching anything: for while another RuSzyna may be changing it.
    pub fn seen(&self) -> Result<ProgramView> {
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
                .filter(|_| state != ProgramState::Loose)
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
            notices: Vec::new(),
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

    /// Puts another version in the place of this one, which is installed or an unpacked package.
    pub fn update(&self, from: &Path, go_on: &mut dyn FnMut(u64, u64, &str) -> bool) -> Result<()> {
        self.undo_cut_short()?;
        self.released()?;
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
        let old = self.released()?;
        enough_room(&self.folder, package.bytes())?;
        let new = self.folder.join(NEW);
        self.clear(&new)?;
        fs::create_dir_all(&new).map_err(io_failure(&new))?;
        let total = package.bytes();
        let unpacked = package::unpack(package, source, &new, &mut |done, file| go_on(done, total, file));
        if let Err(failure) = unpacked {
            let _ = self.clear(&new);
            return Err(failure);
        }
        self.clear(&self.folder.join(OLD))?;
        self.swap(&old, package, false)
    }

    /// Goes back to the version before the last update. That one stays, so that one can go forth again. If anything fails, all is as it
    /// was, and the version before can be tried again.
    pub fn roll_back(&self) -> Result<()> {
        self.undo_cut_short()?;
        let here = self.released()?;
        let (old, new) = (self.folder.join(OLD), self.folder.join(NEW));
        let mut before = Package::of_folder(&old)?.ok_or_else(|| say!("program.no_previous"))?;
        // what the player had deleted before the update isn't there to come back
        before
            .files
            .retain(|file| file.program || old.join(&file.path).exists());
        self.clear(&new)?;
        // from the first move on a note says where the version before belongs
        let taken = Moving {
            back: true,
            ..Moving::default()
        };
        let done = self.note(&taken).and_then(|()| self.rename(&old, &new));
        if let Err(failure) = done {
            self.undo(&taken)?;
            return Err(failure);
        }
        self.swap(&here, &before, true)
    }

    /// Moves the files of `here` to `.old`, which is empty by now, and those of `next` from `.new` to their places. Either all of it
    /// happens or nothing. `back` as in [`Moving`].
    fn swap(&self, here: &Package, next: &Package, back: bool) -> Result<()> {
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
            back,
        };
        let moved = self.note(&moving).and_then(|()| self.move_all(&moving));
        if let Err(failure) = moved.and_then(|()| self.remove_note()) {
            self.undo(&moving)?;
            return Err(failure);
        }
        // from here on the new version is in its place, and what is left behind does no harm
        let _ = self.clear(&self.folder.join(NEW));
        self.tidy(&moving.out);
        // the system knows nothing of an unpacked package
        if !self.is_installed() {
            return Ok(());
        }
        let installed: Installed = read_json(&self.folder.join(INSTALLED)).unwrap_or_default();
        self.step("register")?;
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
                self.rename(&from, &old.join(name))?;
            }
        }
        for name in &moving.into {
            let to = self.folder.join(name);
            if to.exists() {
                return Err(say!("program.in_the_way", path = to.display()).into());
            }
            self.rename(&new.join(name), &to)?;
        }
        Ok(())
    }

    fn undo(&self, moving: &Moving) -> Result<()> {
        let (old, new) = (self.folder.join(OLD), self.folder.join(NEW));
        for name in &moving.into {
            let (here, there) = (self.folder.join(name), new.join(name));
            // while the new one is still there, the one in the place is the old one or a stranger
            if here.exists() && !there.exists() && !self.is_waiting(moving, name) {
                self.rename(&here, &there)?;
            }
        }
        for name in &moving.out {
            let (here, there) = (self.folder.join(name), old.join(name));
            if there.exists() && !here.exists() {
                self.rename(&there, &here)?;
            }
        }
        self.tidy(&moving.into);
        if moving.back {
            self.keep_old(moving)?;
        }
        self.remove_note()?;
        // what is left of the new version can be unpacked again
        let _ = self.clear(&new);
        Ok(())
    }

    /// Gives the version before its place in `.old` again, once the files of this one are back in theirs.
    fn keep_old(&self, moving: &Moving) -> Result<()> {
        let (old, new) = (self.folder.join(OLD), self.folder.join(NEW));
        // a file of this version which couldn't go back would be lost with the folder
        if let Some(name) = moving.out.iter().find(|name| old.join(name).exists()) {
            let path = self.folder.join(name);
            return Err(say!("program.in_the_way", path = path.display()).into());
        }
        // if this is cut short now, only the folder is left to be moved, and no file any more
        self.note(&Moving {
            back: true,
            ..Moving::default()
        })?;
        if new.exists() && !old.join(package::MANIFEST).exists() {
            self.clear(&old)?;
            self.rename(&new, &old)?;
        }
        Ok(())
    }

    /// Writes the note that files change places. It is on the disk itself before the first of them does, and there is always the one
    /// before or the new one, whole.
    fn note(&self, moving: &Moving) -> Result<()> {
        let (note, part) = (self.folder.join(MOVING), self.folder.join(MOVING_PART));
        self.step("note")?;
        let text = serde_json::to_vec_pretty(moving).unwrap_or_default();
        let written = package::write_through(&part, &text, &mut || self.step("flush"))
            .and_then(|()| fs::rename(&part, &note).map_err(io_failure(&note)));
        if written.is_err() {
            let _ = fs::remove_file(&part);
        }
        // a new name in a folder has to be flushed there on these systems
        #[cfg(unix)]
        fs::File::open(&self.folder)
            .and_then(|folder| folder.sync_all())
            .map_err(io_failure(&self.folder))?;
        written
    }

    fn remove_note(&self) -> Result<()> {
        self.step("remove the note")?;
        let note = self.folder.join(MOVING);
        match fs::remove_file(&note) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io_failure(&note)(error)),
            _ => Ok(()),
        }
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        self.step("move")?;
        rename(from, to)
    }

    fn clear(&self, folder: &Path) -> Result<()> {
        self.step("clear")?;
        clear(folder, &[self.temporary()]).map(|_| ())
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
            // cut short while the note itself was written, by a version which didn't flush it: nothing was moved yet
            _ => self.remove_note()?,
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

    /// Registers those links anew which were registered so that a link could bring options along: `"program" "%1"`, without the `--`.
    /// Only those which open this very program are touched.
    pub fn mend_links(&self) -> Result<()> {
        if Package::of_folder(&self.folder)?.is_none() {
            return Ok(());
        }
        system::mend(&self.places, &self.folder)
    }

    /// Removes the program and all the system knows of it. Files which aren't ours stay, and their folder with them.
    ///
    /// The launcher goes as the last program, and what the system knows of it after that: as long as anything fails, RuSzyna can be
    /// removed again from where it was.
    pub fn remove(&self) -> Result<Removed> {
        self.undo_cut_short()?;
        let package = self.installed()?;
        // Windows moves a program which runs, but not to another disk
        let temporary = self.temporary();
        let mut away = vec![temporary.clone()];
        away.extend(self.folder.parent().map(ToOwned::to_owned));
        let mut aside = clear(&self.folder.join(NEW), &away)?;
        aside.extend(clear(&self.folder.join(OLD), &away)?);
        let launcher = program(Path::new(""), LAUNCHER);
        let mut files = package.files;
        files.sort_by_key(|file| (file.program, Path::new(&file.path) == launcher));
        let mut names: Vec<String> = files.into_iter().map(|file| file.path).collect();
        let mut remove_all = |names: &[String]| -> Result<()> {
            for path in names.iter().map(|name| self.folder.join(name)) {
                if path.exists() {
                    self.step("remove")?;
                    aside.extend(remove_file(&path, &away)?);
                }
            }
            Ok(())
        };
        remove_all(&names)?;
        system::forget(&self.places, &self.folder)?;
        // without its list nobody knows any more that this is an installed RuSzyna: from there on it is gone, and what can't be deleted
        // is one of the files which are left
        let lists = [MOVING_PART, package::MANIFEST, INSTALLED].map(str::to_owned);
        remove_all(&lists[..2])?;
        let _ = remove_all(&lists[2..]);
        aside.retain(|path| !path.starts_with(&temporary));
        names.extend(lists);
        self.tidy(&names);
        // Windows keeps a folder which a program is in
        if std::env::current_dir().is_ok_and(|here| here.starts_with(&self.folder)) {
            let _ = std::env::set_current_dir(std::env::temp_dir());
        }
        let left = fs::read_dir(&self.folder).map_or(0, Iterator::count);
        if left == 0 {
            let _ = fs::remove_dir(&self.folder);
        }
        Ok(Removed { left, aside })
    }
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(io_failure(folder))?;
    }
    fs::rename(from, to).map_err(io_failure(from))
}

/// Deletes a file. Windows doesn't delete a program which runs, but lets it be moved within its disk: then it goes into the first of the
/// folders `away` which takes it, and the answer says where it is.
fn remove_file(path: &Path, away: &[PathBuf]) -> Result<Option<PathBuf>> {
    let Err(error) = fs::remove_file(path) else {
        return Ok(None);
    };
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let free = |folder: &PathBuf| {
        (0..100)
            .map(|number| folder.join(format!("removed-{}-{number}-{name}", std::process::id())))
            .find(|to| !to.exists())
    };
    let moved = (away.iter().filter_map(free)).find(|to| fs::rename(path, to).is_ok());
    moved.map(Some).ok_or_else(|| io_failure(path)(error))
}

/// Deletes one of our own folders with all it has, and says which programs of it were put away as in [`remove_file`].
fn clear(folder: &Path, away: &[PathBuf]) -> Result<Vec<PathBuf>> {
    if !folder.exists() || fs::remove_dir_all(folder).is_ok() {
        return Ok(Vec::new());
    }
    // a program in it still runs
    let mut aside = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(at) = folders.pop() {
        for entry in fs::read_dir(&at).map_err(io_failure(&at))?.flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                _ => aside.extend(remove_file(&entry.path(), away)?),
            }
        }
    }
    fs::remove_dir_all(folder).map_err(io_failure(folder))?;
    Ok(aside)
}

/// The version of a package for this computer.
pub(crate) fn look_into(path: &Path) -> Result<String> {
    let (package, _) = package::open(path)?;
    package.fits_this_computer()?;
    Ok(package.version)
}

pub(crate) fn enough_room(folder: &Path, bytes: u64) -> Result<()> {
    let there = folder.ancestors().find(|folder| folder.is_dir());
    match there.and_then(free_space) {
        Some(free) if free < bytes + SPARE => {
            let (path, needed) = (folder.display(), size(bytes + SPARE));
            Err(say!("program.no_room", path = path, needed = needed, free = size(free)).into())
        }
        _ => Ok(()),
    }
}
