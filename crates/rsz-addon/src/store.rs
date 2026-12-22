// SPDX-License-Identifier: MPL-2.0
//! The installed add-ons.
//!
//! ```text
//! addons.toml             the state: what is installed, switched on, and in what order
//! addons.lock             held by the program which changes them
//! ep07-pack/7/            the package number 7 of the add-on ep07-pack
//!     files/              what the game sees, the root of its layer
//!     documents/          readmes, for the player
//!     files.txt           the hash and the size of every file
//!     package.toml        what the state says of the package, for making the state again
//! .unpacking/             what is being unpacked
//! ```
//!
//! A package never changes once it has its place: a new version gets a folder of its own. Only the state is written again, and
//! always whole. Before a folder is made or deleted the state names it as one to discard, so whatever a crash leaves
//! behind is known and is deleted the next time.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, TryLockError};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rsz_vfs::{Layer, LayerSource, UserDir, Vfs, VfsPath};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::manifest::compare_versions;
use crate::message::Message;
use crate::names::is_slug;
use crate::plan::{in_game, is_merged};
use crate::records::{self, FileRecord};
use crate::state::{Addon, Package, STATE, State, folder_of, parse_folder};
use crate::watch::{Meter, Stage, Watch};

pub(crate) const UNPACKING: &str = ".unpacking";
const LOCK: &str = "addons.lock";
pub(crate) const FILES: &str = "files";
pub(crate) const DOCUMENTS: &str = "documents";
pub(crate) const RECORDS: &str = "files.txt";
pub(crate) const PACKAGE: &str = "package.toml";
/// The largest state, list of files and the like which is read.
const SIZE_LIMIT: u64 = 256 << 20;

/// The installed add-ons, open for changes. One program at a time can have them open; the game itself only needs
/// [`read_layers`].
#[derive(Debug)]
pub struct Store {
    pub(crate) dir: UserDir,
    pub(crate) state: State,
    recovery: Recovery,
    /// Held as long as this lives.
    _lock: File,
    #[cfg(test)]
    pub(crate) crash: crate::crash::Crash,
}

/// What was put in order when the add-ons were opened.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Recovery {
    /// The state was broken or gone, and was made again of the folders. The add-ons are switched off then, since nobody
    /// knows which were on. This is the name the broken file was given, empty when there was none.
    pub rebuilt: Option<String>,
    /// How many folders left by a stopped installation or removal were deleted.
    pub discarded: usize,
}

/// What the file `package.toml` has.
#[derive(Serialize, Deserialize)]
pub(crate) struct PackageFile {
    pub id: String,
    pub declared: bool,
    pub package: Package,
}

/// What [`Store::verify`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Verification {
    /// How many files were read.
    pub checked: usize,
    /// Files which are gone.
    pub missing: Vec<VfsPath>,
    /// Files whose content isn't what was installed.
    pub changed: Vec<VfsPath>,
    /// Files, folders and links somebody added.
    pub added: Vec<String>,
    /// Files which weren't kept, since the game had the same, but which the game no longer has. The add-on needs to be
    /// installed again.
    pub gone_from_game: Vec<VfsPath>,
}

impl Verification {
    /// Whether the add-on is as it was installed.
    pub fn is_good(&self) -> bool {
        self.missing.is_empty()
            && self.changed.is_empty()
            && self.added.is_empty()
            && self.gone_from_game.is_empty()
    }
}

/// A file which several of the add-ons switched on have.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Overlap {
    /// Its path in the game.
    pub path: VfsPath,
    /// The ids of the add-ons, from the bottom to the top. The game sees the file of the last one.
    pub addons: Vec<String>,
    /// All of them have the same file, so it doesn't matter which one is seen.
    pub same: bool,
    /// The entries of all of them are read, so that none hides another.
    pub merged: bool,
}

/// Something the player should know of the installed add-ons.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "problem", rename_all = "snake_case")]
#[allow(missing_docs)] // `addon` has the problem because of the add-on `id`
pub enum Problem {
    /// An add-on it needs isn't installed.
    Missing { addon: String, id: String },
    /// An add-on it needs is switched off.
    Disabled { addon: String, id: String },
    /// An add-on it needs is older than `version`.
    Old {
        addon: String,
        id: String,
        version: String,
    },
    /// Its files are gone from the disk.
    FolderMissing { addon: String },
}

