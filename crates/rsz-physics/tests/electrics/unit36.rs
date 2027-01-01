// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_36wea.cpp
//! The Newag Impuls 36WEa the newer original proposes (`docs/36wea`) against its technical and operating documentation (DTR
//! NS/36WEa/2509/14): the losses of its drive, its blended braking, its holding brake, and the unit hauled dead.

use rsz_brakes::HandlePosition;
use rsz_physics::{Settings, VehicleCommand as C, VehicleDefinition};

use crate::common::{WIRE, start_up};
use crate::driven::Driven;
use crate::support::proposed;
use crate::train::{FULL_COUPLING, HOOK_AND_BRAKE_HOSE, Train, assert_near, real};

const CARS: [&str; 3] = ["36wea/36wea-a", "36wea/36wea-b", "36wea/36wea-c"];
/// 40 per mille \[m of height in a m\].
const STEEP: f64 = 0.04;

/// Which cab it is driven from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    Front,
    Rear,
}

/// The unit ready to run, driven from one of its cabs: with the rear one everything goes the other way.
struct Unit {
    driven: Driven,
    /// 1 front first, -1 rear first.
    way: f64,
}

/// The unit with 345 people aboard (135 t with them) or none (107 t), and behind it, when `hauled`, another one with as many,
/// prepared for hauling and coupled by its automatic coupler, the control among the rest. The most force of the motors of a
/// car \[kN\], where the test lowers it.
fn unit(people: bool, from: From, hauled: bool, most: Option<f64>) -> Option<Unit> {
    let mut settings = Settings::default();
    settings.load_weights.insert("passengers".to_owned(), 80.0);
    let mut train = Train::with(settings);
    train.rig.voltage = WIRE;
    train.rig.track.friction = 0.3;
    let (lead, way) = match from {
        From::Front => (0, 1),
        From::Rear => (2, -1),
    };
    for index in 0..if hauled { 6 } else { 3 } {
        let mut definition = proposed(CARS[index % 3])?;
        if let Some(most) = most {
            let mut fiz = definition.fiz.clone();
            let traction = &mut fiz.induction.traction;
            traction.starting_force = traction.starting_force.min(most);
            definition = VehicleDefinition::new(CARS[index % 3], fiz).expect("a whole definition");
        }
        let seats = definition.fiz.load.max;
        train.add(
            definition,
            if index == lead { way } else { 0 },
            FULL_COUPLING,
            0.0,
        );
        if index >= 3 {
            assert!(train.command(index, C::PulleeModeSwitch { on: true }));
        }
        if people {
            let (name, amount) = ("passengers".to_owned(), seats);
            assert!(train.command(index, C::AssignLoad { name, amount }));
        }
    }
    let mut driven = Driven {
        train,
        lead,
        engine: lead,
        pantographs: 0,
    };
    start_up(&mut driven);
    driven.forward();
    driven.release_brakes();
    for index in 0..driven.train.ids.len() {
        // nobody minds the vigilance device, and the compressor has run for long
        driven.train.hold_pipe(index, 5.0);
        driven.train.hold_reservoir(index, 9.0);
    }
    driven.train.run(20.0);
    Some(Unit {
        driven,
        way: f64::from(way),
    })
}

impl Unit {
    fn cars(&self) -> usize {
        self.driven.train.ids.len()
    }

    fn run(&mut self, seconds: f64) {
        self.driven.train.run(seconds);
    }

    /// The way it is driven \[m/s\].
    fn velocity(&self) -> f64 {
        self.driven.train.state(self.driven.lead).body.velocity * self.way
    }

    /// \[km/h\]
    fn speed(&self) -> f64 {
        self.driven.train.state(self.driven.lead).body.speed
    }

    fn controller(&mut self, position: i32) {
        let lead = self.driven.lead;
        self.driven.train.vehicle_mut(lead).state.controllers.main = position;
    }

    fn lever(&mut self, position: f64) {
        let lead = self.driven.lead;
        let levers = &mut self.driven.train.vehicle_mut(lead).state.air.brakes.levers;
        levers.independent = position;
    }

    fn drive(&mut self) {
        let vehicle = self.driven.train.vehicle(self.driven.lead);
        self.controller(vehicle.definition().fiz.control.main_positions);
    }

    fn brake(&mut self) {
        self.controller(0);
        self.lever(1.0);
    }

    fn set_speed(&mut self, speed: f64) {
        let speed = speed * self.way;
        self.driven.train.rig.push(speed / 3.6);
        for car in 0..self.cars() {
            self.driven.train.vehicle_mut(car).state.body.speed = speed.abs();
        }
    }

    fn set_uphill(&mut self, grade: f64) {
        self.driven.train.rig.shape.slope = -grade * self.way;
    }

