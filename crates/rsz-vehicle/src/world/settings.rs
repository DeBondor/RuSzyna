// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.h
//! The settings of the vehicles in the world which the physics itself doesn't ask for.

use serde::{Deserialize, Serialize};

/// The settings of the world of vehicles. Those of the physics are in [`rsz_physics::Settings`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Electric vehicles take their power from the wires over them; else from anywhere, with a pantograph up (`livetraction`).
    pub live_wires: bool,
    /// A wire which comes in under the strip of a pantograph breaks it (`enabletraction`). Off for sceneries with crooked wires.
    pub wires_break: bool,
    /// The multiplier of the friction of all tracks (`friction`).
    pub friction: f32,
    /// Snow lies on the tracks, and the vehicles clear it (`physics.snow`).
    pub snow: bool,
    /// Road vehicles hit each other at junctions, not only trains (`physics.collisions.road.junctions`).
    pub road_junctions: bool,
    /// Road vehicles stop for the trains at level crossings (`physics.collisions.road.yield`).
    pub road_yield: bool,
    /// Road vehicles far from everybody go by one step a frame (`physics.roadlod`). Not in a session of several players: who is
    /// near differs between their machines.
    pub coarse_roads: bool,
    /// Trains driven by the computer farther than this from everybody go without their forces, 0: none (`physics.lod`) \[m\]. In a
    /// session the machine which moves a train decides by where all players are, and the others are shown it as ever.
    pub kinematic_radius: f64,
    /// Several players share the simulation.
    pub networked: bool,
    /// Trains of two machines run into each other; else they pass through each other.
    pub replicas_collide: bool,
    /// Pantographs strike arcs as the wire has it, not only on ice (`catenary.arcing`): the breaks on ice give none then.
    pub wire_arcs: bool,
    /// With one desk for both ways the figure of a player turns with the reverser (`driverfigure.followsdirection`); else it
    /// looks the way of the cab it sits in.
    pub figure_follows: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            live_wires: true,
            wires_break: true,
            friction: 1.0,
            snow: false,
            road_junctions: false,
            road_yield: true,
            coarse_roads: true,
            kinematic_radius: 5000.0,
            networked: false,
            replicas_collide: true,
            wire_arcs: false,
            figure_follows: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_far_from_everybody_goes_by_the_cheaper_physics() {
        let settings = Settings::default();
        assert!(settings.coarse_roads);
        assert_eq!(settings.kinematic_radius, 5000.0);
    }
}
