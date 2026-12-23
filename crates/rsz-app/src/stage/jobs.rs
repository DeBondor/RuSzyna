// SPDX-License-Identifier: MPL-2.0
//! Work for other threads: the nearest things first, the answers in a queue.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

type Work<T> = Box<dyn FnOnce() -> Option<T> + Send>;

struct Job<T> {
    /// The lower, the sooner.
    rank: f32,
    number: u64,
    work: Work<T>,
}

impl<T> PartialEq for Job<T> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl<T> Eq for Job<T> {}
impl<T> PartialOrd for Job<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<T> Ord for Job<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        // the heap gives the greatest first
        other
            .rank
            .total_cmp(&self.rank)
            .then(other.number.cmp(&self.number))
    }
}

struct Queue<T> {
    jobs: Mutex<(BinaryHeap<Job<T>>, bool)>,
    ready: Condvar,
    busy: AtomicUsize,
}

/// Threads which work.
pub struct Jobs<T: Send + 'static> {
    queue: Arc<Queue<T>>,
    answers: Receiver<T>,
    threads: Vec<JoinHandle<()>>,
    number: u64,
}

fn run<T>(queue: &Queue<T>, answers: &Sender<T>) {
    loop {
        let job = {
            let mut jobs = queue.jobs.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if jobs.1 {
                    return;
                }
                if let Some(job) = jobs.0.pop() {
                    break job;
                }
                jobs = queue.ready.wait(jobs).unwrap_or_else(PoisonError::into_inner);
            }
        };
        // a file which upsets a reader costs that file, not the thread
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job.work));
        match answer {
            Ok(Some(answer)) => {
                if answers.send(answer).is_err() {
                    return;
                }
            }
            Ok(None) => {}
            Err(_) => tracing::error!("a piece of work failed and is left out"),
        }
        queue.busy.fetch_sub(1, Relaxed);
    }
}

impl<T: Send + 'static> Jobs<T> {
    /// Starts the threads. Their answers come out of [`Jobs::answer`].
    pub fn new(count: usize) -> Self {
        let queue = Arc::new(Queue {
            jobs: Mutex::new((BinaryHeap::new(), false)),
            ready: Condvar::new(),
            busy: AtomicUsize::new(0),
        });
        let (sender, answers) = channel();
        let start = |number: usize| {
            let (queue, sender) = (Arc::clone(&queue), sender.clone());
            std::thread::Builder::new()
                .name(format!("rsz-load-{number}"))
                .spawn(move || run(&queue, &sender))
                .inspect_err(|error| tracing::error!(%error, "a thread for the loading can't be started"))
                .ok()
        };
        Self {
            threads: (0..count.max(1)).filter_map(start).collect(),
            queue,
            answers,
            number: 0,
        }
    }

    /// As many threads as leave some of the processor to the game and to others.
    pub fn usual_count() -> usize {
        let all = std::thread::available_parallelism().map_or(4, usize::from);
        (all / 2).clamp(2, 8)
    }

    /// Gives work; what has a lower rank is done sooner.
    pub fn give(&mut self, rank: f32, work: impl FnOnce() -> Option<T> + Send + 'static) {
        self.number += 1;
        self.queue.busy.fetch_add(1, Relaxed);
        let job = Job {
            rank,
            number: self.number,
            work: Box::new(work),
        };
        self.queue
            .jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .0
            .push(job);
        self.queue.ready.notify_one();
    }

    /// The next answer, if one is there.
    pub fn answer(&self) -> Option<T> {
        self.answers.try_recv().ok()
    }

    /// How much isn't done yet.
    pub fn waiting(&self) -> usize {
        self.queue.busy.load(Relaxed)
    }
}

impl<T: Send + 'static> Drop for Jobs<T> {
    fn drop(&mut self) {
        {
            let mut jobs = self.queue.jobs.lock().unwrap_or_else(PoisonError::into_inner);
            jobs.1 = true;
            jobs.0.clear();
        }
        self.queue.ready.notify_all();
        for thread in self.threads.drain(..) {
            // what it was at is of no use any more
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_comes_first_and_a_failure_does_no_harm() {
        let mut jobs: Jobs<u32> = Jobs::new(1);
        let (go, wait) = channel::<()>();
        jobs.give(0.0, move || {
            let _ = wait.recv();
            Some(0)
        });
        jobs.give(5.0, || Some(5));
        jobs.give(1.0, || None);
        jobs.give(2.0, || Some(2));
        jobs.give(5.0, || Some(6));
        go.send(()).expect("the thread waits");
        let mut answers = Vec::new();
        while jobs.waiting() > 0 || answers.len() < 4 {
            answers.extend(jobs.answer());
            std::thread::yield_now();
        }
        assert_eq!(answers, [0, 2, 5, 6]);
    }

    #[test]
    fn dropping_it_does_not_wait_for_what_has_not_begun() {
        let mut jobs: Jobs<u32> = Jobs::new(1);
        for _ in 0..1000 {
            jobs.give(1.0, || {
                std::thread::sleep(std::time::Duration::from_millis(5));
                None
            });
        }
        let start = std::time::Instant::now();
        drop(jobs);
        assert!(start.elapsed().as_secs_f64() < 1.0);
    }
}
