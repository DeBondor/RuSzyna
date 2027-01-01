// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_consist_braking.cpp
//! The electrodynamic brake of an Elf handed over to the electropneumatic one before a stop, and its holding brake, with the keys
//! of the newer original (`EdFadeRate`, `EdFadeDelay`, `HoldingSpeed`, `HoldingRelease`, `SBDReleaseDelay`).

use rsz_physics::VehicleDefinition;
use rsz_physics::controllers::{check_eimic, positions};
use rsz_vehicle_def::fiz::FizDef;

use crate::common::{start_up, train_of};
use crate::driven::Driven;
use crate::train::{assert_near, real};

const CARS: [&str; 3] = ["elf_v1/21we-a", "elf_v1/21we-b", "elf_v1/21we-c"];
/// The grade of the cases \[m of height in a m\], uphill.
const UPHILL: f64 = -0.02;

/// A three-car Elf with its definition changed, made ready and standing with its brakes released, driven from the front cab. The
/// rails hold it, and its brake pipe has air: nobody minds the vigilance device, and the electrodynamic brake would go out with it.
struct Elf(Driven);

impl Elf {
    fn new(change: impl Fn(&mut FizDef)) -> Option<Self> {
        let mut cars = Vec::new();
        for path in CARS {
            let mut fiz = real(path)?.fiz.clone();
            change(&mut fiz);
            cars.push(VehicleDefinition::new(path, fiz).expect("a whole definition"));
        }
        let mut driven = train_of(cars);
        start_up(&mut driven);
        driven.forward();
        driven.release_brakes();
        driven.train.rig.track.friction = 1.0;
        for car in 0..CARS.len() {
            driven.train.hold_pipe(car, 5.0);
        }
        Some(Self(driven))
    }

    /// The controller in a position: 0 the full braking, 3 neutral, the last one power.
    fn controller(&mut self, position: i32) {
        self.0.train.vehicle_mut(0).state.controllers.main = position;
    }

    fn neutral(&mut self) {
        self.controller(positions::no_power(self.0.train.vehicle(0).definition()));
    }

    fn power(&mut self) {
        let last = self.0.train.vehicle(0).definition().fiz.control.main_positions;
        self.controller(last);
    }

    /// A speed \[km/h\] of all the cars.
    fn set_speed(&mut self, speed: f64) {
        self.0.train.rig.push(speed / 3.6);
        for car in 0..CARS.len() {
            self.0.train.vehicle_mut(car).state.body.speed = speed;
        }
    }

    /// So many hundredths of a second with the speed held \[km/h\].
    fn hold(&mut self, speed: f64, steps: u32) {
        for _ in 0..steps {
            self.set_speed(speed);
            self.step();
        }
    }

    /// A step as the original's test makes it: both its vehicle and its blending work the controller, so the demand goes twice
    /// as fast as in the game.
    fn step(&mut self) {
        let dt = self.0.train.dt;
        self.0.train.turn(0, |turn| check_eimic(turn, dt));
        self.0.train.step();
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 100.0).round() as u32 {
            self.step();
        }
    }

    fn speed(&self) -> f64 {
        self.0.train.state(0).body.speed
    }

    /// \[m/s\]
    fn velocity(&self) -> f64 {
        self.0.train.state(0).body.velocity
    }

    /// Whether the electrodynamic brake of a car has been handed over.
    fn fading(&self, car: usize) -> bool {
        self.0.train.brakes(car).blending.ed_fading
    }

    /// The part of it which the blending leaves.
    fn share(&self) -> f64 {
        self.0.train.state(0).controllers.analog
    }

    /// What the electrodynamic brake of a car is to give \[kN\].
    fn braking(&self, car: usize) -> f64 {
        let motor = self.0.train.state(car).traction.induction.as_ref();
        -motor.expect("induction motors").state.max_force.min(0.0)
    }

    fn holds(&self) -> bool {
        self.0.train.state(0).controllers.shunt_mode
    }
}

/// What the cases under the speed of full braking have: nothing else brakes the train first.
fn with_air_let_out(change: impl Fn(&mut FizDef)) -> Option<Elf> {
    let mut elf = Elf::new(change)?;
    elf.run(12.0);
    Some(elf)
}

/// The Elf at full service braking from 50 km/h to a stop, its electrodynamic brake giving its whole force down to 8 km/h.
struct Stop {
    /// The decelerations of the tenths of a second from there to 1.5 km/h \[m/s2\].
    least: f64,
    most: f64,
    /// Of the head car at the end \[kN\].
    left: f64,
    handed_over: bool,
}

