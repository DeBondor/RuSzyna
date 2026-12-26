// SPDX-License-Identifier: MPL-2.0
//! The commands of a frame are made ready for the card on other threads, a part of them while the next one is recorded.
//!
//! `wgpu` only writes down what is recorded, and does all the work when a list of commands is finished: with a thousand draws that takes
//! longer than all the rest of a frame.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Parts which are finished at a time.
const THREADS: usize = 3;

/// A part with its number, or the panic which came of it.
type Finished = (usize, std::thread::Result<wgpu::CommandBuffer>);

/// The threads.
#[derive(Debug)]
pub(super) struct Finisher {
    /// Nothing if the system gives none: then every part is finished at once where it was recorded.
    pool: Option<rayon::ThreadPool>,
}

impl Finisher {
    pub fn new() -> Self {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(THREADS)
            .thread_name(|number| format!("commands {number}"))
            .build();
        Self {
            pool: pool
                .inspect_err(|error| tracing::warn!(%error, "no threads for the commands of the card"))
                .ok(),
        }
    }

    /// Begins a frame.
    pub fn begin(&self) -> Parts<'_> {
        Parts {
            finisher: self,
            given: 0,
            done: channel(),
        }
    }
}

/// The parts of a frame in the order they were recorded in.
#[derive(Debug)]
pub(super) struct Parts<'a> {
    finisher: &'a Finisher,
    given: usize,
    done: (Sender<Finished>, Receiver<Finished>),
}

impl Parts<'_> {
    /// Takes the next part.
    pub fn give(&mut self, encoder: wgpu::CommandEncoder) {
        let (number, done) = (self.given, self.done.0.clone());
        self.given += 1;
        let finish = move || {
            // a fault in the commands is told by a panic, which belongs to the thread that draws
            let finished = catch_unwind(AssertUnwindSafe(|| encoder.finish()));
            // nobody waits any more if the frame was given up
            let _ = done.send((number, finished));
        };
        match &self.finisher.pool {
            Some(pool) => pool.spawn(finish),
            None => finish(),
        }
    }

    /// Finishes the last part here and waits for the others.
    pub fn end(mut self, last: wgpu::CommandEncoder) -> Vec<wgpu::CommandBuffer> {
        let last = last.finish();
        let mut parts: Vec<Option<wgpu::CommandBuffer>> = (0..self.given).map(|_| None).collect();
        for _ in 0..std::mem::take(&mut self.given) {
            // this side holds a sender too, so the wait ends only with a part
            if let Ok((number, finished)) = self.done.1.recv()
                && let Some(part) = parts.get_mut(number)
            {
                *part = Some(finished.unwrap_or_else(|panic| resume_unwind(panic)));
            }
        }
        parts.into_iter().flatten().chain([last]).collect()
    }
}
