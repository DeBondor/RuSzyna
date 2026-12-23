// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp (next_uc_step, stepped_uc_value)
//! The demand of the universal controller in whole steps, as with `CtrlValStep` of `UCList:`.

use rsz_vehicle_def::fiz::UniversalPosition;

use crate::traction::num::{clamp, max, min};

/// How near two demands are the same.
const SAME: f64 = 1e-9;

/// The next whole step from a demand towards a limit, never past it (`next_uc_step`).
fn next_step(value: f64, limit: f64, step: f64) -> f64 {
    const EPSILON: f64 = 1e-6;
    if limit > value {
        min(((value / step + EPSILON).floor() + 1.0) * step, limit)
    } else {
        max(((value / step - EPSILON).ceil() - 1.0) * step, limit)
    }
}

/// The demand which the smooth ramp brought to `ramped`, in whole steps (`stepped_uc_value`).
///
/// A move of the controller onto a position which changes the demand makes one step at once. After that the ramp makes a step
/// each time it covered the length of one, which `progress` counts. The steps end at the demand of the position, or at its
/// bound, past which the ramp doesn't go.
pub fn stepped(
    current: f64,
    ramped: f64,
    position: &UniversalPosition,
    step: f64,
    moved: bool,
    progress: &mut f64,
) -> f64 {
    if moved {
        *progress = 0.0;
    }
    let change = ramped - current;
    if change.abs() < SAME {
        *progress = 0.0;
        return ramped;
    }
    let limit = if change > 0.0 {
        if position.target > current {
            position.target
        } else {
            position.max
        }
    } else if position.target < current {
        position.target
    } else {
        position.min
    };
    *progress = if moved { step } else { *progress + change.abs() };
    let mut value = current;
    let mut reached = (value - limit).abs() < SAME;
    while !reached && *progress >= step - SAME {
        let next = next_step(value, limit, step);
        *progress -= step;
        // a step too short to change the demand would never end
        reached = (next - limit).abs() < SAME || next == value;
        value = next;
    }
    if reached {
        *progress = 0.0;
    }
    // the bounds of a definition may be the wrong way round
    let (lowest, highest) = if position.max < position.min {
        (position.max, position.min)
    } else {
        (position.min, position.max)
    };
    clamp(value, lowest, highest)
}
