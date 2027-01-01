// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.h
//! What the physics of the original reads from its global settings (`Global`), as a value the caller hands in.

use std::collections::BTreeMap;

use rsz_dynamics::weather;
use serde::{Deserialize, Serialize};

/// How vehicles collide (`physics.collisions`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CollisionModel {
    /// The momentum passed on, and the derailments by chance.
    Old,
    /// The crush of the ends, climbing and pushing off.
    #[default]
    Physical,
    /// The old one acts, the messages tell what the physical one would do.
    Monitor,
}

/// How vehicles leave the rails (`physics.derailment`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DerailmentModel {
    /// Not in curves.
    Off,
    /// By chance, over a limit of the lateral acceleration.
    Old,
    /// By the forces between the wheels and the rails.
    #[default]
    Physical,
    /// The old one acts, the messages tell what the physical one would do.
    Monitor,
}

/// Which couplers go by the physical model (`couplerphysics`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CouplerModel {
    /// None: the linear springs of the original.
    #[default]
    Linear,
    /// Those of the vehicles marked by [`crate::Fleet::set_coupler_physics`]: of the trains of the players and the ones
    /// they close in on.
    Marked,
    /// All of them.
    All,
}

/// The buffer stops the vehicles meet (`physics.bufferstops`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BufferStops {
    /// None.
    Off,
    /// Those the scenery names.
    #[default]
    Marked,
    /// Those too, and one at every end of a track.
    Automatic,
}

/// The settings of the physics. All vehicles of a [`crate::Fleet`] go by the same ones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// How vehicles collide.
    pub collisions: CollisionModel,
    /// Whether collisions damage the vehicles and derail them (`crashdamage`).
    pub crash_damage: bool,
    /// Whether road vehicles collide with the others (`physics.collisions.road`).
    pub road_collisions: bool,
    /// Whether vehicles on tracks side by side hit each other at a switch (`physics.collisions.flank`).
    pub flank_collisions: bool,
    /// How vehicles derail.
    pub derailment: DerailmentModel,
    /// Whether the speed limit of a track is trusted to be safe for its curve (`derailment_trust_limits`).
    pub derailment_trust_limits: bool,
    /// Whether a switch run through from its frog end is damaged by it (`derailment_run_through_damage`).
    pub run_through_damage: bool,
    /// The buffer stops.
    pub buffer_stops: BufferStops,
    /// The model of the couplers.
    pub couplers: CouplerModel,
    /// Whether a control cable joins only vehicles which understand each other (`control_coupling_engine_check`).
    pub control_coupling_check: bool,
    /// Whether vehicles held by their brakes on a slope rest too (`physics.sleepheld`).
    pub rest_when_held: bool,
    /// The change of the pressure in the pipes which wakes a resting neighbour \[bar\], 0: any flow (`physics.pipewake`).
    pub pipe_wake: f64,
    /// Whether the road vehicles the caller finds fit go by the light model (`physics.roadsimple`).
    pub simple_road_vehicles: bool,
    /// The temperature of the air \[degrees C\] (`AirTemperature`).
    pub air_temperature: f32,
    /// The effects of the weather (`physics.weather`).
    pub weather: weather::Settings,
    /// Whether the scenery lies on a curved body: the vertical isn't the y of the world, and the distances between vehicles are
    /// taken in all three axes, not in the plan.
    pub curved_world: bool,
    /// Whether the player is in debug mode: no failures by chance, and no vigilance device (`DebugModeFlag`).
    pub debug: bool,
    /// The mass of a piece of each kind of load \[kg\], by its name in small letters (`simulation::Weights`).
    pub load_weights: BTreeMap<String, f32>,
}

impl Default for Settings {
    /// Those of the original when nothing is set. Its newer versions have the cheaper physics on, older ones had it off.
    fn default() -> Self {
        Self {
            collisions: CollisionModel::default(),
            crash_damage: true,
            road_collisions: true,
            flank_collisions: true,
            derailment: DerailmentModel::default(),
            derailment_trust_limits: true,
            run_through_damage: false,
            buffer_stops: BufferStops::default(),
            couplers: CouplerModel::default(),
            control_coupling_check: true,
            rest_when_held: true,
            pipe_wake: 0.0,
            simple_road_vehicles: true,
            air_temperature: 15.0,
            weather: weather::Settings::default(),
            curved_world: false,
            debug: false,
            load_weights: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cheaper_physics_is_on_unless_it_is_switched_off() {
        let settings = Settings::default();
        assert!(settings.rest_when_held && settings.simple_road_vehicles);
        assert_eq!(settings.pipe_wake, 0.0);
    }
}
