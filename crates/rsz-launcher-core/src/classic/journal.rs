// SPDX-License-Identifier: MPL-2.0
//! Changing the folder of the original game so that it can be put back exactly.
//!
//! The original knows nothing of layers, so what it is to see has to be copied into its folder. Before each file is written,
//! a copy of the one it replaces is kept and a line of the journal is on the disk; whatever happens after that, a loss of
//! power included, [`Journal::undo`] can put everything back.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rsz_vfs::{UserDir, VfsPath};
use serde::{Deserialize, Serialize};

use crate::text::{Message, Result, io_failure, say};

/// The version of the format of the journal.
const VERSION: u32 = 1;
/// The largest journal read.
const JOURNAL_LIMIT: u64 = 1 << 30;
/// The end of the name of a file which isn't whole yet.
const UNFINISHED: &str = ".ruszyna-unfinished";

/// The consent of the player to change the folder of the original game. It names the folder, so that a consent to one isn't
/// taken for one to another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    /// The folder of the game which may be written to.
    pub write_to: PathBuf,
}

impl Consent {
    /// An error unless it is for this folder.
    pub(super) fn allows(&self, game: &Path) -> Result<()> {
        let real = |path: &Path| fs::canonicalize(path).map_err(io_failure(path));
        if self.write_to.as_os_str().is_empty() || real(game)? != real(&self.write_to)? {
            return Err(say!("classic.no_consent", path = game.display()).into());
        }
        Ok(())
    }
}

/// One line of the journal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line {
    /// The first one.
    Begin {
        version: u32,
        game: PathBuf,
        fingerprint: String,
        at: u64,
    },
    /// A folder which wasn't there.
    Folder { path: String },
    /// A file about to be written.
    File {
        path: String,
        /// The number of the copy of the one it replaces.
        saved: Option<u64>,
        /// BLAKE3 of the one it replaces.
        before: Option<String>,
        /// BLAKE3 of what is written.
        after: String,
        /// When the one it replaces was changed, nanoseconds since 1970.
        modified: Option<u64>,
    },
    /// Everything is written.
    Done,
}

/// What the folder of the game is to have.
pub(super) trait Source {
    /// The bytes.
    fn content(&self) -> Result<Vec<u8>>;
}

impl Source for Vec<u8> {
    fn content(&self) -> Result<Vec<u8>> {
        Ok(self.clone())
    }
}

/// What was put back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Undone {
    /// Files which were added and are gone again.
    pub removed: usize,
    /// Files which have their old content again.
    pub restored: usize,
    /// Files somebody has changed since. They were left as they are; the ones from before are in the folder `left`.
    pub left: Vec<String>,
    /// Where that folder is, if there is anything in it.
    pub left_folder: Option<PathBuf>,
}

/// A set of changes to the folder of the game, and their record.
#[derive(Debug)]
pub struct Journal {
    dir: UserDir,
}

/// What a journal says of the state of the game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    /// The folder which was changed.
    pub game: PathBuf,
    /// Tells one set of changes from another.
    pub fingerprint: String,
    /// When, in seconds since 1970.
    pub at: u64,
    /// How many files were written.
    pub files: usize,
    /// Whether all of them were: false after a loss of power in the middle.
    pub finished: bool,
}

/// Nobody else changes the folder of the game while it is there.
struct Lock(fs::File);

impl Drop for Lock {
    fn drop(&mut self) {
        // closing it isn't enough where programs are started by a fork: one which begins in this moment has the file open too
        let _ = self.0.unlock();
    }
}

impl Journal {
    /// The journal which is kept in this folder of the player's.
    pub fn open(dir: UserDir) -> Self {
        Self { dir }
    }

    /// What is applied now, if anything.
    pub fn applied(&self) -> Result<Option<Applied>> {
        let lines = self.read()?;
        let Some(Line::Begin {
            game,
            fingerprint,
            at,
            ..
        }) = lines.first()
        else {
            return Ok(None);
        };
        Ok(Some(Applied {
            game: game.clone(),
            fingerprint: fingerprint.clone(),
            at: *at,
            files: lines
                .iter()
                .filter(|line| matches!(line, Line::File { .. }))
                .count(),
            finished: matches!(lines.last(), Some(Line::Done)),
        }))
    }

