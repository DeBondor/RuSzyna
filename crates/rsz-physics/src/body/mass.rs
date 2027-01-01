// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (ComputeConstans, ComputeMass)
//! The masses and the coefficients of the resistance.

use crate::definition::VehicleDefinition;
use crate::diesel::steam::mass_without_load;
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::types::{Damage, GRAVITY};

/// What a piece of a load weighs when nobody says \[kg\].
const DEFAULT_UNIT_WEIGHT: f32 = 1000.0;
/// The part of its cross-section a vehicle ahead shields.
const SHIELDED: f64 = 0.85;

/// The mass of the vehicle with its load \[kg\] (`ComputeMass`). To be called after every change of the load.
pub fn compute_mass(definition: &VehicleDefinition, state: &mut VehicleState, settings: &Settings) {
    let body = &definition.fiz.body;
    // the rotating masses are counted in here, though the original doubts whether they should be everywhere
    let mut total = body.empty_mass + body.rotating_mass;
    if let Some(changing) = mass_without_load(definition, state) {
        total = changing + body.rotating_mass;
    }
    if state.load.amount != 0.0 {
        let unit = if definition.fiz.load.quantity.eq_ignore_ascii_case("tonns") {
            1000.0
        } else {
            let name = state.load.kind.as_ref().map_or("", |kind| kind.name.as_str());
            settings
                .load_weights
                .get(name)
                .copied()
                .unwrap_or(DEFAULT_UNIT_WEIGHT)
        };
        total += f64::from(state.load.amount * unit);
    }
    state.body.mass.total = total;
}

/// The weight and the coefficients of the resistance, worked out once a frame (`ComputeConstans`).
///
/// `ahead` is the cross-section of the vehicle joined with the end it runs with ahead \[m2\]: it shields this one from the
/// air.
pub fn compute_constants(definition: &VehicleDefinition, state: &mut VehicleState, ahead: Option<f64>) {
    let fiz = &definition.fiz;
    let body = &mut state.body;
    // the rotating masses count in the weight, as they always did, or in the inertia alone (`MredWeight=No`, in the newer
    // original only, feat/br189-physics)
    let weighed = if fiz.body.rotating_mass_weighs {
        body.mass.total
    } else {
        body.mass.total - fiz.body.rotating_mass
    };
    let weight = weighed * GRAVITY;
    let bearing = if body.damage.has(Damage::BEARING) {
        2.0
    } else {
        0.0
    };
    let mut rolling = if fiz.wheels.roller_bearings { 0.015 } else { 0.05 };
    rolling += bearing / 200.0;
    if fiz.wheels.powered_axles > 0 {
        rolling += 0.025;
    }
    let mass = &mut body.mass;
    mass.weight = weight;
    mass.rolling = weight * (bearing + rolling * body.velocity * body.velocity / 10.0) / 1000.0;
    mass.friction_square = weight * rolling / 10000.0;
    // the draft of the vehicle ahead is simple and doesn't have much to do with reality
    let mut area = fiz.body.width * fiz.body.height;
    if let Some(ahead) = ahead {
        area = (area - ahead).max(0.0);
    }
    mass.drag = fiz.body.drag * area;
    mass.friction_square += mass.drag;
    // only the flanges of rail vehicles rub in a curve; a radius of 0 is a straight track
    let curvature = if definition.is_rail() && body.shape.radius != 0.0 {
        1.0 / body.shape.radius.abs()
    } else {
        0.0
    };
    let curve = 500.0 * definition.gauge() * curvature;
    mass.friction_standing = weight * (curve + 2.5 + 2.0 * bearing / 4.0) * 0.001;
    mass.friction_moving = weight * (curve + 2.0 + bearing / 4.0) * 0.001;
}

/// The cross-section a vehicle shields the next one with \[m2\].
pub fn cross_section(definition: &VehicleDefinition) -> f64 {
    // multiplied from the left, as the original has it
    SHIELDED * definition.fiz.body.width * definition.fiz.body.height
}
