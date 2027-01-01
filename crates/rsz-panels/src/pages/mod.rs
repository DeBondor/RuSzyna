// SPDX-License-Identifier: MPL-2.0
//! Page builders for each [`crate::PageKind`].

pub mod brakes;
pub mod cells;
pub mod couplers;
pub mod driver;
pub mod engine;
pub mod events;
pub mod power;
pub mod scenario;
pub mod seen;
pub mod vehicle;
pub mod vehicles;
pub mod weather;

use rsz_brakes::BrakeDelays;
use rsz_core::VehicleId;
use rsz_dynamics::coupler::CouplerType;
use rsz_physics::types::Damage;
use rsz_physics::{VehicleDefinition, VehicleState};
use rsz_sim::Simulation;

use crate::model::{Context, State};
use crate::text::translate;

/// Maximum string length accepted for search filters (matches C++ `m_eventsearch` 128 bytes).
pub const MAX_SEARCH_LEN: usize = 128;

/// Truncates a string safely on a UTF-8 char boundary.
pub fn clamp_search(raw: &str) -> String {
    let mut end = raw.len().min(MAX_SEARCH_LEN);
    while !raw.is_char_boundary(end) {
        end -= 1;
    }
    raw[..end].to_owned()
}

/// Resolves which vehicle a vehicle-scoped page targets: explicit context, selected vehicle, or none.
pub fn resolve_vehicle(
    sim: &Simulation,
    context: &Context,
    selected: Option<VehicleId>,
) -> Option<VehicleId> {
    let candidate = context.vehicle.or(selected)?;
    sim.vehicles().vehicle(candidate).map(|_| candidate)
}

/// Port of `physics::Vehicle::EngineDescription(0)` (`physics/components/body.cpp:1352`).
/// Returns `(translation_key, state)` keeping exact C++ precedence (last matching flag wins).
pub fn engine_description(definition: &VehicleDefinition, state: &VehicleState) -> (&'static str, State) {
    describe(definition.power(), state.body.damage, state.body.wheels.flat)
}

/// The same by what it goes by: the power of the vehicle \[kW\], what is damaged, and how flat its wheels are \[mm\].
pub fn describe(power: f64, damage: Damage, flat: f64) -> (&'static str, State) {
    if (damage.0 & 0xff) == 0xff {
        return ("panels.status.wrecked", State::Fault);
    }
    let mut key = "panels.status.ok";
    let mut severity = State::Fine;
    if damage.has(Damage::THIN_WHEEL) {
        key = if power > 0.1 {
            "panels.status.thin_wheel"
        } else {
            "panels.status.load_shifted"
        };
        severity = State::Warning;
    }
    if flat > 5.0 || damage.has(Damage::WHEEL_WEAR) {
        key = "panels.status.wheel_wear";
        severity = State::Warning;
    }
    if damage.has(Damage::BEARING) {
        key = "panels.status.bearing";
        severity = State::Fault;
    }
    if damage.has(Damage::COUPLING) {
        key = "panels.status.coupler";
        severity = State::Fault;
    }
    if damage.has(Damage::FANS) {
        key = if power > 0.1 {
            "panels.status.ventilator"
        } else {
            "panels.status.load_damaged"
        };
        severity = State::Fault;
    }
    if damage.has(Damage::ENGINE) {
        key = if power > 0.1 {
            "panels.status.engine_damaged"
        } else {
            "panels.status.load_destroyed"
        };
        severity = State::Fault;
    }
    if damage.has(Damage::AXLE) {
        key = "panels.status.axle";
        severity = State::Fault;
    }
    if damage.has(Damage::DERAILED) {
        key = "panels.status.derailed";
        severity = State::Fault;
    }
    (key, severity)
}

/// Formats brake delay bits (`G`, `P`, `R`, `+Mg`) as in `driveruipanels.cpp::update_vehicle_brake`.
pub fn brake_delay_text(delay: BrakeDelays) -> String {
    let mut out = String::new();
    for (flag, name) in [
        (BrakeDelays::G, "G"),
        (BrakeDelays::P, "P"),
        (BrakeDelays::R, "R"),
        (BrakeDelays::M, "+Mg"),
    ] {
        if delay.contains(flag) {
            out.push_str(name);
        }
    }
    if out.is_empty() { "-".to_owned() } else { out }
}

/// Translation key for a physical coupler type (`coupler_type_name` in `driveruipanels.cpp`).
pub fn coupler_type_key(kind: CouplerType) -> &'static str {
    match kind {
        CouplerType::Articulated => "panels.coupler.type_articulated",
        CouplerType::Bare => "panels.coupler.type_bare",
        CouplerType::Chain => "panels.coupler.type_chain",
        CouplerType::Screw => "panels.coupler.type_screw",
        CouplerType::Automatic => "panels.coupler.type_automatic",
        CouplerType::None => "panels.common.none",
    }
}

/// 8-point compass direction for an azimuth in degrees (0 = N, 90 = E, 180 = S, 270 = W).
pub fn compass_8(azimuth_deg: f64) -> &'static str {
    const DIRS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    if !azimuth_deg.is_finite() {
        return "N";
    }
    let idx = (((azimuth_deg.rem_euclid(360.0) + 22.5) / 45.0).floor() as usize) % 8;
    DIRS[idx]
}

/// A word of the table of texts in the language of whoever looks.
pub(crate) fn word(context: &Context, key: &'static str) -> &'static str {
    translate(key, context.language).unwrap_or(key)
}