    /// Writes the files into the folder of the game. What an earlier set of this journal changed is put back first. After a
    /// failure, and when `go_on` says no, everything is as it was before.
    ///
    /// `go_on` is told how many files are done.
    pub(super) fn apply(
        &self,
        game: &Path,
        consent: &Consent,
        fingerprint: &str,
        files: &[(VfsPath, Box<dyn Source + '_>)],
        go_on: &mut dyn FnMut(usize, &str) -> bool,
    ) -> Result<()> {
        consent.allows(game)?;
        let _lock = self.lock()?;
        self.undo_locked(game)?;
        let result = self.write_all(game, fingerprint, files, go_on);
        if let Err(failure) = result {
            // what went wrong first is what the player should hear, unless not even the way back works
            self.undo_locked(game)?;
            return Err(failure);
        }
        Ok(())
    }

    /// Puts the folder of the game back as it was before the changes. Nothing happens if there are none. `game` is where the game of the
    /// player is now: the whole folder may have been moved since.
    pub fn undo(&self, game: &Path) -> Result<Undone> {
        let _lock = self.lock()?;
        self.undo_locked(game)
    }

    fn lock(&self) -> Result<Lock> {
        self.dir.create_folder("")?;
        let path = self.dir.disk_path("lock")?;
        let open = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path);
        let file = open.map_err(io_failure(&path))?;
        match file.try_lock() {
            Ok(()) => Ok(Lock(file)),
            Err(fs::TryLockError::WouldBlock) => Err(say!("classic.busy").into()),
            Err(fs::TryLockError::Error(error)) => Err(io_failure(&path)(error)),
        }
    }

    fn read(&self) -> Result<Vec<Line>> {
        if !self.dir.exists("journal.jsonl") {
            return Ok(Vec::new());
        }
        let bytes = self.dir.read("journal.jsonl", JOURNAL_LIMIT)?;
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = Vec::new();
        for (number, line) in text.lines().enumerate() {
            match serde_json::from_str(line) {
                Ok(Line::Begin { version, .. }) if version > VERSION => {
                    return Err(say!("error.newer_file", file = "journal.jsonl").into());
                }
                Ok(line) => lines.push(line),
                // the last line may be cut short: what it was about hadn't been done yet
                Err(_) if number + 1 == text.lines().count() => {}
                Err(error) => {
                    return Err(say!(
                        "classic.bad_journal",
                        line = number + 1,
                        reason = error.to_string()
                    )
                    .into());
                }
            }
        }
        Ok(lines)
    }

    fn write_all(
        &self,
        game: &Path,
        fingerprint: &str,
        files: &[(VfsPath, Box<dyn Source + '_>)],
        go_on: &mut dyn FnMut(usize, &str) -> bool,
    ) -> Result<()> {
        let mut journal = self.dir.append("journal.jsonl")?;
        let place = self.dir.disk_path("journal.jsonl")?;
        let mut note = |line: &Line| -> Result<()> {
            let mut text = serde_json::to_string(line).unwrap_or_default();
            text.push('\n');
            journal
                .write_all(text.as_bytes())
                .and_then(|()| journal.sync_data())
                .map_err(io_failure(&place))
        };
        note(&Line::Begin {
            version: VERSION,
            game: fs::canonicalize(game).map_err(io_failure(game))?,
            fingerprint: fingerprint.to_owned(),
            at: crate::date::now(),
        })?;
        let mut made = HashSet::new();
        let mut places = Places::new(game);
        for (number, (path, source)) in files.iter().enumerate() {
            if !go_on(number, path.as_str()) {
                return Err(say!("error.cancelled").into());
            }
            let target = places.of(path)?;
            let content = source.content()?;
            let after = blake3::hash(&content).to_hex().to_string();
            let old = match fs::File::open(&target) {
                Ok(file) => Some(read_whole(file, &target)?),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(io_failure(&target)(error)),
            };
            let before = old
                .as_ref()
                .map(|(bytes, _)| blake3::hash(bytes).to_hex().to_string());
            if before.as_ref() == Some(&after) {
                continue;
            }
            let mut saved = None;
            let mut modified = None;
            if let Some((bytes, time)) = &old {
                self.dir.write(&format!("saved/{number}"), bytes)?;
                saved = Some(number as u64);
                modified = time.and_then(|time| {
                    let since = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
                    u64::try_from(since.as_nanos()).ok()
                });
            }
            // the folders on the way, each noted before it is made
            let mut missing = Vec::new();
            let mut folder = target.parent();
            while let Some(path) = folder.filter(|path| !path.exists() && path.starts_with(game)) {
                missing.push(path.to_owned());
                folder = path.parent();
            }
            for folder in missing.into_iter().rev() {
                if made.insert(folder.clone()) {
                    let name = folder
                        .strip_prefix(game)
                        .unwrap_or(&folder)
                        .to_string_lossy()
                        .replace('\\', "/");
                    note(&Line::Folder { path: name })?;
                }
                fs::create_dir(&folder).map_err(io_failure(&folder))?;
            }
            let name = target
                .strip_prefix(game)
                .unwrap_or(&target)
                .to_string_lossy()
                .replace('\\', "/");
            note(&Line::File {
                path: name,
                saved,
                before,
                after,
                modified,
            })?;
            replace(&target, &content, None)?;
        }
        note(&Line::Done)
    }

    /// The folder to put back, by the first line of the journal: the one which was changed, or `now`, if all of it was moved there. The
    /// journal is a file like any other, so what it names is written to only if it is the game of the player or has the shape of one.
    fn place(&self, lines: &[Line], changed: &Path, now: &Path) -> Result<PathBuf> {
        let real = |path: &Path| fs::canonicalize(path).ok().filter(|path| path.is_dir());
        let now = real(now);
        if let Some(changed) = real(changed)
            && (now.as_ref() == Some(&changed) || crate::find::looks_right(&changed))
        {
            return Ok(changed);
        }
        match now {
            Some(now) if was_moved(lines, &now)? => Ok(now),
            _ => Err(say!("classic.game_gone", path = changed.display()).into()),
        }
    }

    /// Notes that the game is in another folder now. An undoing which is cut short goes on there, though less and less of what was
    /// written is left to know the folder by.
    fn note_moved(&self, lines: &mut [Line], to: &Path) -> Result<()> {
        if let Some(Line::Begin { game, .. }) = lines.first_mut() {
            to.clone_into(game);
        }
        let mut text = String::new();
        for line in lines.iter() {
            text.push_str(&serde_json::to_string(line).unwrap_or_default());
            text.push('\n');
        }
        Ok(self.dir.write("journal.jsonl", text.as_bytes())?)
    }

    fn undo_locked(&self, now: &Path) -> Result<Undone> {
        let mut lines = self.read()?;
        let mut undone = Undone::default();
        let Some(Line::Begin { game: changed, .. }) = lines.first() else {
            // copies made for a journal whose first line never got to the disk
            self.forget()?;
            return Ok(undone);
        };
        let changed = changed.clone();
        let game = &self.place(&lines, &changed, now)?;
        if fs::canonicalize(&changed).ok().as_ref() != Some(game) {
            self.note_moved(&mut lines, game)?;
        }
        let mut folders = BTreeSet::new();
        let mut places = Places::new(game);
        for line in lines.iter().rev() {
            match line {
                Line::File {
                    path,
                    saved,
                    before,
                    after,
                    modified,
                } => {
                    let Ok(name) = VfsPath::parse(path) else {
                        continue;
                    };
                    let target = places.of(&name)?;
                    let _ = fs::remove_file(unfinished(&target));
                    let now = sum_of(&target)?;
                    if now == *before {
                        continue;
                    }
                    let copy = saved.map(|number| format!("saved/{number}"));
                    if now.is_none() || now.as_ref() == Some(after) {
                        match &copy {
                            Some(copy) => {
                                let time = modified.map(|since| {
                                    SystemTime::UNIX_EPOCH + std::time::Duration::from_nanos(since)
                                });
                                let old = self.dir.read(copy, u64::MAX)?;
                                replace(&target, &old, time)?;
                                undone.restored += 1;
                            }
                            None => {
                                fs::remove_file(&target).map_err(io_failure(&target))?;
                                undone.removed += 1;
                            }
                        }
                    } else {
                        undone.left.push(name.to_string());
                        if let Some(copy) = &copy {
                            let old = self.dir.read(copy, u64::MAX)?;
                            self.dir.write(&format!("left/{name}"), &old)?;
                            undone.left_folder = Some(self.dir.disk_path("left")?);
                        }
                    }
                }
                Line::Folder { path } => {
                    folders.extend(VfsPath::parse(path));
                }
                Line::Begin { .. } | Line::Done => {}
            }
        }
        // the deepest first; one with something of somebody else's in it stays
        for folder in folders.iter().rev() {
            let _ = fs::remove_dir(places.of(folder)?);
        }
        self.forget()?;
        undone.left.sort();
        Ok(undone)
    }

    /// The journal goes last: until then the undoing can be done again.
    fn forget(&self) -> Result<()> {
        if self.dir.exists("journal.jsonl") {
            self.dir.remove_file("journal.jsonl")?;
        }
        if self.dir.exists("saved") {
            self.dir.remove_folder("saved")?;
        }
        Ok(())
    }
}

/// What the journal has done, for the player.
impl Undone {
    /// In one sentence.
    pub fn message(&self) -> Message {
        if self.left.is_empty() {
            say!("classic.undone", removed = self.removed, restored = self.restored)
        } else {
            say!(
                "classic.undone_but",
                removed = self.removed,
                restored = self.restored,
                left = self.left.len()
            )
        }
    }
}

/// Whether the game in this folder is the one the lines are about: most of what was written has to be there as it was written. A fresh
/// installation has none of it, or little which came to it in another way, and has to be left alone. If nothing was written yet, any will do.
fn was_moved(lines: &[Line], game: &Path) -> Result<bool> {
    let mut places = Places::new(game);
    let (mut ours, mut others) = (0_usize, 0_usize);
    for line in lines {
        let Line::File {
            path, before, after, ..
        } = line
        else {
            continue;
        };
        let Ok(name) = VfsPath::parse(path) else {
            continue;
        };
        let now = sum_of(&places.of(&name)?)?;
        if now.as_ref() == Some(after) {
            ours += 1;
        } else if now != *before {
            others += 1;
        }
    }
    let nothing_written = !lines.iter().any(|line| matches!(line, Line::File { .. }));
    Ok(ours > others || nothing_written)
}

/// BLAKE3 of a file, if it is there.
fn sum_of(path: &Path) -> Result<Option<String>> {
    match fs::File::open(path) {
        Ok(file) => Ok(Some(
            blake3::hash(&read_whole(file, path)?.0).to_hex().to_string(),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_failure(path)(error)),
    }
}

fn read_whole(mut file: fs::File, path: &Path) -> Result<(Vec<u8>, Option<SystemTime>)> {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(io_failure(path))?;
    let time = file.metadata().and_then(|data| data.modified()).ok();
    Ok((bytes, time))
}

fn unfinished(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(UNFINISHED);
    name.into()
}

/// The new content comes in one step: a reader sees the old file or the new one, never a part.
fn replace(target: &Path, content: &[u8], modified: Option<SystemTime>) -> Result<()> {
    let part = unfinished(target);
    let write = || {
        let mut file = fs::File::create(&part)?;
        file.write_all(content)?;
        if let Some(time) = modified {
            file.set_modified(time)?;
        }
        file.sync_data()?;
        drop(file);
        fs::rename(&part, target)
    };
    write().map_err(|error| {
        let _ = fs::remove_file(&part);
        io_failure(target)(error)
    })
}

/// Where the paths of the game are on the disk. Each part is spelled as it is there, in whatever case it was asked for, so
/// that replacing a file doesn't rename it; those missing are spelled as they were asked for the first time.
struct Places<'g> {
    game: &'g Path,
    /// By the folder and the name in lower case: how it is spelled, and whether it is a link.
    folders: HashMap<PathBuf, HashMap<String, (OsString, bool)>>,
}

impl<'g> Places<'g> {
    fn new(game: &'g Path) -> Self {
        Self {
            game,
            folders: HashMap::new(),
        }
    }

    /// Links aren't followed: they may lead anywhere.
    fn of(&mut self, path: &VfsPath) -> Result<PathBuf> {
        let mut place = self.game.to_owned();
        for part in path.as_str().split('/').filter(|part| !part.is_empty()) {
            let folder = self.folders.entry(place.clone()).or_insert_with(|| list(&place));
            let (name, is_link) = folder
                .entry(part.to_lowercase())
                .or_insert_with(|| (part.into(), false));
            place.push(name);
            if *is_link {
                return Err(say!("classic.link", path = place.display()).into());
            }
        }
        Ok(place)
    }
}

fn list(folder: &Path) -> HashMap<String, (OsString, bool)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let named = entries.map(|entry| {
        let is_link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
        (
            entry.file_name().to_string_lossy().to_lowercase(),
            (entry.file_name(), is_link),
        )
    });
    named.collect()
}

#[cfg(test)]
#[path = "moved_tests.rs"]
mod moved_tests;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// Everything below a folder: the content and the time of the files, and the folders.
    pub type Picture = BTreeMap<String, Option<(Vec<u8>, SystemTime)>>;

    /// Looks at a folder.
    pub fn picture(root: &Path) -> Picture {
        let mut all = BTreeMap::new();
        let mut open = vec![root.to_owned()];
        while let Some(folder) = open.pop() {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if path.is_dir() {
                    all.insert(name, None);
                    open.push(path);
                } else {
                    let time = entry.metadata().unwrap().modified().unwrap();
                    all.insert(name, Some((fs::read(&path).unwrap(), time)));
                }
            }
        }
        all
    }

