// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_road_motion.cpp
use super::*;
use crate::num::testing::{approx, approx_eps};
use proptest::prelude::*;

/// How much more than a figure still counts as no more than it, as the comparisons with it of the original.
const TOLERANCE: f64 = 1e-5;

fn no_more(value: f64, limit: f64) {
    assert!(
        value <= limit + TOLERANCE * (1.0 + limit),
        "{value} is more than {limit}"
    );
}

#[derive(Default)]
struct Run {
    /// At the end, m/s.
    speed: f64,
    /// On the way, m/s.
    fastest: f64,
    /// m.
    distance: f64,
    /// The hardest braking on the way, positive, m/s2.
    hardest: f64,
    /// The quickest speeding up on the way, m/s2.
    quickest: f64,
}

/// A vehicle going at the speed \[m/s\] for the time \[s\], by one demand all the time.
fn go_by(mut speed: f64, demand: Demand, limits: &Limits, time: f64, dt: f64, outside: f64) -> Run {
    let mut result = Run::default();
    for _ in 0..(time / dt).round() as usize {
        let acceleration = acceleration(speed, &demand, limits, dt, outside);
        let before = speed;
        speed += acceleration * dt;
        result.distance += (before + speed) * 0.5 * dt;
        result.fastest = result.fastest.max(speed);
        result.hardest = result.hardest.max(-acceleration);
        result.quickest = result.quickest.max(acceleration);
    }
    result.speed = speed;
    result
}

fn go(speed: f64, demand: Demand, limits: &Limits, time: f64) -> Run {
    go_by(speed, demand, limits, time, 0.01, 0.0)
}

fn go_on_slope(speed: f64, demand: Demand, limits: &Limits, time: f64, outside: f64) -> Run {
    go_by(speed, demand, limits, time, 0.01, outside)
}

/// The driver allows the speed \[km/h\] and asks for the acceleration, without power.
fn asks(speed: f64, acceleration: f64) -> Demand {
    Demand {
        speed: speed / 3.6,
        acceleration,
        power: false,
    }
}

fn speed_up(speed: f64, acceleration: f64) -> Demand {
    Demand {
        power: true,
        ..asks(speed, acceleration)
    }
}

/// How a vehicle whose driver decides twice a second goes.
struct Driven {
    speed: f64,
    /// After the settling time, m/s.
    slowest: f64,
    fastest: f64,
    fastest_before: f64,
    /// How often the acceleration changed its sign after the settling time.
    swings: u32,
}

struct Trip {
    limits: Limits,
    /// m/s.
    allowed: f64,
    /// The rise of the road along its way, below 0 down a hill.
    grade: f64,
    time: f64,
    settle: f64,
    /// m/s.
    speed: f64,
}

/// The driver looks at the vehicle every 0.5 s, asks for 1 m/s2 and gives power by what it sees then; the steps of the
/// physics between are of 0.02 s.
fn drive(trip: &Trip, sees: impl Fn(f64) -> Driver) -> Driven {
    const DT: f64 = 0.02;
    let mut speed = trip.speed;
    let mut result = Driven {
        speed,
        slowest: 1.0e9,
        fastest: 0.0,
        fastest_before: 0.0,
        swings: 0,
    };
    let mut demand = Demand::default();
    let mut sign = 0;
    for count in 0..(trip.time / DT).round() as u32 {
        let time = f64::from(count) * DT;
        if count % 25 == 0 {
            demand = Demand {
                speed: trip.allowed,
                acceleration: 1.0,
                power: sees(time).gives_power(),
            };
        }
        // the slope, and the resistance of the air of a car: about 0.3 x 2 m2 for 1200 kg
        let outside = -9.81 * trip.grade - 0.0005 * speed * speed;
        let acceleration = acceleration(speed, &demand, &trip.limits, DT, outside);
        speed += acceleration * DT;
        if time < trip.settle {
            result.fastest_before = result.fastest_before.max(speed);
            continue;
        }
        result.slowest = result.slowest.min(speed);
        result.fastest = result.fastest.max(speed);
        let now = i32::from(acceleration > 1.0e-9) - i32::from(acceleration < -1.0e-9);
        if now != 0 {
            result.swings += u32::from(sign != 0 && now != sign);
            sign = now;
        }
    }
    result.speed = speed;
    result
}

