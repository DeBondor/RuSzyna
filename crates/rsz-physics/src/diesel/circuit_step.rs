// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (DieselElectricCircuitStep, dieselCircuitOwnDynamicBrake, dieselCircuitMotorSpeeds, circuitForceShares)
//! The step of the main circuit of a diesel-electric by its own parts ([`crate::traction::circuits`]): what the vehicle
//! gives it, and the current, the voltage and the force the vehicle takes from it.

use std::f64::consts::PI;

use rsz_core::End;

use super::electric::{is_excitation_cut, set_force};
use super::generator::POSITIONS;
use super::governor::EngineMap;
use super::{revolutions, rows};
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::numbers::max;
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::traction;
use crate::traction::circuits::{self, CircuitInputs, CircuitView, EngineView, MAX_MOTORS};
use crate::types::TWO_PI;

/// The angular speed of each motor \[rad/s\] in the direction it drives in: with the adhesion of each wheelset that of its
/// own one, else that of the wheels together (`dieselCircuitMotorSpeeds`).
fn motor_speeds(
    definition: &VehicleDefinition,
    state: &VehicleState,
    circuit: &CircuitView<'_>,
) -> [f64; MAX_MOTORS] {
    let mut omega = [0.0; MAX_MOTORS];
    // rolling against the reverser the motors turn backwards; with the reverser in neutral they take no current anyway
    let direction = match state.controllers.direction_absolute {
        0 => 1.0,
        direction => f64::from(direction),
    };
    let wheelsets = if definition.adhesion.is_some() {
        state.body.wheels.wheelsets.wheelsets()
    } else {
        &[]
    };
    let ratio = definition.fiz.engine.transmission.ratio;
    let diameter = definition.wheel_diameter();
    let wheels = state.body.wheels.revolutions;
    // the motors the disconnector takes out turn with their wheelsets as well
    let motors = circuit.motors().min(MAX_MOTORS);
    if circuit.in_vehicle_drive() {
        // the speed of the wheels, that of each wheelset by its slip against the mean of them
        let own = wheelsets.len() == motors && motors > 0;
        let mean = if own {
            wheelsets.iter().fold(0.0, |sum, wheelset| sum + wheelset.slip) / motors as f64
        } else {
            0.0
        };
        for (motor, omega) in omega.iter_mut().enumerate().take(motors) {
            let mut revolutions = wheels;
            if let Some(wheelset) = wheelsets.get(motor).filter(|_| own) {
                revolutions += (wheelset.slip - mean) / (PI * diameter);
            }
            *omega = revolutions * direction * TWO_PI * ratio;
        }
        return omega;
    }
    for (motor, omega) in omega.iter_mut().enumerate().take(motors) {
        let rim = match wheelsets.get(motor) {
            Some(wheelset) => state.body.velocity + wheelset.slip,
            None => wheels * PI * diameter,
        };
        *omega = rim * 2.0 / diameter * ratio * direction;
    }
    omega
}

/// What the vehicle gives its circuit in a step.
fn inputs(
    definition: &VehicleDefinition,
    state: &VehicleState,
    settings: &Settings,
    motor_omega: [f64; MAX_MOTORS],
    dt: f64,
) -> CircuitInputs {
    let main = &state.traction.main;
    let contactors = main.contactors.closed;
    let blowers = &state.traction.blowers;
    let guard = &definition.fiz.diesel_electric.guard;
    CircuitInputs {
        position: positions::power_position(definition, state).max(0),
        contactors: contactors && main.line_breaker.closed && state.controllers.direction_absolute != 0,
        engine_revolutions: state.traction.revolutions,
        heating_revolutions: revolutions::heating_revolutions(definition, state),
        motor_omega,
        powered_axles: state.controllers.disconnector.powered_axles,
        water_hot: state.diesel.heat.water.hot,
        oil_hot: state.diesel.heat.oil.hot,
        brake_pipe_pressure: state.air.brake_pipe.pressure,
        security_braking: state.security.protection.security.is_braking(),
        excitation_cut: is_excitation_cut(state),
        // without blowers in the definition the motors count as cooled
        blowers: definition.fiz.engine.motor_blowers.speed == 0.0
            || blowers[End::Front].active
            || blowers[End::Rear].active,
        // all the stages there are: the switch of the driver for the third one has no control in a cab yet
        stages: definition.fiz.control.second_positions,
        ambient: f64::from(settings.air_temperature),
        dt,
        brake_demand: state.diesel.dynamic_brake.level,
        line_contactors: contactors && !state.traction.fuse_blown,
        // the pressure switch of the brake pipe whatever PressureSwitchExcitation, the pressure of the oil, the load taken
        // off by the temperatures. Not `revolutions::is_held_idle` on purpose, see there
        excitation_held: main.relays.pressure_switch
            || (guard.oil_excitation_pressure > 0.0
                && f64::from(state.diesel.oil_pump.pressure) < guard.oil_excitation_pressure)
            || state.diesel.guard.load_shed,
        emergency_excitation: state.diesel.guard.emergency_excitation,
        part_motors: state.controllers.disconnector.on,
        stage: state.controllers.second,
    }
}

