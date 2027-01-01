// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/blackboxrecorder.cpp (write_cab, devices_of)
//! A look at the train of the player, for the black box.

use rsz_ai::{Driver, Orders};
use rsz_core::{End, VehicleId};
use rsz_physics::VehicleState;
use rsz_physics::types::Side;
use rsz_record::blackbox::{
    CabDevices, CabFlags, CabSample, ComputerReference, Engine, Lights, Movement, SecurityFlags,
};
use rsz_vehicle_def::fiz::EngineKind;

use super::{driver_of, seen};
use crate::sim::desks::Desks;
use crate::sim::railway::Railway;

fn small(value: i32) -> i8 {
    value.clamp(i32::from(i8::MIN), i32::from(i8::MAX)) as i8
}

/// A look at the train a player drives.
pub(super) fn sample(rail: &Railway, desks: &Desks, id: VehicleId) -> Option<CabSample> {
    let (vehicle, occupied) = seen(rail, id)?;
    let leader = rail.vehicles.driver_in_charge(id).unwrap_or(id);
    let owner = rail.drivers.get(leader).or_else(|| rail.drivers.get(id));
    let controlling_id = owner.map_or(id, |owner| owner.controlling);
    let (engine, controlling) = seen(rail, controlling_id).unwrap_or((vehicle, occupied));
    let powered_id = rail.vehicles.find_powered(id);
    let powered = seen(rail, powered_id);
    let train = rail
        .vehicles
        .train(id, End::Front, rsz_vehicle_def::fiz::Couplings::COUPLER);
    let ends = {
        // the head is where the driver of the train goes to
        let mut ends = [train.first().copied(), train.last().copied()];
        if !vehicle.state.along {
            ends.reverse();
        }
        ends.map(|end| end.map_or(id, |(id, _)| id))
    };
    let outward = |of: VehicleId, head: bool| {
        let own = rail.vehicles.vehicle(of);
        let along = own.is_none_or(|own| own.state.along);
        if head == along { End::Front } else { End::Rear }
    };
    let lit = |of: VehicleId, head: bool| {
        seen(rail, of).map_or(Lights(0), |(_, state)| {
            Lights(state.electrics.lights.lit[outward(of, head)].0)
        })
    };
    let equipped = |of: VehicleId, head: bool| {
        rail.vehicles
            .vehicle(of)
            .map_or(Lights(0), |own| Lights(own.stock.look.lamps(outward(of, head)).0))
    };
    let mut sample = CabSample::new(0.0, rsz_record::blackbox::VehicleNo::MIN);
    sample.position = vehicle.state.frame.position;
    sample.speed_kmh = (occupied.body.velocity * 3.6) as f32;
    if let Some((own, state)) = powered {
        let same_way = if own.state.along == vehicle.state.along {
            1.0
        } else {
            -1.0
        };
        let diameter = f64::from(own.stock.definition.fiz.wheels.diameter);
        let turns = state.body.wheels.revolutions;
        sample.wheel_speed_kmh = (same_way * std::f64::consts::PI * diameter * turns * 3.6) as f32;
    }
    // of the occupied one, as the speed: the one with the motors may face the other way
    sample.acceleration = occupied.body.acceleration as f32;
    sample.lateral_acceleration = occupied.body.lateral as f32;
    if let Some(owner) = owner {
        let orders = owner.assignment.list.current();
        sample.movement = if orders.any(Orders::OBEY_TRAIN) {
            Movement::Train
        } else if orders.any(Orders::SHUNT.with(Orders::LOOSE_SHUNT).with(Orders::CONNECT)) {
            Movement::Shunting
        } else {
            Movement::Idle
        };
    }
    sample.odometer_km = occupied.body.distance as f32;
    sample.driver = driver_of(rail, id);
    // only the train protection of the vehicle driven from is on
    let security = &occupied.security.protection.security;
    let outputs = &occupied.security.outputs;
    sample.flags = CabFlags(all_of(&[
        (true, CabFlags::IN_CAB.0),
        (
            owner.is_some_and(|owner| owner.flags.active),
            CabFlags::COMPUTER_VALID.0,
        ),
        (security.is_blinking(), CabFlags::ALERTER_BLINKING.0),
        (security.is_beeping(), CabFlags::ALERTER_BEEPING.0),
        (controlling.body.wheels.slipping, CabFlags::WHEEL_SLIP.0),
        (
            occupied.security.protection.radio_stop_state().is_braking(),
            CabFlags::RADIO_STOP.0,
        ),
        (occupied.air.brakes.alarm_chain, CabFlags::ALARM_CHAIN.0),
    ]));
    sample.security = SecurityFlags(all_of(&[
        (security.is_vigilance_blinking(), SecurityFlags::VIGILANCE.0),
        (outputs.cab_signal_lamp, SecurityFlags::CAB_SIGNAL.0),
        (security.is_beeping(), SecurityFlags::VIGILANCE_BEEPING.0),
        (
            security.is_cab_signal_beeping(),
            SecurityFlags::CAB_SIGNAL_BEEPING.0,
        ),
        (security.is_braking(), SecurityFlags::BRAKING.0),
    ]));
    sample.main_controller = small(controlling.controllers.main);
    sample.secondary_controller = small(controlling.controllers.second);
    sample.reverser = small(controlling.controllers.direction);
    let brakes = &occupied.air.brakes;
    sample.train_brake = brakes.levers.handle_smooth as f32;
    sample.local_brake = brakes.levers.independent as f32;
    sample.brake_cylinder = brakes.cylinder_pressure as f32;
    sample.brake_pipe = occupied.air.brake_pipe.pressure as f32;
    sample.motor_current = controlling.traction.motor_current as f32;
    sample.devices = devices_of(occupied, controlling);
    sample.main_reservoir = controlling.air.supply.main_reservoir_pressure as f32;
    sample.voltage = controlling.traction.engine_voltage as f32;
    sample.engine_rpm = (controlling.traction.revolutions.abs() * 60.0) as f32;
    (sample.lights_head, sample.lights_tail) = (lit(ends[0], true), lit(ends[1], false));
    (sample.equipped_head, sample.equipped_tail) = (equipped(ends[0], true), equipped(ends[1], false));
    sample.cab = small(occupied.cab.occupied);
    sample.engine = match engine.stock.definition.fiz.engine.kind {
        EngineKind::ElectricSeriesMotor => Engine::Electric,
        EngineKind::ElectricInductionMotor => Engine::ElectricInduction,
        EngineKind::DieselEngine => Engine::Diesel,
        EngineKind::DieselElectric => Engine::DieselElectric,
        EngineKind::SteamEngine => Engine::Steam,
        _ => Engine::None,
    };
    sample.brake_delay = brakes.delay_setting.bits();
    let channel = desks.get(id).map_or(1, |desk| desk.cab.radio_channel());
    sample.radio_channel = channel.clamp(0, 255) as u8;
    sample.driver_valve = brakes.handle.control_pressure() as f32;
    sample.feed_pipe = occupied.air.main_pipe.pressure as f32;
    let diesel = &controlling.diesel;
    sample.oil_pressure = diesel.oil_pump.pressure;
    sample.water_temperature = diesel.heat.water_temperature;
    sample.oil_temperature = diesel.heat.oil_temperature;
    sample.engine_temperature = diesel.heat.engine_temperature;
    sample.speed_control_kmh = controlling.controllers.speed_control.desired_speed as f32;
    sample.engine_power = controlling.traction.engine_power as f32;
    sample.hand_brake = small(brakes.levers.hand_brake);
    sample.brake_mode = brakes.operating_mode.bits();
    sample.horn = occupied.cab.horns.0;
    sample.integrated_controller = controlling.controllers.integrated.demand as f32;
    sample.clutch = diesel.engine.clutch as f32;
    sample.converter_fill = diesel.converter.fill as f32;
    sample.train_brake_cylinder = train
        .iter()
        .filter_map(|(id, _)| seen(rail, *id))
        .map(|(_, state)| state.air.brakes.cylinder_pressure as f32)
        .fold(sample.brake_cylinder, f32::max);
    if let Some(owner) = owner.filter(|owner| owner.flags.active) {
        sample.computer = computer(owner, occupied);
    }
    Some(sample)
}

