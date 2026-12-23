// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/blackboxfile.cpp
//! A file written on a thread of its own, so that the simulation never waits for the disk.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How much may wait for a disk which doesn't answer.
const BACKLOG: usize = 64 * 1024 * 1024;
/// How often the system is told to bring what it has to the disk itself: a loss of power costs no more than this.
const SYNC: Duration = Duration::from_secs(5);

/// How the writing goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// All is well.
    #[default]
    Writing,
    /// It is closed, everything is in the file.
    Closed,
    /// It couldn't be written any more. The file has all that came before.
    Failed(String),
}

#[derive(Debug, Default)]
struct Waiting {
    bytes: Vec<u8>,
    stop: bool,
    state: State,
}

#[derive(Debug, Default)]
struct Shared {
    waiting: Mutex<Waiting>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A file written in the background. Each part handed over gets to the system before the next one is written, so when the
/// program crashes the file has all but the last parts, and nothing torn between them.
#[derive(Debug)]
pub struct BackgroundFile {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl BackgroundFile {
    /// Makes the file. There mustn't be one of this name.
    pub fn create(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        let shared = Arc::new(Shared::default());
        let for_thread = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("black box".to_owned())
            .spawn(move || write_all(file, &for_thread))?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Gives the bytes to the thread and leaves `bytes` empty, with memory to go on collecting in.
    pub fn hand_over(&self, bytes: &mut Vec<u8>) {
        {
            let mut waiting = self.shared.lock();
            if matches!(waiting.state, State::Writing) && !bytes.is_empty() {
                if waiting.bytes.len().saturating_add(bytes.len()) > BACKLOG {
                    // records left out in between would make the rest of the recording wrong
                    waiting.state = State::Failed("the disk doesn't keep up".to_owned());
                } else if waiting.bytes.is_empty() {
                    std::mem::swap(&mut waiting.bytes, bytes);
                } else {
                    waiting.bytes.append(bytes);
                }
            }
        }
        bytes.clear();
        self.shared.wake.notify_one();
    }

    /// How the writing goes.
    pub fn state(&self) -> State {
        self.shared.lock().state.clone()
    }

    /// Writes the rest, closes the file and tells how it went.
    pub fn close(&mut self) -> State {
        if let Some(thread) = self.thread.take() {
            self.shared.lock().stop = true;
            self.shared.wake.notify_one();
            if thread.join().is_err() {
                self.shared.lock().state = State::Failed("the thread which writes has died".to_owned());
            }
        }
        self.state()
    }
}

impl Drop for BackgroundFile {
    fn drop(&mut self) {
        self.close();
    }
}

fn write_all(mut file: File, shared: &Shared) {
    // kept between the parts, so that its memory is used again
    let mut part = Vec::new();
    let mut synced = Instant::now();
    loop {
        {
            let mut waiting = shared.lock();
            while waiting.bytes.is_empty() && !waiting.stop {
                waiting = shared.wake.wait(waiting).unwrap_or_else(PoisonError::into_inner);
            }
            if waiting.bytes.is_empty() {
                drop(waiting);
                let result = file.sync_all();
                let mut waiting = shared.lock();
                if matches!(waiting.state, State::Writing) {
                    waiting.state =
                        result.map_or_else(|error| State::Failed(error.to_string()), |()| State::Closed);
                }
                return;
            }
            std::mem::swap(&mut part, &mut waiting.bytes);
        }
        let mut result = file.write_all(&part).and_then(|()| file.flush());
        part.clear();
        if result.is_ok() && synced.elapsed() >= SYNC {
            result = file.sync_data();
            synced = Instant::now();
        }
        if let Err(error) = result {
            let mut waiting = shared.lock();
            waiting.state = State::Failed(error.to_string());
            waiting.bytes = Vec::new();
            return;
        }
    }
}
