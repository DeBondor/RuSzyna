// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/update.cpp (distributeInductionBraking), physics/consistbraking.cpp (Update, SetControl, SetIndependentPosition)
//! The brakes of a train of vehicles with induction motors, blended by the vehicle it is driven from:
//! [`rsz_brakes::ConsistBlending`] gets what it reads of the vehicles, and what it decides is set on them.

use rsz_brakes::consist::{
    BlendingSettings, BrakeRigging, HoldingBrake, LeadDoors, LeadInput, LeadSpringBrake, UnitInput,
    followed_position,
};
use rsz_brakes::flow::min;
use rsz_brakes::{FrictionPair, HandlePosition};
use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::{self, Couplings};

use crate::commands::relay::send_ctrl_to_next;
use crate::commands::wire::WireCommand;
use crate::controllers::{self, positions};
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::Side;
use crate::vehicle::Vehicle;

/// The most vehicles a train is searched for, should its couplings go round in a circle.
const LONGEST_TRAIN: usize = 300;

/// The vehicle joined with an end of another one by all these couplings, and its end there.
fn next(turn: &Turn<'_, '_>, id: VehicleId, end: End, couplings: Couplings) -> Option<(VehicleId, End)> {
    let coupler = &turn.other(id)?.state.couplers[end];
    let next = coupler.coupled.filter(|_| coupler.couplings.has(couplings))?;
    turn.other(next.vehicle)?;
    Some((next.vehicle, next.end))
}

/// The vehicles from one on, itself first, out of an end of it and on, as far as these couplings go. The second value is the
/// end of the last one the way goes on by.
pub(crate) fn line(
    turn: &Turn<'_, '_>,
    first: VehicleId,
    end: End,
    couplings: Couplings,
) -> (Vec<VehicleId>, End) {
    let mut vehicles = vec![first];
    let (mut here, mut out) = (first, end);
    while vehicles.len() < LONGEST_TRAIN
        && let Some((other, there)) = next(turn, here, out, couplings)
    {
        vehicles.push(other);
        (here, out) = (other, there.other());
    }
    (vehicles, out)
}

/// The vehicles which are braked together, joined by the control cable: from the end of the train at the occupied cab to the
/// other one.
fn consist(turn: &Turn<'_, '_>) -> Vec<VehicleId> {
    let ahead = if turn.state().cab.occupied < 0 {
        End::Rear
    } else {
        End::Front
    };
    let (vehicles, out) = line(turn, turn.id(), ahead, Couplings::CONTROL);
    let first = vehicles.last().copied().unwrap_or(turn.id());
    line(turn, first, out.other(), Couplings::CONTROL).0
}

/// The vehicle with the engine this one drives, looked for in its unit towards the rear and then towards the front
/// (`FindPowered`). None for a train without any.
fn powered(turn: &Turn<'_, '_>) -> Option<VehicleId> {
    let has_power = |id: &VehicleId| {
        turn.other(*id)
            .is_some_and(|vehicle| vehicle.definition().power() > 1.0)
    };
    let couplings = if turn.definition().is_multiple_unit() {
        Couplings::PERMANENT
    } else {
        Couplings::CONTROL
    };
    [End::Rear, End::Front].into_iter().find_map(|end| {
        line(turn, turn.id(), end, couplings)
            .0
            .into_iter()
            .find(has_power)
    })
}

/// A vehicle without an engine drives by the controller of the one it drives: takes over its position and its speed control.
fn follow_powered(turn: &mut Turn<'_, '_>) {
    if turn.definition().power() >= 1.0 {
        return;
    }
    let Some(owner) = powered(turn).and_then(|id| turn.other(id)) else {
        return;
    };
    let theirs = &owner.state.controllers;
    let (main, speed, active) = (
        theirs.main,
        theirs.speed_control.speed,
        theirs.speed_control.active,
    );
    let positions = owner.definition().fiz.control.main_positions;
    let own = turn.own();
    let controllers = &mut own.state.controllers;
    controllers.main = followed_position(main, positions, own.definition.fiz.control.main_positions);
    controllers.speed_control.speed = speed;
    controllers.speed_control.active = active;
}

/// A count of the definition, none for one under 0.
fn count(value: i32) -> u32 {
    u32::try_from(value).unwrap_or_default()
}

