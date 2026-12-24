// SPDX-License-Identifier: MPL-2.0
//! What the server keeps on the disk: its key, the token of the control port, the bans, the saves, and whether it stopped as it should.

use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rsz_net::bounded::Line;
use rsz_net::host::Ban;
use rsz_sim::Saved;
use serde::{Deserialize, Serialize};

use crate::command::CommandReply;
use crate::config::{SHORTEST_TOKEN, encode_hex_key, parse_hex_key};

/// Prefix of rotating autosave files.
const AUTOSAVE_PREFIX: &str = "autosave-";
/// Extension of RuSzyna save files.
const SAVE_EXT: &str = ".rszsave";
/// Name of the unclean-shutdown marker inside the autosave directory.
const RUN_MARKER: &str = ".running";
/// Held by the server which uses the folder.
const LOCK: &str = ".lock";
/// A save isn't larger: a little more than `rsz-sim` reads.
const MOST_SAVE: u64 = 513 << 20;
const MOST_TEXT: u64 = 4 << 20;

/// Persistence errors.
#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    /// Disk I/O failure.
    #[error("I/O error at {path}: {source}")]
    Io {
        /// File path.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// Invalid file content.
    #[error("invalid persisted data in {path}: {reason}")]
    Invalid {
        /// File path.
        path: PathBuf,
        /// Reason.
        reason: String,
    },
    /// Another server uses the same folder.
    #[error("another server uses the folder {0}")]
    InUse(PathBuf),
    /// Simulation serialization failed.
    #[error("save serialization failed: {0}")]
    Save(#[from] rsz_sim::SaveError),
    /// Simulation restore failed.
    #[error("save restore failed: {0}")]
    Restore(#[from] rsz_sim::RestoreError),
}

fn io_err(path: &Path, source: std::io::Error) -> PersistError {
    PersistError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Writes a file so that it is there whole or not at all: beside its place first, then moved over it.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), PersistError> {
    write_beside(path, bytes, fs::OpenOptions::new())
}

/// The same for what nobody else on this computer is to read. On Unix it is made so, not changed to it later; on Windows the rights of the
/// folder count.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), PersistError> {
    #[allow(unused_mut)]
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // one left behind by a crash would keep the rights it has
    let _ = fs::remove_file(temporary_path(path));
    write_beside(path, bytes, options)
}

fn write_beside(path: &Path, bytes: &[u8], mut options: fs::OpenOptions) -> Result<(), PersistError> {
    make_folder(path)?;
    let tmp = temporary_path(path);
    let written = options
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        // it takes the place of an older one on Windows too
        .and_then(|()| fs::rename(&tmp, path));
    written.map_err(|source| {
        let _ = fs::remove_file(&tmp);
        io_err(path, source)
    })
}

fn make_folder(path: &Path) -> Result<(), PersistError> {
    match path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        Some(parent) => fs::create_dir_all(parent).map_err(|source| io_err(parent, source)),
        None => Ok(()),
    }
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".tmp");
    PathBuf::from(os)
}

/// Reads a file which isn't longer than it may be.
fn read_limited(path: &Path, most: u64) -> Result<Vec<u8>, PersistError> {
    let file = fs::File::open(path).map_err(|source| io_err(path, source))?;
    let mut bytes = Vec::new();
    file.take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| io_err(path, source))?;
    if bytes.len() as u64 > most {
        return Err(invalid(path, format!("it is larger than {most} bytes")));
    }
    Ok(bytes)
}

fn read_text(path: &Path, most: u64) -> Result<String, PersistError> {
    String::from_utf8(read_limited(path, most)?).map_err(|error| invalid(path, error.to_string()))
}

fn invalid(path: &Path, reason: impl Into<String>) -> PersistError {
    PersistError::Invalid {
        path: path.to_path_buf(),
        reason: reason.into(),
    }
}

/// Generates 32 cryptographically random bytes using OS entropy via `iroh::SecretKey`.
pub fn random_bytes_32() -> [u8; 32] {
    iroh::SecretKey::generate().to_bytes()
}

/// Loads the server's 32-byte secret key from `path`, or generates and stores a new one.
pub fn load_or_create_key(path: &Path) -> Result<[u8; 32], PersistError> {
    if path.exists() {
        return parse_hex_key(&read_text(path, MOST_TEXT)?)
            .ok_or_else(|| invalid(path, "expected 64 hex characters"));
    }
    let key = random_bytes_32();
    write_private(path, format!("{}\n", encode_hex_key(&key)).as_bytes())?;
    Ok(key)
}