fn ready() -> Driver {
    Driver {
        engine: true,
        asks: true,
        ..Driver::default()
    }
}

#[test]
fn the_limits_come_from_the_mass_and_the_top_speed() {
    let car = Limits::new(580.0, 120.0);
    approx(car.acceleration, LIGHT_ACCELERATION);
    approx(car.power, LIGHT_POWER);
    approx(car.braking, LIGHT_BRAKING);
    approx(car.speed, 120.0 / 3.6);
    let bus = Limits::new(12000.0, 90.0);
    approx(bus.acceleration, HEAVY_ACCELERATION);
    approx(bus.power, HEAVY_POWER);
    approx(bus.braking, HEAVY_BRAKING);
    let van = Limits::new(6000.0, 90.0);
    for (light, between, heavy) in [
        (car.acceleration, van.acceleration, bus.acceleration),
        (car.power, van.power, bus.power),
        (car.braking, van.braking, bus.braking),
    ] {
        assert!(light > between && between > heavy);
    }
}

#[test]
fn the_engine_pushes_by_its_power_at_speed_by_the_lowest_gear_below() {
    let car = Limits::new(1000.0, 170.0);
    approx(car.traction(0.0), LIGHT_DRIVE);
    approx(car.traction(5.0), LIGHT_DRIVE);
    // 45 W/kg at 72 km/h
    approx(car.traction(20.0), 2.25);
    let bus = Limits::new(12000.0, 90.0);
    approx(bus.traction(5.0), HEAVY_DRIVE);
    // 12 W/kg at 60 km/h
    approx(bus.traction(60.0 / 3.6), 0.72);
}

#[test]
fn a_car_told_2_ms2_up_to_30_kmh_gets_there_in_about_4_s_and_goes_no_faster() {
    let result = go(0.0, speed_up(30.0, 2.0), &Limits::new(580.0, 120.0), 10.0);
    no_more(result.fastest, 30.0 / 3.6);
    approx(result.speed, 30.0 / 3.6);
    no_more(result.quickest, 2.0);
    // 4.2 s at 2 m/s2, then 30 km/h
    approx_eps(result.distance, 8.33 * 10.0 - 8.33 * 8.33 / 4.0, 0.03);
}

#[test]
fn however_long_the_driver_takes_to_decide_again_the_speed_comes_up_to_what_it_allowed_and_no_further() {
    let limits = Limits::new(990.0, 167.0);
    for dt in [0.01, 0.1, 0.5, 2.0] {
        let result = go_by(20.0 / 3.6, speed_up(26.0, 2.0), &limits, 6.0, dt, 0.0);
        no_more(result.fastest, 26.0 / 3.6);
        approx(result.speed, 26.0 / 3.6);
    }
}

#[test]
fn no_faster_than_the_vehicle_can() {
    let bus = Limits::new(12000.0, 90.0);
    // asked for more than it has, it speeds up with what it has
    no_more(
        go(0.0, speed_up(50.0, 2.0), &bus, 1.0).quickest,
        HEAVY_ACCELERATION,
    );
    // at speed it speeds up by its power
    let result = go(60.0 / 3.6, speed_up(80.0, 2.0), &bus, 0.5);
    no_more(result.quickest, 0.72);
    assert!(result.quickest > 0.68);
    // never past its top speed, whatever the driver allows
    let result = go(0.0, speed_up(200.0, 2.0), &Limits::new(1000.0, 60.0), 30.0);
    no_more(result.fastest, 60.0 / 3.6);
    approx(result.speed, 60.0 / 3.6);
}

#[test]
fn braking() {
    let limits = Limits::new(990.0, 167.0);
    // it brakes with what the driver asks for, to a stand and not back
    let result = go(50.0 / 3.6, asks(50.0, -3.0), &limits, 10.0);
    approx(result.hardest, 3.0);
    assert_eq!(result.speed, 0.0);
    // 13.9 m/s at 3 m/s2
    approx_eps(result.distance, 13.89 * 13.89 / 6.0, 0.01);
    // no harder than the vehicle can
    let result = go(50.0 / 3.6, asks(50.0, -20.0), &limits, 10.0);
    approx(result.hardest, LIGHT_BRAKING);
    assert_eq!(result.speed, 0.0);
    // told to stand, it brakes at least as an ordinary stop does
    approx(
        go(30.0 / 3.6, asks(0.0, -0.05), &limits, 0.5).hardest,
        STAND_BRAKING,
    );
    // a standing one stays standing
    let result = go(0.0, asks(0.0, -2.0), &limits, 5.0);
    assert_eq!((result.fastest, result.speed), (0.0, 0.0));
}