fn rigging(definition: &VehicleDefinition, state: &VehicleState) -> BrakeRigging {
    let brakes = &definition.fiz.brakes;
    BrakeRigging {
        pressure_to_force: brakes.pressure_to_force,
        max_pressure: brakes.max_cylinder_pressure.local,
        spring_force: brakes.cylinders.spring_force,
        lever_ratio: state.air.brakes.lever_ratio,
        slack_adjuster_force: brakes.cylinders.slack_adjuster_force,
        cylinder_count: count(brakes.cylinders.count),
        efficiency: brakes.cylinders.rigging_efficiency,
        axles: count(definition.fiz.wheels.axles),
        blocks_per_axle: count(brakes.blocks_per_axle),
    }
}

fn settings(blending: &fiz::Blending) -> BlendingSettings {
    BlendingSettings {
        max_speed: blending.max_speed,
        min_speed: blending.min_speed,
        reference_speed: blending.reference_speed,
        max_deceleration: blending.max_deceleration,
        ep_correction: blending.ep_correction,
        ep_correction_time: blending.ep_correction_time,
        min_ed_demand: blending.min_ed_demand,
        ed_force_factor: blending.ed_force_factor,
        ed_first_delay: blending.ed_first_delay,
        ed_next_delay: blending.ed_next_delay,
        ed_fade_rate: blending.ed_fade_rate,
        ed_fade_delay: blending.ed_fade_delay,
    }
}

/// What the blending reads of a vehicle of the train.
fn unit_input(definition: &VehicleDefinition, state: &VehicleState) -> UnitInput {
    let fiz = &definition.fiz;
    let base = state.air.brakes.distributor.base();
    let friction: FrictionPair = base.friction;
    let motor = state.traction.induction.as_ref();
    let drive = definition
        .drive(state.traction.supply_system)
        .map(|drive| &drive.braking);
    UnitInput {
        rigging: rigging(definition, state),
        friction,
        weather_factor: base.weather_factor,
        settings: settings(&fiz.brakes.blending),
        max_pressure_mass: fiz.brakes.max_pressure_mass,
        empty_mass: fiz.body.empty_mass,
        rotating_mass: fiz.body.rotating_mass,
        total_mass: state.body.mass.total,
        speed: state.body.speed,
        traxx_independent_brake: fiz.brakes.independent_traxx,
        ed_max_force: fiz.induction.braking.max_force,
        ed_full_speed: fiz.induction.braking.full_speed,
        powered_axles: count(state.controllers.disconnector.powered_axles),
        max_ep_deceleration: fiz.induction.braking.max_ep_deceleration,
        drive_ready: state.traction.main.line_breaker.closed
            && state.controllers.direction != 0
            && !drive.is_some_and(|drive| drive.off_in_emergency(state.air.brake_pipe.pressure)),
        ed_share: drive
            .zip(motor)
            .map_or(0.0, |(drive, motor)| drive.working_share(motor.inverter_ratio)),
        drive_force: motor.map_or(0.0, |motor| motor.state.max_force),
        full_drive_force: motor.map_or(0.0, |motor| motor.state.full_force),
        ep_correction_timer: state.air.brakes.blending.ep_correction_timer,
    }
}

fn unit_of(vehicle: &Vehicle) -> UnitInput {
    unit_input(vehicle.definition(), &vehicle.state)
}

/// Whether the motors give enough for the holding brake to let go without the train rolling back: [`HoldingBrake::release_force`]
/// times what the grade pulls all of it back with, a vehicle hauled among it too (`HoldsGrade`).
fn holds_grade(turn: &Turn<'_, '_>) -> bool {
    let release = turn.definition().fiz.brakes.holding.release_force;
    if release <= 0.0 {
        return true;
    }
    // a vehicle prepared for hauling has no direction of its own: the way each stands comes from the couplers
    let of = |vehicle: &Vehicle, way: f64| {
        let body = &vehicle.state.body;
        (
            vehicle.state.traction.force * way,
            -(body.mass.weight * body.shape.slope * way),
        )
    };
    let lead = turn.vehicle();
    let heading = f64::from(lead.state.controllers.direction_absolute);
    // the force of the motors on the wheels the way the train is to go, and what the grade pulls it back with [N]
    let (mut tractive, mut rollback) = of(lead, heading);
    for end in [End::Front, End::Rear] {
        let (mut here, mut ahead, mut way) = (turn.id(), end, heading);
        for _ in 0..LONGEST_TRAIN {
            let Some((id, joined)) = next(turn, here, ahead, Couplings::COUPLER) else {
                break;
            };
            if id == turn.id() {
                return tractive >= release * rollback; // a ring, all of it counted
            }
            let Some(vehicle) = turn.other(id) else {
                break;
            };
            if joined == ahead {
                way = -way; // turned the other way round
            }
            let (force, pull) = of(vehicle, way);
            tractive += force;
            rollback += pull;
            (here, ahead) = (id, joined.other());
        }
    }
    tractive >= release * rollback
}