/// Loads an existing control-port token from `token_file`, or generates and saves a new random one.
pub fn load_or_create_token(explicit: Option<&str>, token_file: &Path) -> Result<String, PersistError> {
    if let Some(token) = explicit.map(str::trim).filter(|token| !token.is_empty()) {
        return Ok(token.to_owned());
    }
    if token_file.exists() {
        let text = read_text(token_file, MOST_TEXT)?;
        let trimmed = text.trim();
        if trimmed.len() < SHORTEST_TOKEN || trimmed.contains(char::is_whitespace) {
            let reason = format!(
                "expected {SHORTEST_TOKEN} characters or more without spaces; delete it for a new one"
            );
            return Err(invalid(token_file, reason));
        }
        return Ok(trimmed.to_owned());
    }
    let token = encode_hex_key(&random_bytes_32());
    write_private(token_file, format!("{token}\n").as_bytes())?;
    Ok(token)
}

/// Serialised ban file format.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BanFile {
    #[serde(default)]
    bans: Vec<BanEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BanEntry {
    identity: String,
    name: String,
    reason: String,
}

/// Reads persisted bans from `path`. Missing files return an empty list.
pub fn load_bans(path: &Path) -> Result<Vec<Ban>, PersistError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let parsed: BanFile =
        toml::from_str(&read_text(path, MOST_TEXT)?).map_err(|error| invalid(path, error.to_string()))?;
    parsed
        .bans
        .iter()
        .map(|entry| {
            // leaving one out would let somebody in who is to stay out
            let identity = parse_hex_key(&entry.identity).ok_or_else(|| {
                invalid(
                    path,
                    format!("the key of `{}` isn't 64 hex characters", entry.name),
                )
            })?;
            Ok(Ban {
                identity,
                name: Line::tidy(&entry.name),
                reason: Line::tidy(&entry.reason),
            })
        })
        .collect()
}

/// Writes the current ban list atomically to `path`.
pub fn save_bans(path: &Path, bans: &[Ban]) -> Result<(), PersistError> {
    let file = BanFile {
        bans: bans
            .iter()
            .map(|ban| BanEntry {
                identity: encode_hex_key(&ban.identity),
                name: ban.name.to_string(),
                reason: ban.reason.to_string(),
            })
            .collect(),
    };
    let text = toml::to_string_pretty(&file).map_err(|error| invalid(path, error.to_string()))?;
    write_atomic(path, text.as_bytes())
}

/// Holds the folder of the saves for one server. The system lets go of it whatever way the program ends.
#[derive(Debug)]
pub struct FolderLock {
    _file: fs::File,
}

impl FolderLock {
    /// Takes the folder, which is made if it isn't there.
    pub fn take(dir: &Path) -> Result<Self, PersistError> {
        fs::create_dir_all(dir).map_err(|source| io_err(dir, source))?;
        let path = dir.join(LOCK);
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|source| io_err(&path, source))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(fs::TryLockError::WouldBlock) => Err(PersistError::InUse(dir.to_path_buf())),
            Err(fs::TryLockError::Error(source)) => Err(io_err(&path, source)),
        }
    }
}

/// Crash-recovery marker written while the server is running and removed on clean shutdown.
pub struct RunMarker {
    path: PathBuf,
    cleaned: bool,
}

impl RunMarker {
    /// Returns whether the previous run left the `.running` marker behind (crashed / killed).
    pub fn was_unclean(dir: &Path) -> bool {
        dir.join(RUN_MARKER).exists()
    }

    /// Creates or refreshes the `.running` marker in `dir`.
    pub fn begin(dir: &Path) -> Result<Self, PersistError> {
        fs::create_dir_all(dir).map_err(|source| io_err(dir, source))?;
        let path = dir.join(RUN_MARKER);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let content = format!("pid={}\nstarted_unix={now}\n", std::process::id());
        write_atomic(&path, content.as_bytes())?;
        Ok(Self { path, cleaned: false })
    }

    /// Removes the marker on a clean shutdown.
    pub fn finish(&mut self) {
        if !self.cleaned {
            let _ = fs::remove_file(&self.path);
            self.cleaned = true;
        }
    }
}

/// Synchronously serialises and atomically writes `saved` to `path`, returning bytes written.
pub fn save_now(saved: &Saved, path: &Path) -> Result<usize, PersistError> {
    let bytes = saved.to_bytes()?;
    let len = bytes.len();
    write_atomic(path, &bytes)?;
    Ok(len)
}

/// Reads and validates a [`Saved`] state from `path`.
pub fn load_saved(path: &Path) -> Result<Saved, PersistError> {
    Ok(Saved::from_bytes(&read_limited(path, MOST_SAVE)?)?)
}

