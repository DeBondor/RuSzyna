// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/pneumatics.cpp (UpdateLocalBrakeValve, UpdateMainValve, MainValveSupply, MainValveHandlePosition, UpdateEmergencyValve, UpdateDistributorSettings, UpdateEPBrake)
//! The valves the driver and the train protection work the brakes by, and what they tell the distributor. Called by
//! [`super::pipes::update_pipe_pressure`], in its order.

use rsz_brakes::flow::{max, pf};
use rsz_brakes::{
    BrakeStatus, BrakeSubsystem, DistributorKind, HandleInput, HandleKind, HandlePosition, OperatingModes,
};
use rsz_core::End;
use rsz_vehicle_def::fiz::{Couplings, EimController, EngineKind, TrainKind};

use super::controls::ep_brake_control_powered;
use crate::commands::relay::send_ctrl_to_next;
use crate::commands::wire::WireCommand;
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::CabActions;

/// The opening of the brake pipe by the emergency brake.
const EMERGENCY_BRAKE_AREA: f64 = 0.15;
/// How much of the air of the driver's valve, in the unit of the pipe, a litre of the main reservoir is.
const RESERVOIR_SHARE: f64 = 1500.0;

/// The lever or what else works the valve of the independent brake now, 0 to 1.
fn independent_lever(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let brakes = &definition.fiz.brakes;
    let control = &definition.fiz.control;
    let controllers = &state.controllers;
    let lever = state.air.brakes.levers.independent;
    if definition.engine() == EngineKind::ElectricInductionMotor {
        // the pneumatic independent brake of such a vehicle is worked by the blending only (`independent_eim`). With the
        // brakes split the lever works it too, and the timed lever of a TRAXX goes past the blending
        return if brakes.independent_traxx {
            controllers.integrated.local_brake
        } else if brakes.dynamic.split_from_pneumatic {
            lever
        } else {
            0.0
        };
    }
    let mut position = if brakes.independent_traxx {
        controllers.integrated.local_brake
    } else {
        lever
    };
    if control.eim_controller != EimController::Direct && control.universal.integrated_local_brake {
        position = max(0.0, -controllers.integrated.effective);
    }
    if controllers.speed_control.parking {
        position = max(position, brakes.holding.deceleration);
    }
    position
}

/// The valve of the independent brake, by its lever, the timed one of a TRAXX, the integrated controller or the parking
/// (`UpdateLocalBrakeValve`).
pub(super) fn update_local_brake_valve(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let state = own.state;
    // of a vehicle made ready to be hauled it is kept released, whatever asks for it
    let position = if state.cab.pullee_mode {
        0.0
    } else {
        max(
            independent_lever(own.definition, state),
            state.air.brakes.levers.independent_eim,
        )
    };
    let brakes = &mut state.air.brakes;
    brakes.independent_flow = brakes.independent_handle.step(&HandleInput {
        position,
        pipe: brakes.distributor.base().cylinder_pressure(),
        supply: state.air.main_pipe.pressure,
        dt,
        train_pipe: 0.0,
    });
}

/// The pressure the driver's valve is fed with: that of the main pipe, or with the brake pipe locked its own
/// (`MainValveSupply`).
fn main_valve_supply(definition: &VehicleDefinition, state: &mut VehicleState) -> f64 {
    let config = &definition.fiz.brakes;
    let pipe = state.air.brake_pipe.pressure;
    let brakes = &mut state.air.brakes;
    let lock = &mut brakes.pipe_lock;
    let threshold = if lock.locked {
        config.pipe_lock.off_pressure
    } else {
        config.pipe_lock.on_pressure
    };
    lock.locked = pipe < threshold;
    let locked = (lock.locked
        && !lock.unlock_pressed
        && brakes.levers.handle_real > config.pipe_lock.unlock_position)
        // the flow of the step before: the emergency valve comes after the driver's
        || (config.emergency_cuts_off_handle && brakes.emergency_valve.flow > 0.0);
    // before the definitions told it, the original guessed a lock by the kind of the vehicle, and still does
    let locked_by_kind = definition.brakes.handle == HandleKind::FV4a
        && pipe < 2.75
        && !brakes.distributor.base().status.contains(BrakeStatus::RELEASER)
        && definition.brakes.subsystem == BrakeSubsystem::LSt
        && definition.train_kind() != TrainKind::Emu
        && !lock.unlock_pressed;
    if locked || locked_by_kind {
        pipe + 0.00001
    } else {
        state.air.main_pipe.pressure
    }
}

/// Whether the driver's valve stands in the position of the emergency brake.
fn in_emergency(state: &VehicleState) -> bool {
    let brakes = &state.air.brakes;
    f64::from(brakes.levers.handle) == brakes.handle.position(HandlePosition::Emergency)
}

