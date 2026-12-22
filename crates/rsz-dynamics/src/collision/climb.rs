// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/collision.cpp
//! One vehicle climbing onto the other one.
//!
//! An end climbs onto the other one only once something lifts it over the headstock of the other one: the two
//! underframes crushing in line keep each other level as long as the structure of both ends holds. Past the crush of the
//! contact of both ends that takes the buffer beams away:
//!
//! * the lighter vehicle climbs, its end lifted more by the pitch of the hit;
//! * or the higher one, the ends of the pair off each other in height by the vertical offset of the design collision of
//!   EN 15227, a vehicle off the rails sitting lower on the sleepers than one on them;
//! * and without either, once the end of one of them is crushed past its densify, the structure there packed down: the
//!   ends no longer held in line, both leave the rails.
//!
//! Interlocked anticlimbers keep the ends level until the crush zone of one of them is used up, the anticlimber of one
//! end alone until its own crush zone is.

use serde::{Deserialize, Serialize};

/// The crush of the contact of both ends that takes the buffer beams away, m.
pub const OVERRIDE_CRUSH: f64 = 0.35;
/// The masses differ enough for the lighter one to climb.
pub const OVERRIDE_MASS_RATIO: f64 = 1.3;
/// The buffers differ in height enough for the higher one to climb: the vertical offset of the design collision of
/// EN 15227, m.
pub const OVERRIDE_HEIGHT: f64 = 0.04;
/// How much lower the buffers of a vehicle off the rails are than on them: its wheels on the sleepers, the height of the
/// rail over them less the flange, m.
pub const DERAILED_DROP: f64 = 0.15;

/// The two ends pressed onto each other.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverrideInput {
    /// Of the end of the first vehicle, m.
    pub crush1: f64,
    /// Of the end of the second one, m.
    pub crush2: f64,
    /// kg.
    pub mass1: f64,
    /// kg.
    pub mass2: f64,
    /// Of the buffers of the first vehicle, m.
    pub height1: f64,
    /// Of those of the second one, m.
    pub height2: f64,
    /// Off the rails already, its buffers lower (not one that got off them climbing).
    pub derailed1: bool,
    /// The same of the second one.
    pub derailed2: bool,
    /// The end has anticlimbers: two of them interlock; one alone, of a front built to EN 15227, holds the buffer beam of
    /// the other end down, as its design collision with the buffered wagon of 80 t has it.
    pub anticlimber1: bool,
    /// The same of the second end.
    pub anticlimber2: bool,
    /// The structure of the first end, its densify, m.
    pub zone1: f64,
    /// Of the second one, m.
    pub zone2: f64,
}

impl Default for OverrideInput {
    fn default() -> Self {
        Self {
            crush1: 0.0,
            crush2: 0.0,
            mass1: 0.0,
            mass2: 0.0,
            height1: 1.0,
            height2: 1.0,
            derailed1: false,
            derailed2: false,
            anticlimber1: false,
            anticlimber2: false,
            zone1: 0.0,
            zone2: 0.0,
        }
    }
}

/// Which of the vehicles left the rails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OverrideResult {
    pub first: bool,
    pub second: bool,
}

/// Which of the vehicles climbs off the rails at the crush of their ends.
pub fn override_of(input: &OverrideInput) -> OverrideResult {
    let mut result = OverrideResult::default();
    // the structure of an end used up: packed down past its densify
    let spent1 = input.zone1 <= 0.0 || input.crush1 >= input.zone1;
    let spent2 = input.zone2 <= 0.0 || input.crush2 >= input.zone2;
    let anticlimbers = input.anticlimber1 || input.anticlimber2;
    if input.anticlimber1 && input.anticlimber2 && !spent1 && !spent2 {
        // interlocked, they keep the ends level until the crush zone of one of them is used up
        return result;
    }
    if input.anticlimber1 != input.anticlimber2 && !(if input.anticlimber1 { spent1 } else { spent2 }) {
        // one alone holds the buffer beam of the other end down until its own crush zone is used up
        return result;
    }
    if input.crush1 + input.crush2 <= OVERRIDE_CRUSH {
        // the buffer beams hold the ends level
        return result;
    }
    let height1 = input.height1 - if input.derailed1 { DERAILED_DROP } else { 0.0 };
    let height2 = input.height2 - if input.derailed2 { DERAILED_DROP } else { 0.0 };
    if input.mass1 * OVERRIDE_MASS_RATIO < input.mass2 {
        result.first = true;
    } else if input.mass2 * OVERRIDE_MASS_RATIO < input.mass1 {
        result.second = true;
    } else if !anticlimbers && (height1 - height2).abs() >= OVERRIDE_HEIGHT - 1e-9 {
        // the higher one rides up
        result.first = height1 > height2;
        result.second = !result.first;
    } else if spent1 || spent2 {
        // alike and level, past the structure of an end nothing holds them in line any more
        result.first = true;
        result.second = true;
    }
    result
}