/// Returns the newest valid autosave in `dir`, skipping any truncated or damaged files.
pub fn latest_valid_autosave(dir: &Path) -> Option<(PathBuf, Saved)> {
    let mut candidates = list_autosaves(dir);
    // Names contain monotonic timestamps and sequence numbers, so reverse lexical order is newest first.
    candidates.reverse();
    for path in candidates {
        match load_saved(&path) {
            Ok(saved) => return Some((path, saved)),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "skipping unreadable autosave");
            }
        }
    }
    None
}

/// Lists autosave files in `dir` sorted oldest-first.
pub fn list_autosaves(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(AUTOSAVE_PREFIX) && name.ends_with(SAVE_EXT))
        })
        .collect();
    files.sort();
    files
}

/// Where a save goes, or is, which somebody names on the console: a name alone is one in the folder of the autosaves. It always
/// ends in `.rszsave`, so that no other file is written over by a slip of the keys.
pub fn save_path(dir: &Path, wanted: &Path) -> PathBuf {
    let mut path = match wanted.components().collect::<Vec<_>>()[..] {
        [Component::Normal(name)] => dir.join(name),
        _ => wanted.to_path_buf(),
    };
    let is_save = path
        .to_str()
        .is_some_and(|text| text.to_ascii_lowercase().ends_with(SAVE_EXT));
    if !is_save {
        path.as_mut_os_string().push(SAVE_EXT);
    }
    path
}

/// Removes the oldest autosaves beyond `keep`.
pub fn prune_autosaves(dir: &Path, keep: usize) {
    let files = list_autosaves(dir);
    if files.len() > keep {
        for old in &files[..files.len() - keep] {
            let _ = fs::remove_file(old);
        }
    }
}

/// Formats a unique sortable autosave path inside `dir`.
pub fn next_autosave_path(dir: &Path, sequence: u64) -> PathBuf {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    dir.join(format!("{AUTOSAVE_PREFIX}{secs:012}-{sequence:06}{SAVE_EXT}"))
}

/// Who waits for a save, and is told what came of it.
pub type Waiting = tokio::sync::oneshot::Sender<CommandReply>;

struct SaveJob {
    saved: Saved,
    path: PathBuf,
    /// The folder of the autosaves and how many are kept, for one of them.
    rotation: Option<(PathBuf, usize)>,
    waiting: Option<Waiting>,
}

/// Writes saves on a thread of its own, so that the simulation doesn't wait for the disk.
pub struct BackgroundSaver {
    jobs: Option<SyncSender<SaveJob>>,
    completed: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

fn do_job(job: SaveJob, completed: &AtomicU64) {
    let start = Instant::now();
    let done = save_now(&job.saved, &job.path);
    let write_ms = start.elapsed().as_millis() as u64;
    let path = job.path.display();
    let reply = match done {
        Ok(bytes) => {
            if let Some((dir, keep)) = &job.rotation {
                completed.fetch_add(1, Ordering::Relaxed);
                prune_autosaves(dir, *keep);
            }
            tracing::info!(%path, bytes, write_ms, "saved");
            CommandReply::ok(format!("saved {path} ({bytes} bytes)"))
        }
        Err(error) => {
            tracing::error!(%path, %error, "a save failed");
            CommandReply::err(format!("save failed: {error}"))
        }
    };
    if let Some(waiting) = job.waiting {
        let _ = waiting.send(reply);
    }
}

impl BackgroundSaver {
    /// Starts the thread.
    pub fn start() -> std::io::Result<Self> {
        let (jobs, inbox) = sync_channel::<SaveJob>(1);
        let completed = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&completed);
        let thread = thread::Builder::new()
            .name("rsz-autosave".into())
            .spawn(move || {
                while let Ok(job) = inbox.recv() {
                    do_job(job, &counter);
                }
            })?;
        Ok(Self {
            jobs: Some(jobs),
            completed,
            thread: Some(thread),
        })
    }

    /// Gives a state to be written, and doesn't wait. False: the disk is so slow that another one still waits. Who waits for this one is told
    /// so. `is_last`: it waits for its turn instead.
    pub fn write(
        &self,
        saved: Saved,
        path: PathBuf,
        rotation: Option<(PathBuf, usize)>,
        waiting: Option<Waiting>,
        is_last: bool,
    ) -> bool {
        let job = SaveJob {
            saved,
            path,
            rotation,
            waiting,
        };
        let Some(jobs) = &self.jobs else { return false };
        let sent = if is_last {
            jobs.send(job)
                .map_err(|error| TrySendError::Disconnected(error.0))
        } else {
            jobs.try_send(job)
        };
        let refused = match sent {
            Ok(()) => return true,
            Err(TrySendError::Full(job) | TrySendError::Disconnected(job)) => Some(job),
        };
        if let Some(waiting) = refused.and_then(|job| job.waiting) {
            let _ = waiting.send(CommandReply::err("another save is still being written"));
        }
        false
    }

