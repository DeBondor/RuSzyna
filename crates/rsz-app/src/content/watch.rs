// SPDX-License-Identifier: MPL-2.0
//! How far a loading has got, seen from other threads, and the way to stop it.

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

/// The parts of a loading, in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// The host of a session is looked for.
    Door,
    /// The host is asked whether the player may come in.
    Asked,
    /// The files are listed.
    #[default]
    Files,
    /// The text of the scenery is read, with its ground.
    Scenery,
    /// Tracks and wires are joined.
    Tracks,
    /// The materials of the ground are looked for.
    Materials,
    /// The definitions of the vehicles are read.
    Vehicles,
    /// The world is made.
    World,
    /// The surroundings of the player are brought to the graphics card.
    Surroundings,
}

impl Stage {
    /// All of them, with the share of the whole each takes of a usual scenery.
    pub const ALL: [(Stage, f32); 9] = [
        (Stage::Door, 0.01),
        (Stage::Asked, 0.01),
        (Stage::Files, 0.03),
        (Stage::Scenery, 0.45),
        (Stage::Tracks, 0.05),
        (Stage::Materials, 0.05),
        (Stage::Vehicles, 0.05),
        (Stage::World, 0.05),
        (Stage::Surroundings, 0.30),
    ];

    /// The key of its name.
    pub fn key(self) -> &'static str {
        match self {
            Stage::Files => "loading.files",
            Stage::Door => "loading.door",
            Stage::Asked => "loading.asked",
            Stage::Scenery => "loading.scenery",
            Stage::Tracks => "loading.tracks",
            Stage::Materials => "loading.materials",
            Stage::Vehicles => "loading.vehicles",
            Stage::World => "loading.world",
            Stage::Surroundings => "loading.surroundings",
        }
    }
}

/// How far it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// What is done now.
    pub stage: Stage,
    /// Of the whole, 0 to 1. It never goes back.
    pub share: f32,
    /// What it is at: a file, a number.
    pub item: String,
}

#[derive(Debug, Default)]
struct Shared {
    stopped: AtomicBool,
    /// The share as the bits of an `f32`, which grow with it.
    share: AtomicU32,
    stage: Mutex<(Stage, String)>,
}

/// One end of it for whoever works, others for whoever looks on. Cheap to clone.
#[derive(Clone, Debug, Default)]
pub struct Watch(Arc<Shared>);

impl Watch {
    /// Stops the work as soon as it looks.
    pub fn stop(&self) {
        self.0.stopped.store(true, Relaxed);
    }

    /// Whether the work is to stop.
    pub fn is_stopped(&self) -> bool {
        self.0.stopped.load(Relaxed)
    }

    /// The same for whoever uses `?`.
    pub fn check(&self) -> ControlFlow<()> {
        if self.is_stopped() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }

    /// Tells how much of a part is done, 0 to 1.
    pub fn at(&self, stage: Stage, done: f64) {
        let before: f32 = Stage::ALL
            .iter()
            .take_while(|(other, _)| *other < stage)
            .map(|(_, share)| share)
            .sum();
        let own = Stage::ALL.iter().find(|(other, _)| *other == stage);
        let done = if done.is_finite() {
            done.clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let share = before + own.map_or(0.0, |(_, share)| share * done);
        self.0.share.fetch_max(share.to_bits(), Relaxed);
        let mut now = self.0.stage.lock().unwrap_or_else(PoisonError::into_inner);
        if now.0 != stage {
            *now = (stage, String::new());
        }
    }

    /// Tells what it is at.
    pub fn item(&self, item: impl Into<String>) {
        self.0.stage.lock().unwrap_or_else(PoisonError::into_inner).1 = item.into();
    }

    /// How far it is.
    pub fn progress(&self) -> Progress {
        let (stage, item) = self
            .0
            .stage
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Progress {
            stage,
            share: f32::from_bits(self.0.share.load(Relaxed)).clamp(0.0, 1.0),
            item,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shares_make_a_whole() {
        let sum: f32 = Stage::ALL.iter().map(|(_, share)| share).sum();
        assert!((sum - 1.0).abs() < 1e-5);
        assert!(Stage::ALL.windows(2).all(|two| two[0].0 < two[1].0));
    }

    #[test]
    fn progress_never_goes_back() {
        let watch = Watch::default();
        watch.at(Stage::Scenery, 0.5);
        let half = watch.progress().share;
        assert!((half - 0.275).abs() < 1e-5, "{half}");
        watch.at(Stage::Scenery, 0.2);
        assert_eq!(watch.progress().share, half);
        watch.at(Stage::Surroundings, 1.0);
        assert!((watch.progress().share - 1.0).abs() < 1e-5);
        watch.at(Stage::Surroundings, f64::NAN);
        assert!(watch.progress().share <= 1.0);
    }

    #[test]
    fn it_is_stopped_from_anywhere() {
        let watch = Watch::default();
        assert!(watch.check().is_continue());
        watch.clone().stop();
        assert!(watch.check().is_break());
    }
}
