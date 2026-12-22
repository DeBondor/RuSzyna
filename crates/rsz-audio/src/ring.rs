// SPDX-License-Identifier: MPL-2.0
//! A queue of samples between one thread which makes them and one which plays them, without locks.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};

/// Samples on the way from a decoder or a voice chat to the mixer. One thread pushes, one pops; the samples are kept
/// as the bits of `f32` in atomics, so this needs no unsafe code.
#[derive(Debug)]
pub(crate) struct Ring {
    samples: Box<[AtomicU32]>,
    /// Counts of all samples pushed and popped so far; they wrap around, the capacity is a power of two.
    pushed: AtomicUsize,
    popped: AtomicUsize,
    /// The maker has no more.
    finished: AtomicBool,
    /// The player wants no more.
    closed: AtomicBool,
    /// The player wants the sound over again from its start when it ends.
    pub looping: AtomicBool,
}

impl Ring {
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.next_power_of_two();
        Self {
            samples: (0..capacity).map(|_| AtomicU32::new(0)).collect(),
            pushed: AtomicUsize::new(0),
            popped: AtomicUsize::new(0),
            finished: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            looping: AtomicBool::new(false),
        }
    }

    pub fn len(&self) -> usize {
        self.pushed.load(Acquire).wrapping_sub(self.popped.load(Acquire))
    }

    pub fn space(&self) -> usize {
        self.samples.len() - self.len().min(self.samples.len())
    }

    /// Takes as many of the samples as there is space for, and says how many. What isn't a number becomes silence.
    pub fn push(&self, samples: &[f32]) -> usize {
        let count = samples.len().min(self.space());
        let at = self.pushed.load(Relaxed);
        let mask = self.samples.len() - 1;
        for (index, sample) in samples[..count].iter().enumerate() {
            let sample = if sample.is_finite() {
                sample.clamp(-4.0, 4.0)
            } else {
                0.0
            };
            self.samples[at.wrapping_add(index) & mask].store(sample.to_bits(), Relaxed);
        }
        self.pushed.store(at.wrapping_add(count), Release);
        count
    }

    pub fn pop(&self) -> Option<f32> {
        let at = self.popped.load(Relaxed);
        if at == self.pushed.load(Acquire) {
            return None;
        }
        let sample = self.samples[at & (self.samples.len() - 1)].load(Relaxed);
        self.popped.store(at.wrapping_add(1), Release);
        Some(f32::from_bits(sample))
    }

    /// Drops up to `count` samples, and says how many there were.
    pub fn skip(&self, count: usize) -> usize {
        let count = count.min(self.len());
        self.popped
            .store(self.popped.load(Relaxed).wrapping_add(count), Release);
        count
    }

    pub fn finish(&self) {
        self.finished.store(true, Release);
    }

    pub fn close(&self) {
        self.closed.store(true, Release);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Acquire)
    }

    /// Whether the maker is done; the samples pushed before may still wait.
    pub fn is_finished(&self) -> bool {
        self.finished.load(Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn keeps_order_between_threads() {
        let ring = Arc::new(Ring::new(100));
        assert_eq!(ring.space(), 128);
        let maker = ring.clone();
        let thread = std::thread::spawn(move || {
            let mut next = 0_u32;
            while next < 50_000 {
                let piece: Vec<f32> = (next..(next + 37).min(50_000))
                    .map(|v| v as f32 / 50_000.0)
                    .collect();
                next += maker.push(&piece) as u32;
                std::thread::yield_now();
            }
            maker.finish();
        });
        let mut expected = 0_u32;
        loop {
            let finished = ring.is_finished();
            match ring.pop() {
                Some(value) => {
                    assert_eq!(value, expected as f32 / 50_000.0);
                    expected += 1;
                }
                None if finished => break,
                None => std::thread::yield_now(),
            }
        }
        thread.join().unwrap();
        assert_eq!(expected, 50_000);
    }

    #[test]
    fn full_ring_takes_no_more_and_silences_garbage() {
        let ring = Ring::new(4);
        assert_eq!(ring.push(&[f32::NAN, 1e30, 0.5, 0.25, 0.1]), 4);
        assert_eq!(ring.push(&[0.1]), 0);
        assert_eq!((ring.pop(), ring.pop()), (Some(0.0), Some(4.0)));
        assert_eq!((ring.skip(9), ring.pop()), (2, None));
    }
}
