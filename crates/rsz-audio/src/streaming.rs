// SPDX-License-Identifier: MPL-2.0
//! Long sounds decoded a little ahead of their playing, on a thread of its own.

use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::decode::{Decoder, LongSound};
use crate::ring::Ring;

/// Samples decoded ahead: 0.7 s at 48 kHz.
const AHEAD: usize = 1 << 15;
const NAP: Duration = Duration::from_millis(20);

struct Job {
    ring: Arc<Ring>,
    sound: Arc<LongSound>,
    decoder: Option<Decoder>,
    /// Decoded samples which didn't fit into the ring, from `sent` on.
    piece: Vec<f32>,
    sent: usize,
    /// Samples still to be left out before the first one played.
    skip: usize,
    /// Whether the current pass over the file gave anything, so that an empty one isn't looped for ever.
    gave: bool,
}

impl Job {
    /// Fills the ring as far as it goes. False when the job is over.
    fn fill(&mut self) -> bool {
        loop {
            if self.ring.is_closed() {
                return false;
            }
            self.sent += self.ring.push(&self.piece[self.sent..]);
            if self.sent < self.piece.len() {
                return true;
            }
            self.piece.clear();
            self.sent = 0;
            if !self.decode() {
                self.ring.finish();
                return false;
            }
        }
    }

    fn decode(&mut self) -> bool {
        if self.decoder.is_none() {
            self.decoder = Decoder::new(self.sound.bytes.clone(), &self.sound.extension).ok();
            self.gave = false;
            // a long way is jumped over, so that the other sounds needn't wait for it to be decoded
            if let Some(decoder) = &mut self.decoder
                && self.skip > self.sound.rate as usize
                && let Some(before) = decoder.seek(self.skip as f64 / f64::from(self.sound.rate))
            {
                self.skip = (before * f64::from(self.sound.rate)).round() as usize;
            }
        }
        let Some(decoder) = &mut self.decoder else {
            return false;
        };
        match decoder.next(&mut self.piece) {
            Ok(true) => {
                self.gave = true;
                let skipped = self.skip.min(self.piece.len());
                self.sent = skipped;
                self.skip -= skipped;
                true
            }
            // the end of the file, or as far as it can be decoded
            _ => {
                self.decoder = None;
                self.gave && self.ring.looping.load(Relaxed)
            }
        }
    }
}

struct Jobs {
    list: Mutex<Vec<Job>>,
    stop: AtomicBool,
}

fn lock(jobs: &Jobs) -> MutexGuard<'_, Vec<Job>> {
    jobs.list.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Decodes the long sounds being played.
pub(crate) struct Streamer {
    jobs: Arc<Jobs>,
    thread: Option<JoinHandle<()>>,
}

impl Streamer {
    /// With `threaded` false nothing is decoded but by [`Streamer::pump`]; for rendering offline.
    pub fn new(threaded: bool) -> Self {
        let jobs = Arc::new(Jobs {
            list: Mutex::default(),
            stop: AtomicBool::new(false),
        });
        let thread = threaded.then(|| {
            let jobs = jobs.clone();
            std::thread::Builder::new()
                .name("sound streaming".into())
                .spawn(move || {
                    while !jobs.stop.load(Relaxed) {
                        // out of the list while at work, so that nobody who starts a sound waits for the decoder
                        let mut taken = std::mem::take(&mut *lock(&jobs));
                        taken.retain_mut(Job::fill);
                        lock(&jobs).append(&mut taken);
                        std::thread::park_timeout(NAP);
                    }
                })
        });
        Self {
            jobs,
            // without the thread the long sounds are pumped by the updates of the game
            thread: thread.and_then(Result::ok),
        }
    }

    /// Begins to decode a sound `skip` seconds from its start.
    pub fn play(&self, sound: Arc<LongSound>, skip: f64, looping: bool) -> Arc<Ring> {
        let ring = Arc::new(Ring::new(AHEAD));
        ring.looping.store(looping, Relaxed);
        lock(&self.jobs).push(Job {
            ring: ring.clone(),
            skip: (skip * f64::from(sound.rate)) as usize,
            sound,
            decoder: None,
            piece: Vec::new(),
            sent: 0,
            gave: false,
        });
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
        ring
    }

    pub fn is_threaded(&self) -> bool {
        self.thread.is_some()
    }

    /// Decodes right here what the voices will need next.
    pub fn pump(&self) {
        lock(&self.jobs).retain_mut(Job::fill);
    }
}

impl Drop for Streamer {
    fn drop(&mut self) {
        self.jobs.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{Sample, decode, encode_wav};

    fn long(samples: usize) -> Arc<LongSound> {
        let samples: Vec<i16> = (0..samples).map(|i| (i % 30_000) as i16).collect();
        match decode(encode_wav(&samples, 1, 8000), "wav", 0.0).unwrap() {
            Sample::Long(long) => long,
            Sample::Pcm(_) => panic!("expected a long sound"),
        }
    }

    fn value(sample: f32) -> usize {
        (sample * 32768.0).round() as usize
    }

    #[test]
    fn a_long_sound_comes_whole_from_where_it_starts() {
        assert_eq!(long(100_000).duration, Some(12.5));
        // half a second is decoded and left out, more is jumped over
        for (skip, first) in [(0.0, 0), (0.5, 4000), (1.0, 8000), (7.25, 58_000)] {
            let streamer = Streamer::new(false);
            let ring = streamer.play(long(100_000), skip, false);
            let mut count = first;
            loop {
                streamer.pump();
                if ring.len() == 0 {
                    break;
                }
                while let Some(sample) = ring.pop() {
                    assert_eq!(value(sample), count % 30_000, "{skip}");
                    count += 1;
                }
            }
            assert_eq!(count, 100_000);
            assert!(ring.is_finished());
            assert!(lock(&streamer.jobs).is_empty());
        }
    }

    #[test]
    fn a_looped_one_goes_on_until_closed() {
        let streamer = Streamer::new(false);
        let ring = streamer.play(long(5000), 0.0, true);
        for count in 0..40_000 {
            if ring.len() == 0 {
                streamer.pump();
            }
            assert_eq!(value(ring.pop().unwrap()), count % 5000);
        }
        ring.close();
        streamer.pump();
        assert!(lock(&streamer.jobs).is_empty());
    }

    #[test]
    fn the_thread_does_it_by_itself() {
        let streamer = Streamer::new(true);
        let ring = streamer.play(long(5000), 0.0, false);
        for _ in 0..500 {
            if ring.is_finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(ring.len(), 5000);
    }
}
