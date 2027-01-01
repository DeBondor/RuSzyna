// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/audio.cpp (buffer_manager)
//! Finding the sound files, decoding them in the background and keeping them in memory up to a limit.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use crate::decode::{Pcm, Sample, SoundError, decode};

/// Where the sound files come from. Paths are relative to the installation, with `/` and in lower case.
pub trait SoundFiles: Send + Sync + 'static {
    /// The path as [`SoundFiles::read`] takes it, if there is such a file; its case doesn't matter.
    fn find(&self, path: &str) -> Option<String>;
    /// The content of a file.
    fn read(&self, path: &str) -> io::Result<Vec<u8>>;
}

/// The files of a folder on the disk.
#[derive(Clone, Debug)]
pub struct FolderFiles {
    root: PathBuf,
}

/// The largest file read.
const MAX_FILE: u64 = 256 << 20;

impl FolderFiles {
    /// Files under `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

/// The entry of a folder with the given name, whatever its case.
fn entry_of(folder: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.to_lowercase() == name)
        })
        .map(|entry| entry.path())
}

impl SoundFiles for FolderFiles {
    fn find(&self, path: &str) -> Option<String> {
        let path = clean_path(path)?;
        if self.root.join(&path).is_file() {
            return Some(path);
        }
        if cfg!(windows) {
            return None;
        }
        let mut found = self.root.clone();
        for name in path.split('/') {
            let direct = found.join(name);
            found = if direct.exists() {
                direct
            } else {
                entry_of(&found, name)?
            };
        }
        let relative = found.strip_prefix(&self.root).ok()?.to_str()?.to_owned();
        found.is_file().then_some(relative)
    }

    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        // the case is kept: the path comes from find()
        let path = without_dots(path)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a path out of the game"))?;
        let path = self.root.join(path);
        let size = std::fs::metadata(&path)?.len();
        if size > MAX_FILE {
            return Err(io::Error::other(format!(
                "expected at most {MAX_FILE} bytes, the file has {size}"
            )));
        }
        std::fs::read(path)
    }
}