fn stop(rate: f64, delay: f64) -> Option<Stop> {
    let mut elf = Elf::new(|fiz| {
        fiz.brakes.blending.ed_fade_rate = rate;
        fiz.brakes.blending.ed_fade_delay = delay;
        fiz.induction.braking.full_speed = 8.0;
    })?;
    elf.controller(0);
    elf.set_speed(50.0);
    let mut stop = Stop {
        least: 100.0,
        most: 0.0,
        left: 0.0,
        handed_over: false,
    };
    for _ in 0..600 {
        if elf.speed() <= 1.5 {
            break;
        }
        let before = elf.velocity();
        elf.run(0.1);
        if elf.speed() > 8.0 {
            continue;
        }
        let slowing = (before - elf.velocity()) / 0.1;
        stop.least = stop.least.min(slowing);
        stop.most = stop.most.max(slowing);
        let blending = &elf.0.train.brakes(0).consist_blending;
        stop.handed_over = blending.ed_fade_time().is_some();
    }
    assert!(elf.speed() <= 1.5, "{} km/h", elf.speed());
    stop.left = elf.braking(0);
    Some(stop)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_electrodynamic_brake_is_handed_over_by_time_the_air_ahead_of_it() {
    // by the speed, from Vh1 to Vh0: some of it is left down to 2 km/h
    let Some(by_speed) = stop(0.0, 0.0) else { return };
    assert!(!by_speed.handed_over);
    let together = stop(0.7, 0.0).unwrap();
    let ahead = stop(0.7, 0.2).unwrap();
    assert!(together.handed_over && ahead.handed_over);
    assert!(ahead.left < 0.001, "{} kN", ahead.left);
    // started together the air is late, and the unit brakes weaker in the middle of it
    let least = (by_speed.least, together.least, ahead.least);
    println!("by the speed, together, the air ahead: {least:?} m/s2");
    assert!(ahead.least > together.least + 0.08, "{least:?}");
    assert!(ahead.least > by_speed.least, "{least:?}");
    assert!(ahead.most < 1.2, "{}", ahead.most);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn it_stays_handed_over_until_the_unit_is_faster_again() {
    let Some(mut elf) = Elf::new(|fiz| fiz.brakes.blending.ed_fade_rate = 5.0) else {
        return;
    };
    elf.controller(0);
    elf.hold(30.0, 500);
    assert_near(elf.share(), 1.0, 1e-5);
    elf.hold(4.0, 200);
    assert_eq!(elf.share(), 0.0);
    elf.hold(4.0, 500);
    assert_eq!(elf.share(), 0.0);
    assert!((0..3).all(|car| elf.fading(car)));
    // a little over the 5 km/h it was handed over at
    elf.hold(6.0, 200);
    assert_eq!(elf.share(), 0.0);
    assert!(elf.fading(0));
    elf.hold(7.5, 500);
    assert_near(elf.share(), 1.0, 1e-5);
    assert!(!elf.fading(0));
    // and back, not under it yet
    elf.hold(6.0, 200);
    assert_near(elf.share(), 1.0, 1e-5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn it_stays_so_where_the_motors_brake_alone_and_the_air_brakes_then() {
    let Some(mut elf) = Elf::new(|fiz| {
        fiz.brakes.blending.ed_fade_rate = 5.0;
        fiz.control.shunt_in_series = true;
    }) else {
        return;
    };
    elf.controller(0);
    elf.hold(30.0, 501);
    assert!(!elf.fading(0));
    elf.hold(4.0, 501);
    assert!(elf.fading(0));
    elf.hold(6.0, 501);
    assert!(elf.fading(0));
    assert_eq!(elf.share(), 0.0);
    assert!(elf.0.cylinder(0) > 0.5, "{} bar", elf.0.cylinder(0));
    elf.hold(7.5, 501);
    assert!(!elf.fading(0));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn it_gives_nothing_under_its_lowest_speed_however_slowly_it_is_handed_over() {
    let Some(mut elf) = with_air_let_out(|fiz| {
        fiz.brakes.blending.ed_fade_rate = 0.01;
        fiz.induction.braking.off_speed = 5.0;
        fiz.induction.braking.full_speed = 8.0;
    }) else {
        return;
    };
    elf.controller(0);
    elf.hold(30.0, 500);
    elf.hold(5.1, 500);
    // hardly any of it handed over yet
    assert!(elf.braking(0) > 40.0, "{} kN", elf.braking(0));
    assert!(elf.fading(0));
    elf.hold(4.9, 500);
    assert!(elf.braking(0) < 0.001, "{} kN", elf.braking(0));
    assert!(elf.fading(0));
    assert!(elf.0.cylinder(0) > 0.5, "{} bar", elf.0.cylinder(0));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_vehicle_the_blending_no_longer_reaches_fades_by_the_speed_again() {
    let Some(mut elf) = with_air_let_out(|fiz| fiz.brakes.blending.ed_fade_rate = 0.01) else {
        return;
    };
    elf.controller(0);
    elf.hold(30.0, 500);
    elf.hold(4.0, 500);
    assert!(elf.fading(2));
    let full = elf.braking(2);
    assert!(full > 40.0, "{full} kN");
    // the blending runs for the vehicle with the driver alone
    elf.0.train.vehicle_mut(0).state.driver = None;
    elf.hold(4.0, 500);
    assert!(!elf.fading(2));
    // of Vh0 2 to Vh1 5
    assert_near(elf.braking(2), full * 2.0 / 3.0, 0.02);
}

/// The Elf held by its holding brake on the grade, then power for 20 s, each motor car giving so much at most \[kN\]; the grade
/// pulls it back with some 21 kN. The position at the end, up the grade, and the furthest it rolled back \[m\].
fn hill_start(release: f64, force: f64) -> Option<(f64, f64)> {
    let mut elf = Elf::new(|fiz| {
        fiz.brakes.holding.release_force = release;
        let traction = &mut fiz.induction.traction;
        traction.starting_force = traction.starting_force.min(force);
    })?;
    elf.0.train.rig.shape.slope = UPHILL;
    elf.controller(0);
    elf.run(5.0);
    assert!(elf.holds());
    elf.power();
    let (mut position, mut back) = (0.0, 0.0_f64);
    for _ in 0..200 {
        elf.run(0.1);
        position += elf.velocity() * 0.1;
        back = back.min(position);
    }
    println!("release {release}, {force} kN: {position} m, {back} m back");
    Some((position, back))
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_holding_brake_waits_for_the_motors_to_hold_the_train_on_the_grade() {
    // motors too weak for the grade: let go of, the unit rolls back
    let Some((_, back)) = hill_start(0.0, 8.0) else {
        return;
    };
    assert!(back < -1.0, "{back} m");
    let (position, back) = hill_start(1.1, 8.0).unwrap();
    assert!(back > -0.02 && position < 0.02, "{position} m, {back} m");
    // strong enough, it starts
    let (position, back) = hill_start(1.1, 75.0).unwrap();
    assert!(back > -0.02 && position > 20.0, "{position} m, {back} m");
}

/// The start at a tenth of a second.
struct Moment {
    /// Of the controller, as the cab shows it.
    demand: f64,
    /// Of all the motors \[kN\].
    force: f64,
    /// The most of the motor currents \[A\].
    current: f64,
    /// The frequency the sound of the inverters goes by.
    inverter: f64,
    speed: f64,
}

/// The Elf held by its holding brake, then power demanded for 12 s.
struct HeldStart {
    run: Vec<Moment>,
    position: f64,
    back: f64,
}

impl HeldStart {
    fn new(delay: f64, release: f64, slope: f64) -> Option<Self> {
        let mut elf = Elf::new(|fiz| {
            fiz.brakes.holding.release_delay = delay;
            fiz.brakes.holding.release_force = release;
        })?;
        elf.0.train.rig.shape.slope = slope;
        elf.controller(0);
        elf.run(5.0);
        // the driver waits at neutral: straight from braking the electrodynamic brake would keep the motors for a while
        elf.neutral();
        elf.run(5.0);
        assert!(elf.holds());
        assert!(elf.0.cylinder(0) > 1.0, "{} bar", elf.0.cylinder(0));
        elf.power();
        let mut start = Self {
            run: Vec::new(),
            position: 0.0,
            back: 0.0,
        };
        for _ in 0..120 {
            elf.run(0.1);
            start.position += elf.velocity() * 0.1;
            start.back = start.back.min(start.position);
            let mut now = Moment {
                demand: elf.0.train.state(0).controllers.integrated.effective,
                force: 0.0,
                current: 0.0,
                inverter: 0.0,
                speed: elf.speed(),
            };
            for car in 0..CARS.len() {
                let traction = &elf.0.train.state(car).traction;
                now.force += traction.force.abs() * 0.001;
                if let Some(motor) = &traction.induction {
                    now.current = now.current.max(motor.state.field_current.abs());
                    now.inverter = now.inverter.max(motor.switching_frequency);
                }
            }
            start.run.push(now);
        }
        Some(start)
    }

    /// After so many tenths of a second.
    fn at(&self, tenths: usize) -> &Moment {
        &self.run[tenths - 1]
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_motors_stay_off_until_the_holding_brake_lets_go_then_come_in_from_nothing() {
    // as the EN76 starts: the demand rises after 1 s, the brake lets go after 2 s
    let Some(start) = HeldStart::new(2.0, 0.0, 0.0) else {
        return;
    };
    for tenths in 1..20 {
        let now = start.at(tenths);
        assert!(now.force < 0.1, "{tenths}: {} kN", now.force);
        assert!(now.current < 1.0, "{tenths}: {} A", now.current);
        assert!(now.inverter < 0.001, "{tenths}: {}", now.inverter);
        assert!(now.speed < 0.01, "{tenths}: {} km/h", now.speed);
    }
    // the demand shown isn't held back
    assert!(start.at(19).demand > 0.1, "{}", start.at(19).demand);
    // no jump as the brake lets go, nor anywhere on the way to the demand
    let full = start.at(120).force;
    for (index, pair) in start.run.windows(2).enumerate() {
        let jump = pair[1].force - pair[0].force;
        assert!(jump < 0.1 * full, "{index}: {jump} of {full} kN");
    }
    assert!(start.at(25).force > 1.0, "{} kN", start.at(25).force);
    assert!(start.at(80).speed > 5.0, "{} km/h", start.at(80).speed);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_motors_of_a_holding_brake_without_a_delay_or_one_waiting_for_them_are_not_held_back() {
    let Some(undelayed) = HeldStart::new(0.0, 0.0, 0.0) else {
        return;
    };
    assert!(undelayed.at(5).force > 0.5, "{} kN", undelayed.at(5).force);
    // the brake waits for the force of the motors: without it, it would never let go
    let waiting = HeldStart::new(2.0, 1.1, 0.0).unwrap();
    assert!(waiting.at(19).force > 1.0, "{} kN", waiting.at(19).force);
    assert!(waiting.at(80).speed > 5.0, "{} km/h", waiting.at(80).speed);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn with_the_motors_off_until_the_brake_lets_go_the_unit_starts_up_a_grade() {
    let Some(start) = HeldStart::new(2.0, 0.0, UPHILL) else {
        return;
    };
    assert!(start.back > -0.05, "{} m", start.back);
    assert!(start.position > 5.0, "{} m", start.position);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_motors_follow_the_demand_at_once_under_way() {
    let Some(mut elf) = Elf::new(|fiz| fiz.brakes.holding.release_delay = 2.0) else {
        return;
    };
    elf.set_speed(40.0);
    elf.neutral();
    elf.run(5.0);
    assert!(!elf.holds());
    elf.power();
    // short of the delay, with what was left of the braking before gone
    elf.run(1.5);
    for car in 0..CARS.len() {
        assert_eq!(elf.0.train.brakes(car).holding_traction_limit, 1.0);
    }
    let force = elf.0.train.state(0).traction.force;
    assert!(force > 10_000.0, "{force} N");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_holding_brake_comes_in_under_its_speed_and_is_off_over_twice_of_it() {
    // as before without the key, and the unit's own
    for (holding, speed, before, wanted) in [
        (None, 0.4, false, true),
        (None, 0.9, false, false),
        (None, 0.9, true, true),
        (None, 1.1, true, false),
        (Some(1.0), 0.9, false, true),
        (Some(1.0), 1.9, true, true),
        (Some(1.0), 2.1, true, false),
    ] {
        let Some(mut elf) = Elf::new(|fiz| {
            if let Some(holding) = holding {
                fiz.brakes.holding.speed = holding;
            }
        }) else {
            return;
        };
        let state = &mut elf.0.train.vehicle_mut(0).state.controllers;
        state.shunt_mode = before;
        state.integrated.demand = -1.0;
        elf.controller(0);
        elf.set_speed(speed);
        elf.step();
        assert_eq!(
            elf.holds(),
            wanted,
            "{holding:?} at {speed} km/h, before {before}"
        );
    }
}
