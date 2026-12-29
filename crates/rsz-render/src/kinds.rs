// SPDX-License-Identifier: MPL-2.0
//! Pipelines for what is known of the things they draw.
//!
//! One program draws all kinds of surfaces and asks at each pixel what its material is made of ([`Features`](crate::material::Features)).
//! What it holds for the other kinds takes room on the card all the same, so fewer pixels are worked on at a time. Here a pipeline is made
//! for each kind of surface which is seen, with a program in which all of that is known and the rest is left out. The picture is the same.
//!
//! They are made on a thread of their own while the program for all kinds draws, so no picture waits for them.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use crate::batches::{Batch, Known, Way};
use crate::gpu::Gpu;
use crate::guard;
use crate::pipelines::{Calm, Models};

/// No more are made: whoever writes a scenery with a hundred kinds of materials gets the program for all of them.
const MOST: usize = 256;

/// What a pipeline is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    way: Way,
    two_sided: bool,
    known: Known,
    calm: Calm,
}

/// The pipelines there are, and those which are being made.
#[derive(Debug)]
pub(crate) struct Kinds {
    calm: Calm,
    ready: HashMap<Key, wgpu::RenderPipeline>,
    asked: HashSet<Key>,
    /// What the frame being recorded would have liked to have.
    wanted: RefCell<Vec<Key>>,
    maker: Maker,
}

/// The thread, once there is something to do.
#[derive(Debug)]
struct Maker {
    gpu: Gpu,
    models: Models,
    thread: Option<Thread>,
    /// There is no thread, or the driver crashed on them.
    gone: bool,
}

#[derive(Debug)]
struct Thread {
    /// `None` when it is to end.
    orders: Option<Sender<Key>>,
    done: Receiver<(Key, wgpu::RenderPipeline)>,
    ends: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for Thread {
    fn drop(&mut self) {
        // the driver must not be at work when the program ends
        self.ends.store(true, Ordering::Relaxed);
        self.orders = None;
        if let Some(handle) = self.handle.take() {
            // a panic in it was written down by the hook
            let _ = handle.join();
        }
    }
}

impl Kinds {
    pub fn new(gpu: &Gpu, models: &Models) -> Self {
        Self {
            calm: Calm::default(),
            ready: HashMap::new(),
            asked: HashSet::new(),
            wanted: RefCell::default(),
            maker: Maker {
                gpu: gpu.clone(),
                models: models.clone(),
                thread: None,
                gone: false,
            },
        }
    }

    /// Begins a picture in which nothing is drawn of what `calm` says.
    pub fn begin(&mut self, calm: Calm) {
        self.calm = calm;
        self.take();
    }

    /// Takes those which are finished.
    fn take(&mut self) {
        if let Some(thread) = &self.maker.thread {
            self.ready.extend(thread.done.try_iter());
        }
    }

    /// The pipeline for a thing, if it was made already.
    pub fn of(&self, batch: &Batch) -> Option<&wgpu::RenderPipeline> {
        if batch.known == Known::NOTHING {
            return None;
        }
        let key = Key {
            way: batch.way,
            two_sided: batch.two_sided,
            known: batch.known,
            calm: self.calm,
        };
        let found = self.ready.get(&key);
        if found.is_none() {
            self.wanted.borrow_mut().push(key);
        }
        found
    }

    /// The picture is recorded: what was missing is made for the next ones.
    pub fn end(&mut self) {
        for key in self.wanted.get_mut().drain(..) {
            if self.asked.len() < MOST && self.asked.insert(key) {
                self.maker.make(key);
            }
        }
    }

    /// Whether some are being made.
    pub fn is_busy(&mut self) -> bool {
        self.take();
        !self.maker.is_gone() && self.asked.len() > self.ready.len()
    }
}

impl Maker {
    fn is_gone(&self) -> bool {
        let ended = |thread: &Thread| thread.handle.as_ref().is_none_or(JoinHandle::is_finished);
        self.gone || self.thread.as_ref().is_some_and(ended)
    }

    fn make(&mut self, key: Key) {
        if self.gone {
            return;
        }
        if self.thread.is_none() {
            match Thread::start(&self.gpu, &self.models) {
                Ok(thread) => self.thread = Some(thread),
                Err(error) => {
                    tracing::warn!(%error, "no thread for the programs of the card");
                    self.gone = true;
                }
            }
        }
        if let Some(orders) = self.thread.as_ref().and_then(|thread| thread.orders.as_ref()) {
            // a thread which has ended makes nothing more: all is drawn by the program for all kinds
            let _ = orders.send(key);
        }
    }
}

impl Thread {
    fn start(gpu: &Gpu, models: &Models) -> std::io::Result<Self> {
        let (orders, inbox) = channel::<Key>();
        let (give, done) = channel();
        let ends = Arc::new(AtomicBool::new(false));
        let (gpu, models, told) = (gpu.clone(), models.clone(), Arc::clone(&ends));
        let work = move || {
            while let Ok(first) = inbox.recv() {
                let mut next = Some(first);
                let key = || guard::key("scene", &format!("kinds {:?}", models.shape()));
                let made = gpu.guarded(key, || {
                    while let Some(key) = next.filter(|_| !told.load(Ordering::Relaxed)) {
                        let known = Some((key.known, key.calm));
                        // nobody listens any more when the settings have changed
                        let _ = give.send((key, models.pipeline(key.way, key.two_sided, known)));
                        next = inbox.try_recv().ok();
                    }
                });
                if made.is_none() {
                    return;
                }
            }
        };
        Ok(Self {
            orders: Some(orders),
            done,
            ends,
            handle: Some(std::thread::Builder::new().name("programs".into()).spawn(work)?),
        })
    }
}