/// The position the driver's valve works at: its own, or the one the speed control or the train protection brakes with
/// (`MainValveHandlePosition`).
fn main_valve_handle_position(state: &VehicleState) -> f64 {
    let brakes = &state.air.brakes;
    let control = &state.controllers.speed_control;
    let mut position = brakes.levers.handle_real;
    if control.active && control.brake_intervention && !control.standby && !in_emergency(state) {
        position = brakes.handle.position(if control.intervention_releasing {
            HandlePosition::Running
        } else if control.intervention_braking {
            HandlePosition::FullService
        } else {
            HandlePosition::CutOff
        });
    }
    // a full service application, unless the driver brakes harder
    let full_service = brakes.handle.position(HandlePosition::FullService);
    if state.security.protection.atp.demand().service_brake && position < full_service {
        position = full_service;
    }
    position
}

/// Where the driver's valve is to work in this step. None for a valve which is cut out and isn't stepped, and whose flow so
/// stays 0.
fn main_valve_working_position(definition: &VehicleDefinition, state: &VehicleState) -> Option<f64> {
    let brakes = &state.air.brakes;
    if state.cab.pullee_mode {
        // cut out for hauling, whatever the handle shows
        return None;
    }
    let can_be_cut_out = definition.brakes.available_modes.contains(OperatingModes::PS);
    if !can_be_cut_out || (state.cab.occupied != 0 && brakes.operating_mode != OperatingModes::PS) {
        // in the modes of the electropneumatic brake these two handles don't work the pipe before the emergency brake
        let electropneumatic = brakes.operating_mode.bits() >= OperatingModes::EP.bits()
            && brakes.handle.position(HandlePosition::Emergency) - 0.5 >= brakes.levers.handle_real
            && matches!(
                definition.brakes.handle,
                HandleKind::MHZ_EN57 | HandleKind::MHZ_K8P
            );
        return Some(if electropneumatic {
            0.0
        } else {
            main_valve_handle_position(state)
        });
    }
    in_emergency(state).then_some(brakes.levers.handle_real)
}

/// The lock of the brake pipe, and the driver's valve, which feeds it of the main pipe or lets it out (`UpdateMainValve`).
pub(super) fn update_main_valve(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let supply = main_valve_supply(definition, state);
    let cap = state.air.brakes.levers.handle_cap;
    state.air.brakes.handle.set_reductor(cap);
    let position = main_valve_working_position(definition, state);

    let air = &mut state.air;
    let brakes = &mut air.brakes;
    if let Some(position) = position {
        brakes.handle_flow = brakes.handle.step(&HandleInput {
            position,
            pipe: air.brake_pipe.pressure,
            supply,
            dt,
            train_pipe: brakes.equivalent_pipe_pressure,
        });
    }
    if brakes.handle_flow < 0.0 {
        if air.supply.main_reservoir_pressure > air.main_pipe.pressure {
            air.supply.compressed_volume += brakes.handle_flow / RESERVOIR_SHARE;
            air.main_pipe.reservoir.flow(brakes.handle_flow / 3.0);
        } else {
            air.main_pipe.reservoir.flow(brakes.handle_flow);
        }
    }
}

/// Whether something of this vehicle asks for the emergency brake, but for the alarm chain.
fn own_emergency(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let brakes = &state.air.brakes;
    let cab = &state.cab;
    let protection = &state.security.protection;
    let too_fast = definition.fiz.brakes.spring.drive_emergency_speed;
    // the emergency brake position of the controller counts only in the vehicle driven from, whatever the others show, and not where
    // it leaves the brake pipe charged
    let cab_master = cab.active == cab.occupied && cab.master;
    protection.radio_stop_state().is_braking()
        || (definition.fiz.control.eim_emergency && brakes.levers.independent >= 1.0)
        || (positions::is_emergency(definition, state)
            && !positions::in_emergency_loop(definition, state)
            && cab_master)
        || protection.security.is_braking()
        || protection.atp.demand().emergency_brake
        || (too_fast >= 0.0 && state.body.speed > too_fast && brakes.spring.active)
        || (cab.active == 0 && cab.inactive_actions.has(CabActions::EMERGENCY_BRAKE))
}

/// The emergency brake, which opens the brake pipe (`UpdateEmergencyValve`). A vehicle made ready to be hauled does it for
/// nothing of its own, only for the alarm chain, which a train which parted pulls too.
pub(super) fn update_emergency_valve(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let state = own.state;
    let open =
        state.air.brakes.alarm_chain || (own_emergency(own.definition, state) && !state.cab.pullee_mode);
    let flow = if open {
        pf(0.0, state.air.brake_pipe.pressure, EMERGENCY_BRAKE_AREA) * dt
    } else {
        0.0
    };
    state.air.brakes.emergency_valve.flow = flow;
    state.air.brakes.handle_flow += flow;
}