    /// The force of the motors on the wheels \[kN\], at a speed \[km/h\] held for three seconds.
    fn force_at(&mut self, speed: f64) -> f64 {
        for _ in 0..300 {
            self.set_speed(speed);
            self.run(0.01);
        }
        let force = |car| self.driven.train.state(car).traction.force * 0.001;
        (0..self.cars()).map(force).sum()
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_tractive_and_the_electrodynamic_force_on_the_wheels() {
    let Some(mut unit) = unit(false, From::Front, false, None) else {
        return;
    };
    unit.drive();
    for (speed, wanted) in [(5.0, 155.7), (50.0, 111.7), (100.0, 55.9), (160.0, 34.9)] {
        let force = unit.force_at(speed);
        println!("{speed} km/h: {force} kN");
        assert_near(force, wanted, 0.01);
    }
    unit.brake();
    // 1600 kW
    assert_near(unit.force_at(100.0), -57.6, 0.01);
    assert_near(unit.force_at(40.0), -100.0, 0.01);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_electrodynamic_brake_stays_with_the_line_lifted_over_3600_v() {
    let Some(mut unit) = unit(false, From::Front, false, None) else {
        return;
    };
    // what a unit giving its energy back alone makes of an open line of some 3600 V
    unit.driven.train.rig.voltage = 3850.0;
    unit.brake();
    assert_near(unit.force_at(40.0), -100.0, 0.01);
    for car in 0..unit.cars() {
        let vehicle = unit.driven.train.vehicle(car);
        let closed = vehicle.state.traction.main.line_breaker.closed;
        assert!(closed || vehicle.definition().power() < 1.0, "{car}");
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn from_a_standstill_to_50_km_h() {
    // the times of the equations of motion, on the level at 3000 V
    for (people, wanted) in [(false, 11.4), (true, 14.0)] {
        let Some(mut unit) = unit(people, From::Front, false, None) else {
            return;
        };
        unit.drive();
        let mut steps = 0;
        while steps < 1200 && unit.speed() < 50.0 {
            unit.run(0.05);
            steps += 1;
        }
        let time = f64::from(steps) * 0.05;
        println!("people {people}: {time} s");
        assert_near(time, wanted, 0.05);
        // as the DTR has it on average, without the load it's for
        assert!(people || 50.0 / 3.6 / time >= 1.0, "{time} s");
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_service_braking_is_even_down_to_the_stop() {
    for (people, from) in [(false, From::Front), (true, From::Front), (true, From::Rear)] {
        let Some(mut unit) = unit(people, from, false, None) else {
            return;
        };
        unit.brake();
        unit.set_speed(60.0);
        // the deceleration with the electrodynamic brake in full, just before it's handed over, and those after it
        let (mut steady, mut least, mut most) = (0.0, 10.0_f64, 0.0_f64);
        for _ in 0..300 {
            if unit.speed() <= 1.5 {
                break;
            }
            let before = unit.velocity();
            unit.run(0.2);
            let deceleration = (before - unit.velocity()) / 0.2;
            if unit.speed() > 9.0 {
                steady = deceleration;
            } else {
                least = least.min(deceleration);
                most = most.max(deceleration);
            }
        }
        let case = format!("people {people}, {from:?}: {steady}, {least} to {most} m/s2");
        println!("{case}");
        assert!(unit.speed() <= 1.5, "{case}");
        // the most the DTR allows, in an emergency
        assert!(steady > 0.9 && steady < 1.2, "{case}");
        assert!(least > 0.88 * steady && most < 1.12 * steady, "{case}");
        // the electrodynamic brake is out
        let motor = unit
            .driven
            .train
            .state(unit.driven.lead)
            .traction
            .induction
            .as_ref();
        assert!(-motor.expect("induction motors").state.max_force < 1.0, "{case}");
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_emergency_braking_from_160_km_h() {
    for people in [false, true] {
        let Some(mut unit) = unit(people, From::Front, false, None) else {
            return;
        };
        unit.set_speed(160.0);
        for car in 0..unit.cars() {
            unit.driven.train.let_pipe_go(car);
        }
        unit.driven.train.handle_to(0, HandlePosition::Emergency);
        // the distance, and the deceleration for a moment
        let (mut distance, mut most) = (0.0, 0.0_f64);
        for _ in 0..1200 {
            if unit.speed() <= 0.1 {
                break;
            }
            let before = unit.velocity();
            unit.run(0.1);
            most = most.max((before - unit.velocity()) / 0.1);
            distance += unit.velocity() * 0.1;
        }
        assert!(unit.speed() <= 0.1);
        // the DTR allows 1.2 m/s2 at most, taken here as the average of the braking
        let average = (160.0_f64 / 3.6).powi(2) / 2.0 / distance;
        println!("people {people}: {distance} m, {average} m/s2, {most} for a moment");
        assert!(average < 1.2 && average > 1.12, "{average}");
        assert_near(most, 1.27, 0.01);
    }
}

/// The unit held uphill on 40 per mille, then all the power asked for 15 s: the position at the end and the furthest it rolled
/// back \[m\], and the force of all the motors \[kN\].
fn hill_start(unit: &mut Unit) -> (f64, f64, f64) {
    unit.brake();
    unit.run(5.0);
    unit.set_uphill(STEEP);
    let (mut position, mut back) = (0.0_f64, 0.0_f64);
    for tenth in 0..232 {
        if tenth == 81 {
            let lead = unit.driven.train.state(unit.driven.lead);
            assert!(lead.controllers.shunt_mode);
            assert!(position.abs() < 0.01, "{position} m");
            unit.lever(0.0);
            unit.drive();
        }
        unit.run(0.1);
        position += unit.velocity() * 0.1;
        back = back.min(position);
    }
    let force = |car| unit.driven.train.state(car).traction.force.abs() * 0.001;
    let force = (0..unit.cars()).map(force).sum();
    println!("{position} m, {back} m back, {force} kN");
    (position, back, force)
}

#[test]
#[ignore = "needs the C++ sources"]
fn it_starts_on_40_per_mille_with_345_people_without_rolling_back() {
    for from in [From::Front, From::Rear] {
        let Some(mut unit) = unit(true, from, false, None) else {
            return;
        };
        let (position, back, _) = hill_start(&mut unit);
        assert!(position > 20.0, "{from:?}: {position} m");
        assert!(back > -0.01, "{from:?}: {back} m");
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn hauling_another_unit_uphill_the_holding_brake_waits_for_the_force_both_need() {
    // 2 x 135 t pull back with 106 kN. the motors give 81 kN: enough for one of the units, not for both
    let Some(mut weak) = unit(true, From::Front, true, Some(42.0)) else {
        return;
    };
    assert_eq!(weak.driven.train.state(5).controllers.direction_absolute, 0);
    let (position, _, force) = hill_start(&mut weak);
    assert!(force > 60.0 && force < 100.0, "{force} kN");
    assert!(position.abs() < 0.02, "{position} m");
    let (position, back, _) = hill_start(&mut unit(true, From::Front, true, None).unwrap());
    assert!(position > 5.0, "{position} m");
    assert!(back > -0.02, "{back} m");
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_spring_brakes_alone_hold_345_people_on_40_per_mille() {
    let Some(mut unit) = unit(true, From::Front, false, None) else {
        return;
    };
    // without the blending, which runs for the vehicle with the driver: its holding brake would help them with the air
    unit.driven.train.vehicle_mut(0).state.driver = None;
    for car in 0..unit.cars() {
        let brakes = &mut unit.driven.train.vehicle_mut(car).state.air.brakes;
        brakes.spring.activate = true;
        brakes.levers.independent_eim = 0.0;
    }
    unit.run(30.0);
    assert!(unit.driven.cylinder(0) < 0.1, "{} bar", unit.driven.cylinder(0));
    unit.set_uphill(STEEP);
    let mut position = 0.0;
    for _ in 0..2000 {
        unit.run(0.01);
        position += unit.velocity() * 0.01;
    }
    assert!(unit.driven.cylinder(0) < 0.1, "{} bar", unit.driven.cylinder(0));
    assert!(position.abs() < 0.05, "{position} m");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn hauled_dead_and_empty_of_air_its_pipe_charges_and_its_brakes_let_go() {
    let Some(locomotive) = real("4e_v1/4e") else {
        return;
    };
    let Some(first) = proposed(CARS[0]) else { return };
    let mut train = Train::new();
    train.rig.voltage = WIRE;
    train.rig.track.friction = 0.3;
    train.add(locomotive, 1, FULL_COUPLING, 0.0);
    train.hold_reservoir(0, 8.0);
    train.add(first, 0, HOOK_AND_BRAKE_HOSE, 0.0);
    for path in &CARS[1..] {
        train.add(proposed(path).unwrap(), 0, FULL_COUPLING, 0.0);
    }
    for car in 1..4 {
        train.empty_main(car);
        assert!(train.command(car, C::PulleeModeSwitch { on: true }));
    }
    let mut driven = Driven {
        train,
        lead: 0,
        engine: 0,
        pantographs: 0,
    };
    driven.cab(C::BatterySwitch {
        on: true,
        scope: crate::common::WHOLE,
    });
    driven.cab(C::CabActivisation { enforce: false });
    driven.release_brakes();
    driven.drive(180);
    assert!(driven.train.pipe(0) > 4.7, "{} bar", driven.train.pipe(0));
    for car in 1..4 {
        assert!(
            driven.train.pipe(car) > 4.7,
            "{car}: {} bar",
            driven.train.pipe(car)
        );
        assert!(driven.cylinder(car) < 0.2, "{car}: {} bar", driven.cylinder(car));
        // the air for the next braking
        let main = driven.train.air(car).main_pipe.pressure;
        assert!(main > 4.0, "{car}: {main} bar");
    }
}