#[test]
fn without_power_it_rolls_and_slows_down_a_little() {
    let limits = Limits::new(990.0, 167.0);
    let result = go(50.0 / 3.6, asks(50.0, 0.0), &limits, 10.0);
    approx(result.speed, 50.0 / 3.6 - COASTING * 10.0);
    // faster than it may go, with power on: it rolls down to that speed and holds it
    let result = go(60.0 / 3.6, speed_up(50.0, 2.0), &limits, 60.0);
    approx(result.hardest, COASTING);
    approx(result.speed, 50.0 / 3.6);
    // asked to speed up but held by a stop ahead, it doesn't set off
    assert_eq!(go(0.0, asks(30.0, 1.0), &limits, 5.0).fastest, 0.0);
    // no step at all, no change
    assert_eq!(acceleration(10.0, &speed_up(50.0, 2.0), &limits, 0.0, 0.0), 0.0);
}

#[test]
fn up_a_hill_the_engine_makes_up_for_the_slope_and_the_resistance_as_far_as_it_can() {
    let bus = Limits::new(12000.0, 90.0);
    // 5 % up, and the resistance of a bus at 40 km/h: it holds the speed its driver allows
    let result = go_on_slope(40.0 / 3.6, speed_up(40.0, 2.0), &bus, 30.0, -9.81 * 0.05 - 0.06);
    approx(result.speed, 40.0 / 3.6);
    // 12 % up: 1.18 m/s2, which 12 W/kg hold at 10 m/s
    let result = go_on_slope(50.0 / 3.6, speed_up(50.0, 2.0), &bus, 120.0, -9.81 * 0.12);
    approx_eps(result.speed, 12.0 / (9.81 * 0.12), 0.02);
    // from standing the lowest gear takes the slope too
    let start = go_on_slope(0.0, speed_up(50.0, 1.0), &bus, 3.0, -9.81 * 0.05);
    approx(start.speed, 3.0);
    // at 50 km/h 12 W/kg give 0.86 m/s2, of which the slope takes 0.49
    let flat = go(50.0 / 3.6, speed_up(80.0, 1.0), &bus, 0.1);
    let hill = go_on_slope(50.0 / 3.6, speed_up(80.0, 1.0), &bus, 0.1, -9.81 * 0.05);
    approx_eps(flat.quickest, 12.0 * 3.6 / 50.0, 0.01);
    approx_eps(hill.quickest, 12.0 * 3.6 / 50.0 - 9.81 * 0.05, 0.01);
}

#[test]
fn down_a_hill_the_driver_holds_the_speed_with_the_brakes() {
    let car = Limits::new(1000.0, 170.0);
    let down = 9.81 * 0.06;
    let result = go_on_slope(40.0 / 3.6, speed_up(40.0, 2.0), &car, 30.0, down);
    no_more(result.fastest, 40.0 / 3.6);
    approx(result.speed, 40.0 / 3.6);
    // with neither power nor the brakes, it speeds up
    let result = go_on_slope(40.0 / 3.6, asks(40.0, 0.0), &car, 10.0, down);
    approx(result.speed, 40.0 / 3.6 + (down - COASTING) * 10.0);
    // the brakes give what the driver asks for, the slope in
    approx(
        go_on_slope(50.0 / 3.6, asks(50.0, -3.0), &car, 1.0, down).hardest,
        3.0,
    );
    // up a hill the slope alone slows it down more than the driver asks for: no brakes, the slope
    approx(
        go_on_slope(50.0 / 3.6, asks(50.0, -0.5), &car, 1.0, -9.81 * 0.1).hardest,
        0.981,
    );
    // no harder than the brakes and the slope together
    let hard = go_on_slope(50.0 / 3.6, asks(50.0, -20.0), &car, 0.5, down);
    approx(hard.hardest, LIGHT_BRAKING - down);
    // rolling without power it slows down by the resistance too
    let result = go_on_slope(50.0 / 3.6, asks(50.0, 0.0), &car, 10.0, -0.2);
    approx(result.speed, 50.0 / 3.6 - (0.2 + COASTING) * 10.0);
}

