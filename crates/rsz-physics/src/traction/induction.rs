// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/traction.cpp (InductionMotorTractionForce, InductionMotorSpeedControl, SpeedControlByPosition, SpeedControlByTime, InductionMotorBrakeBlending, InductionMotorDynamicBrakeFlag, InductionMotorBrakeRatio, EDShare, electrodynamicForceDemanded, InductionMotorDrive, InductionMotorOff), physics/components/inductionmotor.h (DriverLimitShare)
//! Asynchronous motors fed by inverters. The motors themselves are in `rsz_dynamics::induction_motor`; here is what the
//! vehicle asks of them: the controller and the speed control, the electrodynamic brake with its share of the pneumatic one,
//! and the force taken off a slipping wheel.

use rsz_brakes::BrakeDelays;
use rsz_dynamics::induction_motor::{
    DriveInput, DriveLimits, DriveState, EnergyShare, InductionMotor, InductionMotorConfig,
};
use rsz_vehicle_def::fiz::SourceKind;

use super::cut;
use super::switches::{dynamic_brake_available, lever_ratio};
use super::train_power;
use crate::air::levers::local_brake_ratio;
use crate::body::sand;
use crate::definition::VehicleDefinition;
use crate::electrics;
use crate::electrics::sources::genset_selected;
use crate::fleet::{Own, Turn};
use crate::numbers::{clamp, max, min};
use crate::state::VehicleState;
use crate::types::{Scope, Side, sign};

/// The force of the induction motors with everything it depends on (`InductionMotorTractionForce`).
pub(super) fn traction_force(turn: &mut Turn<'_, '_>, dt: f64) {
    if turn.definition().induction.is_none() || turn.state().traction.induction.is_none() {
        return;
    }
    let blocked = turn.state().security.protection.security.is_engine_blocked();
    let powered = electrics::main_circuit_powered(turn);
    let Own {
        definition, state, ..
    } = turn.own();
    cut::follow(definition, state, powered);
    if !powered || blocked {
        let state = turn.state_mut();
        switch_off(state);
        return;
    }
    let genset_power = genset_selected(turn.state()).then(|| electrics::genset_traction_power_limit(turn));

    let Own {
        definition, state, ..
    } = turn.own();
    speed_control(definition, state, dt);
    let share = blend_brakes(definition, state);
    let slipping = state.body.wheels.slipping;
    let braking = state.air.brakes.electrodynamic.on;
    // the sand by itself while the wheels slip, along the whole unit
    sand::sandbox_auto(turn, slipping, Scope::Unit);
    let train_power = train_power::limit(turn);

    let Own {
        definition, state, ..
    } = turn.own();
    if let (Some(config), Some(motor)) = (
        definition.drive(state.traction.supply_system),
        &mut state.traction.induction,
    ) {
        motor.follow(config, share, braking, slipping, dt);
    }
    drive(definition, state, genset_power, train_power, dt);
}

/// The drive without power, or blocked by the security system (`InductionMotorOff`).
fn switch_off(state: &mut VehicleState) {
    let traction = &mut state.traction;
    if let Some(motor) = &mut traction.induction {
        motor.switch_off();
    }
    traction.motor_current = 0.0;
    traction.motor_moment = 0.0;
    traction.wheel_moment = 0.0;
    traction.wheel_force = 0.0;
    traction.force = 0.0;
    traction.total_current = 0.0;
    traction.engine_power = 0.0;
    state.air.brakes.distributor.set_electrodynamic(0.0);
}

/// The speed control set by the second controller (`InductionMotorSpeedControl`).
fn speed_control(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) {
    let control = &definition.fiz.control;
    if control.second_positions == 4 && control.speed_control.by_time {
        speed_by_time(definition, state, dt);
    } else if control.second_positions > 1 {
        speed_by_position(definition, state, dt);
    }
}