/// The mass or, for a definition without masses, the pressure the distributor weighs the load by.
fn weighed(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let config = &definition.fiz.brakes;
    if config.max_pressure_mass >= 2.0 {
        return state.body.mass.total - definition.fiz.body.rotating_mass;
    }
    let pressures = &config.max_cylinder_pressure;
    match state.air.brakes.load_setting {
        1 => pressures.tare,
        2 => pressures.medium,
        3 => pressures.loaded,
        4 => pressures.anti_slip,
        _ => pressures.local,
    }
}

/// The pressure of the independent brake for the distributor of an ET41 or ET42, whose units share it through the main pipe
/// and the control cable.
fn shared_independent_pressure(turn: &Turn<'_, '_>) -> f64 {
    let shares = |kind: TrainKind| matches!(kind, TrainKind::Et41 | TrainKind::Et42);
    let needed = Couplings::CONTROL.with(Couplings::MAIN_HOSE);
    let mut pressure = turn.state().air.brakes.independent_handle.control_pressure();
    if !shares(turn.definition().train_kind()) {
        return pressure;
    }
    for end in End::BOTH {
        if let Some(other) = turn.coupled(end)
            && shares(other.definition.train_kind())
            && turn.state().couplers[end].couplings.has(needed)
        {
            let theirs = other.state.air.brakes.independent_handle.control_pressure();
            pressure = max(theirs, pressure);
        }
    }
    pressure
}

/// Tells the distributor the pressure of the independent brake and the load, by its kind (`UpdateDistributorSettings`).
pub(super) fn update_distributor_settings(turn: &mut Turn<'_, '_>) {
    use DistributorKind as Kind;
    let kind = turn.definition().brakes.distributor;
    let independent = match kind {
        Kind::K | Kind::W => {
            // the pressure of one without an independent brake stays what it was
            (turn.definition().brakes.independent_handle != HandleKind::NoHandle)
                .then(|| turn.state().air.brakes.independent_handle.control_pressure())
        }
        Kind::LSt | Kind::EStED => Some(shared_independent_pressure(turn)),
        Kind::CV1_L_TR | Kind::ESt3AL2 | Kind::NESt3 | Kind::ESt4 | Kind::ESt3 | Kind::KE => {
            Some(turn.state().air.brakes.independent_handle.control_pressure())
        }
        _ => None,
    };
    let own = turn.own();
    let load = match kind {
        Kind::K
        | Kind::W
        | Kind::EStED
        | Kind::ESt3AL2
        | Kind::NESt3
        | Kind::ESt4
        | Kind::ESt3
        | Kind::KE => Some(weighed(own.definition, own.state)),
        Kind::EP1 | Kind::EP2 => Some(own.state.body.mass.total - own.definition.fiz.body.rotating_mass),
        _ => None,
    };
    let brakes = &mut own.state.air.brakes;
    // the two don't touch one another in any of the models, so one order does for all kinds
    if let Some(pressure) = independent {
        brakes.independent_cylinder_pressure = pressure;
        brakes.distributor.set_local_pressure(pressure);
    }
    if let Some(load) = load {
        brakes.distributor.weigh(load);
    }
}

/// The electropneumatic brake of the handles FVel6 and FVE408, passed along the unit (`UpdateEPBrake`).
pub(super) fn update_ep_brake(turn: &mut Turn<'_, '_>) {
    let own = turn.own();
    let state = own.state;
    let powered = ep_brake_control_powered(state);
    let brakes = &mut state.air.brakes;
    let force = if powered { brakes.handle.ep() } else { 0.0 };
    brakes.ep_force = force;
    let works = force <= 0.001 || state.electrics.low_voltage.power_110v;
    brakes.electrodynamic.unit_works = works;

    // the electrodynamic brake takes over from it
    let limits = &own.definition.fiz.brakes.emu_dynamic;
    let too_fast = limits.ep_max_speed > 0.001 && state.body.speed > limits.ep_max_speed;
    let enough_current =
        limits.ep_min_current > 0.001 && state.traction.motor_current.abs() > limits.ep_min_current;
    let intensity = if works && (too_fast || enough_current) {
        0.0
    } else {
        force
    };
    brakes.distributor.set_ep(intensity);

    let tuhex = &mut state.traction.tuhex;
    tuhex.stage = force as i32;
    tuhex.active = tuhex.stage > 0;
    let direction = f64::from(state.cab.active);
    send_ctrl_to_next(turn, WireCommand::Brake, force, direction, Couplings::CONTROL);
}
