// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp, simulation/simulationstateserializer.cpp
//! What the weather of a simulation starts with.

use rsz_core::Rng;
use rsz_dynamics::weather::Settings;
use rsz_scenery::{Atmosphere, Item};
use serde::{Deserialize, Serialize};

use super::World;
use crate::climate::Kind;
use crate::clock::Date;
use crate::conditions::{Conditions, Place};
use crate::num::clamp;
use crate::section::{self, Fault};
use crate::sky::Observer;

/// Who says what the weather is like at the start.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Choice {
    /// The scenery, as it always was.
    #[default]
    Scenery,
    /// The scenery, and over it the player: the words of a weather section, which win where both say something.
    Manual(Vec<String>),
    /// The climate of the place and the month, where the place is known; elsewhere the scenery.
    Climate,
    /// A kind of weather of the climate, of the middle of Poland where the place isn't known. `None`: one drawn as often as
    /// each comes in the month.
    Preset(Option<Kind>),
    /// The weather of now at the place ([`crate::live`]); until the first report comes, the scenery.
    Live,
}

/// Everything the weather is made of at the start. Machines with the same one have the same weather.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    /// The seed of the session.
    pub seed: u64,
    /// The date the simulation starts at.
    pub date: Date,
    /// The local time it starts at \[s since midnight\].
    pub seconds: f64,
    /// Who describes the weather.
    pub choice: Choice,
    /// The words of the weather sections of the scenery, one after the other (without `weather` and `endweather`).
    pub section: Vec<String>,
    /// The fog and the clouds of its old `atmo` section.
    pub atmosphere: Option<Atmosphere>,
    /// The temperature of the air where the weather tells none \[degrees C\].
    pub temperature: f32,
    /// Whether the reports of a scenery are taken with their wind at the ground and their dew point, and the light goes by
    /// the described weather. Always so when the player chose the weather.
    pub full: bool,
    /// Where the scenery lies, for its climate; its own `location` entry wins.
    pub place: Option<Place>,
    /// Where the sky is looked at from. The original puts every scenery at 52 N 19 E.
    pub observer: Observer,
    /// The height of the ground the heights of the weather are counted from \[m\], where no `elevation` entry says it. The
    /// original takes the first place of the camera less 3 m.
    pub ground: f32,
    /// What the weather does in the physics: how many leaves fall and which kinds of ice the wires get.
    pub physics: Settings,
}

impl Default for Setup {
    /// 21 June 2023 at 10.30 with a clear sky.
    fn default() -> Self {
        Self {
            seed: 0,
            date: Date {
                year: 2023,
                month: 6,
                day: 21,
            },
            seconds: 10.5 * 3600.0,
            choice: Choice::Scenery,
            section: Vec::new(),
            atmosphere: None,
            temperature: 15.0,
            full: false,
            place: None,
            observer: Observer::default(),
            ground: 0.0,
            physics: Settings::default(),
        }
    }
}

impl Setup {
    /// Takes what a scenery says: its weather sections, its `atmo` and its time. The last `atmo` and the last time count, as
    /// they did.
    pub fn take_scenery<'a>(&mut self, items: impl IntoIterator<Item = &'a Item>) {
        for item in items {
            match item {
                Item::Weather(words) => self.section.extend(words.iter().cloned()),
                Item::Atmosphere(atmosphere) => self.atmosphere = Some(atmosphere.clone()),
                Item::Time(time) => {
                    self.seconds = f64::from(time.hour) * 3600.0 + f64::from(time.minute) * 60.0;
                }
                _ => {}
            }
        }
    }

    pub(super) fn leaves(&self) -> f32 {
        let leaves = self.physics.leaves;
        if leaves.is_finite() {
            clamp(leaves, 0.0, 2.0)
        } else {
            1.0
        }
    }

    pub(super) fn wire_ice_kinds(&self) -> [bool; 4] {
        [
            self.physics.glaze,
            self.physics.rime_hard,
            self.physics.rime_soft,
            self.physics.wet_snow,
        ]
    }

    /// The words the weather is described by at the start.
    fn words(&self) -> Vec<String> {
        let mut words = self.section.clone();
        let mut add = |more: &[&str]| words.extend(more.iter().map(|&word| word.to_owned()));
        match &self.choice {
            Choice::Scenery | Choice::Live => {}
            Choice::Manual(manual) => words.extend(manual.iter().cloned()),
            // rather the weather of the starter than the climate of a stand-in station
            Choice::Climate => {
                let located = self
                    .section
                    .iter()
                    .any(|word| word.eq_ignore_ascii_case("location"));
                if located || self.place.is_some() {
                    add(&["climate", "random"]);
                }
            }
            Choice::Preset(kind) => add(&["climate", kind.map_or("random", Kind::name)]),
        }
        words
    }
}

impl World {
    /// The old fog and clouds of a scenery.
    pub(super) fn start_atmosphere(&mut self, atmosphere: Option<&Atmosphere>, draws: &mut Rng) {
        let Some(atmosphere) = atmosphere else { return };
        let [from, to] = atmosphere.fog;
        let fog = draws.range(from.min(to), from.max(to));
        if fog.is_finite() {
            self.state.fog_range = fog.clamp(10.0, 25000.0) as f32;
        }
        if let Some(overcast) = atmosphere.overcast.filter(|overcast| overcast.is_finite()) {
            self.state.overcast = if overcast < 0.0 {
                draws.range(0.0, f64::from(overcast.abs().min(2.0))) as f32
            } else {
                overcast.min(2.0)
            };
        }
    }

    /// The weather described, or the one made of the old overcast and range of the fog.
    pub(super) fn start_weather(&mut self, setup: &Setup) -> Vec<Fault> {
        let words = setup.words();
        let mut faults = Vec::new();
        if words.is_empty() {
            self.follow_overcast();
            self.follow_fog_range();
        } else {
            let mut weather = Conditions::default();
            let extras = section::read(&words, &mut self.surroundings(), &mut weather);
            faults = extras.faults;
            self.state.ground = extras.elevation.unwrap_or(self.state.ground);
            self.state.temperature = weather.temperature.unwrap_or(self.state.temperature);
            self.state.target = weather;
            (self.state.described_clouds, self.state.described_fog) = (true, true);
        }
        self.state.current.clone_from(&self.state.target);
        self.write_back();
        self.lay_snow();
        faults
    }
}
