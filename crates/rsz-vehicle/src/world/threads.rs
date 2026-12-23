// SPDX-License-Identifier: MPL-2.0
//! The threads the vehicles are stepped on. How many there are changes nothing of what comes out.

use std::sync::Arc;

use rayon::{ThreadPool, ThreadPoolBuilder};

use super::VehicleWorld;

/// No more threads than this, whatever is asked for.
const MOST_THREADS: usize = 256;

/// The threads of a world. None: those all of the program shares.
#[derive(Clone, Debug, Default)]
pub(super) struct Threads(Option<Arc<ThreadPool>>);

impl Threads {
    /// Does work which may be shared out among them, and waits for it.
    pub fn share<R: Send>(&self, work: impl FnOnce() -> R + Send) -> R {
        match &self.0 {
            Some(pool) => pool.install(work),
            None => work(),
        }
    }
}

impl VehicleWorld {
    /// How many threads the vehicles are stepped on: some of their own, or with None those the whole program shares, one for each
    /// core. False: the system gives no such threads, and nothing is changed.
    ///
    /// A few are better than all: a frame has several short parts which wait for the last thread each time, and with every core
    /// taken by something else they wait long. With 412 vehicles four threads were the fastest.
    pub fn set_threads(&mut self, threads: Option<usize>) -> bool {
        let Some(threads) = threads else {
            self.threads = Threads::default();
            return true;
        };
        let pool = ThreadPoolBuilder::new()
            .num_threads(threads.clamp(1, MOST_THREADS))
            .thread_name(|index| format!("vehicles {index}"))
            .build();
        match pool {
            Ok(pool) => {
                self.threads = Threads(Some(Arc::new(pool)));
                true
            }
            Err(_) => false,
        }
    }
}