/// A path with `.` and `..` worked out. None for one which leads out of the installation.
fn without_dots(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ if part.contains([':', '\0']) => return None,
            _ => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn clean_path(path: &str) -> Option<String> {
    without_dots(path).map(|p| p.to_lowercase())
}

/// The name without the extension.
fn stem(path: &str) -> &str {
    let name = path.rfind('/').map_or(0, |at| at + 1);
    match path.rfind('.') {
        Some(dot) if dot > name => &path[..dot],
        _ => path,
    }
}

/// The extensions looked for, in this order; the one in the definition doesn't matter.
pub const EXTENSIONS: [&str; 5] = ["ogg", "flac", "wav", "opus", "mp3"];
/// The language of the recordings, and of the texts nearly all of them have.
const SPOKEN: &str = "pl";
/// The folder of the shared sounds.
pub const SOUNDS_FOLDER: &str = "sounds/";

/// A sound of a [`SoundBank`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SampleId(u32);

/// How a [`SoundBank`] works.
#[derive(Clone, Debug, PartialEq)]
pub struct BankOptions {
    /// Bytes of decoded sounds above which those not playing are let go of, to be decoded again when needed.
    pub memory_limit: usize,
    /// Seconds from which on a sound is decoded as it plays instead of being kept in memory.
    pub long: f64,
    /// Threads which decode; 0 for as many as suit the processor.
    pub threads: usize,
    /// The language of the captions of the spoken sounds, as in the names of their files (`-pl.txt`), until
    /// [`SoundBank::set_language`]. One which has no text in it is told in Polish, the language nearly all of them have.
    pub language: String,
}

impl Default for BankOptions {
    fn default() -> Self {
        Self {
            memory_limit: 512 << 20,
            long: 30.0,
            threads: 0,
            language: SPOKEN.into(),
        }
    }
}

/// The state of a sound of a [`SoundBank`].
#[derive(Clone, Debug)]
pub enum Fetch {
    /// The sample, decoded or ready to be streamed.
    Ready(Sample),
    /// Being decoded, to be asked for again.
    Pending,
    /// It can't be had, and why.
    Failed(SoundError),
}

enum State {
    Queued,
    Ready(Sample),
    Failed(SoundError),
    /// Let go of for want of memory.
    Evicted,
}

struct Entry {
    path: String,
    state: State,
    used: u64,
    caption: Option<Arc<str>>,
    /// Made by code, so it can't be decoded again.
    pinned: bool,
    /// Makes it, in place of a file.
    recipe: Option<Recipe>,
}

/// Where a sound without a file of the game comes from.
#[derive(Clone, Copy)]
enum Recipe {
    /// A function makes it, with so many samples a second.
    Made(fn() -> Vec<i16>, u32),
    /// A file in the program itself, with its extension.
    Given(&'static [u8], &'static str),
}

#[derive(Default)]
struct Inner {
    entries: Vec<Entry>,
    queue: VecDeque<u32>,
    /// Decoded, but with the text in another language than the one asked for by now.
    outdated: VecDeque<u32>,
    language: Arc<str>,
    working: usize,
    bytes: usize,
    clock: u64,
    warnings: Vec<String>,
    stop: bool,
}

struct Shared {
    files: Box<dyn SoundFiles>,
    options: BankOptions,
    inner: Mutex<Inner>,
    queued: Condvar,
    decoded: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn work(&self) {
        let mut inner = self.lock();
        while !inner.stop {
            let Some(index) = inner.queue.pop_front() else {
                if let Some(index) = inner.outdated.pop_front() {
                    inner.working += 1;
                    let path = inner.entries[index as usize].path.clone();
                    let language = inner.language.clone();
                    drop(inner);
                    let caption = self.caption(&path, &language);
                    inner = self.lock();
                    inner.working -= 1;
                    inner.entries[index as usize].caption = caption;
                    self.decoded.notify_all();
                    continue;
                }
                inner = self.queued.wait(inner).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            inner.working += 1;
            let entry = &inner.entries[index as usize];
            let (path, recipe) = (entry.path.clone(), entry.recipe);
            let language = inner.language.clone();
            drop(inner);
            let result = match recipe {
                Some(Recipe::Made(make, rate)) => Ok(Sample::Pcm(Arc::new(Pcm::new(make(), rate)))),
                Some(Recipe::Given(file, extension)) => decode(file.to_vec(), extension, self.options.long),
                None => self.load(&path),
            };
            let caption = self.caption(&path, &language);
            inner = self.lock();
            inner.working -= 1;
            if inner.language != language {
                inner.outdated.push_back(index);
            }
            inner.finish(index, result, caption, self.options.memory_limit);
            self.decoded.notify_all();
        }
    }

    fn load(&self, path: &str) -> Result<Sample, SoundError> {
        let bytes = self
            .files
            .read(path)
            .map_err(|e| SoundError::Read(e.to_string()))?;
        let extension = path.rsplit('.').next().unwrap_or_default();
        decode(bytes, extension, self.options.long)
    }

    /// The text spoken in a sound, from the file next to it.
    fn caption(&self, path: &str, language: &str) -> Option<Arc<str>> {
        let file = [language, SPOKEN]
            .iter()
            .find_map(|language| self.files.find(&format!("{}-{language}.txt", stem(path))))?;
        let bytes = self.files.read(&file).ok()?;
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
            Err(_) => encoding_rs::WINDOWS_1250.decode(&bytes).0.into_owned(),
        };
        let text = text.trim();
        (!text.is_empty()).then(|| text.into())
    }
}

impl Inner {
    fn finish(
        &mut self,
        index: u32,
        result: Result<Sample, SoundError>,
        caption: Option<Arc<str>>,
        limit: usize,
    ) {
        self.clock += 1;
        let clock = self.clock;
        let entry = &mut self.entries[index as usize];
        entry.caption = caption;
        entry.used = clock;
        match result {
            Ok(sample) => {
                self.bytes += sample.bytes();
                entry.state = State::Ready(sample);
            }
            Err(error) => {
                self.warnings.push(format!("sound \"{}\": {error}", entry.path));
                entry.state = State::Failed(error);
            }
        }
        self.evict(limit, Some(index));
    }

    /// Lets go of the sounds nobody plays, the longest unused first, until the rest fits.
    fn evict(&mut self, limit: usize, keep: Option<u32>) {
        if self.bytes <= limit {
            return;
        }
        let mut unused: Vec<(u64, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(index, entry)| {
                !entry.pinned
                    && Some(*index as u32) != keep
                    && matches!(&entry.state, State::Ready(sample) if sample.unused())
            })
            .map(|(index, entry)| (entry.used, index))
            .collect();
        unused.sort_unstable();
        for (_, index) in unused {
            if self.bytes <= limit {
                return;
            }
            let state = std::mem::replace(&mut self.entries[index].state, State::Evicted);
            if let State::Ready(sample) = state {
                self.bytes -= sample.bytes();
            }
        }
    }
}

/// The sounds known, by their files. Decoding runs on threads of its own.
pub struct SoundBank {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    /// Path without the extension to the sound.
    known: HashMap<String, SampleId>,
    /// Path without the extension to the file found, or not.
    lookups: HashMap<String, Option<String>>,
}

impl SoundBank {
    /// A bank of the sounds of the given files.
    pub fn new(files: impl SoundFiles, options: BankOptions) -> Self {
        let count = match options.threads {
            0 => std::thread::available_parallelism().map_or(1, |n| n.get().clamp(2, 9) - 1),
            count => count.min(64),
        };
        let shared = Arc::new(Shared {
            files: Box::new(files),
            inner: Mutex::new(Inner {
                language: options.language.as_str().into(),
                ..Inner::default()
            }),
            options,
            queued: Condvar::new(),
            decoded: Condvar::new(),
        });
        let threads = (0..count)
            .filter_map(|_| {
                let shared = shared.clone();
                std::thread::Builder::new()
                    .name("sound decoding".into())
                    .spawn(move || shared.work())
                    .ok()
            })
            .collect();
        Self {
            shared,
            threads,
            known: HashMap::new(),
            lookups: HashMap::new(),
        }
    }

    /// The places a name from a definition is looked for in: the folder of the vehicle, then the name as a path, then
    /// the folder of the shared sounds. Without the extension, which doesn't matter.
    fn places(name: &str, vehicle_folder: Option<&str>) -> impl Iterator<Item = String> + use<> {
        let lower = name.trim().to_lowercase().replace('\\', "/");
        let base = stem(&lower);
        let folder = vehicle_folder.filter(|f| !f.is_empty() && !base.is_empty());
        let own = folder.map(|f| format!("{}/{base}", f.trim_end_matches(['/', '\\'])));
        let direct = base.contains('/').then(|| base.to_owned());
        let shared = (!base.is_empty()).then(|| format!("{SOUNDS_FOLDER}{base}"));
        [own, direct, shared]
            .into_iter()
            .flatten()
            .filter_map(|place| clean_path(&place))
    }

    /// The file [`SoundBank::fetch`] would take for the name, without decoding it.
    pub fn find_file(&mut self, name: &str, vehicle_folder: Option<&str>) -> Option<String> {
        Self::places(name, vehicle_folder).find_map(|place| self.find(&place))
    }

    /// The sound of a name from a definition: a file in the folder of the vehicle, then the name as a path, then one in
    /// the folder of the shared sounds, with any known extension. Its decoding starts at once. None, with a warning, if
    /// there is no such file; an empty name is no sound at all.
    pub fn fetch(&mut self, name: &str, vehicle_folder: Option<&str>) -> Option<SampleId> {
        if name.trim().is_empty() {
            return None;
        }
        for place in Self::places(name, vehicle_folder) {
            if let Some(id) = self.known.get(&place) {
                return Some(*id);
            }
            if let Some(file) = self.find(&place) {
                let id = self.add(file, State::Queued, false);
                self.known.insert(place, id);
                self.shared.lock().queue.push_back(id.0);
                self.shared.queued.notify_one();
                return Some(id);
            }
        }
        self.warn(format!("sound \"{name}\": no such file"));
        None
    }

    /// A sound made by code. A file of its name among the shared sounds takes its place.
    pub fn generated(&mut self, name: &str, samples: Vec<i16>, rate: u32) -> SampleId {
        let place = format!("{SOUNDS_FOLDER}{}", name.to_lowercase());
        if let Some(id) = self.known_or_file(name, &place) {
            return id;
        }
        let sample = Sample::Pcm(Arc::new(Pcm::new(samples, rate.max(1))));
        self.shared.lock().bytes += sample.bytes();
        let id = self.add(place.clone(), State::Ready(sample), true);
        self.known.insert(place, id);
        id
    }

    /// A sound a function makes, on the threads of the bank, once it is asked for by its name. A file of its name among the shared
    /// sounds takes its place.
    pub fn promised(&mut self, name: &str, rate: u32, make: fn() -> Vec<i16>) -> SampleId {
        self.order(name, Recipe::Made(make, rate.max(1)))
    }

    /// A recording the program carries: the bytes of a file and its extension, decoded on the threads of the bank. A file of its
    /// name among the shared sounds takes its place.
    pub fn given(&mut self, name: &str, file: &'static [u8], extension: &'static str) -> SampleId {
        self.order(name, Recipe::Given(file, extension))
    }

    fn order(&mut self, name: &str, recipe: Recipe) -> SampleId {
        let place = format!("{SOUNDS_FOLDER}{}", name.to_lowercase());
        if let Some(id) = self.known_or_file(name, &place) {
            return id;
        }
        let id = self.add(place.clone(), State::Queued, false);
        self.known.insert(place, id);
        let mut inner = self.shared.lock();
        if let Some(entry) = inner.entries.get_mut(id.0 as usize) {
            entry.recipe = Some(recipe);
        }
        inner.queue.push_back(id.0);
        drop(inner);
        self.shared.queued.notify_one();
        id
    }

    fn known_or_file(&mut self, name: &str, place: &str) -> Option<SampleId> {
        if let Some(id) = self.known.get(place) {
            return Some(*id);
        }
        self.find(place)?;
        self.fetch(name, None)
    }

    fn add(&self, path: String, state: State, pinned: bool) -> SampleId {
        let mut inner = self.shared.lock();
        inner.entries.push(Entry {
            path,
            state,
            used: 0,
            caption: None,
            pinned,
            recipe: None,
        });
        SampleId((inner.entries.len() - 1) as u32)
    }

    fn find(&mut self, place: &str) -> Option<String> {
        if let Some(found) = self.lookups.get(place) {
            return found.clone();
        }
        let files = &self.shared.files;
        let found = EXTENSIONS
            .iter()
            .find_map(|extension| files.find(&format!("{place}.{extension}")));
        self.lookups.insert(place.to_owned(), found.clone());
        found
    }

    pub(crate) fn warn(&self, text: String) {
        let mut inner = self.shared.lock();
        if inner.warnings.len() < 100_000 {
            inner.warnings.push(text);
        }
    }

    /// The sound itself, once it's decoded. One let go of for want of memory is decoded again, ahead of the others.
    pub fn get(&self, id: SampleId) -> Fetch {
        let mut inner = self.shared.lock();
        inner.clock += 1;
        let clock = inner.clock;
        let Some(entry) = inner.entries.get_mut(id.0 as usize) else {
            return Fetch::Failed(SoundError::Empty);
        };
        entry.used = clock;
        match &entry.state {
            State::Ready(sample) => return Fetch::Ready(sample.clone()),
            State::Failed(error) => return Fetch::Failed(error.clone()),
            State::Queued => return Fetch::Pending,
            State::Evicted => entry.state = State::Queued,
        }
        inner.queue.push_front(id.0);
        drop(inner);
        self.shared.queued.notify_one();
        Fetch::Pending
    }

    /// The text spoken in the sound, if it's decoded and has one.
    pub fn caption(&self, id: SampleId) -> Option<Arc<str>> {
        let inner = self.shared.lock();
        inner.entries.get(id.0 as usize)?.caption.clone()
    }

    /// The path of the file of the sound.
    pub fn path(&self, id: SampleId) -> Option<String> {
        let inner = self.shared.lock();
        Some(inner.entries.get(id.0 as usize)?.path.clone())
    }

    /// The language of the captions.
    pub fn language(&self) -> Arc<str> {
        Arc::clone(&self.shared.lock().language)
    }

    /// The language of the captions from now on, `pl` or `en`. Those of the sounds which are decoded are read anew on the threads.
    pub fn set_language(&self, language: &str) {
        let mut inner = self.shared.lock();
        if *inner.language == *language {
            return;
        }
        inner.language = language.into();
        let has_text = |entry: &Entry| matches!(entry.state, State::Ready(_) | State::Evicted);
        let known = inner
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| has_text(entry));
        inner.outdated = known.map(|(index, _)| index as u32).collect();
        drop(inner);
        self.shared.queued.notify_all();
    }

    /// Waits until everything asked for is decoded, such as at the end of the loading of a scenery.
    pub fn wait(&self) {
        if self.threads.is_empty() {
            return;
        }
        let mut inner = self.shared.lock();
        while !inner.queue.is_empty() || !inner.outdated.is_empty() || inner.working > 0 {
            inner = self
                .shared
                .decoded
                .wait(inner)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Lets go of what is over the memory limit and not playing any more.
    pub fn trim(&self) {
        self.shared.lock().evict(self.shared.options.memory_limit, None);
    }

    /// Forgets which files were found and which weren't, for the next scenery.
    pub fn forget_lookups(&mut self) {
        self.lookups.clear();
    }

    /// The number of the sounds in memory and the bytes they take.
    pub fn memory(&self) -> (usize, usize) {
        let inner = self.shared.lock();
        let ready = |e: &&Entry| matches!(e.state, State::Ready(_));
        (inner.entries.iter().filter(ready).count(), inner.bytes)
    }

    /// What went wrong since the last call, for the log.
    pub fn take_warnings(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.lock().warnings)
    }
}

impl Drop for SoundBank {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.queued.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::decode::encode_wav;

    /// Files kept in memory.
    #[derive(Default)]
    pub(crate) struct MemoryFiles(pub HashMap<String, Vec<u8>>);

    impl MemoryFiles {
        pub fn with(mut self, path: &str, samples: &[i16], rate: u32) -> Self {
            self.0.insert(path.into(), encode_wav(samples, 1, rate));
            self
        }
    }

    impl SoundFiles for MemoryFiles {
        fn find(&self, path: &str) -> Option<String> {
            self.0.contains_key(path).then(|| path.to_owned())
        }
        fn read(&self, path: &str) -> io::Result<Vec<u8>> {
            self.0
                .get(path)
                .cloned()
                .ok_or_else(|| io::ErrorKind::NotFound.into())
        }
    }

    fn length(bank: &SoundBank, id: SampleId) -> usize {
        match bank.get(id) {
            Fetch::Ready(Sample::Pcm(pcm)) => pcm.samples.len(),
            other => panic!("not ready: {other:?}"),
        }
    }

    #[test]
    fn names_are_looked_for_where_the_game_does() {
        let files = MemoryFiles::default()
            .with("dynamic/pkp/x_v1/horn.ogg", &[1; 10], 8000)
            .with("sounds/horn.wav", &[1; 20], 8000)
            .with("sounds/other/deep.wav", &[1; 30], 8000)
            .with("scenery/a/b.wav", &[1; 40], 8000);
        let mut bank = SoundBank::new(files, BankOptions::default());
        let folder = Some("dynamic/pkp/x_v1/");
        let own = bank.fetch("Horn.wav", folder).unwrap();
        let shared = bank.fetch("horn.flac", None).unwrap();
        let deep = bank.fetch("other\\deep", folder).unwrap();
        let direct = bank.fetch("scenery/a/b.ogg", None).unwrap();
        assert_eq!(bank.fetch("HORN", folder), Some(own));
        assert_eq!(bank.fetch("missing.wav", folder), None);
        assert_eq!(bank.fetch("", folder), None);
        assert_eq!(bank.fetch("../../../etc/passwd", None), None);
        bank.wait();
        assert_eq!(
            [own, shared, deep, direct].map(|id| length(&bank, id)),
            [10, 20, 30, 40]
        );
        let warnings = bank.take_warnings();
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("missing.wav"));
    }

    #[test]
    fn unused_sounds_make_room_and_come_back() {
        let mut files = MemoryFiles::default();
        for i in 0..10 {
            files = files.with(&format!("sounds/{i}.wav"), &[1; 1000], 8000);
        }
        let options = BankOptions {
            memory_limit: 5000,
            threads: 1,
            ..Default::default()
        };
        let mut bank = SoundBank::new(files, options);
        let first = bank.fetch("0", None).unwrap();
        bank.wait();
        let Fetch::Ready(held) = bank.get(first) else {
            panic!("not ready")
        };
        let ids: Vec<_> = (0..10)
            .map(|i| bank.fetch(&i.to_string(), None).unwrap())
            .collect();
        bank.wait();
        assert_eq!(bank.memory(), (2, 4000));
        assert!(matches!(bank.get(first), Fetch::Ready(_)), "it is in use");
        drop(held);
        assert!(matches!(bank.get(ids[3]), Fetch::Pending));
        bank.wait();
        assert_eq!(length(&bank, ids[3]), 1000);
        assert!(bank.memory().1 <= 5000);
    }

    #[test]
    fn a_promised_sound_is_made_on_a_thread_and_a_file_goes_before_it() {
        let files = MemoryFiles::default().with("sounds/bell.wav", &[1; 20], 8000);
        let mut bank = SoundBank::new(files, BankOptions::default());
        let bell = bank.promised("bell", 8000, || panic!("there is a file of it"));
        let horn = bank.promised("own/Horn", 8000, || vec![7; 33]);
        assert_eq!(bank.promised("own/horn", 8000, || vec![7; 34]), horn);
        assert_eq!(bank.fetch("own/horn", Some("dynamic/x")), Some(horn));
        bank.wait();
        assert_eq!((length(&bank, bell), length(&bank, horn)), (20, 33));
        assert!(bank.take_warnings().is_empty());
    }

    #[test]
    fn a_given_file_is_decoded_on_a_thread_and_one_of_the_game_goes_before_it() {
        let given = |samples: &[i16]| -> &'static [u8] { encode_wav(samples, 1, 8000).leak() };
        let files = MemoryFiles::default().with("sounds/bell.wav", &[1; 20], 8000);
        let options = BankOptions {
            memory_limit: 110,
            threads: 1,
            ..Default::default()
        };
        let mut bank = SoundBank::new(files, options);
        let bell = bank.given("bell", given(&[1; 10]), "wav");
        let step = bank.given("own/Step", given(&[7; 33]), "wav");
        let broken = bank.given("own/broken", b"nonsense", "opus");
        assert_eq!(bank.fetch("own/step", None), Some(step));
        bank.wait();
        assert_eq!((length(&bank, bell), length(&bank, step)), (20, 33));
        assert!(matches!(bank.get(broken), Fetch::Failed(_)));
        assert_eq!(bank.take_warnings().len(), 1);
        // let go of for want of room, it is decoded again
        bank.given("own/more", given(&[7; 40]), "wav");
        bank.wait();
        assert!(matches!(bank.get(step), Fetch::Pending));
        bank.wait();
        assert_eq!(length(&bank, step), 33);
    }

    #[test]
    fn captions_and_failures() {
        let mut files = MemoryFiles::default().with("sounds/departure.wav", &[1; 10], 8000);
        files
            .0
            .insert("sounds/departure-pl.txt".into(), b"Odjazd, \xbfegnam\n".into());
        files.0.insert("sounds/bad.ogg".into(), b"nonsense".into());
        let mut bank = SoundBank::new(files, BankOptions::default());
        let departure = bank.fetch("departure", None).unwrap();
        let bad = bank.fetch("bad", None).unwrap();
        bank.wait();
        assert_eq!(bank.caption(departure).as_deref(), Some("Odjazd, żegnam"));
        assert!(matches!(bank.get(bad), Fetch::Failed(SoundError::Format(_))));
        assert!(bank.take_warnings()[0].contains("sounds/bad.ogg"));
    }

    #[test]
    fn the_captions_are_in_the_language_of_the_player_or_else_in_polish() {
        let mut files = MemoryFiles::default()
            .with("sounds/departure.wav", &[1; 10], 8000)
            .with("sounds/arrival.wav", &[1; 10], 8000);
        for (name, text) in [
            ("departure-pl", "Odjazd"),
            ("departure-en", "Departure"),
            ("arrival-pl", "Przyjazd"),
        ] {
            files.0.insert(format!("sounds/{name}.txt"), text.into());
        }
        let options = BankOptions {
            language: "en".into(),
            ..BankOptions::default()
        };
        let mut bank = SoundBank::new(files, options);
        let all = ["departure", "arrival"].map(|name| bank.fetch(name, None).unwrap());
        let texts = |bank: &SoundBank| {
            bank.wait();
            all.map(|id| bank.caption(id).unwrap().to_string())
        };
        assert_eq!(texts(&bank), ["Departure", "Przyjazd"]);
        // the player changes it while the sounds are there
        bank.set_language("pl");
        assert_eq!(texts(&bank), ["Odjazd", "Przyjazd"]);
    }

    #[test]
    fn a_file_takes_the_place_of_a_generated_sound() {
        let files = MemoryFiles::default().with("sounds/made.wav", &[1; 7], 8000);
        let mut bank = SoundBank::new(files, BankOptions::default());
        let made = bank.generated("made", vec![1; 5], 8000);
        let other = bank.generated("other", vec![1; 5], 8000);
        assert_eq!(bank.generated("Other", vec![1; 9], 8000), other);
        bank.wait();
        assert_eq!((length(&bank, made), length(&bank, other)), (7, 5));
    }

    #[test]
    fn folder_files() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("Sounds")).unwrap();
        std::fs::write(folder.path().join("Sounds/Horn.WAV"), b"x").unwrap();
        let files = FolderFiles::new(folder.path());
        let found = files.find("sounds/./horn.wav").unwrap();
        assert_eq!(files.read(&found).unwrap(), b"x");
        assert_eq!(files.find("sounds/../../horn.wav"), None);
        assert!(files.read("../horn.wav").is_err());
        assert!(files.read("c:/horn.wav").is_err());
        assert_eq!(files.find("sounds"), None);
    }

    #[test]
    fn stems() {
        assert_eq!(stem("a.b/c"), "a.b/c");
        assert_eq!(stem("a/c.d.wav"), "a/c.d");
        assert_eq!(stem(".hidden"), ".hidden");
    }
}
