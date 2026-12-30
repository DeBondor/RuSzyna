// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (drivingaid_panel::update)
//! The numbers of the driving aid beyond those every driver sees: the signal ahead, the gradient, the current, the vehicle ahead, the
//! alarms.

use rsz_ai::scene::SignId;
use rsz_ai::table::{PointFlags, Source, SpeedPoint};
use rsz_ai::{Driver, Orders};
use rsz_core::glam::DVec3;
use rsz_core::{VehicleId, math};
use rsz_input::DeskTime;
use rsz_map::Aspect;
use rsz_sim::Simulation;

/// Gradients under this aren't shown, per mille: a quarter of a per cent, as in the original.
const LEVEL: f64 = 2.5;
/// A vehicle ahead farther than this isn't told of, metres. The original tells of it from 75 m on, which is late for whoever drives
/// up to a train to couple.
const AHEAD: f64 = 300.0;

/// The next signal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SignalAhead {
    /// How far it is, metres.
    pub distance: f64,
    /// What it shows.
    pub aspect: Aspect,
}

/// The numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AidFacts {
    /// Climbing along the way of the train, per mille. Nothing where it is level.
    pub grade: Option<f64>,
    /// The next signal.
    pub signal: Option<SignalAhead>,
    /// How far the next vehicle on the way is, metres.
    pub obstacle: Option<f64>,
    /// Seconds the passengers or the load still need.
    pub exchange: Option<f64>,
    /// The voltage of the wire, volts, in a vehicle which takes it.
    pub voltage: Option<f64>,
    /// The current of the motors, amperes.
    pub current: Option<f64>,
    /// The voltage of the battery, volts.
    pub battery: f64,
    /// What the engine pulls with, kilonewtons; negative: it brakes.
    pub force: Option<f64>,
    /// How hard the electrodynamic brake is asked to brake, per cent.
    pub dynamic_brake: Option<i32>,
    /// The wheels slip.
    pub slips: bool,
    /// The speed is held by the vehicle itself.
    pub holds_speed: bool,
    /// The vigilance device waits for an answer.
    pub vigilance: bool,
    /// So does the cab signal, SHP.
    pub cab_signal: bool,
    /// One of the two brakes the train already.
    pub braked: bool,
}

/// The first of these places a driver with these orders minds the signal of. The signals for shunting don't concern a train on the line:
/// their blue light isn't for it.
fn first_signal(points: &[SpeedPoint], orders: Orders) -> Option<&SpeedPoint> {
    let kinds = PointFlags::SIGNAL.with(PointFlags::SHUNT_SIGNAL);
    let is_train = orders.any(Orders::OBEY_TRAIN);
    let ahead = |point: &&SpeedPoint| {
        let counts = point.flags.any(kinds) && (!is_train || point.is_signal_for(orders));
        counts && point.distance >= 0.0
    };
    let ahead = points.iter().filter(ahead);
    ahead.min_by(|a, b| a.distance.total_cmp(&b.distance))
}

/// The first signal ahead a driver minds.
fn signal(simulation: &Simulation, driver: &Driver) -> Option<SignalAhead> {
    let point = first_signal(&driver.table.points, driver.assignment.list.current())?;
    let Some(Source::Event(SignId::Event(event))) = point.source else {
        return None;
    };
    let sign = simulation.events().sign(event)?;
    Some(SignalAhead {
        // to the metre, so that a standing train has the same facts from look to look
        distance: point.distance.round(),
        aspect: Aspect::of(sign.command, sign.values),
    })
}

/// How a track climbs under a vehicle, per mille, seen the way of its reverser.
fn grade(front: DVec3, direction: i32) -> Option<f64> {
    let flat = math::hypot(front.x, front.z).max(1e-6);
    let climb = 1000.0 * front.y / flat * if direction < 0 { -1.0 } else { 1.0 };
    (climb.abs() >= LEVEL).then(|| (climb * 10.0).round() / 10.0)
}

/// The facts for the driver of a vehicle.
pub fn aid(simulation: &Simulation, vehicle: VehicleId) -> Option<AidFacts> {
    let fleet = simulation.vehicles().fleet();
    let own = fleet.vehicle(vehicle)?;
    let state = &own.state;
    let cab = &simulation.desks().get(vehicle)?.cab;
    let desk = cab.desk_state(fleet, DeskTime::default(), false);
    let driver = simulation.driver(vehicle);
    // the engine may be in another vehicle of a unit
    let engine = driver
        .and_then(|driver| fleet.vehicle(driver.controlling))
        .unwrap_or(own);
    let is_electric = engine.definition().has_collectors() || desk.hv_voltage > 0.0;
    let has_engine = engine.definition().power() > 0.0;
    let security = &state.security.protection.security;
    let obstacle = driver.map(|driver| &driver.obstacle).filter(|obstacle| {
        let known = obstacle.vehicle.is_some();
        known && obstacle.distance.abs() <= AHEAD
    });
    let exchange = simulation.vehicles().train_exchange_time(vehicle);
    Some(AidFacts {
        grade: super::front_of(simulation, vehicle)
            .and_then(|front| grade(front, state.controllers.direction_absolute)),
        signal: driver.and_then(|driver| signal(simulation, driver)),
        obstacle: obstacle.map(|obstacle| (obstacle.distance.abs() * 10.0).round() / 10.0),
        exchange: (exchange > 0.0).then(|| f64::from(exchange).ceil()),
        voltage: is_electric.then_some(desk.hv_voltage),
        current: has_engine.then_some(engine.state.traction.motor_current),
        battery: desk.lv_voltage,
        force: has_engine.then(|| engine.state.traction.force / 1000.0),
        dynamic_brake: cab.driving_aid(fleet).and_then(|aid| aid.dynamic_brake),
        slips: state.body.wheels.slipping || engine.state.body.wheels.slipping,
        holds_speed: state.controllers.speed_control.active,
        vigilance: security.is_vigilance_blinking(),
        cab_signal: security.is_cab_signal_lit(),
        braked: security.is_braking()
            || state.security.protection.atp.demand().emergency_brake
            || state.security.protection.atp.demand().service_brake,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_train_minds_no_signals_for_shunting() {
        let point = |distance: f64, flags: PointFlags| SpeedPoint {
            distance,
            flags,
            ..SpeedPoint::default()
        };
        let points = [
            point(-20.0, PointFlags::SIGNAL),
            point(900.0, PointFlags::SIGNAL),
            point(77.0, PointFlags::SHUNT_SIGNAL),
        ];
        let first = |orders| first_signal(&points, orders).map(|point| point.distance);
        assert_eq!(first(Orders::OBEY_TRAIN), Some(900.0));
        assert_eq!(first(Orders::SHUNT), Some(77.0));
        assert_eq!(first(Orders::WAIT), Some(77.0));
        assert_eq!(first_signal(&points[2..], Orders::OBEY_TRAIN), None);
    }

    #[test]
    fn a_climb_is_one_the_way_the_train_goes() {
        let up = DVec3::new(0.0, 0.01, 1.0);
        assert_eq!(grade(up, 1), Some(10.0));
        assert_eq!(grade(up, -1), Some(-10.0));
        // without a direction it is that of the vehicle, and a quarter of a per cent is level
        assert_eq!(grade(up, 0), Some(10.0));
        assert_eq!(grade(DVec3::new(0.0, 0.002, 1.0), 1), None);
        assert!(grade(DVec3::Y, 1).is_some_and(f64::is_finite));
    }
}
