// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (DieselElectricTractionForce, dieselDriveGenerator, dieselCheckOvercurrent, dieselControlFieldShunting, DieselElectricBalance, DieselElectricShuntForce, DieselElectricDigitalForce, DieselElectricForce, DieselElectricShuntPower, DieselElectricGenerator, dieselelectric_motor_current), physics/components/excitationprotection.h
//! The force of a diesel-electric: what its generator gives the motors at the speed.
//!
//! Three ways lead to it, by what the definition has. The main circuit by its own parts, in [`super::circuit_step`]; the
//! characteristic of the generator (`DEGenUI:`), in [`super::generator`]; and else the hyperbola of the power, from which the
//! current and the voltage are worked back.

use rsz_vehicle_def::fiz::GeneratorPosition;

use super::circuit_step::electric_circuit_step;
use super::engine::is_digital;
use super::generator::{self, GeneratorInput, RAISE_SPEED_BAND};
use super::rows;
use crate::controllers::field_shunting::{self, FieldShunting, ShuntButton};
use crate::controllers::positions;
use crate::controllers::rows::motor;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::numbers::{max, min, safe_clamp, square};
use crate::state::VehicleState;
use crate::traction;
use crate::traction::circuits::CircuitView;
use crate::types::TWO_PI;

/// What the drive of a step works out before the current: the power, and the limits of the generator.
#[derive(Clone, Copy, Debug, Default)]
struct Demand {
    /// The power the generator gives \[kW\].
    power: f64,
    /// The most voltage of the generator \[V\].
    max_voltage: f64,
    /// The most current \[A\].
    max_current: f64,
    /// The power against the greatest one of the controller, which the relays of field shunting go by.
    position_ratio: f64,
}

/// The speed of the rims of the wheels in the direction the vehicle is to go \[m/s\].
fn rim_speed(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    state.body.wheels.revolutions
        * TWO_PI
        * 0.5
        * definition.wheel_diameter()
        * f64::from(state.controllers.direction_absolute)
}

/// A power against the greatest one of the controller; none without any power in the definition.
fn against_top(definition: &VehicleDefinition, state: &VehicleState, power: f64) -> f64 {
    let top = rows::top(definition, state).power;
    if top > 0.0 { power / top } else { 0.0 }
}

/// The force of the drive on the wheels, and the moments it makes from that of the vehicle \[N\].
pub(super) fn set_force(definition: &VehicleDefinition, state: &mut VehicleState, force: f64) {
    let axles = f64::from(state.controllers.disconnector.powered_axles.max(1));
    let traction = &mut state.traction;
    traction.force = force;
    traction.wheel_force = force / axles;
    traction.wheel_moment = traction.wheel_force * definition.wheel_diameter() / 2.0;
    traction.motor_moment = traction.wheel_moment / definition.fiz.engine.transmission.ratio;
}

/// The force of a diesel-electric in the step (`DieselElectricTractionForce`). `demand` is the revolutions its engine is to
/// have \[1/s\], which only the shunt mode with its contactors open takes for its power, and then gives no force.
pub fn electric_traction_force(turn: &mut Turn<'_, '_>, demand: f64, dt: f64) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let speed = rim_speed(definition, state);
    protect_excitation(definition, state, speed);

    let in_charge = CircuitView::in_charge(definition, state).map(|circuit| circuit.in_vehicle_drive());
    if in_charge == Some(false) {
        electric_circuit_step(turn, dt);
        return;
    }
    // a circuit in the vehicle's own drive, the ST44's, gives the current and the force below, and the overcurrent relay and
    // the relays of field shunting of the vehicle act after it
    let circuit = in_charge.is_some();
    let shunting = state.controllers.shunt_mode;
    let digital = is_digital(definition);
    let balanced =
        !circuit && !digital && !shunting && generator::has_tables(&definition.fiz.diesel_electric.generator);
    let demand = if digital {
        digital_force(definition, state, speed)
    } else if shunting {
        shunt_force(definition, state, speed, demand)
    } else {
        position_force(definition, state, speed, circuit || balanced)
    };

    if circuit {
        electric_circuit_step(turn, dt);
    } else if balanced {
        balance(turn, dt);
    } else {
        drive_generator(definition, state, &demand);
    }
    check_overcurrent(turn);
    control_field_shunting(turn, speed, &demand, dt);
}

