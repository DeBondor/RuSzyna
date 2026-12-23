// SPDX-License-Identifier: MPL-2.0
//! How far a loading is, and stopping it.

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// What is being done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Stage {
    /// The text of the scenery is read.
    #[default]
    Scenery,
    /// Events, tracks and wires are joined.
    Joining,
    /// The definitions of the vehicles are read.
    Vehicles,
    /// The trains are put on the tracks.
    Trains,
    /// All is done.
    Done,
}

impl Stage {
    /// All of them, in their order.
    pub const ALL: [Self; 5] = [
        Self::Scenery,
        Self::Joining,
        Self::Vehicles,
        Self::Trains,
        Self::Done,
    ];

    /// Where it begins and how much of the whole loading it is, as a rule.
    fn share(self) -> (f64, f64) {
        match self {
            Self::Scenery => (0.0, 0.5),
            Self::Joining => (0.5, 0.1),
            Self::Vehicles => (0.6, 0.35),
            Self::Trains => (0.95, 0.05),
            Self::Done => (1.0, 0.0),
        }
    }

    /// The key of its text.
    pub fn key(self) -> &'static str {
        match self {
            Self::Scenery => "sim.load.scenery",
            Self::Joining => "sim.load.joining",
            Self::Vehicles => "sim.load.vehicles",
            Self::Trains => "sim.load.trains",
            Self::Done => "sim.load.done",
        }
    }
}

#[derive(Debug, Default)]
struct Shared {
    stopped: AtomicBool,
    /// The bits of the part of the stage which is done.
    done: AtomicU64,
    stage: Mutex<Stage>,
}

/// Looks on while something is loaded, from any thread, and may stop it. Clones look at the same loading.
#[derive(Clone, Debug, Default)]
pub struct Watch(Arc<Shared>);

impl Watch {
    /// Of a loading which hasn't begun.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops the loading soon.
    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::Relaxed);
    }

    /// Whether it is to stop.
    pub fn is_stopped(&self) -> bool {
        self.0.stopped.load(Ordering::Relaxed)
    }

    /// What is being done, and how much of it is done, 0 to 1.
    pub fn stage(&self) -> (Stage, f64) {
        let stage = *self.0.stage.lock().unwrap_or_else(PoisonError::into_inner);
        (stage, f64::from_bits(self.0.done.load(Ordering::Relaxed)))
    }

    /// How much of the whole is done, 0 to 1.
    pub fn progress(&self) -> f64 {
        let (stage, done) = self.stage();
        let (begin, share) = stage.share();
        begin + share * done.clamp(0.0, 1.0)
    }

    pub(crate) fn at(&self, stage: Stage, done: f64) {
        *self.0.stage.lock().unwrap_or_else(PoisonError::into_inner) = stage;
        self.0.done.store(done.to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn flow(&self) -> ControlFlow<()> {
        if self.is_stopped() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_progress_only_grows() {
        let watch = Watch::new();
        let seen = watch.clone();
        let mut last = -1.0;
        for stage in Stage::ALL {
            for done in [0.0, 0.5, 1.0] {
                watch.at(stage, done);
                assert!(seen.progress() >= last, "{stage:?} {done}");
                last = seen.progress();
            }
        }
        assert!((last - 1.0).abs() < 1e-12);
        assert!(!seen.is_stopped() && watch.flow().is_continue());
        seen.stop();
        assert!(watch.is_stopped() && watch.flow().is_break());
    }
}
