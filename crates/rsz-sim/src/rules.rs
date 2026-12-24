// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp in the settings of the difficulty
//! What a simulation goes by: how hard it is, and how much of it is reckoned.

use rsz_physics::settings::{BufferStops, CollisionModel, CouplerModel, DerailmentModel};

/// How real a drive is to be, by one word. In a session the host chooses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Difficulty {
    /// Engines need no wire, nothing breaks, nothing derails, and rails are always dry.
    Easy,
    /// As the original is set by default.
    #[default]
    Usual,
    /// The couplers, collisions and derailments by their forces, icy wires, slippery rails, and switches which stay damaged.
    Real,
}

impl Difficulty {
    /// All of them.
    pub const ALL: [Self; 3] = [Self::Easy, Self::Usual, Self::Real];

    /// The key of its name.
    pub fn key(self) -> &'static str {
        match self {
            Self::Easy => "sim.difficulty.easy",
            Self::Usual => "sim.difficulty.usual",
            Self::Real => "sim.difficulty.real",
        }
    }

    /// Its name in English and in Polish.
    pub fn text(self) -> [&'static str; 2] {
        match self {
            Self::Easy => ["Easy", "Łatwy"],
            Self::Usual => ["Usual", "Zwykły"],
            Self::Real => ["Realistic", "Realistyczny"],
        }
    }
}

/// What a simulation goes by.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rules {
    /// The physics of the vehicles.
    pub physics: rsz_physics::Settings,
    /// The vehicles in the world.
    pub vehicles: rsz_vehicle::world::Settings,
    /// The drivers.
    pub drivers: rsz_ai::Settings,
    /// On how many threads the vehicles are stepped; none: those of the whole program. The result is the same on any number.
    #[serde(skip)]
    pub threads: Option<usize>,
    /// Deer and wild boars come onto the line.
    pub animals: bool,
}

/// The fastest number of threads found for some hundreds of vehicles.
const USUAL_THREADS: usize = 4;

/// Trains driven by the computer farther than this from every player go without their forces \[m\]: nobody sees them there, and a
/// scenery with hundreds of vehicles is twice as fast.
const FAR: f64 = 5000.0;

impl Default for Rules {
    fn default() -> Self {
        Self::of(Difficulty::default())
    }
}

impl Rules {
    /// Those of a difficulty.
    pub fn of(difficulty: Difficulty) -> Self {
        let mut rules = Self {
            physics: rsz_physics::Settings {
                // no scenery marks its buffer stops, but their models stand there
                buffer_stops: BufferStops::Automatic,
                ..Default::default()
            },
            vehicles: rsz_vehicle::world::Settings {
                kinematic_radius: FAR,
                ..Default::default()
            },
            drivers: Default::default(),
            threads: Some(USUAL_THREADS),
            animals: true,
        };
        match difficulty {
            Difficulty::Easy => {
                rules.physics.crash_damage = false;
                rules.physics.derailment = DerailmentModel::Off;
                rules.vehicles.live_wires = false;
                rules.vehicles.wires_break = false;
                rules.animals = false;
            }
            Difficulty::Usual => {}
            Difficulty::Real => {
                rules.physics.collisions = CollisionModel::Physical;
                rules.physics.derailment = DerailmentModel::Physical;
                rules.physics.run_through_damage = true;
                rules.physics.couplers = CouplerModel::Marked;
                rules.physics.weather.enabled = true;
                rules.vehicles.live_wires = true;
                rules.vehicles.snow = true;
            }
        }
        rules
    }

    /// The same for a session of several players: nothing each machine reckons for itself goes by who is near, for that differs between
    /// them.
    pub fn for_session(mut self) -> Self {
        self.vehicles.networked = true;
        self.vehicles.coarse_roads = false;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_difficulty_is_another() {
        let [easy, usual, real] = Difficulty::ALL.map(Rules::of);
        assert!(easy != usual && usual != real);
        assert!(!easy.physics.crash_damage && !easy.vehicles.live_wires);
        assert!(real.physics.weather.enabled && real.vehicles.live_wires);
        assert!(real.for_session().vehicles.networked);
        for difficulty in Difficulty::ALL {
            let [english, polish] = difficulty.text();
            assert!(english != polish && !difficulty.key().is_empty());
        }
    }
}
