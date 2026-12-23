// SPDX-License-Identifier: MPL-2.0
//! Showing how far the check is, and stopping it.

use std::sync::atomic::{AtomicUsize, Ordering};

use rsz_addon::Cancel;

/// The stages of a check, in the order they are done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Stage {
    /// The definitions of the vehicles and all they name.
    Vehicles,
    /// The models.
    Models,
    /// The sceneries and all they name.
    Sceneries,
    /// The shape of the tracks of the sceneries. Done together with them, and counted in tracks.
    Tracks,
    /// The materials.
    Materials,
    /// The textures.
    Textures,
}

impl Stage {
    /// All of them, in order.
    pub const ALL: [Self; 6] = [
        Self::Vehicles,
        Self::Models,
        Self::Sceneries,
        Self::Tracks,
        Self::Materials,
        Self::Textures,
    ];

    /// Its name in JSON and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            Self::Vehicles => "vehicles",
            Self::Models => "models",
            Self::Materials => "materials",
            Self::Textures => "textures",
            Self::Sceneries => "sceneries",
            Self::Tracks => "tracks",
        }
    }
}

/// How far the check is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress<'a> {
    /// What is being checked.
    pub stage: Stage,
    /// How many files of the stage are done.
    pub done: usize,
    /// Of how many.
    pub total: usize,
    /// The file which was just done.
    pub item: &'a str,
}

/// Who watches a check. The callback is called from many threads at every file, so it should return at once.
#[derive(Clone, Default)]
pub struct Watch<'a> {
    /// Stops the check; what was found by then is still reported.
    pub cancel: Cancel,
    /// Told of every file which is done.
    pub progress: Option<&'a (dyn Fn(&Progress<'_>) + Sync)>,
}

/// Counts the files of a stage.
pub(crate) struct Counter<'w> {
    watch: &'w Watch<'w>,
    stage: Stage,
    done: AtomicUsize,
    total: usize,
}

impl<'w> Counter<'w> {
    pub fn new(watch: &'w Watch<'w>, stage: Stage, total: usize) -> Self {
        Self {
            watch,
            stage,
            done: AtomicUsize::new(0),
            total,
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.watch.cancel.is_cancelled()
    }

    pub fn finished(&self, item: &str) {
        let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(progress) = self.watch.progress {
            progress(&Progress {
                stage: self.stage,
                done,
                total: self.total,
                item,
            });
        }
    }
}
