// SPDX-License-Identifier: MPL-2.0
//! Ends processes which take too long. The threads which talk to them wait in reads that nothing else interrupts.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::sys::Process;

struct Watch {
    process: Arc<Process>,
    until: Instant,
    has_ended_it: bool,
}

#[derive(Default)]
struct Watched {
    /// One for each host, while it has something to do.
    hosts: Vec<Option<Watch>>,
    quit: bool,
}

#[derive(Default)]
pub(super) struct Watchdog {
    watched: Mutex<Watched>,
    changed: Condvar,
}

impl Watchdog {
    pub fn new(hosts: usize) -> Self {
        let watched = Watched {
            hosts: (0..hosts).map(|_| None).collect(),
            quit: false,
        };
        Self {
            watched: Mutex::new(watched),
            changed: Condvar::new(),
        }
    }

    fn watched(&self) -> MutexGuard<'_, Watched> {
        self.watched.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The host has so much time to answer.
    pub fn watch(&self, host: usize, process: &Arc<Process>, time: Duration) {
        let mut watched = self.watched();
        if watched.quit {
            process.end();
        }
        if let Some(place) = watched.hosts.get_mut(host) {
            *place = Some(Watch {
                process: Arc::clone(process),
                until: Instant::now() + time,
                has_ended_it: false,
            });
        }
        drop(watched);
        self.changed.notify_all();
    }

    /// The host has answered, or is gone. Says whether it was too late and has been ended.
    pub fn release(&self, host: usize) -> bool {
        let watch = self.watched().hosts.get_mut(host).and_then(Option::take);
        watch.is_some_and(|watch| watch.has_ended_it)
    }

    /// The work of its thread.
    pub fn run(&self) {
        let mut watched = self.watched();
        while !watched.quit {
            let now = Instant::now();
            let mut next: Option<Instant> = None;
            for watch in watched
                .hosts
                .iter_mut()
                .flatten()
                .filter(|watch| !watch.has_ended_it)
            {
                if watch.until <= now {
                    watch.process.end();
                    watch.has_ended_it = true;
                } else {
                    next = Some(next.map_or(watch.until, |next| next.min(watch.until)));
                }
            }
            watched = match next {
                Some(next) => {
                    let waited = self.changed.wait_timeout(watched, next - now);
                    waited.unwrap_or_else(PoisonError::into_inner).0
                }
                None => self.changed.wait(watched).unwrap_or_else(PoisonError::into_inner),
            };
        }
    }

    /// Ends every process which is at work, and the thread.
    pub fn stop(&self) {
        let mut watched = self.watched();
        watched.quit = true;
        for watch in watched.hosts.iter().flatten() {
            watch.process.end();
        }
        drop(watched);
        self.changed.notify_all();
    }
}