/// What takes the excitation away (`ExcitationProtection::Update`): the overspeed relay goes by the speedometer, driven
/// from a wheelset. Picked up, it opens the line contactors too, and they close again only from the first position, once the
/// master controller has been back at 0.
fn protect_excitation(definition: &VehicleDefinition, state: &mut VehicleState, speed: f64) {
    let config = &definition.fiz.diesel_electric;
    let at_zero = positions::power_position(definition, state) <= 0;
    let braking = state.security.protection.security.is_braking();
    let excitation = &mut state.traction.excitation;
    if config.overspeed > 0.0 {
        if speed.abs() * 3.6 > config.overspeed {
            excitation.overspeed_tripped = true;
        } else if at_zero {
            excitation.overspeed_tripped = false;
        }
    }
    excitation.security_braking = config.security_excitation_off && braking;
    excitation.security_idling = config.security_engine_idle && braking;
    if excitation.overspeed_tripped {
        state.traction.main.contactors.closed = false;
    }
}

/// The excitation is taken away (`ExcitationProtection::IsCut`).
pub(super) fn is_excitation_cut(state: &VehicleState) -> bool {
    let excitation = &state.traction.excitation;
    excitation.overspeed_tripped || excitation.security_braking
}

/// A stage of the relays of `RelayType=3` waits to go up, the excitation of the generator at its minimum meanwhile
/// (`ShuntCurrentRelay::IsExcitationMin`).
fn is_excitation_at_minimum(state: &VehicleState) -> bool {
    state.traction.shunt_current_relay.pending > 0
}

/// The force at a position of the controller: `idle` with a generator of its own, which gives it later.
fn position_force(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    speed: f64,
    by_generator: bool,
) -> Demand {
    let row = rows::generator(definition, state, state.controllers.main);
    let mut power = definition.power();
    if state.electrics.heating.on {
        power -= definition.fiz.heating.power;
    }
    let power = max(power, 0.0);
    // a very crude way to have the power at the revolutions of now; it doesn't count those raised by the heating
    let given = if row.rpm > 0.0 {
        row.power * (60.0 * state.traction.revolutions / row.rpm)
    } else {
        0.0
    };
    let limited = min(power, given);
    let ratio = against_top(definition, state, given);
    // the current of a generator with its characteristic makes the force; with the controller at zero there is none
    state.traction.force = if state.traction.main.contactors.closed && !by_generator {
        hyperbola(definition, state, speed, power, ratio, limited)
    } else {
        0.0
    };
    Demand {
        power: limited,
        max_voltage: row.max_voltage,
        max_current: row.max_current,
        position_ratio: against_top(definition, state, limited),
    }
}

/// The force set by the integrated controller (`DieselElectricDigitalForce`).
fn digital_force(definition: &VehicleDefinition, state: &mut VehicleState, speed: f64) -> Demand {
    let demand = max(0.0, state.controllers.integrated.effective);
    let reached = min(demand, rows::engine_rpm_ratio(definition, state));
    let top = rows::top(definition, state);
    let power = top.power * reached;
    state.traction.force = if state.traction.main.contactors.closed {
        hyperbola(definition, state, speed, power, demand, power)
    } else {
        0.0
    };
    Demand {
        power,
        max_voltage: top.max_voltage * reached,
        max_current: top.max_current * demand,
        position_ratio: against_top(definition, state, power),
    }
}

/// The force in the shunt mode, by the figures of the position and the lever of it (`DieselElectricShuntForce`).
fn shunt_force(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    speed: f64,
    revolutions: f64,
) -> Demand {
    // the figures of WWList, whatever the disconnector does
    let row = &rows::normal(definition, state.controllers.main).shunt_mode;
    let lever = state.controllers.analog;
    let mut power = revolutions;
    if state.traction.main.contactors.closed {
        state.traction.engine_voltage = row.max_voltage * lever + row.min_voltage * (1.0 - lever);
        power = rows::engine_rpm_ratio(definition, state) * (row.max_power * lever)
            + row.min_power * (1.0 - lever);
        state.traction.force = power * 1000.0 / (speed.abs() + 1.6);
    } else {
        state.traction.engine_voltage = 0.0;
        state.traction.force = 0.0;
    }
    Demand {
        power,
        position_ratio: 1.0,
        ..Demand::default()
    }
}

/// The force at the speed \[N\]: on the straight part of the characteristic under the speed `Vhyp` gives at the power of the
/// line, a share of it; on the hyperbola of a power over it (`DieselElectricForce`).
fn hyperbola(
    definition: &VehicleDefinition,
    state: &VehicleState,
    speed: f64,
    line_power: f64,
    ratio: f64,
    hyperbola_power: f64,
) -> f64 {
    let config = &definition.fiz.diesel_electric;
    let top = rows::top(definition, state).power;
    if top <= 0.0 {
        return 0.0;
    }
    let most = definition.fiz.engine.max_force;
    if speed < config.hyperbola_speed * line_power / top {
        let at_hyperbola = 1000.0 * top / (config.hyperbola_speed + config.added_speed);
        return (most - (most - at_hyperbola) * (speed / config.hyperbola_speed) / config.power_factor)
            * ratio;
    }
    // the ratio of the power is in the power itself
    1000.0 * hyperbola_power / (speed + config.added_speed) / config.power_factor
}