    pub struct Setup {
        pub folder: tempfile::TempDir,
        pub journal: Journal,
        pub game: PathBuf,
    }

    pub fn setup() -> Setup {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("game");
        fs::create_dir_all(game.join("Scenery")).unwrap();
        fs::write(game.join("Scenery/td.scn"), "old").unwrap();
        let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        fs::File::options()
            .write(true)
            .open(game.join("Scenery/td.scn"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        let dir = UserDir::open(&folder.path().join("own"), &[&game]).unwrap();
        Setup {
            journal: Journal::open(dir),
            folder,
            game,
        }
    }

    pub type Files = Vec<(VfsPath, Box<dyn Source>)>;

    pub fn files(list: &[(&str, &str)]) -> Files {
        let one = |(path, text): &(&str, &str)| {
            let source: Box<dyn Source> = Box::new(text.as_bytes().to_vec());
            (VfsPath::parse(path).unwrap(), source)
        };
        list.iter().map(one).collect()
    }

    pub fn consent(game: &Path) -> Consent {
        Consent {
            write_to: game.to_owned(),
        }
    }

    #[test]
    fn changed_and_put_back_exactly() {
        let Setup {
            folder: _folder,
            journal,
            game,
        } = setup();
        let before = picture(&game);
        let set = files(&[
            ("scenery/TD.scn", "new"),
            ("dynamic/pkp/x/a.fiz", "x"),
            ("dynamic/pkp/x/b.fiz", "y"),
        ]);
        journal
            .apply(&game, &consent(&game), "one", &set, &mut |_, _| true)
            .unwrap();
        assert_eq!(fs::read(game.join("Scenery/td.scn")).unwrap(), b"new");
        assert_eq!(fs::read(game.join("dynamic/pkp/x/b.fiz")).unwrap(), b"y");
        let applied = journal.applied().unwrap().unwrap();
        assert!(applied.finished && applied.files == 3 && applied.fingerprint == "one");
        // another set takes the place of the first one
        journal
            .apply(
                &game,
                &consent(&game),
                "two",
                &files(&[("new.txt", "n")]),
                &mut |_, _| true,
            )
            .unwrap();
        assert_eq!(fs::read(game.join("Scenery/td.scn")).unwrap(), b"old");
        assert!(!game.join("dynamic").exists());
        let undone = journal.undo(&game).unwrap();
        assert_eq!((undone.removed, undone.restored), (1, 0));
        assert_eq!(picture(&game), before);
        assert_eq!(journal.applied().unwrap(), None);
        assert_eq!(journal.undo(&game).unwrap(), Undone::default());
    }

    #[test]
    fn nothing_without_consent_to_this_very_folder() {
        let Setup {
            folder,
            journal,
            game,
        } = setup();
        let other = folder.path().join("other");
        fs::create_dir(&other).unwrap();
        let before = picture(&game);
        let failure = journal
            .apply(&game, &consent(&other), "", &files(&[("a", "b")]), &mut |_, _| {
                true
            })
            .unwrap_err();
        assert_eq!(failure.message.key, "classic.no_consent");
        assert_eq!(picture(&game), before);
    }

    #[test]
    fn stopped_in_the_middle_or_failed() {
        let Setup {
            folder: _folder,
            journal,
            game,
        } = setup();
        let before = picture(&game);
        let set = files(&[("scenery/td.scn", "new"), ("a/b/c", "x"), ("d", "y")]);
        let failure = journal
            .apply(&game, &consent(&game), "", &set, &mut |done, _| done < 2)
            .unwrap_err();
        assert_eq!(failure.message.key, "error.cancelled");
        assert_eq!(picture(&game), before);
        // a file where a folder is wanted
        let set = files(&[("scenery/td.scn", "new"), ("scenery/td.scn/inside", "x")]);
        journal
            .apply(&game, &consent(&game), "", &set, &mut |_, _| true)
            .unwrap_err();
        assert_eq!(picture(&game), before);
    }

    /// The power goes at any line of the journal, before or after the change the line is about.
    #[test]
    fn after_a_loss_of_power() {
        let set = [("scenery/td.scn", "new"), ("a/b/c", "x"), ("d", "y")];
        let whole = {
            let Setup {
                folder: _folder,
                journal,
                game,
            } = setup();
            journal
                .apply(&game, &consent(&game), "", &files(&set), &mut |_, _| true)
                .unwrap();
            journal.read().unwrap().len()
        };
        for lines in 0..=whole {
            for cut in [false, true] {
                let Setup {
                    folder: _folder,
                    journal,
                    game,
                } = setup();
                let before = picture(&game);
                journal
                    .apply(&game, &consent(&game), "", &files(&set), &mut |_, _| true)
                    .unwrap();
                // as if nothing after so many lines had happened
                let place = journal.dir.disk_path("journal.jsonl").unwrap();
                let text = fs::read_to_string(&place).unwrap();
                let kept: Vec<&str> = text.lines().take(lines).collect();
                for line in journal.read().unwrap().iter().skip(lines).rev() {
                    match line {
                        Line::File {
                            path,
                            saved: Some(number),
                            ..
                        } => {
                            let old = journal.dir.read(&format!("saved/{number}"), 1000).unwrap();
                            let time = before["Scenery/td.scn"].as_ref().unwrap().1;
                            replace(&game.join(path), &old, Some(time)).unwrap();
                        }
                        Line::File { path, .. } => fs::remove_file(game.join(path)).unwrap(),
                        Line::Folder { path } => fs::remove_dir(game.join(path)).unwrap(),
                        _ => {}
                    }
                }
                let mut text: String = kept.iter().flat_map(|line| [line, "\n"]).collect();
                if cut {
                    // the change of the last whole line hadn't been made, and another line was begun
                    text.push_str("{\"file\":{\"pa");
                }
                fs::write(&place, text).unwrap();
                journal.undo(&game).unwrap();
                assert_eq!(picture(&game), before, "{lines} lines, cut: {cut}");
            }
        }
    }

    #[test]
    fn what_others_changed_is_left() {
        let Setup {
            folder: _folder,
            journal,
            game,
        } = setup();
        let set = files(&[("scenery/td.scn", "new"), ("a/b", "x"), ("a/c", "x")]);
        journal
            .apply(&game, &consent(&game), "", &set, &mut |_, _| true)
            .unwrap();
        fs::write(game.join("Scenery/td.scn"), "from an update").unwrap();
        fs::write(game.join("a/b"), "mine").unwrap();
        let undone = journal.undo(&game).unwrap();
        assert_eq!(undone.left, ["Scenery/td.scn", "a/b"], "spelled as they were");
        assert_eq!(undone.removed, 1);
        assert_eq!(fs::read(game.join("Scenery/td.scn")).unwrap(), b"from an update");
        let left = undone.left_folder.clone().unwrap();
        assert_eq!(fs::read(left.join("Scenery/td.scn")).unwrap(), b"old");
        assert_eq!(undone.message().key, "classic.undone_but");
    }

    #[test]
    fn a_broken_journal_is_said_and_not_guessed_at() {
        let Setup {
            folder: _folder,
            journal,
            game,
        } = setup();
        journal.dir.write("journal.jsonl", b"{\n{}\n").unwrap();
        assert_eq!(
            journal.undo(&game).unwrap_err().message.key,
            "classic.bad_journal"
        );
        assert!(journal.dir.exists("journal.jsonl"));
    }
}