/// What the computer would do ([`Driver::reference`], which wants the whole world around it).
fn computer(owner: &Driver, occupied: &VehicleState) -> ComputerReference {
    let (limit, distance) = owner.next_speed_limit();
    let is_new = limit != owner.speeds.desired as i32;
    let timetable = owner.service.run.max_speed;
    let track = occupied.body.track.max_speed;
    ComputerReference {
        target_kmh: owner.speeds.desired as f32,
        next_limit_kmh: is_new.then_some(limit as f32),
        next_limit_distance: is_new.then_some(distance as f32),
        acceleration: owner.speeds.acceleration as f32,
        braking_distance: owner.braking.distance as f32,
        timetable_limit_kmh: (timetable > 0.0).then_some(timetable as f32),
        track_limit_kmh: (track >= 0.0).then_some(track as f32),
    }
}

/// The bits of all which are so.
fn all_of<T: Copy + Default + std::ops::BitOr<Output = T>>(bits: &[(bool, T)]) -> T {
    let set = bits.iter().filter(|(is_so, _)| *is_so);
    set.fold(T::default(), |all, (_, bit)| all | *bit)
}

/// The switches of the train: those of the vehicle of the player, and those of the one with the motors.
fn devices_of(occupied: &VehicleState, controlling: &VehicleState) -> CabDevices {
    use CabDevices as D;
    let electrics = &controlling.electrics;
    let main = &controlling.traction.main;
    let doors = &occupied.doors;
    let (left, right) = (&doors.sides[Side::Left], &doors.sides[Side::Right]);
    let blowers = &controlling.traction.blowers;
    let battery = occupied.electrics.low_voltage.battery_on || electrics.low_voltage.battery_on;
    let speed_control = controlling.controllers.speed_control.active;
    CabDevices(all_of(&[
        (battery, D::BATTERY.0),
        (main.line_breaker.closed, D::MAIN_BREAKER.0),
        (electrics.pantographs[End::Front].active, D::PANTOGRAPH_FRONT.0),
        (electrics.pantographs[End::Rear].active, D::PANTOGRAPH_REAR.0),
        (electrics.converter.running, D::CONVERTER.0),
        (controlling.air.supply.compressor.running, D::COMPRESSOR.0),
        (main.contactors.closed, D::LINE_CONTACTORS.0),
        (controlling.traction.fuse_blown, D::OVERLOAD_RELAY.0),
        (controlling.body.sand.dosing, D::SANDING.0),
        (!occupied.cab.horns.is_none(), D::HORN.0),
        (!left.closed, D::DOORS_LEFT.0),
        (!right.closed, D::DOORS_RIGHT.0),
        (occupied.cab.radio, D::RADIO.0),
        (electrics.heating.on, D::HEATING.0),
        (occupied.air.brakes.spring.active, D::SPRING_BRAKE.0),
        (controlling.controllers.shunt_mode, D::SHUNT_MODE.0),
        (occupied.cab.departure_signal, D::DEPARTURE_SIGNAL.0),
        (left.open_permit, D::DOOR_PERMIT_LEFT.0),
        (right.open_permit, D::DOOR_PERMIT_RIGHT.0),
        (doors.step_enabled, D::DOOR_STEP.0),
        (doors.lock_enabled, D::DOOR_LOCK.0),
        (doors.locked, D::DOORS_LOCKED.0),
        (
            occupied.air.brakes.distributor.base().releaser(),
            D::BRAKE_RELEASER.0,
        ),
        (controlling.diesel.fuel_pump.active, D::FUEL_PUMP.0),
        (controlling.diesel.oil_pump.active, D::OIL_PUMP.0),
        (
            blowers[End::Front].active || blowers[End::Rear].active,
            D::MOTOR_BLOWERS.0,
        ),
        (controlling.diesel.heat.engine_is_hot, D::ENGINE_HOT.0),
        (speed_control, D::SPEED_CONTROL.0),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_add_up() {
        assert_eq!(all_of(&[(true, 1_u8), (false, 2), (true, 4)]), 5);
        assert_eq!(all_of::<u32>(&[]), 0);
        assert_eq!((small(300), small(-300), small(7)), (127, -128, 7));
    }
}