/// The force, the moment and the current from the generator with neither a main circuit nor a characteristic of its own
/// (`dieselDriveGenerator`).
fn drive_generator(definition: &VehicleDefinition, state: &mut VehicleState, demand: &Demand) {
    // the excitation at its minimum while a stage of the relays waits to go up is taken as none
    let unexcited = state.traction.fuse_blown || is_excitation_at_minimum(state) || is_excitation_cut(state);
    let force = if unexcited {
        0.0
    } else {
        state.traction.force * f64::from(state.controllers.direction_absolute)
    };
    set_force(definition, state, force);
    state.traction.motor_current = motor_current(definition, state, state.traction.motor_moment);
    if state.controllers.shunt_mode {
        limit_shunt_power(state, demand.power);
    } else {
        limit_generator(definition, state, demand);
    }
}

/// In the shunt mode, the power of the generator limited to that the engine gives \[kW\] (`DieselElectricShuntPower`).
fn limit_shunt_power(state: &mut VehicleState, power: f64) {
    let traction = &mut state.traction;
    traction.engine_power = traction.engine_voltage * traction.motor_current / 1000.0;
    if traction.engine_power > power {
        traction.engine_power = power;
        traction.engine_voltage = traction.engine_power * 1000.0 / traction.motor_current;
    }
    if traction.engine_power < power {
        traction.force *= traction.engine_power / power;
    }
}

/// The current of the generator limited to the most of the position, its voltage by the characteristic of a separately
/// excited one, under the most of the position and the power (`DieselElectricGenerator`).
fn limit_generator(definition: &VehicleDefinition, state: &mut VehicleState, demand: &Demand) {
    let digital = is_digital(definition);
    let traction = &mut state.traction;
    if traction.motor_current.abs() > demand.max_current {
        // no overload relay here, only the most current
        traction.force = traction.force / traction.motor_current * demand.max_current;
        traction.motor_current = demand.max_current;
    }
    let current = traction.motor_current;
    if current > 0.0 {
        let by_power = 1000.0 * demand.power / current.abs();
        traction.engine_voltage = if definition.fiz.diesel_electric.flat {
            by_power
        } else {
            let (position, last) = if digital {
                // max(1, demand), not min: a controller of a hundred positions always on its last one, which leaves the
                // ellipse alone. The voltages of the digital diesel-electrics have been this for years
                (
                    1.0 + 99.0 * max(1.0, state.controllers.integrated.effective),
                    100.0,
                )
            } else {
                (
                    f64::from(state.controllers.main),
                    f64::from(definition.fiz.control.main_positions),
                )
            };
            let most = demand.max_voltage;
            let share = current / demand.max_current;
            // an ellipse at the last position, a straight line at the first
            let ellipse = (square(most) - square(most * current / demand.max_current))
                .abs()
                .sqrt();
            let voltage =
                (ellipse * (position - 1.0) + (1.0 - share) * most * (last - position)) / (last - 1.0);
            // a controller of one position has no line between its first and its last
            let voltage = if voltage.is_nan() { by_power } else { voltage };
            safe_clamp(voltage, current * 0.05, by_power)
        };
    }
    if traction.engine_voltage > demand.max_voltage || current == 0.0 {
        // idling, or a voltage too high
        traction.engine_voltage = if state.electrics.converter.running {
            demand.max_voltage
        } else {
            0.0
        };
    }
    traction.engine_power = traction.engine_voltage * traction.motor_current / 1000.0;
}

/// The current of all the motors which gives a moment of one of them \[N m\] (`dieselelectric_motor_current`).
pub fn motor_current(definition: &VehicleDefinition, state: &VehicleState, moment: f64) -> f64 {
    let curve = motor(definition, state.controllers.second);
    let axles = f64::from(state.controllers.disconnector.powered_axles);
    if moment.abs() > curve.fi {
        axles * (moment.abs() / curve.mfi + curve.m_isat).abs()
    } else {
        axles * (moment * curve.isat).abs().sqrt()
    }
}

/// The overcurrent relay (`dieselCheckOvercurrent`); on a part of the motors, those of the ones left go by their share of
/// the current.
fn check_overcurrent(turn: &mut Turn<'_, '_>) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let most = state.traction.max_current;
    let disconnector = &state.controllers.disconnector;
    let all_axles = definition.fiz.wheels.powered_axles;
    let limit = if disconnector.on && all_axles > 0 {
        f64::from(most) * f64::from(disconnector.powered_axles) / f64::from(all_axles)
    } else {
        f64::from(most)
    };
    if most > 1 && state.traction.motor_current > limit {
        traction::fuse_off(turn);
    }
    let traction = &mut turn.state_mut().traction;
    if traction.fuse_blown {
        traction.engine_voltage = 0.0;
    }
}