impl Problem {
    /// The text for the player.
    pub fn message(&self) -> Message {
        match self {
            Problem::Missing { addon, id } => Message::new("addon.problem.missing")
                .with("addon", addon)
                .with("id", id),
            Problem::Disabled { addon, id } => Message::new("addon.problem.disabled")
                .with("addon", addon)
                .with("id", id),
            Problem::Old { addon, id, version } => Message::new("addon.problem.old")
                .with("addon", addon)
                .with("id", id)
                .with("version", version),
            Problem::FolderMissing { addon } => {
                Message::new("addon.problem.folder_missing").with("addon", addon)
            }
        }
    }
}

impl Store {
    /// Opens the add-ons in this folder, which nothing else should be in, and puts in order what a crash may have left.
    /// An empty folder is one without add-ons.
    pub fn open(dir: UserDir) -> Result<Self> {
        let lock_path = dir.disk_path(LOCK)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(Error::io(&lock_path))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Error::Busy),
            Err(TryLockError::Error(error)) => return Err(Error::io(lock_path)(error)),
        }

        let mut recovery = Recovery::default();
        for entry in dir.list("")? {
            // a state whose writing was stopped
            if !entry.is_folder && entry.name.starts_with("addons.toml.") && entry.name.ends_with(".tmp") {
                dir.remove_file(&entry.name)?;
            }
        }
        let kept = match read_state(&dir)? {
            Kept::State(state) => Some(state),
            Kept::Nothing => None,
            Kept::Broken => {
                recovery.rebuilt = Some(set_aside(&dir)?);
                None
            }
        };
        let is_new = kept.is_none();
        let state = match kept {
            Some(state) => state,
            None => rebuild(&dir)?,
        };
        if is_new && !state.addons.is_empty() {
            recovery.rebuilt.get_or_insert_default();
        }
        let mut store = Self {
            dir,
            state,
            recovery,
            _lock: lock,
            #[cfg(test)]
            crash: Default::default(),
        };
        if store.dir.exists(UNPACKING) {
            // it may be in use by a scanner; the next installation needs it empty and will tell
            if retry(|| store.dir.remove_folder(UNPACKING)).is_ok() {
                store.recovery.discarded += 1;
            }
        }
        if is_new {
            store.commit(store.state.clone())?;
        }
        store.recovery.discarded += store.discard()?;
        Ok(store)
    }

    /// What was put in order when they were opened.
    pub fn recovery(&self) -> &Recovery {
        &self.recovery
    }

    /// The add-ons in the order of their layers, from the bottom to the top.
    pub fn addons(&self) -> &[Addon] {
        &self.state.addons
    }

    /// The add-on of this id.
    pub fn get(&self, id: &str) -> Option<&Addon> {
        self.state.addons.iter().find(|addon| addon.id == id)
    }

    fn known(&self, id: &str) -> Result<&Addon> {
        self.get(id).ok_or_else(|| Error::UnknownAddon(id.to_owned()))
    }

    /// The folder with the files of the package in use, to be read only.
    pub fn folder(&self, id: &str) -> Result<PathBuf> {
        self.path_in(self.known(id)?, FILES)
    }

    /// The folder with the readmes of the package in use. It isn't there when it has none.
    pub fn documents(&self, id: &str) -> Result<PathBuf> {
        self.path_in(self.known(id)?, DOCUMENTS)
    }

    fn path_in(&self, addon: &Addon, name: &str) -> Result<PathBuf> {
        let folder = folder_of(&addon.id, addon.current);
        Ok(self.dir.disk_path(&format!("{folder}/{name}"))?)
    }

    /// The files of the package in use, in the order of their paths.
    pub fn files(&self, id: &str) -> Result<Vec<FileRecord>> {
        let path = self.path_in(self.known(id)?, RECORDS)?;
        let broken = |reason| Error::BrokenPackage {
            path: path.clone(),
            reason,
        };
        let text = read_text(&path)?.ok_or_else(|| broken("not a text".into()))?;
        records::parse(&text).map_err(broken)
    }

    /// Switches an add-on on or off.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        self.change(id, |addon| addon.enabled = enabled)
    }

    fn change(&mut self, id: &str, change: impl FnOnce(&mut Addon)) -> Result<()> {
        let mut state = self.state.clone();
        let addon = state.addons.iter_mut().find(|addon| addon.id == id);
        change(addon.ok_or_else(|| Error::UnknownAddon(id.to_owned()))?);
        self.commit(state)
    }

    /// Moves an add-on to this place, 0 being the bottom. A place above the top is the top.
    pub fn move_to(&mut self, id: &str, place: usize) -> Result<()> {
        let mut state = self.state.clone();
        let from = state.addons.iter().position(|addon| addon.id == id);
        let addon = state
            .addons
            .remove(from.ok_or_else(|| Error::UnknownAddon(id.to_owned()))?);
        state.addons.insert(place.min(state.addons.len()), addon);
        self.commit(state)
    }

    /// Puts all the add-ons in this order, from the bottom to the top.
    pub fn set_order(&mut self, ids: &[&str]) -> Result<()> {
        let places: HashMap<&str, usize> = ids.iter().enumerate().map(|(place, &id)| (id, place)).collect();
        let known = |addon: &Addon| places.contains_key(addon.id.as_str());
        if places.len() != ids.len()
            || ids.len() != self.state.addons.len()
            || !self.state.addons.iter().all(known)
        {
            return Err(Error::BadOrder);
        }
        let mut state = self.state.clone();
        state
            .addons
            .sort_by_key(|addon| places.get(addon.id.as_str()).copied());
        self.commit(state)
    }

    /// Removes an add-on with all its versions. Files the game still has open are deleted when the add-ons are opened the
    /// next time.
    pub fn uninstall(&mut self, id: &str) -> Result<()> {
        let addon = self.known(id)?;
        let folders: Vec<_> = addon
            .packages
            .iter()
            .map(|package| folder_of(id, package.number))
            .collect();
        let mut state = self.state.clone();
        state.addons.retain(|addon| addon.id != id);
        state.discard.extend(folders);
        self.commit(state)?;
        self.checkpoint()?;
        self.discard()?;
        Ok(())
    }

    /// Goes back to the version installed before the one in use.
    pub fn roll_back(&mut self, id: &str) -> Result<&Package> {
        let previous = self.known(id)?.previous().map(|package| package.number);
        let previous = previous.ok_or_else(|| Error::NoSuchPackage(id.to_owned()))?;
        self.use_package(id, previous)
    }

    /// Uses this one of the packages which are on the disk, as after going back too far.
    pub fn use_package(&mut self, id: &str, number: u32) -> Result<&Package> {
        let addon = self.known(id)?;
        if !addon.packages.iter().any(|package| package.number == number) {
            return Err(Error::NoSuchPackage(id.to_owned()));
        }
        self.change(id, |addon| addon.current = number)?;
        Ok(self.known(id)?.package())
    }

    /// Deletes the versions which aren't in use, to free the disk. There's nothing to go back to then.
    pub fn drop_others(&mut self, id: &str) -> Result<()> {
        self.prune(id, 1)
    }

    /// Keeps only so many of the newest packages, and the one in use.
    pub(crate) fn prune(&mut self, id: &str, keep: usize) -> Result<()> {
        let mut state = self.state.clone();
        let Some(addon) = state.addons.iter_mut().find(|addon| addon.id == id) else {
            return Err(Error::UnknownAddon(id.to_owned()));
        };
        let current = addon.current;
        let mut others = addon.packages.len().saturating_sub(keep.max(1));
        let discard = &mut state.discard;
        addon.packages.retain(|package| {
            if others == 0 || package.number == current {
                return true;
            }
            others -= 1;
            discard.push(folder_of(id, package.number));
            false
        });
        if state.discard == self.state.discard {
            return Ok(());
        }
        self.commit(state)?;
        self.checkpoint()?;
        self.discard()?;
        Ok(())
    }

    /// Reads every file of the package in use and compares it with what was installed. With the installation of the game
    /// also the files which weren't kept, as the game had the same.
    pub fn verify(&self, id: &str, game: Option<&Vfs>, watch: &mut dyn Watch) -> Result<Verification> {
        let records = self.files(id)?;
        let root = self.folder(id)?;
        let mut found = Verification::default();
        let checked = |record: &&FileRecord| !record.in_game || game.is_some();
        let total = records.iter().filter(checked).map(|record| record.size).sum();
        let mut meter = Meter::new(watch, Stage::Verifying, total);
        meter.advance(0, "")?;
        for record in records.iter().filter(checked) {
            let path = if record.in_game {
                in_game(game, &record.path).map(|file| file.disk_path())
            } else {
                Some(on_disk(&root, &record.path))
            };
            found.checked += 1;
            let hash =
                path.map(|path| hash_file(&path, record.size, |bytes| meter.advance(bytes, &record.path)));
            let list = match hash.transpose()?.unwrap_or(Hashed::Missing) {
                Hashed::Whole(hash) if hash == record.hash => continue,
                _ if record.in_game => &mut found.gone_from_game,
                Hashed::Missing => &mut found.missing,
                Hashed::Whole(_) | Hashed::OtherSize => &mut found.changed,
            };
            list.push(record.path.clone());
        }
        let known: HashSet<&VfsPath> = records
            .iter()
            .filter(|record| !record.in_game)
            .map(|record| &record.path)
            .collect();
        for entry in walkdir::WalkDir::new(&root).min_depth(1).follow_links(false) {
            // what can't be listed is missing already
            let Ok(entry) = entry else { continue };
            if entry.file_type().is_dir() {
                continue;
            }
            let path = entry.path().strip_prefix(&root).unwrap_or(entry.path());
            let path = path.to_string_lossy();
            let expected = VfsPath::parse(&path).is_ok_and(|path| known.contains(&path));
            if !expected || !entry.file_type().is_file() {
                found.added.push(path.replace('\\', "/"));
            }
        }
        found.added.sort();
        Ok(found)
    }

    /// The files which several of the add-ons switched on have.
    pub fn overlaps(&self) -> Result<Vec<Overlap>> {
        let mut users: BTreeMap<VfsPath, Vec<(&str, blake3::Hash)>> = BTreeMap::new();
        for addon in self.state.addons.iter().filter(|addon| addon.enabled) {
            for record in self.files(&addon.id)? {
                if !record.in_game {
                    users
                        .entry(record.path)
                        .or_default()
                        .push((&addon.id, record.hash));
                }
            }
        }
        let shared = users.into_iter().filter(|(_, users)| users.len() > 1);
        let overlap = |(path, users): (VfsPath, Vec<(&str, blake3::Hash)>)| Overlap {
            merged: is_merged(&path),
            same: users.windows(2).all(|pair| pair[0].1 == pair[1].1),
            addons: users.into_iter().map(|(id, _)| id.to_owned()).collect(),
            path,
        };
        Ok(shared.map(overlap).collect())
    }

    /// What the player should know: add-ons which are needed and aren't there, and files which are gone.
    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        for addon in self.state.addons.iter().filter(|addon| addon.enabled) {
            let name = || addon.id.clone();
            if !self.folder(&addon.id).is_ok_and(|folder| folder.is_dir()) {
                problems.push(Problem::FolderMissing { addon: name() });
            }
            for needed in &addon.package().dependencies {
                let id = needed.id.clone();
                problems.push(match self.get(&needed.id) {
                    None => Problem::Missing { addon: name(), id },
                    Some(other) if !other.enabled => Problem::Disabled { addon: name(), id },
                    Some(other) if compare_versions(&other.package().version, &needed.version).is_lt() => {
                        Problem::Old {
                            addon: name(),
                            id,
                            version: needed.version.clone(),
                        }
                    }
                    Some(_) => continue,
                });
            }
        }
        problems
    }

    /// The layers of the add-ons which are switched on, from the bottom to the top. One whose folder is gone is left out;
    /// [`Store::problems`] tells of it.
    pub fn layers(&self) -> Vec<LayerSource> {
        layers_of(&self.dir, &self.state)
    }

    /// Writes the state, and only then takes it for the present one.
    pub(crate) fn commit(&mut self, state: State) -> Result<()> {
        let text = state.to_text()?;
        // a scanner may have the old one open for a moment
        retry(|| self.dir.write(STATE, text.as_bytes()))?;
        self.state = state;
        Ok(())
    }

    /// Deletes the folders which belong to nobody, and says how many. Those in use by another program stay for the next
    /// time.
    pub(crate) fn discard(&mut self) -> Result<usize> {
        if self.state.discard.is_empty() {
            return Ok(0);
        }
        let mut state = self.state.clone();
        let mut deleted = 0;
        state.discard.retain(|folder| {
            // somebody may have edited the state: only a folder of a package nobody uses is deleted
            let Some((id, _)) = parse_folder(folder).filter(|_| !self.state.has_folder(folder)) else {
                return false;
            };
            if self.dir.exists(folder) {
                if retry(|| self.dir.remove_folder(folder)).is_err() && self.dir.exists(folder) {
                    return true;
                }
                deleted += 1;
            }
            // that of the add-on, if it was the last one in it
            if let Ok(place) = self.dir.disk_path(id) {
                let _ = fs::remove_dir(place);
            }
            false
        });
        self.commit(state)?;
        Ok(deleted)
    }

    /// Where the tests pretend that the power went off.
    pub(crate) fn checkpoint(&self) -> Result<()> {
        #[cfg(test)]
        self.crash.step()?;
        Ok(())
    }
}