/// The speed set by the position of the second controller, once it was held for its delay (`SpeedControlByPosition`).
fn speed_by_position(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) {
    let positions = definition.fiz.control.second_positions;
    let position = state.controllers.second;
    let control = &mut state.controllers.speed_control;
    // here the position waits in the field of the speed
    if f64::from(position) != control.new_speed {
        control.timer = 0.0;
        control.new_speed = f64::from(position);
    } else {
        control.timer += dt;
        if control.timer > definition.fiz.control.speed_control.delay {
            let share = position as f32 / positions as f32;
            control.speed = (f64::from(share) * definition.fiz.body.max_speed).trunc();
        }
    }
    control.active = control.speed > 0.0;
}

/// The speed set by how long the second controller of four positions is held: off, down by 10 km/h a step, held, up, and at the
/// top (`SpeedControlByTime`).
fn speed_by_time(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) {
    let delay = definition.fiz.control.speed_control.delay;
    let most = definition.fiz.body.max_speed;
    let position = state.controllers.second;
    let control = &mut state.controllers.speed_control;
    // whether it is on is told before the speed changes: it takes a step more to come on
    control.active = control.speed > 0.0;
    match position {
        0 => {
            control.new_speed = 0.0;
            control.speed = 0.0;
            control.timer = 10.0;
        }
        1 | 3 => {
            if control.timer > delay {
                control.timer = 0.0;
                if position == 1 {
                    control.new_speed -= 10.0;
                    if control.new_speed < 0.0 {
                        control.new_speed = 0.0;
                    }
                } else {
                    control.new_speed += 10.0;
                    if control.new_speed > most {
                        control.new_speed = most;
                    }
                }
            } else {
                control.timer += dt;
            }
        }
        2 => {
            control.timer = 10.0;
            control.speed = control.new_speed;
        }
        4 => {
            control.new_speed = most;
            control.speed = most;
            control.timer = 10.0;
        }
        _ => {}
    }
}

/// Whether the motors brake, and the share of the force asked of them, under 0 for the brake (`InductionMotorBrakeBlending`).
fn blend_brakes(definition: &VehicleDefinition, state: &mut VehicleState) -> f64 {
    let (Some(config), Some(active)) = (
        definition.drive(state.traction.supply_system),
        state
            .traction
            .induction
            .as_ref()
            .map(InductionMotor::active_inverters),
    ) else {
        return 0.0;
    };
    state.air.brakes.electrodynamic.on = brakes(definition, state);
    if state.air.brakes.electrodynamic.on {
        return brake_share(definition, config, state, active);
    }
    let demand = cut::allow(
        definition,
        state,
        max(state.controllers.integrated.effective, 0.0),
    );
    // the motors stay off while the holding brake of the unit holds: no current and no sound of them before it lets go (in the
    // newer original only, eu07/maszyna#576)
    let mut share = min(demand, state.air.brakes.holding_traction_limit);
    if let Some(motor) = &mut state.traction.induction {
        motor.state.force_demand = demand;
        // a flat characteristic: the share of the starting force in place of that of the force at the speed
        let starting = config.traction.starting_force;
        let full = motor.state.full_force;
        if definition.fiz.diesel_electric.flat && starting * full > 0.0 {
            share = min(share * starting / full, 1.0);
        }
    }
    state.air.brakes.distributor.set_electrodynamic(0.0);
    share
}

/// Whether the electrodynamic brake is on (`InductionMotorDynamicBrakeFlag`): with the doors open or permitted, by the train
/// brake, by the independent one or by its own lever. Between the thresholds it stays as it is.
fn brakes(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let brakes = &state.air.brakes;
    let split = definition.fiz.brakes.dynamic.split_from_pneumatic;
    let asked = brakes.distributor.electrodynamic_pressure();
    let lever = lever_ratio(definition, state) > 0.01 && dynamic_brake_available(definition, state);
    // with a lever of its own the electrodynamic brake leaves the independent one alone
    let independent =
        !split && state.cab.occupied != 0 && brakes.independent_handle.control_pressure() > 0.25;
    let analog = state.controllers.analog;
    let doors = &state.doors.sides;
    let sides = [&doors[Side::Left], &doors[Side::Right]];
    if sides.iter().any(|door| !door.closed)
        || (definition.fiz.doors.permit_needed && sides.iter().any(|door| door.open_permit))
    {
        return true;
    }
    if (asked < 0.25 && !independent && !lever && analog < 0.01)
        || (asked < 0.25
            && state.controllers.shunt_mode_allowed
            && !lever
            && brakes.levers.independent < 0.01)
    {
        return false;
    }
    if (brakes.cylinder_pressure > 0.25 && asked > 0.25) || independent || analog > 0.02 || lever {
        return true;
    }
    brakes.electrodynamic.on
}

