// SPDX-License-Identifier: MPL-2.0
//! The door for other programs on this computer: dispatchers' programs, panels, tools. They read the state of the game and give commands
//! with the rights of the player.
//!
//! It takes the place of the window messages (`input/messaging.cpp`) and of ZeroMQ (`input/zmq_input.cpp`) of the original. It is shut
//! until the player opens it, hears nobody but this computer, and asks everybody for a word which is in a file of the player.
//! `README.md` in this folder describes what is said.
//!
//! [`Door`] has the connections, each on a thread of its own. The world answers: it takes the letters from the [`Board`] and leaves the
//! answers there. So a program never waits for a picture and the world never waits for a program.

mod door;
pub mod words;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rsz_vfs::UserDir;
use serde_json::Value as Json;

pub use door::Door;
use words::Ask;

use crate::world::Pace;

/// The file with the word, in the folder of the settings.
pub const WORD_FILE: &str = "programs-token.txt";
/// So many lines may wait for a program. One which doesn't read them is shown out.
const MOST_WAITING: usize = 256;
/// So many questions of all programs may wait for the world.
const MOST_ASKED: usize = 1024;

/// Something for the world.
#[derive(Clone, Debug, PartialEq)]
pub enum Letter {
    /// A program asks something. The number goes back with the answer.
    Asks(Json, Ask),
    /// It is gone, and what it held is to be let go.
    Gone,
}

/// What a program wants of the pace of the time, for the game.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaceWish {
    /// The time is to stand, or to go.
    pub paused: Option<bool>,
    /// How fast it is to go.
    pub speed: Option<f64>,
}

/// What the connections and the world leave for each other.
#[derive(Debug, Default)]
pub struct Board {
    letters: Mutex<Vec<(u64, Letter)>>,
    /// Something is in `letters`: the world looks here a hundred times a second.
    any: AtomicBool,
    /// Somebody answers.
    served: AtomicBool,
    guests: Mutex<BTreeMap<u64, SyncSender<String>>>,
    next: AtomicU64,
    pace: Mutex<PaceWish>,
    /// The pace there is.
    now: Mutex<Pace>,
    news: Mutex<Vec<DoorNews>>,
}

/// What happens at the door, for the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DoorNews {
    /// A program with the right word came in.
    Came(String),
    /// Somebody came with a wrong word.
    Refused,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Board {
    /// The world begins to answer. Until then programs are told to wait.
    pub fn serve(&self) {
        self.served.store(true, Ordering::Release);
    }

    fn is_served(&self) -> bool {
        self.served.load(Ordering::Acquire)
    }

    /// What came since this was asked last.
    pub fn take_letters(&self) -> Vec<(u64, Letter)> {
        if !self.any.swap(false, Ordering::AcqRel) {
            return Vec::new();
        }
        std::mem::take(&mut lock(&self.letters))
    }

    /// Leaves a line for a program. False when it is gone, or doesn't read.
    pub fn send(&self, guest: u64, line: String) -> bool {
        let mut guests = lock(&self.guests);
        let Some(sender) = guests.get(&guest) else {
            return false;
        };
        match sender.try_send(line) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                // its thread sees that nobody writes to it any more, and ends
                guests.remove(&guest);
                false
            }
        }
    }

    fn enter(&self) -> (u64, Receiver<String>) {
        let guest = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = sync_channel(MOST_WAITING);
        lock(&self.guests).insert(guest, sender);
        (guest, receiver)
    }

    /// Puts a letter there. False when there are too many.
    fn post(&self, guest: u64, letter: Letter) -> bool {
        let mut letters = lock(&self.letters);
        if letters.len() >= MOST_ASKED && letter != Letter::Gone {
            return false;
        }
        letters.push((guest, letter));
        self.any.store(true, Ordering::Release);
        true
    }

    fn leave(&self, guest: u64) {
        lock(&self.guests).remove(&guest);
        self.post(guest, Letter::Gone);
    }

    fn wish(&self, wish: PaceWish) {
        let mut pace = lock(&self.pace);
        pace.paused = wish.paused.or(pace.paused);
        pace.speed = wish.speed.or(pace.speed);
    }

    /// What programs want of the time since this was asked last.
    pub fn take_pace(&self) -> PaceWish {
        std::mem::take(&mut lock(&self.pace))
    }

    /// The game says how the time goes now.
    pub fn note_pace(&self, pace: Pace) {
        *lock(&self.now) = pace;
    }

    /// How the time goes.
    pub fn pace(&self) -> Pace {
        *lock(&self.now)
    }

    fn tell(&self, news: DoorNews) {
        let mut all = lock(&self.news);
        // somebody who tries again and again is told of once
        if !all.contains(&news) {
            all.push(news);
        }
    }

    /// What happened at the door since this was asked last.
    pub fn take_news(&self) -> Vec<DoorNews> {
        std::mem::take(&mut lock(&self.news))
    }
}

/// The word programs have to know: that of the file, or a new one written there.
pub fn word_of(dir: &UserDir) -> std::io::Result<String> {
    if let Ok(bytes) = dir.read(WORD_FILE, 4096) {
        let text = String::from_utf8_lossy(&bytes);
        let word = text.trim();
        // one the player wrote is as good, if nobody guesses it
        if word.len() >= 16 && word.is_ascii() {
            return Ok(word.to_owned());
        }
    }
    let word = new_word()?;
    dir.write(WORD_FILE, format!("{word}\n").as_bytes())
        .map_err(std::io::Error::other)?;
    Ok(word)
}

/// A word nobody guesses.
pub fn new_word() -> std::io::Result<String> {
    let mut bytes = [0_u8; 24];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_is_made_once_and_kept() {
        let home = tempfile::tempdir().unwrap();
        let dir = UserDir::open(home.path(), &[]).unwrap();
        let word = word_of(&dir).unwrap();
        assert_eq!(word.len(), 48);
        assert_eq!(word_of(&dir).unwrap(), word);
        dir.write(WORD_FILE, b"my own long word 1234\n").unwrap();
        assert_eq!(word_of(&dir).unwrap(), "my own long word 1234");
        // an empty or a short one would let anybody in
        dir.write(WORD_FILE, b"\n").unwrap();
        assert_ne!(word_of(&dir).unwrap(), word);
    }

    #[test]
    fn who_does_not_read_is_shown_out() {
        let board = Board::default();
        let (guest, _lines) = board.enter();
        assert!((0..MOST_WAITING).all(|_| board.send(guest, "x".into())));
        assert!(!board.send(guest, "x".into()));
        assert!(!board.send(guest, "x".into()));
        board.leave(guest);
        assert_eq!(board.take_letters(), [(guest, Letter::Gone)]);
        assert!(board.take_letters().is_empty());
    }
}
