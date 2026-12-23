// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (dizel_MomentumRetarder)
//! The hydraulic retarder: a brake which fills with oil, on the shaft of the engine, behind the torque converter or behind
//! the gearbox.

use std::f64::consts::PI;

use rsz_vehicle_def::fiz::Retarder;

use super::momentum::sign;
use crate::air::levers;
use crate::definition::VehicleDefinition;
use crate::numbers::{max, min};
use crate::state::VehicleState;

/// The retarder of a definition, which only one with a torque converter has, if it stands at a place: 0 behind the gears,
/// 1 between the converter and the gears, 2 before the converter.
pub(super) fn at(definition: &VehicleDefinition, placement: i32) -> Option<&Retarder> {
    definition
        .fiz
        .diesel
        .torque_converter
        .as_ref()
        .and_then(|converter| converter.retarder.as_ref())
        .filter(|retarder| retarder.placement == placement)
}

/// The moment \[N m\] the retarder takes from a shaft at its revolutions \[1/s\], filling and emptying as the braking is
/// asked for (`dizel_MomentumRetarder`).
pub(super) fn moment(
    definition: &VehicleDefinition,
    config: &Retarder,
    state: &mut VehicleState,
    shaft: f64,
    dt: f64,
) -> f64 {
    let mut request = if state.traction.main.line_breaker.closed {
        max(0.0, -state.controllers.integrated.effective)
    } else {
        0.0
    };
    if config.with_individual {
        request = levers::local_brake_ratio(definition, state);
    }
    if state.body.speed < config.min_velocity
        || (config.placement == 2 && state.traction.revolutions < definition.fiz.diesel.min_revolutions)
    {
        request = 0.0;
    }

    let retarder = &mut state.diesel.retarder;
    retarder.clutch = !config.has_clutch || request > 0.0;
    retarder.revolutions = if !config.has_clutch || (retarder.clutch && config.clutch_speed == 0.0) {
        shaft * 60.0
    } else if retarder.clutch {
        sign(shaft)
            * min(
                (retarder.revolutions + config.clutch_speed * dt).abs(),
                (shaft * 60.0).abs(),
            )
    } else {
        0.0
    };
    let revolutions = retarder.revolutions / 60.0;

    retarder.fill = if retarder.fill < request {
        min(retarder.fill + config.fill_rate_increase * dt, request)
    } else {
        max(retarder.fill - config.fill_rate_decrease * dt, request)
    };

    let mut most = config.max_torque;
    let power = most * revolutions.abs() * PI * 2.0 * 0.001;
    if power > config.max_power {
        most = most * config.max_power / power;
    }
    let taken = revolutions * revolutions * config.torque_in_in;
    retarder.torque = min(taken, most * retarder.fill);
    retarder.torque
}
