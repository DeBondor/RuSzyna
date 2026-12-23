// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/selective.cpp (selectiveAuxiliaryPower, selectiveEngineGuard, selectiveStarterMoment, EmergencyExcitationSwitch), physics/vehicle.h (HasEmergencyExcitation)
//! The protections of the engine of a locomotive with the selective excitation, what its machinery takes from the shaft and
//! its starter: the ST44 (M62) by its book, E. Domański, Z. Ożóg, "Lokomotywy spalinowe serii ST44", WKiŁ 1984.

use rsz_core::math;
use rsz_vehicle_def::fiz::Circuit;

use super::{engine, rows};
use crate::commands::CommandResult;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::numbers::{clamp, max};
use crate::state::VehicleState;
use crate::traction::circuits::CircuitView;
use crate::types::{Scope, TWO_PI};

/// How near the current of the starter is looked for.
const STARTER_BISECTIONS: usize = 50;
/// The drop on the brushes of the starter \[V\].
const STARTER_BRUSH_DROP: f64 = 2.0;
/// The most a battery counts over what it is made for.
const MOST_CHARGE: f64 = 1.2;

/// The desk has the switch of the emergency excitation, and the engine these protections: a locomotive with the selective
/// circuit (`HasEmergencyExcitation`).
pub fn has_emergency_excitation(definition: &VehicleDefinition) -> bool {
    matches!(
        definition.fiz.diesel_electric.circuit,
        Some(Circuit::Selective(_))
    )
}

/// What the battery is made for \[V\], in the `f32` the original keeps it in.
pub(super) fn nominal_battery_voltage(definition: &VehicleDefinition) -> f64 {
    f64::from(definition.fiz.power.battery_voltage as f32)
}

/// The temperatures of the water and of the oil the protections look at \[degrees C\].
fn water_and_oil(state: &VehicleState) -> (f64, f64) {
    match &state.diesel.cooling {
        Some(cooling) => (cooling.engine_water, cooling.oil),
        None => (
            f64::from(state.diesel.heat.water_temperature),
            f64::from(state.diesel.heat.oil_temperature),
        ),
    }
}

/// What the machinery of the engine takes from its shaft at the revolutions \[1/min\]: its own needs, the compressor, the
/// exciter and the fan of the radiators \[W\] (`selectiveAuxiliaryPower`).
pub(super) fn auxiliary_power(definition: &VehicleDefinition, state: &VehicleState, rpm: f64) -> f64 {
    let guard = &definition.fiz.diesel_electric.guard;
    // the rated revolutions: those of the last position
    let rated = rows::top(definition, state).rpm;
    if rated <= 0.0 || rpm <= 0.0 {
        return 0.0;
    }
    let ratio = rpm / rated;
    let mut power = 1000.0 * (guard.auxiliary_cubic * ratio * ratio * ratio + guard.auxiliary_linear * ratio);
    // the compressor turns with the engine whenever it runs: loaded while it pumps, running light with its suction valves
    // lifted once its governor has cut it out at the top pressure
    let compressor = &state.air.supply.compressor;
    if guard.compressor_power > 0.0 && compressor.running {
        let share = if compressor.governor_locked {
            guard.compressor_light_share
        } else {
            1.0
        };
        power += 1000.0 * guard.compressor_power * ratio * share;
    }
    if let Some(circuit) = &state.traction.circuit {
        power += CircuitView::new(definition, circuit).map_or(0.0, |circuit| circuit.exciter_power());
    }
    if let (Some(config), Some(cooling)) = (&definition.cooling, &state.diesel.cooling) {
        power += cooling.fan_power(config);
    }
    power
}

/// The thermostatic relays take the load off, the safety governor stops the engine (`selectiveEngineGuard`).
pub(super) fn check_engine(turn: &mut Turn<'_, '_>) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let guard = &definition.fiz.diesel_electric.guard;
    let (water, oil) = water_and_oil(state);
    let protections = &mut state.diesel.guard;
    // picked up, the relays drop out so far under their temperatures; the engine idles until it has cooled down
    let margin = if protections.load_shed {
        guard.load_off_hysteresis
    } else {
        0.0
    };
    let over = |value: f64, limit: f64| limit > 0.0 && value >= limit - margin;
    protections.load_shed = over(water, guard.water_load_off) || over(oil, guard.oil_load_off);
    // the safety governor stops the engine over its speed, and keeps it from starting again until it has stopped
    let revolutions = state.traction.revolutions;
    if guard.overspeed_rpm > 0.0 && 60.0 * revolutions >= guard.overspeed_rpm {
        protections.overspeed = true;
    } else if revolutions <= 0.0 {
        protections.overspeed = false;
    }
    if protections.overspeed && state.traction.main.line_breaker.closed {
        engine::stop(turn, Scope::Local);
    }
}

/// The moment the main generator gives turning the engine as a series motor on the battery \[N m\], at the revolutions
/// \[1/s\]; the current it takes goes to the ammeter (`selectiveStarterMoment`).
pub(super) fn starter_moment(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    revolutions: f64,
) -> f64 {
    let guard = &definition.fiz.diesel_electric.guard;
    if guard.starter_flux_a <= 0.0 {
        state.diesel.guard.starter_current = 0.0;
        return 0.0;
    }
    // the voltage of the battery against what it is made for: a run down one turns the engine over slower, a flat one not
    // at all; a battery of no nominal voltage is taken as charged
    let nominal = nominal_battery_voltage(definition);
    let charge = if nominal > 0.0 {
        clamp(
            state.electrics.low_voltage.battery_voltage / nominal,
            0.0,
            MOST_CHARGE,
        )
    } else {
        1.0
    };
    let emf = guard.starter_battery_emf * charge;
    let omega = TWO_PI * max(revolutions, 0.0);
    // the current at which the battery, less the drop on the circuit and the brushes, meets the counter force of the
    // generator
    let (mut low, mut high) = (0.0, emf / guard.starter_resistance);
    for _ in 0..STARTER_BISECTIONS {
        let middle = 0.5 * (low + high);
        let margin = emf
            - middle * guard.starter_resistance
            - STARTER_BRUSH_DROP
            - guard.starter_flux_a * math::tanh(middle / guard.starter_flux_b) * omega;
        if margin > 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    let current = 0.5 * (low + high);
    state.diesel.guard.starter_current = current;
    guard.starter_flux_a * math::tanh(current / guard.starter_flux_b) * current
}

/// The moment the engine resists the starter with, the more of it the colder its oil \[N m\] (`dieselTurnStarter`).
pub(super) fn cranking_resistance(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let guard = &definition.fiz.diesel_electric.guard;
    let (_, oil) = water_and_oil(state);
    guard.cranking_moment * (1.0 + guard.cranking_oil_factor * max(0.0, 75.0 - oil))
}

/// The switch of the emergency excitation on the desk ([`crate::VehicleCommand::EmergencyExcitationSwitch`],
/// `EmergencyExcitationSwitch`).
pub fn emergency_excitation_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    if !has_emergency_excitation(turn.definition()) {
        return Ok(false);
    }
    let switch = &mut turn.state_mut().diesel.guard.emergency_excitation;
    let changed = *switch != on;
    *switch = on;
    Ok(changed)
}