/// The relays of field shunting, each different for each position, or the driver's second controller
/// (`dieselControlFieldShunting`).
fn control_field_shunting(turn: &mut Turn<'_, '_>, speed: f64, demand: &Demand, dt: f64) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let control = field_shunting::of_diesel_electric(definition, state);
    let off = !state.traction.main.contactors.closed
        || state.controllers.shunt_mode
        || state.controllers.disconnector.on
        || control == FieldShunting::Off;
    if off {
        state.controllers.second = 0;
    } else if state.controllers.auto_relay {
        traction::shunt_field_relays_check(turn, speed, demand.position_ratio, demand.power, dt);
        return;
    } else if definition.fiz.diesel_electric.current_relay.block > 0.0
        && ShuntButton::of(definition).is_some()
    {
        // the driver's button: the current relay, picked up, opens the contactors the button closed, and the field is full again
        let config = &definition.fiz.diesel_electric.current_relay;
        let axles = f64::from(state.controllers.disconnector.powered_axles.max(1));
        let current = state.traction.motor_current.abs() / axles;
        let relay = &mut state.traction.shunt_current_relay;
        if current >= config.block {
            relay.blocked = true;
        } else if current <= config.release {
            relay.blocked = false;
        }
        if relay.blocked {
            state.controllers.second = 0;
        }
        state.traction.shunt_resistance_timer = 0.0;
        return;
    }
    // the driver sets it, or nobody: nothing is left waiting from the relays
    let relay = &mut state.traction.shunt_current_relay;
    relay.blocked = false;
    relay.pending = 0;
    relay.timer = 0.0;
    state.traction.shunt_resistance_timer = 0.0;
}

/// The current, the voltage and the force by the characteristic of the generator: the current from the balance of the
/// circuit, the force from the current (`DieselElectricBalance`).
fn balance(turn: &mut Turn<'_, '_>, dt: f64) {
    let position = traction::generator_position(turn);
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let config = &definition.fiz.diesel_electric.generator;
    let row: &GeneratorPosition = rows::generator(definition, state, state.controllers.main);
    let engine_rpm = 60.0 * state.traction.revolutions;
    let circuit_closed = state.traction.main.contactors.closed && !state.traction.fuse_blown;
    let axles = state.controllers.disconnector.powered_axles;
    let ratio = definition.fiz.engine.transmission.ratio;
    // the speed of the motors in the direction they drive in: rolling back against the reverser, as starting a heavy train
    // on a grade, their electromotive force adds to the voltage of the generator rather than taking from it
    let direction = state.controllers.direction_absolute;
    let wheels = state.body.wheels.revolutions;
    let revolutions = if direction != 0 {
        wheels * f64::from(direction)
    } else {
        wheels.abs()
    };
    let at_minimum = is_excitation_at_minimum(state);
    let governor = &state.diesel.governor;
    let on_part = state.controllers.disconnector.on;
    let input = GeneratorInput {
        position,
        circuit_closed,
        engine_speed_ratio: if row.rpm > 0.0 { engine_rpm / row.rpm } else { 0.0 },
        // a stage of the relays waiting to go up takes the excitation towards its minimum through the load regulator, or
        // without one away
        excited: circuit_closed
            && !is_excitation_cut(state)
            && (!at_minimum || config.load_regulator_time > 0.0),
        towards_minimum: at_minimum,
        emergency: on_part,
        shunted: state.controllers.second > 0,
        field_share: generator::field_share(config, state.controllers.second),
        at_set_speed: engine_rpm >= row.rpm - RAISE_SPEED_BAND,
        speed_shortfall: if governor.engaged {
            60.0 * governor.set_revolutions - engine_rpm
        } else {
            0.0
        },
        set_power: row.power,
        motor: motor(definition, state.controllers.second),
        motors: axles,
        // WindingRes is that of the circuits of all the motors in parallel: each one keeps its own on a part of them
        motor_resistance: generator::motor_resistance(
            config,
            if on_part {
                definition.fiz.wheels.powered_axles
            } else {
                axles
            },
        ),
        efficiency: definition.fiz.engine.transmission.efficiency,
        motor_omega: revolutions * TWO_PI * ratio,
        dt,
    };
    let result = state.diesel.generator.update(config, &input);
    state.traction.motor_current = result.current;
    state.traction.engine_voltage = result.voltage;
    // the moments of both kinds of motors include the efficiency of the transmission
    let force = f64::from(axles) * result.motor_moment * ratio * 2.0 / definition.wheel_diameter()
        * f64::from(direction);
    set_force(definition, state, force);
    state.traction.engine_power = state.traction.engine_voltage * state.traction.motor_current / 1000.0;
}