/// What the blending reads of the vehicle the train is driven from.
fn lead_input(vehicle: &Vehicle) -> LeadInput {
    let (definition, state) = (vehicle.definition(), &vehicle.state);
    let config = &definition.fiz.brakes;
    let control = &definition.fiz.control;
    let controllers = &state.controllers;
    let brakes = &state.air.brakes;
    let doors = &state.doors.sides;
    let sides = [&doors[Side::Left], &doors[Side::Right]];
    LeadInput {
        unit: unit_of(vehicle),
        controller: controllers.integrated.demand,
        speed_control: controllers.speed_control.limit,
        ai_driving: !state.driver.is_some_and(|driver| driver.person),
        local_brake: controllers.integrated.local_brake,
        ed_lever: config.dynamic.split_from_pneumatic,
        independent_position: brakes.levers.independent,
        controller_in_emergency: positions::in_emergency_loop(definition, state),
        available_delays: definition.brakes.available_delays,
        delay: brakes.delay_setting,
        rapid_ratio: config.rapid_ratio,
        handle: definition.brakes.handle,
        operating_mode: brakes.operating_mode,
        ep_fuse: brakes.ep_fuse,
        handle_in_emergency: f64::from(brakes.levers.handle)
            == brakes.handle.position(HandlePosition::Emergency),
        emergency_valve_flow: brakes.emergency_valve.flow,
        cylinder_pressure_gain: definition.fiz.induction.braking.cylinder_pressure_gain,
        ed_full_speed: definition.fiz.induction.braking.full_speed,
        force_share_control: control.shunt_in_series,
        electrodynamic_pressure: brakes.distributor.electrodynamic_pressure(),
        cylinder_pressure: brakes.cylinder_pressure,
        doors: LeadDoors {
            closed: sides.map(|side| side.closed),
            permit_needed: definition.fiz.doors.permit_needed,
            permitted: sides.map(|side| side.open_permit),
        },
        spring_brake: LeadSpringBrake {
            active: brakes.spring.active,
            replaces_holding: config.spring.releases_parking,
            replaces_holding_with_open_door: config.spring.releases_parking_with_door_open,
        },
        holding_brake: HoldingBrake {
            deceleration: config.holding.deceleration,
            release_delay: config.holding.release_delay,
            release_timer: brakes.holding_release_timer,
            speed: config.holding.speed,
            release_force: config.holding.release_force,
        },
        rolls_back: false,
        shunt_mode: controllers.shunt_mode,
        shunt_mode_allowed: controllers.shunt_mode_allowed,
        ed_delay_timer: brakes.blending.ed_delay_timer,
    }
}

