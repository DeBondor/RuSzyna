// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h (RoadSimpleState)
//! A road vehicle going by the light model of its motion.

use rsz_dynamics::road_motion::{Demand, Limits};

use crate::types::state_macro::state;

state! {
    /// The light model of a road vehicle (`RoadSimpleState`, `physics.roadsimple`).
    pub struct RoadState {
        /// The vehicle goes by it instead of its forces (`RoadSimple`).
        pub simple: bool,
        /// What its driver asks for (`RoadDemand`).
        pub demand: Demand,
        /// The way it goes along its axis: 1 forward, -1 back, 0 none (`RoadWay`).
        pub way: i32,
        /// What it can do (`RoadLimits`).
        pub limits: Limits = Limits::new(1000.0, 0.0),
        /// The acceleration of the step under way along its axis \[m/s2\].
        pub acceleration: f64,
    }
}
