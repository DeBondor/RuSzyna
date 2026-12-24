// SPDX-License-Identifier: MPL-2.0
//! The log: to the console and to files of a limited size, without the addresses of players unless they are asked for.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::LoggingSection;

/// Inner state of a size-rotating log file.
struct RotatingFile {
    dir: PathBuf,
    base_name: String,
    max_bytes: u64,
    max_files: usize,
    written: u64,
    file: File,
}

impl RotatingFile {
    fn open(dir: &Path, base_name: &str, max_bytes: u64, max_files: usize) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(base_name);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let written = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        Ok(Self {
            dir: dir.to_path_buf(),
            base_name: base_name.to_owned(),
            max_bytes: max_bytes.max(1024),
            max_files: max_files.max(1),
            written,
            file,
        })
    }

    fn current_path(&self) -> PathBuf {
        self.dir.join(&self.base_name)
    }

    fn rotated_path(&self, index: usize) -> PathBuf {
        self.dir.join(format!("{}.{index}", self.base_name))
    }

    fn rotate(&mut self) -> io::Result<()> {
        let _ = self.file.flush();
        // Shift .N-1 -> .N downwards, deleting the oldest beyond max_files.
        let oldest = self.rotated_path(self.max_files);
        if oldest.exists() {
            let _ = fs::remove_file(&oldest);
        }
        for index in (1..self.max_files).rev() {
            let from = self.rotated_path(index);
            let to = self.rotated_path(index + 1);
            if from.exists() {
                let _ = fs::rename(&from, &to);
            }
        }
        // Close handle before renaming (required on Windows).
        let temp_placeholder = self.dir.join(format!("{}.opening", self.base_name));
        let fresh = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&temp_placeholder)?;
        let old_file = std::mem::replace(&mut self.file, fresh);
        drop(old_file);

        let current = self.current_path();
        if current.exists() {
            let _ = fs::rename(&current, self.rotated_path(1));
        }
        // Close placeholder, rename it into place, and reopen for append.
        let reopened = OpenOptions::new().create(true).append(true).open(&current)?;
        let placeholder = std::mem::replace(&mut self.file, reopened);
        drop(placeholder);
        let _ = fs::remove_file(&temp_placeholder);
        self.written = 0;
        Ok(())
    }

    fn write_bytes(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.written > 0 && self.written.saturating_add(bytes.len() as u64) > self.max_bytes {
            self.rotate()?;
        }
        let n = self.file.write(bytes)?;
        self.written = self.written.saturating_add(n as u64);
        Ok(n)
    }

    fn flush_file(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Thread-safe rotating log writer usable with `tracing_subscriber`.
#[derive(Clone)]
pub struct RotatingWriter {
    inner: Arc<Mutex<RotatingFile>>,
}

impl RotatingWriter {
    /// Opens or creates `<dir>/<base_name>` and rotates when it exceeds `max_bytes`.
    pub fn open(dir: &Path, base_name: &str, max_bytes: u64, max_files: usize) -> io::Result<Self> {
        let inner = RotatingFile::open(dir, base_name, max_bytes, max_files)?;
        Ok(Self {
            inner: Arc::new(Mutex::new(inner)),
        })
    }

    /// Flushes buffered data to disk.
    pub fn flush(&self) -> io::Result<()> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .flush_file()
    }
}

/// Per-event handle returned by [`MakeWriter`] for [`RotatingWriter`].
pub struct RotatingGuard {
    inner: Arc<Mutex<RotatingFile>>,
}

impl Write for RotatingGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write_bytes(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .flush_file()
    }
}

impl<'a> MakeWriter<'a> for RotatingWriter {
    type Writer = RotatingGuard;