/// The circuit goes a step on, and gives the vehicle the current, the voltage, the stage of its field shunting and the
/// moment of each motor; the force is that of the moments through the transmission (`DieselElectricCircuitStep`).
pub fn electric_circuit_step(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let Some(circuit) = &state.traction.circuit else {
        return;
    };
    let Some(view) = CircuitView::new(definition, circuit) else {
        return;
    };
    let was_tripped = view.is_overcurrent_tripped();
    let motor_omega = motor_speeds(definition, state, &view);
    let input = inputs(definition, state, own.settings, motor_omega, dt);
    let mut position_revolutions = [0.0; POSITIONS];
    let last = usize::try_from(definition.fiz.control.main_positions)
        .unwrap_or(0)
        .min(POSITIONS - 1);
    for (position, rpm) in (0..).zip(&mut position_revolutions[..=last]) {
        *rpm = rows::generator(definition, state, position).rpm;
    }
    let engine = EngineView {
        map: EngineMap::new(&definition.fiz.diesel_electric.governor, &state.diesel.governor),
        governor: &state.diesel.governor,
        position_revolutions: &position_revolutions[..=last],
    };
    if let Some(circuit) = &mut state.traction.circuit {
        circuits::update(definition, circuit, &input, &engine);
    }

    let Some(view) = state
        .traction
        .circuit
        .as_ref()
        .and_then(|circuit| CircuitView::new(definition, circuit))
    else {
        return;
    };
    let current = view.vehicle_current();
    let voltage = view.voltage();
    let power = if view.in_vehicle_drive() {
        voltage * current / 1000.0
    } else {
        0.001 * voltage * view.current()
    };
    let stage = view.stage();
    let tripped = view.is_overcurrent_tripped();
    let (shares, force) = wheelset_forces(definition, &view, &motor_omega);
    let mut shares_given = shares;
    let (own_brake, braking) = (view.has_own_dynamic_brake(), view.is_own_dynamic_brake_on());
    let divisor = view.share_force(&mut shares_given, state.controllers.disconnector.powered_axles);

    state.traction.motor_current = current;
    state.traction.engine_voltage = voltage;
    state.traction.engine_power = power;
    // the second controller shows the stage the relays set, as with AutoRelay=Yes, whatever it was set to
    state.controllers.second = stage;
    // an overcurrent relay of the circuit shows as the fuse; it drops out with the controller back at 0, and takes the fuse
    // with it only when it was the one which blew it
    if tripped {
        state.traction.fuse_blown_by_circuit =
            state.traction.fuse_blown_by_circuit || !state.traction.fuse_blown;
        traction::fuse_off(turn);
    } else if was_tripped && state.traction.fuse_blown_by_circuit {
        state.traction.fuse_blown = false;
        state.traction.fuse_blown_by_circuit = false;
    }

    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    if own_brake {
        // the motors brake by themselves: the force of the dynamic brake is theirs. Braking they work against the turning
        // whichever way the reverser is set, so the force along the reverser has either sign
        let braking = if braking { force.abs() } else { 0.0 };
        super::dynamic_brake::give_force(definition, state, braking);
    }
    let given = &mut state.traction.force_shares;
    given.shares = shares_given;
    given.given = divisor != 0.0;
    given.divisor = if given.given { divisor } else { 1.0 };
    let force = force * f64::from(state.controllers.direction_absolute);
    set_force(definition, state, force);
}

/// The force at the rims of each wheelset from its motor \[N\], and of all of them: the losses of the transmission go
/// against the way the moment goes.
fn wheelset_forces(
    definition: &VehicleDefinition,
    circuit: &CircuitView<'_>,
    omega: &[f64; MAX_MOTORS],
) -> ([f64; MAX_MOTORS], f64) {
    let transmission = &definition.fiz.engine.transmission;
    let (ratio, efficiency) = (transmission.ratio, transmission.efficiency);
    let diameter = definition.wheel_diameter();
    let mut forces = [0.0; MAX_MOTORS];
    let mut total = 0.0;
    for (motor, force) in forces.iter_mut().enumerate().take(circuit.motors()) {
        let moment = circuit.motor_moment(motor);
        let driving = moment * omega[motor] >= 0.0;
        *force = if circuit.in_vehicle_drive() {
            // as the drive of the ST44 took it, of the transmission at least 1 %
            let geared = if driving {
                moment * efficiency
            } else {
                moment / max(efficiency, 0.01)
            };
            geared * ratio * 2.0 / diameter
        } else {
            moment * ratio * (if driving { efficiency } else { 1.0 / efficiency }) * 2.0 / diameter
        };
        total += *force;
    }
    (forces, total)
}

/// The share of the force each wheelset carries, from the motors of the circuit; `None` with no circuit in charge or no
/// shares given by its last step (`circuitForceShares`).
pub fn circuit_force_shares(turn: &mut Turn<'_, '_>) -> Option<Vec<f64>> {
    let (definition, state) = (turn.definition(), turn.state());
    let shares = &state.traction.force_shares;
    if !shares.given || CircuitView::in_charge(definition, state).is_none() {
        return None;
    }
    let wheelsets = usize::try_from(definition.fiz.wheels.axles).unwrap_or(0);
    Some(shares.shares.iter().copied().take(wheelsets).collect())
}