/// The layers of the add-ons switched on in this folder, from the bottom to the top. For the game, which changes nothing
/// and may run while the launcher has them open. A folder without a state, or with a broken one, has none.
pub fn read_layers(dir: &UserDir) -> Result<Vec<LayerSource>> {
    Ok(match read_state(dir)? {
        Kept::State(state) => layers_of(dir, &state),
        Kept::Nothing | Kept::Broken => Vec::new(),
    })
}

/// Puts layers on the game: `game` at the bottom, each of `addons` above the one before.
pub fn mount(game: Arc<Layer>, addons: Vec<LayerSource>) -> Result<Vfs> {
    let mut layers = vec![game];
    for source in addons {
        layers.push(Arc::new(Layer::scan(source)?));
    }
    Ok(Vfs::new(layers)?)
}

fn layers_of(dir: &UserDir, state: &State) -> Vec<LayerSource> {
    let enabled = state.addons.iter().filter(|addon| addon.enabled);
    let layer = |addon: &Addon| {
        let folder = format!("{}/{FILES}", folder_of(&addon.id, addon.current));
        let root = dir.disk_path(&folder).ok()?;
        root.is_dir().then(|| LayerSource::addon(&addon.id, root))
    };
    enabled.filter_map(layer).collect()
}

enum Kept {
    State(State),
    Nothing,
    Broken,
}

