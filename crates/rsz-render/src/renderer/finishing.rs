// SPDX-License-Identifier: MPL-2.0
//! The commands of a frame are made ready for the card on other threads, a part of them while the next one is recorded, and given to it from
//! there, too.
//!
//! `wgpu` only writes down what is recorded, and does all the work when a list of commands is finished: with a thousand draws that takes
//! longer than all the rest of a frame. The last lists are finished when nothing is left to record, so the game would wait for them and then
//! for the driver to take them. Where the pictures follow each other ([`Finisher::overlap`]) it goes on with the next one meanwhile.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

/// Parts which are finished at a time.
const THREADS: usize = 3;

/// A part with its number, or the panic which came of it.
type Finished = (usize, std::thread::Result<wgpu::CommandBuffer>);
/// What the thread which gives the frames to the card has to do.
type Task = Box<dyn FnOnce() -> Option<wgpu::SubmissionIndex> + Send>;

/// The threads.
#[derive(Debug)]
pub(super) struct Finisher {
    /// Nothing if the system gives none: then every part is finished at once where it was recorded.
    pool: Option<Arc<rayon::ThreadPool>>,
    overlap: bool,
    /// Nothing if the frames shall not overlap, or the system gives no thread.
    giver: Option<Giver>,
}

/// The thread which gives the frames to the card.
#[derive(Debug)]
struct Giver {
    /// `None` when it is to end.
    tasks: Option<Sender<Task>>,
    done: Receiver<std::thread::Result<Option<wgpu::SubmissionIndex>>>,
    /// Tasks it was given and which nobody has waited for.
    on_their_way: usize,
    handle: Option<JoinHandle<()>>,
}

impl Giver {
    fn start() -> std::io::Result<Self> {
        let (tasks, inbox) = channel::<Task>();
        let (tell, done) = channel();
        let work = move || {
            for task in inbox {
                // a fault in the commands is told by a panic, which belongs to the thread that draws
                if tell.send(catch_unwind(AssertUnwindSafe(task))).is_err() {
                    return;
                }
            }
        };
        Ok(Self {
            tasks: Some(tasks),
            done,
            on_their_way: 0,
            handle: Some(std::thread::Builder::new().name("frames".into()).spawn(work)?),
        })
    }

    /// Gives it a task. The task comes back when there is no thread any more.
    fn give(&mut self, task: Task) -> Result<(), Task> {
        let Some(tasks) = &self.tasks else {
            return Err(task);
        };
        tasks.send(task).map_err(|back| back.0)?;
        self.on_their_way += 1;
        Ok(())
    }
}

impl Drop for Giver {
    fn drop(&mut self) {
        // what was drawn last still goes to the card
        self.tasks = None;
        if let Some(handle) = self.handle.take() {
            // a panic of a task was caught
            let _ = handle.join();
        }
    }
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
                .ok()
                .map(Arc::new),
            overlap: false,
            giver: None,
        }
    }

    /// Frames are finished and given to the card while the next one is prepared, or no longer.
    pub fn overlap(&mut self, on: bool) {
        if std::mem::replace(&mut self.overlap, on) == on {
            return;
        }
        self.giver = on.then(Giver::start).and_then(|giver| {
            let giver = giver.inspect_err(|error| tracing::warn!(%error, "no thread for the frames"));
            giver.ok()
        });
    }

    /// What was asked for last.
    pub fn is_to_overlap(&self) -> bool {
        self.overlap
    }

    /// Whether they do.
    pub fn overlaps(&self) -> bool {
        self.giver.is_some()
    }

    /// Begins a frame.
    pub fn begin(&self) -> Parts {
        Parts {
            pool: self.pool.clone(),
            given: 0,
            done: channel(),
        }
    }

    /// Finishes a picture with its last part and gives it to the card, now or on another thread: [`Finisher::wait`] tells when it is there.
    /// Only the `last` one of a frame is told of.
    pub fn finish(
        &mut self,
        queue: &wgpu::Queue,
        parts: Parts,
        encoder: wgpu::CommandEncoder,
        last: bool,
    ) -> Option<wgpu::SubmissionIndex> {
        let queue = queue.clone();
        self.run(Box::new(move || {
            let given = queue.submit(parts.end(encoder));
            given.filter(|_| last)
        }))
    }

    /// Does something after the frames which were finished before: shows the last one.
    pub fn after(&mut self, then: impl FnOnce() + Send + 'static) {
        self.run(Box::new(move || {
            then();
            None
        }));
    }

    fn run(&mut self, task: Task) -> Option<wgpu::SubmissionIndex> {
        match &mut self.giver {
            Some(giver) => match giver.give(task) {
                Ok(()) => None,
                Err(task) => task(),
            },
            None => task(),
        }
    }

    /// Waits until all of that is done. Nothing may be written into a buffer the card reads for a frame before that frame is given to it, or the
    /// frame would find what belongs to the next one. Gives the frames which went to the card since this was asked last.
    pub fn wait(&mut self) -> Vec<wgpu::SubmissionIndex> {
        let mut given = Vec::new();
        if let Some(giver) = &mut self.giver {
            for _ in 0..std::mem::take(&mut giver.on_their_way) {
                match giver.done.recv() {
                    Ok(Ok(frame)) => given.extend(frame),
                    Ok(Err(panic)) => resume_unwind(panic),
                    // it catches every panic, so it ends only with its tasks
                    Err(_) => break,
                }
            }
        }
        given
    }
}

/// The parts of a frame in the order they were recorded in.
#[derive(Debug)]
pub(super) struct Parts {
    pool: Option<Arc<rayon::ThreadPool>>,
    given: usize,
    done: (Sender<Finished>, Receiver<Finished>),
}

impl Parts {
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
        match &self.pool {
            Some(pool) => pool.spawn(finish),
            None => finish(),
        }
    }

    /// Finishes the last part here and waits for the others.
    fn end(mut self, last: wgpu::CommandEncoder) -> Vec<wgpu::CommandBuffer> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    #[test]
    fn what_is_given_is_done_in_its_order_and_waited_for() {
        for overlaps in [false, true] {
            let mut finisher = Finisher::new();
            finisher.overlap(overlaps);
            let done = Arc::new(Mutex::new(Vec::new()));
            for number in 0..4 {
                let done = Arc::clone(&done);
                finisher.after(move || {
                    std::thread::sleep(Duration::from_millis(3 - number));
                    done.lock().expect("nobody panics").push(number);
                });
            }
            assert!(finisher.wait().is_empty(), "no frame was among them");
            assert_eq!(*done.lock().expect("nobody panics"), [0, 1, 2, 3]);
        }
    }

    #[test]
    #[should_panic(expected = "a fault in the commands")]
    fn a_panic_comes_back_to_whoever_draws() {
        let mut finisher = Finisher::new();
        finisher.overlap(true);
        finisher.after(|| panic!("a fault in the commands"));
        finisher.wait();
    }

    #[test]
    fn what_is_on_its_way_is_done_before_the_end() {
        let done = Arc::new(Mutex::new(false));
        let mut finisher = Finisher::new();
        finisher.overlap(true);
        let tell = Arc::clone(&done);
        finisher.after(move || {
            std::thread::sleep(Duration::from_millis(5));
            *tell.lock().expect("nobody panics") = true;
        });
        drop(finisher);
        assert!(*done.lock().expect("nobody panics"));
    }
}
