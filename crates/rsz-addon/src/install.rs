// SPDX-License-Identifier: MPL-2.0
//! Installing: everything or nothing.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use blake3::Hash;
use rsz_vfs::{Vfs, VfsPath};

use crate::archive::{Archive, Visitor, damaged};
use crate::check::listing;
use crate::content::{HEAD, Kind, is_program, kind_of};
use crate::error::{Error, Result};
use crate::mark::Mark;
use crate::plan::{Plan, PlannedFile, in_game};
use crate::records::{self, FileRecord};
use crate::state::{Addon, Package, folder_of};
use crate::store::{
    BUFFER, DOCUMENTS, FILES, Hashed, PACKAGE, PackageFile, RECORDS, Store, UNPACKING, hash_file, on_disk,
    retry,
};
use crate::watch::{Meter, Stage, Watch};

/// What to do with the scripts of an add-on. They are programs, and those in Python can do in MaSzyna whatever the player
/// can.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scripts {
    /// Install nothing if there are any but those the game has too: the player wasn't asked yet.
    #[default]
    Ask,
    /// Install the add-on without them. Screens they draw stay dark.
    LeaveOut,
    /// Install them. Only after the player has seen that they are there.
    Install,
}

/// How to install an add-on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallOptions {
    /// What to do with scripts.
    pub scripts: Scripts,
    /// Whether a new add-on is switched on. A new version of an installed one stays as that was.
    pub enable: bool,
    /// Files the game has exactly the same aren't kept a second time. An archive of the whole game shrinks to what is new
    /// in it.
    pub skip_same_as_game: bool,
    /// How many versions of an add-on are kept, the new one among them, for [`Store::roll_back`].
    pub keep: usize,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            scripts: Scripts::Ask,
            enable: true,
            skip_same_as_game: true,
            keep: 2,
        }
    }
}

/// Left free on the disk after an installation: a system without any space doesn't work well.
const SPARE_SPACE: u64 = 256 << 20;

impl Store {
    /// Installs what a plan says, as a new add-on or as a new version of one: unpacks it into a temporary folder, hashes
    /// every file, and gives the folder its place at the end. An error or a stop leaves everything as it was.
    ///
    /// `game` is the installation, for finding the files it has already.
    pub fn install(
        &mut self,
        plan: &Plan,
        options: &InstallOptions,
        game: Option<&Vfs>,
        watch: &mut dyn Watch,
    ) -> Result<&Addon> {
        if !plan.is_installable() {
            return Err(Error::Refused(plan.refusals().cloned().collect()));
        }
        let scripts = plan.scripts.iter().filter(|script| !script.in_game).count();
        if scripts > 0 && options.scripts == Scripts::Ask {
            return Err(Error::Scripts { count: scripts });
        }
        let wanted = |file: &&PlannedFile| {
            options.scripts != Scripts::LeaveOut || {
                let script = plan.scripts.iter().find(|script| script.path == file.target);
                script.is_none_or(|script| script.in_game)
            }
        };
        let files: Vec<&PlannedFile> = plan.files.iter().filter(wanted).collect();

        let mut archive = Archive::open(&plan.archive, &plan.limits)?;
        if listing(&archive) != plan.listing {
            return Err(Error::ArchiveChanged);
        }
        let size = |files: &mut dyn Iterator<Item = &PlannedFile>| {
            files.fold(0u64, |sum, file| sum.saturating_add(file.size))
        };
        let needed = size(&mut files.iter().copied()).saturating_add(size(&mut plan.documents.iter()));
        let free = fs4::available_space(self.dir.root()).map_err(Error::io(self.dir.root()))?;
        if needed.saturating_add(SPARE_SPACE) > free {
            return Err(Error::Space {
                needed: needed.saturating_add(SPARE_SPACE),
                free,
            });
        }

        if self.dir.exists(UNPACKING) {
            retry(|| self.dir.remove_folder(UNPACKING))?;
        }
        let temporary = self.dir.create_folder(UNPACKING)?;
        let number = self.state.next;
        let made = self
            .unpack(&mut archive, plan, &files, &temporary, options, game, watch)
            .and_then(|records| self.settle(plan, records, &temporary, number, options, watch));
        #[cfg(test)]
        if self.crash.has_come() {
            made?;
            return Err(Error::Cancelled);
        }
        if let Err(error) = made {
            // whatever can't be deleted now is deleted when the store is opened
            let _ = retry(|| self.dir.remove_folder(UNPACKING));
            let _ = self.discard();
            return Err(error);
        }
        // the add-on is there by now, and old files which can't be deleted are no reason to say otherwise
        let _ = self.prune(&plan.about.id, options.keep);
        let _ = self.discard();
        self.get(&plan.about.id)
            .ok_or_else(|| Error::UnknownAddon(plan.about.id.clone()))
    }

