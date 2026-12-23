// SPDX-License-Identifier: MPL-2.0
//! The log goes into the folder the launcher reads it from, and to the console.

use std::io::{IsTerminal, Write};
use std::sync::{Arc, Mutex, PoisonError};

use rsz_launcher_core::run::LogFile;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// What is written without a word in `RUST_LOG`: ours in full, of the libraries only what matters.
const USUAL: &str = "info,wgpu_core=warn,wgpu_hal=error,naga=warn,symphonia=warn,winit=warn";

#[derive(Clone)]
struct Shared(Arc<Mutex<LogFile>>);

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).flush()
    }
}

/// Begins to write. The second call in a process does nothing.
pub fn begin(file: Option<LogFile>) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(USUAL));
    let console = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .with_target(false);
    let file = file.map(|file| {
        let shared = Shared(Arc::new(Mutex::new(file)));
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(move || shared.clone())
    });
    // a test may have begun one already
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(console)
        .with(file)
        .try_init();
}