/// The share of the most force of the electrodynamic brake the vehicle brakes with at the setting of its brake delays
/// (`electrodynamicLevelShare`).
fn level_share(config: &InductionMotorConfig, state: &VehicleState) -> f64 {
    let (braking, set) = (&config.braking, state.air.brakes.delay_setting);
    braking.levels.share(
        braking.max_force,
        set.contains(BrakeDelays::R),
        set.contains(BrakeDelays::G),
    )
}

/// The share of the electrodynamic brake, under 0, and the distributor told how much of the air to let out of the cylinders;
/// none where the air brake or an emergency braking cuts the electrodynamic one off, or with an inverter out if the others
/// don't brake on (`InductionMotorBrakeRatio`).
fn brake_share(
    definition: &VehicleDefinition,
    config: &InductionMotorConfig,
    state: &mut VehicleState,
    active_inverters: usize,
) -> f64 {
    let lever = lever_ratio(definition, state);
    let independent = local_brake_ratio(definition, state);
    let split = definition.fiz.brakes.dynamic.split_from_pneumatic;
    let most_pressure = definition.fiz.brakes.max_cylinder_pressure.local;
    let direction = sign(state.body.velocity) * f64::from(state.controllers.direction_absolute);
    let speed = state.body.speed;
    let analog = state.controllers.analog;
    let level = level_share(config, state);
    let fading = state.air.brakes.blending.ed_fading;
    let distributor = &mut state.air.brakes.distributor;
    let gain = config.braking.cylinder_pressure_gain;
    let asked = distributor.electrodynamic_pressure();
    let pressure = asked * gain;
    let Some(motor) = &mut state.traction.induction else {
        return 0.0;
    };
    if config.braking.off_in_emergency(state.air.brake_pipe.pressure) {
        // all the air to the cylinders at once, whatever the drive still gives while it lets go
        distributor.set_electrodynamic(0.0);
        motor.state.force_demand = 0.0;
        return 0.0;
    }

    // how much of the brake asked for the motors gave in the step before
    let given = if motor.state.max_force * direction < -1.0 {
        let wanted = max(pressure, max(0.01, asked));
        // what the air gives way to: with the levels of the brake delays no more than the level
        let wanted = if config.braking.levels.defined() {
            config.braking.max_force * level * min(wanted / most_pressure, 1.0)
        } else {
            config.braking.max_force * wanted / most_pressure
        };
        let given = clamp(-direction * motor.state.force / wanted, 0.0, 1.0);
        // with the limit of the driver the motors which brake with all of it have done their part: the air doesn't make up for it
        match motor.driver_limit(config) {
            Some(limit) => max(given, clamp(motor.state.force.abs() / limit, 0.0, 1.0)),
            None => given,
        }
    } else {
        0.0
    };
    // in steps of a twentieth
    let mut given = (20.0 * given + 0.5).trunc() / 20.0;
    if given < 19.5 / 20.0 {
        given *= 0.9;
    }
    distributor.set_electrodynamic(max(0.0, min(given, 1.0)));

    let inverters = config.inverter_count as usize;
    let working = config
        .braking
        .working_share(active_inverters as f64 / inverters.max(1) as f64);
    if (asked > 0.25 && gain < 0.001) || (active_inverters < inverters && working == 0.0) {
        motor.state.force_demand = 0.0;
        return 0.0;
    }
    let fade = config.braking.fade(speed);
    let by_air = min(pressure / most_pressure, 1.0);
    let (own, demand) = if split {
        (lever, max(lever, by_air))
    } else {
        (independent, by_air)
    };
    motor.state.force_demand = -min(1.0, max(own, pressure / most_pressure)) * level;
    let demand = demand * level;
    // handed over by time the blending has the fading in what it asks for, and nothing is left where the brake goes off
    let share = if fading {
        -max(demand * fade, if fade > 0.0 { analog } else { 0.0 })
    } else {
        -max(demand, analog) * fade
    };
    // what the blending asks for is a share of the most force: up to the level, not scaled by it
    if config.braking.levels.defined() {
        max(share, -level)
    } else {
        share
    }
}

