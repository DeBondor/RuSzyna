// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_ed74.cpp
//! The ED74 (Pesa 16WEk) the newer original proposes (`docs/ed74_v1`), with the two parts it needs which nothing had: the emergency
//! brake position of the universal controller and the most power of the whole train.

use std::sync::Arc;

use rsz_brakes::HandlePosition;
use rsz_core::End;
use rsz_physics::controllers::positions;
use rsz_physics::couplers::state::Coupled;
use rsz_physics::types::Scope;
use rsz_physics::{VehicleCommand as C, VehicleDefinition};
use rsz_vehicle_def::fiz::{Couplings, FizDef, UniversalEmergency};

use crate::common::{WIRE, attend, start_up, state};
use crate::driven::Driven;
use crate::support::proposed;
use crate::train::{FULL_COUPLING, HOOK_AND_BRAKE_HOSE, Train, assert_near, changed};

// the positions of the controller: R, BP, V, J, S of the driver's manual
const EMERGENCY: i32 = 0;
const BRAKE_MORE: i32 = 1;
const NEUTRAL: i32 = 2;
const HOLD: i32 = 3;
const DRIVE_MORE: i32 = 4;

const MOTOR_CAR: &str = "ed74_v1/310b";
const TRAILER: &str = "ed74_v1/411b";

/// A car of it with its definition changed.
fn car(path: &str, change: impl Fn(&mut FizDef)) -> Option<Arc<VehicleDefinition>> {
    let mut fiz = proposed(path)?.fiz.clone();
    change(&mut fiz);
    Some(VehicleDefinition::new(path, fiz).expect("a whole definition"))
}

/// Units of four cars in multiple, driven from the front one, with the brakes let go.
struct Units(Driven);

impl Units {
    fn new(count: usize) -> Option<Self> {
        Self::with(count, |_, _| {})
    }

    /// The same with the definition of each car changed.
    fn with(count: usize, change: impl Fn(usize, &mut FizDef)) -> Option<Self> {
        let multiple = HOOK_AND_BRAKE_HOSE
            .with(Couplings::MAIN_HOSE)
            .with(Couplings::CONTROL);
        let mut train = Train::new();
        train.rig.voltage = WIRE;
        train.rig.track.friction = 0.3;
        for unit in 0..count {
            for (index, path) in [MOTOR_CAR, TRAILER, TRAILER, MOTOR_CAR].into_iter().enumerate() {
                let between = index == 0 && unit > 0;
                let couplings = if between { multiple } else { FULL_COUPLING };
                let place = unit * 4 + index;
                let definition = car(path, |fiz| change(place, fiz))?;
                train.add(definition, i32::from(place == 0), couplings, 0.0);
            }
        }
        let mut units = Self(Driven {
            train,
            lead: 0,
            engine: 0,
            pantographs: 0,
        });
        start_up(&mut units.0);
        units.0.forward();
        units.0.release_brakes();
        // the start leaves it at the lowest position, the emergency brake
        units.controller(HOLD);
        // a train of three takes its time to charge; it moves, as the holding brake keeps a standing one
        for _ in 0..300 {
            if units.released() {
                break;
            }
            units.run_at(30.0, 1.0);
        }
        assert!(units.released(), "the brakes don't let go");
        Some(units)
    }

    fn cars(&self) -> usize {
        self.0.train.ids.len()
    }

    fn released(&self) -> bool {
        (0..self.cars()).all(|car| self.cylinders(car) < 0.15 && self.0.train.pipe(car) > 4.8)
    }

    fn cylinders(&self, car: usize) -> f64 {
        self.0.train.state(car).air.brakes.cylinder_pressure
    }

    fn controller(&mut self, position: i32) {
        self.0.cab(C::SetMainCtrlPos { position });
        assert_eq!(state(&self.0).controllers.main, position);
    }

    /// So many seconds with the speed held \[km/h\], as on a test stand.
    fn run_at(&mut self, speed: f64, seconds: f64) {
        for _ in 0..(seconds * 10.0).round() as u32 {
            self.0.train.rig.push(speed / 3.6);
            for car in 0..self.cars() {
                self.0.train.vehicle_mut(car).state.body.speed = speed;
            }
            attend(&mut self.0);
            for _ in 0..10 {
                self.0.train.step();
            }
        }
    }