/// The blending of the electrodynamic and the electropneumatic brakes of a train of induction motor vehicles, once a frame for
/// the vehicle driven from (`distributeInductionBraking`). It works its integrated controller too.
///
/// The most deceleration the driver goes by (`SetMedAmax`) stays in
/// [`super::state::BrakeState::consist_blending`]: see [`rsz_brakes::ConsistBlending::figures`].
pub fn distribute_induction_braking(turn: &mut Turn<'_, '_>, dt: f64) {
    let consist = consist(turn);
    follow_powered(turn);
    controllers::check_eimic(turn, dt);
    controllers::check_speed_ctrl(turn, dt);
    let controllers = &mut turn.state_mut().controllers;
    controllers.integrated.effective = min(controllers.integrated.demand, controllers.speed_control.limit);

    let lead = LeadInput {
        rolls_back: !holds_grade(turn),
        ..lead_input(turn.vehicle())
    };
    // the others are told only what they are to drive with, which the blending doesn't read
    let units: Vec<UnitInput> = consist
        .iter()
        .filter_map(|id| turn.other(*id))
        .map(unit_of)
        .collect();
    let mut outputs = Vec::with_capacity(units.len());
    let mut blending = std::mem::take(&mut turn.state_mut().air.brakes.consist_blending);
    let decided = blending.update(&lead, &units, dt, &mut outputs);

    let state = turn.state_mut();
    state.air.brakes.consist_blending = blending;
    state.air.brakes.holding_release_timer = decided.holding_timer;
    state.air.brakes.blending.ed_delay_timer = decided.ed_delay_timer;
    let direction = f64::from(state.cab.active);
    send_ctrl_to_next(
        turn,
        WireCommand::IntegratedController,
        decided.consist_power,
        direction,
        Couplings::CONTROL,
    );

    for (id, output) in consist.iter().zip(&outputs) {
        turn.on(*id, |unit| {
            let state = unit.state_mut();
            state.controllers.analog = output.ed_position;
            state.controllers.shunt_mode = decided.shunt_mode;
            state.controllers.shunt_mode_allowed = decided.shunt_mode_allowed;
            state.air.brakes.holding_traction_limit = decided.traction_limit;
            state.air.brakes.blending.set_fading(decided.ed_fading);
            if let Some(local_brake) = output.local_brake {
                state.controllers.integrated.local_brake = local_brake;
            }
            state.air.brakes.levers.independent_eim = output.ep_position;
            state.air.brakes.blending.ep_correction_timer = output.ep_correction_timer;
        });
    }
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::fiz::FizDef;

    use super::*;
    use crate::rig::{Rig, wagon};
    use crate::vehicle::Placement;

    /// A consist of a vehicle driven, going towards its front, and a heavier one behind it, which may be turned round.
    fn pair(release: f64, turned: bool, joined: bool) -> (Rig, [VehicleId; 2]) {
        let mut rig = Rig::new();
        let mut put = |name: &str, change: &dyn Fn(&mut FizDef), turned: bool| {
            let mut fiz = wagon();
            change(&mut fiz);
            let definition = VehicleDefinition::new(name, fiz).expect("a wagon");
            rig.add(name, definition, &Placement::default(), 0.0, turned)
        };
        let lead = put("lead", &|fiz| fiz.brakes.holding.release_force = release, false);
        let hauled = put("hauled", &|fiz| fiz.body.empty_mass *= 2.0, turned);
        if joined {
            assert!(rig.join_last(Couplings::COUPLER));
        }
        for id in [lead, hauled] {
            let body = &mut rig.vehicle_mut(id).state.body;
            body.mass.weight = body.mass.total * 9.81;
        }
        rig.vehicle_mut(lead).state.controllers.direction_absolute = 1;
        assert_eq!(rig.state(hauled).controllers.direction_absolute, 0);
        (rig, [lead, hauled])
    }

    /// The cases of tests/unit/test_consist_braking.cpp: no force of the motors, and a grade under each of the two.
    #[test]
    fn the_pull_of_the_grade_is_that_on_the_whole_train() {
        for (release, turned, joined, slopes, wanted) in [
            // uphill, downhill, and the other one not coupled yet
            (1.1, false, false, [-0.02, 0.0], false),
            (1.1, false, false, [0.02, 0.0], true),
            (1.1, false, false, [0.02, -0.02], true),
            // the same way round: the same sign of the grade
            (1.1, false, true, [0.0, -0.02], false),
            (1.1, false, true, [0.02, -0.02], false),
            (1.1, false, true, [-0.02, 0.04], true),
            // the other way round
            (1.1, true, true, [0.0, 0.02], false),
            (1.1, true, true, [0.0, -0.02], true),
            // no key, no waiting
            (0.0, true, true, [-0.02, 0.02], true),
        ] {
            let (mut rig, ids) = pair(release, turned, joined);
            for (id, slope) in ids.into_iter().zip(slopes) {
                rig.vehicle_mut(id).state.body.shape.slope = slope;
            }
            let holds = rig.fleet.with_turn(ids[0], |turn| holds_grade(turn));
            assert_eq!(holds, Some(wanted), "{release}, {turned}, {joined}, {slopes:?}");
        }
    }
}
