// SPDX-License-Identifier: MPL-2.0
//! Ends processes which take too long. The threads which talk to them wait in reads that nothing else interrupts.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::sys::Process;

/// A process has had its time once it used so much of it on the processor. One which hangs in a loop uses nearly all of it.
const WORKED: f64 = 0.6;
/// One which doesn't work, for it waits or gets no processor beside a game, a recording and a compiler, has so many times the time.
const STARVED: u32 = 5;
/// It isn't looked at more often than this.
const LOOK: Duration = Duration::from_millis(100);

struct Watch {
    process: Arc<Process>,
    /// How long it may work.
    time: Duration,
    /// How long it had worked before.
    worked: Duration,
    /// It is looked at then.
    until: Instant,
    /// Whatever it did, it is too late then.
    last: Instant,
    has_ended_it: bool,
}

impl Watch {
    /// How much longer it may take. None: it is too late.
    fn more(&self, now: Instant) -> Option<Duration> {
        let worked = self.process.usage().time.saturating_sub(self.worked);
        more_time(self.time, worked, self.last.saturating_duration_since(now))
    }
}

/// How much longer something may take which may work so long and has worked so long, with so much left until it is too late in any case.
fn more_time(time: Duration, worked: Duration, left: Duration) -> Option<Duration> {
    let enough = time.mul_f64(WORKED);
    (worked < enough && !left.is_zero()).then(|| (enough - worked).max(LOOK).min(left))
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

    /// The host has so much time to answer. More of it, if the computer lets it do nothing meanwhile.
    pub fn watch(&self, host: usize, process: &Arc<Process>, time: Duration) {
        let mut watched = self.watched();
        if watched.quit {
            process.end();
        }
        if let Some(place) = watched.hosts.get_mut(host) {
            let now = Instant::now();
            *place = Some(Watch {
                process: Arc::clone(process),
                time,
                worked: process.usage().time,
                until: now + time,
                last: now + time * STARVED,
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
                    let Some(more) = watch.more(now) else {
                        watch.process.end();
                        watch.has_ended_it = true;
                        continue;
                    };
                    watch.until = now + more;
                }
                next = Some(next.map_or(watch.until, |next| next.min(watch.until)));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_gets_no_processor_has_more_time_and_who_hangs_has_not() {
        let seconds = Duration::from_secs_f64;
        let time = seconds(4.0);
        // a loop without an end had the processor all the time
        assert_eq!(more_time(time, seconds(3.9), seconds(16.0)), None);
        // beside a busy computer it had half a second of it in four
        assert_eq!(more_time(time, seconds(0.4), seconds(16.0)), Some(seconds(2.0)));
        assert_eq!(more_time(time, seconds(2.39), seconds(16.0)), Some(LOOK));
        // but not for ever
        assert_eq!(more_time(time, seconds(0.4), seconds(1.5)), Some(seconds(1.5)));
        assert_eq!(more_time(time, seconds(0.4), Duration::ZERO), None);
    }
}