    /// At the wheels of a car \[kN\].
    fn force(&self, car: usize) -> f64 {
        self.0.train.state(car).traction.force / 1000.0
    }

    fn whole_force(&self) -> f64 {
        (0..self.cars()).map(|car| self.force(car)).sum()
    }

    /// What a car takes from the wire \[kW\].
    fn line_power(&self, car: usize) -> f64 {
        let traction = &self.0.train.state(car).traction;
        traction.total_current * traction.engine_voltage / 1000.0
    }

    fn whole_line_power(&self) -> f64 {
        (0..self.cars()).map(|car| self.line_power(car)).sum()
    }

    /// What the motors are to give \[kN\].
    fn motors(&self) -> f64 {
        (0..self.cars())
            .filter_map(|car| self.0.train.state(car).traction.induction.as_ref())
            .map(|motor| motor.state.max_force)
            .sum()
    }

    /// What the friction brakes give \[kN\].
    fn friction(&self) -> f64 {
        (0..self.cars())
            .map(|car| self.0.train.state(car).body.forces.braking.abs() / 1000.0)
            .sum()
    }

    fn demand(&self) -> f64 {
        state(&self.0).controllers.integrated.demand
    }

    /// Full power at 60 km/h.
    fn full_power(&mut self) {
        self.controller(DRIVE_MORE);
        self.run_at(60.0, 15.0);
        assert_near(self.demand(), 1.0, 1e-9);
    }
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn one_unit_pulls_as_in_its_documentation() {
    let Some(mut unit) = Units::new(1) else { return };
    unit.controller(DRIVE_MORE);
    unit.run_at(20.0, 15.0);
    // the force of the unit \[kN\] at the speed \[km/h\]
    for (speed, force) in [
        (20.0, 203.05),
        (40.0, 203.05),
        (60.0, 153.93),
        (80.0, 115.28),
        (98.5, 93.55),
        (120.0, 62.97),
        (140.0, 45.45),
        (160.0, 35.66),
    ] {
        unit.run_at(speed, 5.0);
        assert_near(unit.whole_force(), force, 0.04);
    }
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn the_train_takes_no_more_from_the_line_whatever_its_length() {
    // a single unit is under the limit, the others share it out
    for (count, force) in [(1, 153.4), (2, 96.6), (3, 59.8)] {
        let Some(mut units) = Units::new(count) else {
            return;
        };
        units.full_power();
        assert_near(units.whole_force() / count as f64, force, 0.03);
        if count > 1 {
            assert_near(units.whole_line_power(), 4000.0, 0.02);
        }
        for car in (0..units.cars()).filter(|car| car % 4 == 0 || car % 4 == 3) {
            assert_near(units.force(car), 0.5 * force, 0.03);
        }
        // the start isn't limited
        units.run_at(10.0, 5.0);
        assert_near(units.whole_force() / count as f64, 203.1, 0.02);
    }
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn the_power_of_the_inverters_cut_out_goes_to_the_others() {
    let Some(mut units) = Units::new(3) else { return };
    units.full_power();
    assert_near(units.force(0), 29.9, 0.03);
    let cut_out = |units: &mut Units, car: usize, inverter: usize| {
        let motor = &mut units.0.train.vehicle_mut(car).state.traction.induction;
        motor.as_mut().expect("induction motors").inverters[inverter].switched_on = false;
    };
    // the whole last unit: the two others share what is left, which its auxiliaries still take a part of
    for car in [8, 11] {
        cut_out(&mut units, car, 0);
        cut_out(&mut units, car, 1);
    }
    units.run_at(60.0, 5.0);
    assert!(units.force(8).abs() < 1e-9);
    assert_near(units.force(0), 44.8, 0.03);
    assert_near(units.whole_line_power(), 4000.0, 0.02);

    // and one of the two of the first car: half of what the others give, and the train still takes the same
    cut_out(&mut units, 0, 0);
    units.run_at(60.0, 5.0);
    assert!(units.force(3) > 1.1 * 44.8);
    assert_near(units.force(0) / units.force(3), 0.5, 0.1);
    assert_near(units.whole_line_power(), 4000.0, 0.02);
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn a_unit_with_its_line_breaker_open_takes_nothing_of_the_power_of_the_train() {
    let Some(mut units) = Units::new(3) else { return };
    units.full_power();
    for car in [8, 11] {
        let scope = Scope::Local;
        units.0.train.command(car, C::MainSwitch { on: false, scope });
    }
    units.run_at(60.0, 5.0);
    assert!(!units.0.train.state(8).traction.main.line_breaker.closed);
    assert_near(units.force(0), 48.3, 0.03); // as in a train of two
    assert_near(units.whole_line_power(), 4000.0, 0.02);
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn the_lowest_limit_of_the_train_counts_and_a_vehicle_without_one_is_outside() {
    let limited = |limit: f64| {
        // the first car of the middle unit
        let mut units = Units::with(3, |car, fiz| {
            if car == 4 {
                fiz.induction.traction.train_max_power = limit;
            }
        })?;
        units.full_power();
        Some(units)
    };
    let Some(units) = limited(3000.0) else { return };
    assert_near(units.whole_line_power(), 3000.0, 0.02);
    let units = limited(0.0).unwrap();
    assert_near(units.force(4), 76.7, 0.03); // as in a train of one
    assert_near(units.whole_line_power() - units.line_power(4), 4000.0, 0.02);
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn a_train_coupled_into_a_ring_is_counted_once() {
    let Some(mut units) = Units::new(2) else { return };
    units.full_power();
    let open = units.force(0);
    let (first, last) = (units.0.train.ids[0], units.0.train.ids[7]);
    for (car, end, other) in [(0, End::Front, last), (7, End::Rear, first)] {
        let coupler = &mut units.0.train.vehicle_mut(car).state.couplers[end];
        coupler.coupled = Some(Coupled {
            vehicle: other,
            end: end.other(),
        });
        coupler.couplings = Couplings::CONTROL;
    }
    // a step only: the couplings of the ring have no business with the forces between the cars
    units.0.train.rig.push(60.0 / 3.6);
    units.0.train.step();
    assert_near(units.force(0), open, 0.01);
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn the_motors_brake_down_to_8_km_h_and_the_friction_brake_takes_over() {
    let Some(mut unit) = Units::new(1) else { return };
    unit.controller(NEUTRAL);
    unit.run_at(40.0, 5.0);
    unit.controller(BRAKE_MORE);
    unit.run_at(40.0, 15.0);
    assert_near(unit.motors(), -186.4, 0.03);
    unit.run_at(100.0, 5.0);
    assert_near(unit.motors(), -3.6 * 2883.0 / 100.0, 0.03);
    unit.run_at(4.0, 5.0);
    assert!(unit.motors().abs() < 1e-9);
    assert!(unit.cylinders(1) > 1.0);
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn the_emergency_position_brakes_by_the_friction_in_full_with_the_pipe_charged() {
    let Some(mut unit) = Units::new(1) else { return };
    unit.controller(NEUTRAL);
    unit.run_at(100.0, 10.0);
    let charged = unit.0.train.pipe(0);

    // all of the service braking, by both brakes
    unit.controller(BRAKE_MORE);
    unit.run_at(100.0, 10.0);
    assert_near(unit.demand(), -1.0, 1e-9);
    assert!(unit.motors() < -90.0);
    let service = unit.friction() - unit.whole_force();

    unit.controller(HOLD); // takes the braking off; V would keep it
    unit.run_at(100.0, 10.0);
    assert!(unit.demand().abs() < 1e-9);
    unit.controller(EMERGENCY);
    unit.run_at(100.0, 0.1);
    assert_near(unit.demand(), -1.0, 1e-9); // at once, not at the pace of BP
    unit.run_at(100.0, 5.0);
    assert!(
        unit.friction() > 1.05 * service,
        "{} and {service}",
        unit.friction()
    );
    assert!(unit.motors().abs() < 1e-9);
    assert_near(unit.0.train.pipe(0), charged, 0.05);
    assert!((0..4).all(|car| unit.cylinders(car) > 2.5));

    // the train brake on top of it takes nothing of it away
    unit.0.train.handle_to(0, HandlePosition::FullService);
    unit.run_at(100.0, 5.0);
    assert_near(unit.demand(), -1.0, 1e-9);
    assert!(unit.friction() > 1.05 * service);
    unit.0.train.handle_to(0, HandlePosition::Running);

    // it is a stable position, and the way out of it is J
    assert_eq!(state(&unit.0).controllers.main, EMERGENCY);
    unit.controller(HOLD);
    unit.run_at(100.0, 10.0);
    assert!(unit.demand().abs() < 1e-9);
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn emptying_the_brake_pipe_it_does_so_from_the_vehicle_driven_from_alone() {
    let by_pipe =
        |_: usize, fiz: &mut FizDef| fiz.control.universal.emergency = UniversalEmergency::BrakePipe;
    let Some(mut unit) = Units::with(1, by_pipe) else {
        return;
    };
    unit.controller(NEUTRAL);
    unit.run_at(100.0, 10.0);
    // the controllers of the others show the same, and empty nothing
    for car in 1..4 {
        unit.0.train.vehicle_mut(car).state.controllers.main = EMERGENCY;
    }
    unit.run_at(100.0, 5.0);
    assert!((0..4).all(|car| unit.0.train.pipe(car) > 4.8));

    unit.controller(EMERGENCY);
    let vehicle = unit.0.train.vehicle(0);
    assert!(!positions::in_emergency_loop(
        vehicle.definition(),
        &vehicle.state
    ));
    unit.run_at(100.0, 10.0);
    for car in 0..4 {
        assert!(unit.0.train.pipe(car) < 1.0, "{car}: {}", unit.0.train.pipe(car));
        assert!(unit.cylinders(car) > 2.5, "{car}: {}", unit.cylinders(car));
    }
}

#[test]
#[ignore = "needs the sources of the newer original"]
fn driven_from_a_car_without_an_engine_it_empties_the_pipe_too() {
    // nothing blends the brakes of a unit driven from there
    let Some(trailer) = proposed(TRAILER) else { return };
    assert_eq!(
        trailer.fiz.control.universal.emergency,
        UniversalEmergency::BrakePipe
    );
    for position in [HOLD, EMERGENCY] {
        let mut car = Driven::alone(trailer.clone());
        let scope = Scope::Consist;
        car.cab(C::BatterySwitch { on: true, scope });
        car.cab(C::CabActivisation { enforce: false });
        car.train.vehicle_mut(0).state.controllers.main = position;
        car.train.handle_to(0, HandlePosition::CutOff);
        car.train.hold_pipe(0, 5.0);
        car.train.step();
        // the valve alone: with no compressor in the car its pipe empties by the handle too
        let flow = car.train.brakes(0).emergency_valve.flow;
        assert_eq!(flow != 0.0, position == EMERGENCY, "{position}: {flow}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_controller_has_the_position_only_with_the_key() {
    let given = |path: &str, key: &str| changed(path, &[("Cntrl.", "UniCtrlEmergency", key)]);
    let railcar = "pkp/sa134_v1/218mc_a";
    let Some(plain) = changed(railcar, &[]) else {
        return;
    };
    assert_eq!(positions::universal_emergency_positions(&plain), 0);
    // the brakes of a diesel aren't blended: with the pipe charged nothing would brake
    for key in ["BrakePipe", "Blending"] {
        let fitted = given(railcar, key).unwrap();
        assert_eq!(positions::universal_emergency_positions(&fitted), 1);
        assert_eq!(positions::emergency_positions(&fitted), 0);
        assert_eq!(
            fitted.fiz.control.universal.emergency,
            UniversalEmergency::BrakePipe
        );
        let (mut train, fits) = (Train::of(fitted), |position: i32| position == 0);
        for position in 0..=plain.fiz.control.main_positions {
            train.vehicle_mut(0).state.controllers.main = position;
            let vehicle = train.vehicle(0);
            let (definition, state) = (vehicle.definition(), &vehicle.state);
            assert_eq!(positions::is_emergency(definition, state), fits(position));
            // the others get the positions as they are
            assert_eq!(positions::for_coupled(definition, state), position);
            assert_eq!(positions::from_coupled(definition, position), position);
        }
    }
    // that of the Elf takes nothing of it
    let elf = given("pkp/elf_v1/21we-a", "Blending").unwrap();
    assert_eq!(positions::universal_emergency_positions(&elf), 0);
    assert_eq!(positions::emergency_positions(&elf), 0);
}