/// The limits of the drive only some vehicles have, but for that of the power of the whole train.
fn limits(
    definition: &VehicleDefinition,
    config: &InductionMotorConfig,
    state: &VehicleState,
    on_genset: bool,
) -> DriveLimits {
    let traction = &state.traction;
    let braking = &config.braking;
    let setting = traction.line_current_limit;
    // the generator set feeds the drive past the line, whose current the driver limits
    let line_current = (setting > 0.0 && !on_genset).then(|| {
        let reserve = definition
            .supply_system(traction.supply_system)
            .map_or(definition.fiz.induction.line_current.reserve, |system| {
                system.current_reserve
            });
        clamp(setting - reserve, 0.0, config.traction.max_current)
    });
    DriveLimits {
        line_current,
        never_negative: setting > 0.0 || !definition.supply_systems.is_empty(),
        brake_power: Some(braking.power_limit(braking.resistor_share(traction.resistor_share, on_genset))),
        brake_level: braking.levels.defined().then(|| level_share(config, state)),
        train_power: None,
    }
}

/// The motors and their inverters in the step, and the current of the line: the energy of the brake goes back to it while its
/// voltage lets it, the rest to the resistors (`InductionMotorDrive`).
fn drive(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    genset_power: Option<f64>,
    train_power: Option<f64>,
    dt: f64,
) {
    state.air.brakes.blending.age_fading(dt);
    let Some(config) = definition.drive(state.traction.supply_system) else {
        return;
    };
    let on_genset = genset_power.is_some();
    let limits = DriveLimits {
        train_power,
        ..limits(definition, config, state, on_genset)
    };
    let most_voltage = if definition.fiz.power.engine.kind == SourceKind::CurrentCollector {
        electrics::collector_max_voltage(definition, state)
    } else {
        0.0
    };
    let traction = &mut state.traction;
    let Some(motor) = &mut traction.induction else {
        return;
    };
    let transmission = &definition.fiz.engine.transmission;
    let voltage = traction.engine_voltage;
    motor.follow_supply(config, voltage, dt);
    let output = motor.update(
        config,
        &DriveInput {
            voltage,
            braking: state.air.brakes.electrodynamic.on,
            velocity: state.body.velocity,
            speed: state.body.speed,
            direction: f64::from(state.controllers.direction_absolute),
            direction_active: f64::from(state.controllers.direction),
            turns: traction.revolutions,
            gear_ratio: transmission.ratio,
            transmission_efficiency: transmission.efficiency,
            powered_axles: u32::try_from(state.controllers.disconnector.powered_axles).unwrap_or_default(),
            wheel_diameter: definition.wheel_diameter(),
            genset_power_limit: genset_power,
            limits,
        },
    );
    // A definition may leave the figures of its motors out: the original divides by them, and the whole train is lost in it.
    // Here such a drive gives nothing.
    if !(output.force.is_finite() && output.motor_current.is_finite() && output.engine_power.is_finite()) {
        motor.state = DriveState::default();
        switch_off(state);
        return;
    }
    traction.motor_current = output.motor_current;
    let line_current = motor.state.line_current;
    let now = EnergyShare {
        voltage,
        max_voltage: most_voltage,
        on_genset,
        line_current,
    };
    let braking = &config.braking;
    traction.resistor_share = braking.next_resistor_share(traction.resistor_share, &now, dt);
    traction.total_current = braking.returned_current(line_current, traction.resistor_share, on_genset);
    traction.engine_power = output.engine_power;
    traction.motor_moment = output.motor_moment;
    traction.wheel_moment = output.wheel_moment;
    traction.wheel_force = output.wheel_force;
    traction.force = output.force;
}

#[cfg(test)]
mod tests;
