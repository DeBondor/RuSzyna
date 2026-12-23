// SPDX-License-Identifier: MPL-2.0
//! All that is only a picture, together: birds and insects near the observer, within a budget.

use rsz_core::Rng;
use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::flock::{Air, RavenSettings, Ravens, SparrowSettings, Sparrows};
use crate::input::{Sky, Train, Wire};
use crate::insects::{Lamp, Meadow, MeadowSettings, MothSettings, Moths, Soil, Tuft};
use crate::stance::Instance;

/// A level of quality.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Level {
    Low,
    Medium,
    /// As the original.
    #[default]
    High,
    Ultra,
}

/// How much of everything there may be at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Budget {
    pub sparrows: SparrowSettings,
    pub ravens: RavenSettings,
    pub meadow: MeadowSettings,
    pub moths: MothSettings,
}

impl Budget {
    /// That of a level of quality. The number of animals at the line isn't one of them: they are the same for everybody.
    pub fn of(level: Level) -> Self {
        let mut budget = Self::default();
        let Self {
            sparrows,
            ravens,
            meadow,
            moths,
        } = &mut budget;
        match level {
            Level::Low => {
                sparrows.birds = 16;
                (ravens.flocks, ravens.birds) = (1, 8);
                (meadow.range, meadow.places, meadow.insects, meadow.questions) = (30.0, 16, 64, 16);
                (moths.range, moths.swarms) = (30.0, 4);
            }
            Level::Medium => {
                sparrows.birds = 32;
                (ravens.flocks, ravens.birds) = (2, 24);
                (meadow.range, meadow.places, meadow.insects, meadow.questions) = (60.0, 48, 200, 32);
                (moths.range, moths.swarms) = (50.0, 10);
            }
            Level::High => {}
            Level::Ultra => {
                sparrows.birds = 100;
                (ravens.flocks, ravens.birds) = (6, 72);
                (meadow.density, meadow.places, meadow.insects) = (2.0, 384, 1500);
                (moths.share, moths.range, moths.swarms) = (0.6, 120.0, 60);
            }
        }
        budget
    }

    /// The most instances there are at a time: the room a buffer needs.
    pub fn instances(&self) -> usize {
        self.sparrows.birds + self.ravens.birds + self.meadow.insects + self.moths.swarms * 10
    }
}

/// The world around the observer in a frame.
#[derive(Clone, Copy)]
pub struct Nearby<'a> {
    pub camera: DVec3,
    pub sky: &'a Sky,
    /// The train of the player.
    pub train: Option<&'a Train<'a>>,
    /// The contact wires near the line ahead of it, up to some 250 m.
    pub wires: &'a [Wire],
    /// The lamps which shine near the camera, but the signals.
    pub lamps: &'a [Lamp],
    /// The models of grass and reeds near the camera.
    pub tufts: &'a [Tuft],
    /// The ground at `x` and `z`; `None` where it isn't known yet.
    pub soil: &'a dyn Fn(f64, f64) -> Option<Soil>,
}

impl std::fmt::Debug for Nearby<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Nearby")
            .field("camera", &self.camera)
            .field("sky", &self.sky)
            .field("train", &self.train)
            .finish_non_exhaustive()
    }
}

/// The birds and the insects near the observer. Every computer has its own.
#[derive(Clone, Debug)]
pub struct Ambient {
    pub sparrows: Sparrows,
    pub ravens: Ravens,
    pub meadow: Meadow,
    pub moths: Moths,
    time: f64,
}

impl Ambient {
    pub fn new(seed: u64, budget: &Budget) -> Self {
        Self {
            sparrows: Sparrows::new(seed, budget.sparrows),
            ravens: Ravens::new(seed, budget.ravens),
            meadow: Meadow::new(budget.meadow),
            moths: Moths::new(budget.moths),
            // not the same moment of every flight in every session
            time: Rng::named(seed, "insects").range(0.0, 3600.0),
        }
    }

    /// Forgets everything: another scenery.
    pub fn clear(&mut self) {
        self.sparrows.clear();
        self.ravens.clear();
        self.meadow.forget();
        self.moths.clear();
    }

    /// A frame of `dt` seconds of the simulation, 0 while it is paused.
    pub fn update(&mut self, dt: f64, nearby: &Nearby<'_>) {
        let Nearby {
            camera,
            sky,
            train,
            wires,
            ..
        } = *nearby;
        if dt.is_finite() {
            self.time = (self.time + dt).rem_euclid(3600.0);
        }
        let air = Air {
            train,
            wires,
            camera,
            sky,
        };
        self.sparrows.update(dt, &air);
        self.ravens.update(dt, &air);
        self.meadow.update(camera, sky, nearby.soil, nearby.tufts);
        self.moths.update(camera, sky, nearby.lamps);
    }

    /// Adds all of them as they are now.
    pub fn show(&self, out: &mut Vec<Instance>) {
        self.sparrows.show(out);
        self.ravens.show(out);
        self.meadow.show(self.time, out);
        self.moths.show(self.time, out);
    }
}