    fn make_writer(&'a self) -> Self::Writer {
        RotatingGuard {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// The crates of the network and those below it, which write addresses into their messages.
const OF_THE_NETWORK: [&str; 20] = [
    "iroh",
    "iroh_base",
    "iroh_dns",
    "iroh_relay",
    "n0_dns_resolver",
    "n0_future",
    "n0_watcher",
    "netdev",
    "netwatch",
    "noq",
    "noq_proto",
    "noq_udp",
    "portmapper",
    "hickory_proto",
    "hickory_resolver",
    "hyper",
    "hyper_util",
    "reqwest",
    "rustls",
    "tokio_tungstenite",
];

/// What is written down. Unless addresses may be, nothing of the network crates is, not even their errors, for these tell with whom they
/// had them; and `RUST_LOG` can't ask for it.
pub fn build_filter(config: &LoggingSection) -> EnvFilter {
    let wanted = std::env::var("RUST_LOG").ok();
    filter_of(config, wanted.as_deref())
}

fn filter_of(config: &LoggingSection, wanted: Option<&str>) -> EnvFilter {
    let base = wanted
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .and_then(|text| EnvFilter::try_new(text).ok())
        .or_else(|| EnvFilter::try_new(config.level.trim()).ok())
        .unwrap_or_else(|| EnvFilter::new("info"));
    if config.player_addresses {
        return base;
    }
    // a directive for a part of a crate would count over one for the whole: only those for whole crates of our own stay
    let kept: String = base
        .to_string()
        .split(',')
        .filter(|one| {
            let target = one.split_once('=').map_or("", |(target, _)| target);
            target.is_empty() || target.starts_with("rsz_")
        })
        .collect::<Vec<_>>()
        .join(",");
    let all = OF_THE_NETWORK
        .iter()
        .fold(kept, |all, name| format!("{all},{name}=off"));
    EnvFilter::new(all)
}

/// Initialises global tracing to stderr and (when configured) a size-rotating log file.
/// Returns the rotating writer handle so the server can flush it on shutdown.
pub fn init_logging(config: &LoggingSection) -> io::Result<Option<RotatingWriter>> {
    let filter = build_filter(config);
    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_writer(io::stderr)
        .with_target(true)
        .with_ansi(false);
    if let Some(dir) = &config.dir {
        let writer = RotatingWriter::open(dir, "server.log", config.max_bytes, config.max_files)?;
        let file_layer = tracing_subscriber::fmt::layer()
            .with_writer(writer.clone())
            .with_target(true)
            .with_ansi(false);
        let _ = tracing_subscriber::registry()
            .with(filter)
            .with(stderr_layer)
            .with(file_layer)
            .try_init();
        Ok(Some(writer))
    } else {
        let _ = tracing_subscriber::registry()
            .with(filter)
            .with(stderr_layer)
            .try_init();
        Ok(None)
    }
}

/// Formats a player public key as a short privacy-safe fingerprint (first 12 hex characters).
pub fn short_key(identity: &[u8; 32]) -> String {
    crate::config::encode_hex_key(identity)[..12].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_rotates_and_caps_file_count() {
        let dir = tempfile::tempdir().unwrap();
        let writer = RotatingWriter::open(dir.path(), "server.log", 1024, 3).unwrap();
        let line = "x".repeat(200) + "\n";
        for _ in 0..30 {
            let mut guard = writer.make_writer();
            guard.write_all(line.as_bytes()).unwrap();
        }
        writer.flush().unwrap();

        assert!(dir.path().join("server.log").exists());
        assert!(dir.path().join("server.log.1").exists());
        assert!(dir.path().join("server.log.2").exists());
        assert!(dir.path().join("server.log.3").exists());
        assert!(!dir.path().join("server.log.4").exists());
    }

    /// Lets a line of a network crate and one of ours through the filter, and gives back what was written.
    fn written(config: &LoggingSection, wanted: Option<&str>) -> String {
        let dir = tempfile::tempdir().unwrap();
        let writer = RotatingWriter::open(dir.path(), "server.log", 1 << 20, 3).unwrap();
        let layer = tracing_subscriber::fmt::layer()
            .with_writer(writer.clone())
            .with_ansi(false);
        let subscriber = tracing_subscriber::registry()
            .with(filter_of(config, wanted))
            .with(layer);
        tracing::subscriber::with_default(subscriber, || {
            tracing::error!(target: "iroh::magicsock", "lost 192.0.2.7:4000");
            tracing::error!(target: "noq_proto::connection", "lost 192.0.2.7:4000");
            tracing::info!(target: "rsz_server::server", "a player is in");
        });
        writer.flush().unwrap();
        std::fs::read_to_string(dir.path().join("server.log")).unwrap()
    }

    #[test]
    fn addresses_are_written_only_if_asked_for() {
        let mut config = LoggingSection::default();
        for wanted in [
            None,
            Some("trace"),
            Some("iroh=trace"),
            Some("info,iroh::magicsock=trace"),
        ] {
            let text = written(&config, wanted);
            assert!(!text.contains("192.0.2.7"), "{wanted:?}: {text}");
        }
        assert!(written(&config, None).contains("a player is in"));
        assert!(written(&config, Some("rsz_server=info")).contains("a player is in"));
        config.player_addresses = true;
        assert_eq!(written(&config, None).matches("192.0.2.7").count(), 2);
    }
}
