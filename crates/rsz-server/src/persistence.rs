// SPDX-License-Identifier: MPL-2.0
//! Persistence for server keys, control tokens, bans, crash-recovery markers, and hitch-free autosaves.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rsz_net::bounded::Line;
use rsz_net::host::Ban;
use rsz_sim::Saved;
use serde::{Deserialize, Serialize};

use crate::config::{encode_hex_key, parse_hex_key};

/// Prefix of rotating autosave files.
const AUTOSAVE_PREFIX: &str = "autosave-";
/// Extension of RuSzyna save files.
const SAVE_EXT: &str = ".rszsave";
/// Name of the unclean-shutdown marker inside the autosave directory.
const RUN_MARKER: &str = ".running";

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

/// Writes `bytes` atomically via a temporary file in the same folder + `sync_all` + rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), PersistError> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|source| io_err(parent, source))?;
    }
    let tmp = temporary_path(path);
    {
        let mut file = fs::File::create(&tmp).map_err(|source| io_err(&tmp, source))?;
        file.write_all(bytes).map_err(|source| io_err(&tmp, source))?;
        file.sync_all().map_err(|source| io_err(&tmp, source))?;
    }
    if let Err(err) = fs::rename(&tmp, path) {
        // On Windows `rename` can fail if the target already exists in older/unusual setups;
        // remove-and-rename as fallback after tmp is already synced on disk.
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|_| io_err(path, err))?;
    }
    Ok(())
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".tmp");
    PathBuf::from(os)
}

/// Restricts file permissions to owner-only on Unix (`0o600`).
#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

/// Generates 32 cryptographically random bytes using OS entropy via `iroh::SecretKey`.
pub fn random_bytes_32() -> [u8; 32] {
    iroh::SecretKey::generate().to_bytes()
}

/// Loads the server's 32-byte secret key from `path`, or generates and stores a new one.
pub fn load_or_create_key(path: &Path) -> Result<[u8; 32], PersistError> {
    if path.exists() {
        let text = fs::read_to_string(path).map_err(|source| io_err(path, source))?;
        return parse_hex_key(&text).ok_or_else(|| PersistError::Invalid {
            path: path.to_path_buf(),
            reason: "expected 64 hex characters".into(),
        });
    }
    let key = random_bytes_32();
    write_atomic(path, format!("{}\n", encode_hex_key(&key)).as_bytes())?;
    restrict_permissions(path);
    Ok(key)
}

/// Loads an existing control-port token from `token_file`, or generates and saves a new random one.
pub fn load_or_create_token(explicit: Option<&str>, token_file: &Path) -> Result<String, PersistError> {
    if let Some(token) = explicit.map(str::trim).filter(|token| !token.is_empty()) {
        return Ok(token.to_owned());
    }
    if token_file.exists() {
        let text = fs::read_to_string(token_file).map_err(|source| io_err(token_file, source))?;
        let trimmed = text.trim();
        if trimmed.len() >= 16 {
            return Ok(trimmed.to_owned());
        }
    }
    let token = encode_hex_key(&random_bytes_32());
    write_atomic(token_file, format!("{token}\n").as_bytes())?;
    restrict_permissions(token_file);
    Ok(token)
}

/// Serialised ban file format.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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
    let text = fs::read_to_string(path).map_err(|source| io_err(path, source))?;
    let parsed: BanFile = toml::from_str(&text).map_err(|error| PersistError::Invalid {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    let mut bans = Vec::with_capacity(parsed.bans.len());
    for entry in parsed.bans {
        if let Some(identity) = parse_hex_key(&entry.identity) {
            bans.push(Ban {
                identity,
                name: Line::tidy(&entry.name),
                reason: Line::tidy(&entry.reason),
            });
        }
    }
    Ok(bans)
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
    let text = toml::to_string_pretty(&file).map_err(|error| PersistError::Invalid {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    write_atomic(path, text.as_bytes())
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
    let bytes = fs::read(path).map_err(|source| io_err(path, source))?;
    Ok(Saved::from_bytes(&bytes)?)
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

/// Removes the oldest autosaves beyond `keep`.
pub fn prune_autosaves(dir: &Path, keep: usize) {
    if keep == 0 {
        return;
    }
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

/// Job sent to the background autosave writer thread.
struct SaveJob {
    saved: Saved,
    path: PathBuf,
    prune_dir: Option<(PathBuf, usize)>,
}

/// Non-blocking background save worker so periodic autosaves never stall simulation steps.
pub struct BackgroundSaver {
    tx: Option<SyncSender<SaveJob>>,
    busy: Arc<AtomicBool>,
    completed: Arc<AtomicU64>,
    last_write_ms: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl BackgroundSaver {
    /// Spawns the single background save worker thread.
    pub fn start() -> Self {
        let (tx, rx) = sync_channel::<SaveJob>(1);
        let busy = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicU64::new(0));
        let last_write_ms = Arc::new(AtomicU64::new(0));
        let (busy_c, completed_c, last_c) = (Arc::clone(&busy), Arc::clone(&completed), Arc::clone(&last_write_ms));
        let thread = thread::Builder::new()
            .name("rsz-autosave".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    busy_c.store(true, Ordering::Release);
                    let start = Instant::now();
                    match save_now(&job.saved, &job.path) {
                        Ok(bytes) => {
                            let ms = start.elapsed().as_millis() as u64;
                            last_c.store(ms, Ordering::Relaxed);
                            completed_c.fetch_add(1, Ordering::Relaxed);
                            if let Some((dir, keep)) = &job.prune_dir {
                                prune_autosaves(dir, *keep);
                            }
                            tracing::info!(
                                path = %job.path.display(),
                                bytes,
                                write_ms = ms,
                                "autosave completed"
                            );
                        }
                        Err(error) => {
                            tracing::error!(path = %job.path.display(), %error, "autosave failed");
                        }
                    }
                    busy_c.store(false, Ordering::Release);
                }
            })
            .expect("failed to spawn autosave thread");
        Self {
            tx: Some(tx),
            busy,
            completed,
            last_write_ms,
            thread: Some(thread),
        }
    }

    /// Queues `saved` for background writing without blocking. Returns `false` if a previous write
    /// is still in progress.
    pub fn enqueue(&self, saved: Saved, path: PathBuf, prune_dir: Option<(PathBuf, usize)>) -> bool {
        if self.busy.load(Ordering::Acquire) {
            return false;
        }
        let Some(tx) = &self.tx else {
            return false;
        };
        match tx.try_send(SaveJob {
            saved,
            path,
            prune_dir,
        }) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => false,
        }
    }

    /// Number of background saves completed so far.
    pub fn completed(&self) -> u64 {
        self.completed.load(Ordering::Relaxed)
    }

    /// Duration of the last background write \[ms\].
    pub fn last_write_ms(&self) -> u64 {
        self.last_write_ms.load(Ordering::Relaxed)
    }

    /// Waits for any in-flight save to finish and stops the worker thread.
    pub fn finish(mut self) {
        drop(self.tx.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for BackgroundSaver {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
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