    /// Number of autosaves written so far.
    pub fn completed(&self) -> u64 {
        self.completed.load(Ordering::Relaxed)
    }

    /// Waits for what is being written, and tells how many autosaves there were.
    pub fn finish(&mut self) -> u64 {
        self.join();
        self.completed()
    }

    fn join(&mut self) {
        drop(self.jobs.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for BackgroundSaver {
    fn drop(&mut self) {
        self.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_token_and_bans_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("server.key");
        let key1 = load_or_create_key(&key_path).unwrap();
        let key2 = load_or_create_key(&key_path).unwrap();
        assert_eq!(key1, key2);

        let token_path = dir.path().join("control.token");
        let tok1 = load_or_create_token(None, &token_path).unwrap();
        let tok2 = load_or_create_token(None, &token_path).unwrap();
        assert_eq!(tok1, tok2);
        assert_eq!(tok1.len(), 64);

        let bans_path = dir.path().join("bans.toml");
        let bans = vec![Ban {
            identity: [0x11; 32],
            name: Line::tidy("Troublemaker"),
            reason: Line::tidy("SPAD"),
        }];
        save_bans(&bans_path, &bans).unwrap();
        let loaded = load_bans(&bans_path).unwrap();
        assert_eq!(loaded, bans);
    }

    #[test]
    fn a_spoilt_file_is_an_error_and_not_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let bans = dir.path().join("bans.toml");
        fs::write(
            &bans,
            "[[bans]]\nidentity = \"12\"\nname = \"X\"\nreason = \"\"\n",
        )
        .unwrap();
        assert!(load_bans(&bans).is_err());
        let key = dir.path().join("server.key");
        fs::write(&key, "nothing").unwrap();
        assert!(load_or_create_key(&key).is_err());
        assert_eq!(fs::read_to_string(&key).unwrap(), "nothing");
        let token = dir.path().join("token");
        fs::write(&token, "short").unwrap();
        assert!(load_or_create_token(None, &token).is_err());
        let large = dir.path().join("large");
        fs::write(&large, [b' '; 100]).unwrap();
        assert!(read_limited(&large, 99).is_err());
        assert_eq!(read_limited(&large, 100).unwrap().len(), 100);
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_reads_the_key() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("server.key");
        load_or_create_key(&path).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_folder_is_of_one_server() {
        let dir = tempfile::tempdir().unwrap();
        let held = FolderLock::take(dir.path()).unwrap();
        assert!(matches!(
            FolderLock::take(dir.path()),
            Err(PersistError::InUse(_))
        ));
        drop(held);
        assert!(FolderLock::take(dir.path()).is_ok());
    }

    #[test]
    fn a_save_goes_nowhere_else() {
        let dir = Path::new("saves");
        let of = |text: &str| save_path(dir, Path::new(text));
        assert_eq!(of("evening"), dir.join("evening.rszsave"));
        assert_eq!(of("evening.RSZSAVE"), dir.join("evening.RSZSAVE"));
        assert_eq!(of("server.toml"), dir.join("server.toml.rszsave"));
        assert_eq!(of("../server.toml"), Path::new("../server.toml.rszsave"));
    }

    #[test]
    fn the_oldest_autosaves_go() {
        let dir = tempfile::tempdir().unwrap();
        for sequence in 1..=5 {
            let mut path = next_autosave_path(dir.path(), sequence);
            path.set_file_name(format!("autosave-000000000007-{sequence:06}.rszsave"));
            fs::write(path, "x").unwrap();
        }
        fs::write(dir.path().join("evening.rszsave"), "x").unwrap();
        prune_autosaves(dir.path(), 2);
        let left = list_autosaves(dir.path());
        assert_eq!(left.len(), 2);
        assert!(left[1].to_str().unwrap().contains("000005"));
        assert!(dir.path().join("evening.rszsave").exists());
    }

    #[test]
    fn run_marker_detects_unclean_exit() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!RunMarker::was_unclean(dir.path()));
        let mut marker = RunMarker::begin(dir.path()).unwrap();
        assert!(RunMarker::was_unclean(dir.path()));
        // Dropping without finish simulates a crash.
        drop(marker);
        assert!(RunMarker::was_unclean(dir.path()));
        marker = RunMarker::begin(dir.path()).unwrap();
        marker.finish();
        assert!(!RunMarker::was_unclean(dir.path()));
    }
}