    #[allow(clippy::too_many_arguments)] // all of them come from the one caller
    fn unpack(
        &self,
        archive: &mut Archive,
        plan: &Plan,
        files: &[&PlannedFile],
        temporary: &Path,
        options: &InstallOptions,
        game: Option<&Vfs>,
        watch: &mut dyn Watch,
    ) -> Result<Vec<FileRecord>> {
        let mut jobs = vec![None; archive.entries.len()];
        let folder = temporary.join(FILES);
        let game = game.filter(|_| options.skip_same_as_game);
        for &file in files {
            jobs[file.index] = Some(Job {
                size: file.size,
                disk: on_disk(&folder, &file.target),
                target: Some(&file.target),
            });
        }
        let documents = temporary.join(DOCUMENTS);
        for file in &plan.documents {
            jobs[file.index] = Some(Job {
                size: file.size,
                disk: on_disk(&documents, &file.target),
                target: None,
            });
        }
        fs::create_dir(&folder).map_err(Error::io(&folder))?;
        let total = if archive.is_solid() {
            archive
                .entries
                .iter()
                .fold(0, |sum: u64, entry| sum.saturating_add(entry.size))
        } else {
            jobs.iter()
                .flatten()
                .fold(0, |sum: u64, job| sum.saturating_add(job.size))
        };
        let mut unpacker = Unpacker {
            jobs: &jobs,
            game,
            mark: Mark::of(&plan.archive),
            folders: HashSet::from([folder]),
            records: Vec::with_capacity(files.len()),
            buffer: vec![0; BUFFER],
            meter: Meter::new(watch, Stage::Unpacking, total),
        };
        unpacker.meter.advance(0, "")?;
        archive.read(&|index| jobs[index].is_some(), &mut unpacker)?;
        let records = unpacker.records;
        // an archive which gives less than its own list is broken
        if records.len() != files.len() {
            let what = format!("{} files of {} were found", records.len(), files.len());
            return Err(Error::Damaged(what));
        }
        self.checkpoint()?;
        Ok(records)
    }

    /// Describes the unpacked files, makes sure they are on the disk, and gives them their place.
    fn settle(
        &mut self,
        plan: &Plan,
        mut records: Vec<FileRecord>,
        temporary: &Path,
        number: u32,
        options: &InstallOptions,
        watch: &mut dyn Watch,
    ) -> Result<()> {
        let kept = || records.iter().filter(|record| !record.in_game);
        if kept().next().is_none() {
            return Err(Error::NothingNew);
        }
        let about = &plan.about;
        let mut package = Package {
            number,
            name: about.name.clone(),
            version: about.version.clone(),
            authors: about.authors.clone(),
            licence: about.licence.clone(),
            description: about.description.clone(),
            homepage: about.homepage.clone(),
            kinds: plan.kinds.clone(),
            files: records.len() as u64,
            in_game: (records.len() - kept().count()) as u64,
            size: kept().map(|record| record.size).sum(),
            scripts: kept()
                .filter(|record| kind_of(&record.path) == Kind::Scripts)
                .count() as u64,
            scripts_left_out: match options.scripts {
                Scripts::LeaveOut => plan.scripts.iter().filter(|script| !script.in_game).count() as u64,
                _ => 0,
            },
            content: String::new(),
            archive: plan
                .archive
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            installed: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_secs()),
            dependencies: about.dependencies.clone(),
        };
        package.content = records::digest(&mut records).to_hex().to_string();