#[test]
fn standing_on_a_slope_its_brakes_hold_it() {
    let down = go_on_slope(
        0.0,
        asks(0.0, 0.0),
        &Limits::new(1000.0, 170.0),
        10.0,
        9.81 * 0.08,
    );
    assert_eq!(down.fastest, 0.0);
    // and up a slope too steep for its engine it doesn't roll back
    let up = go_on_slope(
        0.0,
        speed_up(30.0, 2.0),
        &Limits::new(12000.0, 90.0),
        10.0,
        -9.81 * 0.25,
    );
    assert_eq!((up.fastest, up.speed), (0.0, 0.0));
}

#[test]
fn the_driver_gives_power_as_it_would_to_the_controllers_the_speed_aside() {
    let ready = ready();
    assert!(ready.gives_power());
    for driver in [
        Driver {
            engine: false,
            ..ready
        },
        Driver { asks: false, ..ready },
        Driver {
            pressing: true,
            ..ready
        },
        Driver {
            waiting: true,
            ..ready
        },
        Driver { doors: true, ..ready },
    ] {
        assert!(!driver.gives_power());
    }
}

#[test]
fn a_bus_leaves_a_stop_with_its_doors_closed_after_the_warning_and_the_wait() {
    // the doors open till 5 s, then the warning and the wait after closing them till 8 s
    let sees = |time| Driver {
        doors: time < 5.0,
        waiting: time < 8.0,
        ..ready()
    };
    let trip = |grade| Trip {
        limits: Limits::new(12000.0, 70.0),
        allowed: 40.0 / 3.6,
        grade,
        time: 20.0,
        settle: 8.0,
        speed: 0.0,
    };
    let result = drive(&trip(0.0), sees);
    assert_eq!(result.fastest_before, 0.0);
    assert!(result.speed > 30.0 / 3.6);
    // the same on a slope, up and down: it doesn't roll while it waits
    assert_eq!(drive(&trip(0.06), sees).fastest_before, 0.0);
    assert_eq!(drive(&trip(-0.06), sees).fastest_before, 0.0);
}

#[test]
fn deciding_every_half_a_second_the_driver_holds_the_speed_it_allows_and_doesnt_saw_around_it() {
    for mass in [1200.0, 12000.0] {
        for grade in [0.0, 0.06, -0.06] {
            let trip = Trip {
                limits: Limits::new(mass, 120.0),
                allowed: 50.0 / 3.6,
                grade,
                time: 120.0,
                settle: 60.0,
                speed: 0.0,
            };
            let result = drive(&trip, |_| ready());
            approx(result.fastest, 50.0 / 3.6);
            approx(result.slowest, 50.0 / 3.6);
            assert_eq!(result.swings, 0);
        }
    }
    // and down a hill it comes down to it from a higher speed, by the braking of its engine (about 40 s from 70 km/h), and
    // holds it there, not above
    let trip = Trip {
        limits: Limits::new(1200.0, 120.0),
        allowed: 50.0 / 3.6,
        grade: -0.06,
        time: 90.0,
        settle: 50.0,
        speed: 70.0 / 3.6,
    };
    let result = drive(&trip, |_| ready());
    approx(result.fastest, 50.0 / 3.6);
    approx(result.slowest, 50.0 / 3.6);
}

proptest! {
    #[test]
    fn it_never_goes_back_nor_past_what_is_allowed(
        speed in 0.0_f64..60.0, allowed in 0.0_f64..60.0, asked in -10.0_f64..10.0, power: bool, mass in 100.0_f64..4e4,
        top in 0.0_f64..250.0, dt in 0.001_f64..2.0, outside in -10.0_f64..10.0,
    ) {
        let demand = Demand { speed: allowed, acceleration: asked, power };
        let after = speed + acceleration(speed, &demand, &Limits::new(mass, top), dt, outside) * dt;
        prop_assert!(after >= -1e-9);
        if power && asked > 0.0 {
            prop_assert!(after <= speed.max(allowed) + 1e-9);
        }
    }
}