fn read_state(dir: &UserDir) -> Result<Kept> {
    let text = match read_text(&dir.disk_path(STATE)?) {
        Err(Error::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
            return Ok(Kept::Nothing);
        }
        text => text?,
    };
    let state = text.map_or(Ok(None), |text| State::parse(&text))?;
    Ok(state.map_or(Kept::Broken, Kept::State))
}

/// The text of a file, `None` when it's none or far too large.
fn read_text(path: &Path) -> Result<Option<String>> {
    let read = || {
        let mut bytes = Vec::new();
        File::open(path)?.take(SIZE_LIMIT + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().map_err(Error::io(path))?;
    Ok((bytes.len() as u64 <= SIZE_LIMIT)
        .then(|| String::from_utf8(bytes).ok())
        .flatten())
}

/// Gives a broken state another name, in case somebody can still read something out of it.
fn set_aside(dir: &UserDir) -> Result<String> {
    let name = (1..)
        .map(|number| format!("addons.broken-{number}.toml"))
        .find(|name| !dir.exists(name))
        .unwrap_or_default();
    let (from, to) = (dir.disk_path(STATE)?, dir.disk_path(&name)?);
    fs::rename(&from, to).map_err(Error::io(from))?;
    Ok(name)
}

/// Makes the state of what the folders say.
fn rebuild(dir: &UserDir) -> Result<State> {
    let mut state = State::default();
    for folder in dir
        .list("")?
        .into_iter()
        .filter(|entry| entry.is_folder && is_slug(&entry.name))
    {
        let id = folder.name;
        let mut addon = Addon {
            id: id.clone(),
            enabled: false,
            declared: false,
            current: 0,
            packages: Vec::new(),
        };
        for entry in dir.list(&id)?.into_iter().filter(|entry| entry.is_folder) {
            let Some((_, number)) = parse_folder(&format!("{id}/{}", entry.name)) else {
                continue;
            };
            let path = dir.disk_path(&format!("{id}/{number}/{PACKAGE}"))?;
            let text = read_text(&path).ok().flatten();
            let kept = text.and_then(|text| toml::from_str::<PackageFile>(&text).ok());
            if let Some(kept) = kept.filter(|kept| kept.id == id && kept.package.number == number) {
                addon.declared = kept.declared;
                addon.packages.push(kept.package);
            }
            // numbers aren't given twice, even if that folder can't be made sense of
            state.next = state.next.max(number.saturating_add(1));
        }
        addon.packages.sort_by_key(|package| package.number);
        if let Some(newest) = addon.packages.last() {
            addon.current = newest.number;
            state.addons.push(addon);
        }
    }
    // as they were installed, which is most often their order
    state
        .addons
        .sort_by_key(|addon| addon.packages.first().map(|package| package.number));
    Ok(state)
}

/// Where a file of a package is.
pub(crate) fn on_disk(root: &Path, path: &VfsPath) -> PathBuf {
    let mut disk = root.to_owned();
    disk.extend(path.split('/'));
    disk
}

pub(crate) enum Hashed {
    Whole(blake3::Hash),
    OtherSize,
    Missing,
}

/// Hashes a file, unless it isn't there or its size is wrong. `advance` is told how many bytes were read.
pub(crate) fn hash_file(
    path: &Path,
    size: u64,
    mut advance: impl FnMut(u64) -> Result<()>,
) -> Result<Hashed> {
    let data = match fs::symlink_metadata(path) {
        Ok(data) => data,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            advance(size)?;
            return Ok(Hashed::Missing);
        }
        Err(error) => return Err(Error::io(path)(error)),
    };
    if !data.is_file() || data.len() != size {
        advance(size)?;
        return Ok(Hashed::OtherSize);
    }
    let mut file = File::open(path).map_err(Error::io(path))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0; usize::try_from(size).unwrap_or(BUFFER).clamp(1, BUFFER)];
    loop {
        let count = match file.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            read => read.map_err(Error::io(path))?,
        };
        hasher.update(&buffer[..count]);
        advance(count as u64)?;
        if count == 0 {
            return Ok(Hashed::Whole(hasher.finalize()));
        }
    }
}

/// How much is read at once.
pub(crate) const BUFFER: usize = 256 << 10;

/// Tries again for about two seconds while the system refuses: on Windows a virus scanner opens every new file, and a file
/// which is open can be neither renamed nor deleted.
pub(crate) fn retry<T>(mut work: impl FnMut() -> rsz_vfs::Result<T>) -> rsz_vfs::Result<T> {
    let mut wait = 10;
    loop {
        match work() {
            Err(rsz_vfs::Error::Io { source, .. }) if wait < 1000 && is_in_use(&source) => {
                std::thread::sleep(Duration::from_millis(wait));
                wait *= 2;
            }
            result => return result,
        }
    }
}

fn is_in_use(error: &io::Error) -> bool {
    // a sharing violation, and a folder in which a deleted file is still open
    matches!(
        error.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::ResourceBusy
    ) || (cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)))
}