        let write = |name: &str, text: String| {
            let path = temporary.join(name);
            fs::write(&path, text).map_err(Error::io(path))
        };
        write(RECORDS, records::to_text(&records))?;
        let file = PackageFile {
            id: about.id.clone(),
            declared: plan.declared,
            package: package.clone(),
        };
        let text = toml::to_string(&file).map_err(|error| Error::BrokenPackage {
            path: PACKAGE.into(),
            reason: error.to_string(),
        })?;
        write(PACKAGE, text)?;
        flush(temporary, watch)?;
        self.checkpoint()?;

        // from here on the state knows of the folder, whatever happens
        let folder = folder_of(&about.id, number);
        let mut state = self.state.clone();
        state.next = number
            .checked_add(1)
            .ok_or_else(|| Error::BadId(folder.clone()))?;
        state.discard.push(folder.clone());
        self.commit(state)?;
        self.checkpoint()?;

        self.dir.create_folder(&about.id)?;
        let place = self.dir.disk_path(&folder)?;
        retry(|| {
            fs::rename(temporary, &place).map_err(|source| rsz_vfs::Error::Io {
                path: place.clone(),
                source,
            })
        })?;
        self.checkpoint()?;

        let mut state = self.state.clone();
        state.discard.retain(|discarded| *discarded != folder);
        match state.addons.iter_mut().find(|addon| addon.id == about.id) {
            Some(addon) => {
                // the same content again, as after damage: nobody would want to go back to the old copy
                let discard = &mut state.discard;
                addon.packages.retain(|old| {
                    let keep = old.content != package.content;
                    if !keep {
                        discard.push(folder_of(&about.id, old.number));
                    }
                    keep
                });
                addon.current = number;
                addon.declared = plan.declared || addon.declared;
                addon.packages.push(package);
            }
            None => state.addons.push(Addon {
                id: about.id.clone(),
                enabled: options.enable,
                declared: plan.declared,
                current: number,
                packages: vec![package],
            }),
        }
        self.commit(state)?;
        self.checkpoint()
    }
}

/// What is to be done with one file of the archive.
#[derive(Clone)]
struct Job<'a> {
    size: u64,
    disk: PathBuf,
    /// `None` for a document.
    target: Option<&'a VfsPath>,
}

struct Unpacker<'a> {
    /// By the index in the archive.
    jobs: &'a [Option<Job<'a>>],
    game: Option<&'a Vfs>,
    /// That of the archive, for what other programs than the game open.
    mark: Option<Mark>,
    /// The folders made already.
    folders: HashSet<PathBuf>,
    records: Vec<FileRecord>,
    buffer: Vec<u8>,
    meter: Meter<'a>,
}

impl Visitor for Unpacker<'_> {
    fn file(&mut self, index: usize, content: &mut dyn Read) -> Result<()> {
        let jobs = self.jobs;
        let Some(job) = jobs.get(index).and_then(Option::as_ref) else {
            return Ok(());
        };
        if let Some(folder) = job.disk.parent().filter(|folder| !self.folders.contains(*folder)) {
            fs::create_dir_all(folder).map_err(Error::io(folder))?;
            self.folders.insert(folder.to_owned());
        }
        let hash = self.write(job, content)?;
        if let Some(mark) = self.mark {
            mark.put(&job.disk);
        }
        let Some(target) = job.target else {
            return Ok(());
        };
        let in_game = self.is_in_game(target, job.size, &hash)?;
        if in_game {
            fs::remove_file(&job.disk).map_err(Error::io(&job.disk))?;
        }
        self.records.push(FileRecord {
            path: target.clone(),
            size: job.size,
            hash,
            in_game,
        });
        Ok(())
    }

    fn skipped(&mut self, bytes: u64) -> Result<()> {
        self.meter.advance(bytes, "")
    }
}

impl Unpacker<'_> {
    /// Writes one file, no more of it than the archive said there would be.
    fn write(&mut self, job: &Job<'_>, content: &mut dyn Read) -> Result<Hash> {
        let name = job
            .target
            .map_or_else(|| job.disk.to_string_lossy(), |target| target.as_str().into());
        // never follows a link nor writes over a file, not even one made by the same archive
        let mut file = File::create_new(&job.disk).map_err(Error::io(&job.disk))?;
        let mut hasher = blake3::Hasher::new();
        let mut done = 0u64;
        loop {
            let count = fill(content, &mut self.buffer).map_err(|error| damaged(&name, &error))?;
            let bytes = &self.buffer[..count];
            if done == 0 && is_program(&bytes[..count.min(HEAD)]) {
                return Err(Error::HiddenProgram(name.into_owned()));
            }
            done += count as u64;
            if done > job.size {
                return Err(Error::Damaged(format!("{name}: larger than the archive says")));
            }
            hasher.update(bytes);
            file.write_all(bytes).map_err(Error::io(&job.disk))?;
            self.meter.advance(count as u64, &name)?;
            // the end is reached only by reading past it, which is when the checksum is checked
            if count == 0 {
                break;
            }
        }
        if done != job.size {
            return Err(Error::Damaged(format!("{name}: cut short")));
        }
        Ok(hasher.finalize())
    }

    fn is_in_game(&self, target: &VfsPath, size: u64, hash: &Hash) -> Result<bool> {
        let Some(theirs) = in_game(self.game, target).filter(|theirs| theirs.indexed_size() == size) else {
            return Ok(false);
        };
        // a file of the game which can't be read isn't the same
        let same = hash_file(&theirs.disk_path(), size, |_| Ok(()));
        Ok(matches!(same, Ok(Hashed::Whole(theirs)) if theirs == *hash))
    }
}

/// Reads until the buffer is full or there's no more.
fn fill(content: &mut dyn Read, buffer: &mut [u8]) -> io::Result<usize> {
    let mut count = 0;
    while count < buffer.len() {
        match content.read(&mut buffer[count..]) {
            Ok(0) => break,
            Ok(more) => count += more,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(count)
}

/// Waits until every file of the folder is on the disk itself. Otherwise the state could survive a power failure and the files
/// it speaks of not. Several at a time, for the disk to put them together.
fn flush(folder: &Path, watch: &mut dyn Watch) -> Result<()> {
    const THREADS: usize = 8;
    const BATCH: usize = 256;
    let entries = walkdir::WalkDir::new(folder).follow_links(false).into_iter();
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| Error::io(folder)(error.into()))?;
        // the systems which can't do this for a folder don't need it
        if entry.file_type().is_file() || (cfg!(unix) && entry.file_type().is_dir()) {
            files.push(entry.into_path());
        }
    }
    let mut meter = Meter::new(watch, Stage::Finishing, files.len() as u64);
    for batch in files.chunks(BATCH) {
        let next = AtomicUsize::new(0);
        let work = || {
            while let Some(path) = batch.get(next.fetch_add(1, Ordering::Relaxed)) {
                // Windows wants the right to write for this
                let file = File::options().read(true).write(!path.is_dir()).open(path);
                file.and_then(|file| file.sync_all()).map_err(Error::io(path))?;
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..THREADS.min(batch.len())).map(|_| scope.spawn(work)).collect();
            let mut result = Ok(());
            for worker in workers {
                let done = worker.join().unwrap_or(Err(Error::Cancelled));
                result = result.and(done);
            }
            result
        })?;
        meter.advance(batch.len() as u64, "")?;
    }
    Ok(())
}
