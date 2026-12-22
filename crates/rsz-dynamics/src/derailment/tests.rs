// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_derailment.cpp
use super::*;
use crate::num::testing::{approx, approx_eps};
use rsz_core::End;

const KMH: f64 = 1.0 / 3.6;

/// The cant \[rad\] of the height of the outer rail \[mm\] on the standard gauge.
fn cant(millimetres: f64) -> f64 {
    (millimetres / 1000.0 / contact_spacing(1.435)).asin()
}

// the centres of gravity the vehicles get without one of their own
/// EU07: 80 t, a body 4.348 m high.
fn eu07() -> f64 {
    default_centre_of_gravity(4.348, VehicleClass::Powered)
}

/// The 430W coal wagon: 20.5 t, a body 3.235 m high, 59.5 t of coal.
fn coal_wagon() -> f64 {
    default_centre_of_gravity(3.235, VehicleClass::Unpowered)
}

fn coal_wagon_loaded() -> f64 {
    loaded_centre_of_gravity(coal_wagon(), 20500.0, 59500.0, 1.0, 0.0, 3.235)
}

fn curve(radius: f64) -> TrackState {
    TrackState {
        radius,
        ..TrackState::default()
    }
}

/// Both ends pushed with the force \[N\] by vehicles of the length \[m\].
fn pushed(mut vehicle: VehicleState, compression: f64, other_length: f64) -> VehicleState {
    for end in End::BOTH {
        vehicle.ends[end] = EndForce {
            compression,
            other_length,
        };
    }
    vehicle
}

/// EU07 alone, as the criteria see it.
fn eu07_alone() -> VehicleState {
    VehicleState {
        mass: 80000.0,
        axles: 4,
        length: 15.915,
        axle_base: 3.05,
        centre_of_gravity: eu07(),
        ..VehicleState::default()
    }
}

/// The empty 3WL (10.5 t, 2 axles 6 m apart, 9.87 m long) between two EU07, pushed with the force \[N\].
fn pushed_wagon(compression: f64) -> VehicleState {
    let wagon = VehicleState {
        mass: 10500.0,
        axles: 2,
        length: 9.87,
        axle_base: 6.0,
        centre_of_gravity: default_centre_of_gravity(3.0, VehicleClass::Unpowered),
        ..VehicleState::default()
    };
    pushed(wagon, compression, 15.915)
}

#[test]
fn nadals_limit() {
    // 70 degrees of the flange: 1.34 with a friction of 0.3, 1.2 with 0.36, the limit the criterion takes
    approx_eps(nadal_limit(FLANGE_ANGLE, 0.3), 1.342, 0.001);
    approx_eps(nadal_limit(FLANGE_ANGLE, 0.36), CLIMBING_LIMIT, 0.01);
    // a steeper flange holds more, a higher friction less
    assert!(nadal_limit(FLANGE_ANGLE + 0.05, 0.3) > nadal_limit(FLANGE_ANGLE, 0.3));
    assert!(nadal_limit(FLANGE_ANGLE, 0.5) < nadal_limit(FLANGE_ANGLE, 0.3));
}

#[test]
fn the_centre_of_gravity() {
    approx_eps(eu07(), 1.65, 0.01);
    approx_eps(coal_wagon(), 1.13, 0.01);
    // the load raises it: a full coal wagon is near 2 m, the limit of the railways for a loaded wagon is 2 to 2.5 m
    approx_eps(coal_wagon_loaded(), 1.94, 0.01);
    let half = loaded_centre_of_gravity(coal_wagon(), 20500.0, 30000.0, 0.5, 0.0, 3.235);
    assert!(half > coal_wagon() && half < coal_wagon_loaded());
    assert_eq!(
        loaded_centre_of_gravity(coal_wagon(), 20500.0, 0.0, 0.0, 0.0, 3.235),
        coal_wagon()
    );
    // a body height of 2 m or less is the floor, the older meaning of the key: a 4 m high body then
    approx(default_centre_of_gravity(1.2, VehicleClass::Unpowered), 1.4);
}

#[test]
fn the_overturning_speed_by_the_radius_and_the_cant() {
    // the centre [m], the radius [m], the cant [mm], the speed [km/h]
    for (centre, radius, height, speed) in [
        (eu07(), 150.0, 0.0, 77.6),
        (eu07(), 300.0, 0.0, 107.8),
        (eu07(), 300.0, 100.0, 119.0),
        (eu07(), 600.0, 150.0, 175.8),
        (coal_wagon(), 300.0, 0.0, 136.9),
        (coal_wagon(), 300.0, 100.0, 145.9),
        (coal_wagon_loaded(), 300.0, 0.0, 97.5),
        (coal_wagon_loaded(), 300.0, 100.0, 109.6),
        (coal_wagon_loaded(), 1200.0, 150.0, 230.5),
    ] {
        approx_eps(
            overturning_speed(radius, cant(height), centre, 1.435) / KMH,
            speed,
            0.002,
        );
    }
    // on the faster side of 100 km/h, where the vibration is all there: v^2 / R - g sin(cant) + 0.05 g = g s / 2 h'
    let leaning = eu07() + 0.4 * (eu07() - 0.5);
    let limit = GRAVITY * 1.5 / (2.0 * leaning);
    approx(
        overturning_acceleration(eu07(), 1.5, &Suspension::default()),
        limit,
    );
    let speed = ((limit - VIBRATION + GRAVITY * cant(100.0).sin()) * 300.0).sqrt();
    let at = |radius, cant| overturning_speed(radius, cant, eu07(), 1.435);
    approx_eps(at(300.0, cant(100.0)), speed, 0.001);
    // the legacy criterion, the lateral acceleration over g times the gauge to the height of the vehicle, without cant
    let legacy = (GRAVITY * 1.435 / 4.348 * 300.0).sqrt();
    approx_eps(at(300.0, 0.0), legacy, 0.05);
    // faster on a wider curve, as its square root
    approx_eps(at(1200.0, 0.0) / at(300.0, 0.0), 2.0, 0.001);
    // the cant only helps
    assert!(at(300.0, cant(150.0)) > at(300.0, cant(60.0)));
    // no overturning on a straight track
    assert_eq!(at(0.0, 0.0), 0.0);
}

#[test]
fn below_the_balancing_speed_the_cant_leans_the_vehicle_into_the_curve() {
    // 100 mm on the 1.5 m between the contact points of the wheels
    approx(
        unbalanced_acceleration(0.0, 300.0, cant(100.0)),
        -GRAVITY * 0.1 / 1.5,
    );
    // at the balancing speed nothing's left
    let balanced = (GRAVITY * 0.1 / 1.5 * 300.0).sqrt();
    approx_eps(unbalanced_acceleration(balanced, 300.0, cant(100.0)), 0.0, 1e-9);
    // the sign of the radius and of the cant doesn't matter
    approx(
        unbalanced_acceleration(30.0, -300.0, -cant(100.0)),
        unbalanced_acceleration(30.0, 300.0, cant(100.0)),
    );
}

#[test]
fn the_decision_and_the_place_dont_depend_on_the_step() {
    // EU07 runs at a steady speed into a 300 m curve without cant 100 m ahead, the track checked at the end of each step
    const CURVE: f64 = 100.0;
    let vehicle = eu07_alone();
    let critical = overturning_speed(300.0, 0.0, eu07(), 1.435);
    // where the vehicle overturns, if it does within 400 m
    let run = |speed: f64, step: f64| {
        let mut monitor = Monitor::default();
        let mut distance = 0.0;
        while distance < 400.0 {
            let travelled = speed * step;
            distance += travelled;
            let track = curve(if distance >= CURVE { 300.0 } else { 0.0 });
            if monitor.update(&vehicle, &track, speed, travelled).outcome == Outcome::Overturned {
                return Some(distance);
            }
        }
        None
    };
    for step in [0.01, 0.05, 0.5] {
        // 5 % too fast: overturns 2 m into the curve, give or take the step it got there in
        let fast = run(1.05 * critical, step).unwrap();
        assert!(fast >= CURVE + WINDOW - 1.05 * critical * step - 1e-6);
        assert!(fast <= CURVE + WINDOW + 1.05 * critical * step + 1e-6);
        // 5 % below it: never
        assert_eq!(run(0.95 * critical, step), None);
    }
    let fine = run(1.05 * critical, 0.01).unwrap();
    let coarse = run(1.05 * critical, 0.5).unwrap();
    assert!((coarse - fine).abs() <= 1.05 * critical * 0.5);
}

#[test]
fn a_peak_shorter_than_the_window_doesnt_derail() {
    let mut stretch = Stretch::default();
    assert!(!stretch.update(true, 1.5, WINDOW));
    assert!(!stretch.update(false, 0.5, WINDOW));
    assert!(!stretch.update(true, 1.5, WINDOW));
    assert!(stretch.update(true, 0.5, WINDOW));
    approx(stretch.distance(), 2.0);
}

#[test]
fn a_step_of_no_distance_changes_nothing_of_an_idle_monitor() {
    let vehicle = VehicleState {
        length: 16.0,
        axle_base: 2.5,
        ..eu07_alone()
    };
    let track = curve(150.0);
    // far too fast for the curve: it would overturn
    let fast = 60.0;
    let mut monitor = Monitor::default();
    assert!(monitor.is_idle());
    let verdict = monitor.update(&vehicle, &track, fast, 0.0);
    assert!(verdict.unloading >= 1.0);
    assert_eq!(verdict.outcome, Outcome::None);
    assert!(monitor.is_idle());
    assert_eq!(monitor.update(&vehicle, &track, 0.0, 0.0).outcome, Outcome::None);
    assert!(monitor.is_idle());
    // over a distance they count: no more idle, and a step of no distance keeps what they held, it's not skipped
    assert_eq!(monitor.update(&vehicle, &track, fast, 1.0).outcome, Outcome::None);
    assert!(!monitor.is_idle());
    assert_eq!(monitor.update(&vehicle, &track, fast, 0.0).outcome, Outcome::None);
    assert!(!monitor.is_idle());
    assert_ne!(monitor.update(&vehicle, &track, fast, 1.0).outcome, Outcome::None);
    monitor.reset();
    assert!(monitor.is_idle());
}

#[test]
fn a_vehicle_without_a_mass_never_derails() {
    // a definition without M (or with all of it in the rotating masses) gives no forces, not a lifted wheel
    let massless = VehicleState::default();
    let track = curve(150.0);
    assert_eq!(flange_forces(&massless, &track, 30.0).ratio(), 0.0);
    let mut monitor = Monitor::default();
    for _ in 0..10 {
        assert_eq!(
            monitor.update(&massless, &track, 30.0, 1.0).outcome,
            Outcome::None
        );
    }
}

#[test]
fn pushing_a_light_wagon_between_heavy_vehicles_in_a_curve() {
    // the more the train pushes, the more the couplings push the wagon out of the curve, the higher its Y/Q
    let mut track = curve(150.0);
    let speed = 20.0 * KMH;
    let ratio = |vehicle: &VehicleState, track: &TrackState| flange_forces(vehicle, track, speed).ratio();
    let mut previous = ratio(&pushed_wagon(0.0), &track);
    // the leading axle guides the wagon with the friction of its inner wheel: over 0.3 even unpushed
    assert!(previous > TREAD_FRICTION && previous < 0.4);
    for compression in [100e3, 300e3, 600e3, 1000e3] {
        let pushed = ratio(&pushed_wagon(compression), &track);
        assert!(pushed > previous);
        previous = pushed;
    }
    // a loaded 430W in its place is pushed out less
    let loaded = VehicleState {
        mass: 80000.0,
        axles: 4,
        length: 14.028,
        axle_base: 2.0,
        centre_of_gravity: coal_wagon_loaded(),
        ..VehicleState::default()
    };
    let flat = ratio(&pushed_wagon(600e3), &track);
    assert!(ratio(&pushed(loaded, 600e3, 15.915), &track) < flat);
    // pulled, the couplings draw the wagon into the curve: the flange of the inner wheel then
    assert!(flange_forces(&pushed_wagon(-600e3), &track, speed).lateral < 0.0);
    // on a twisted track the wheel is lighter, so the same push comes nearer the limit
    track.uneven_cross = 30.0;
    assert!(ratio(&pushed_wagon(600e3), &track) > flat);
    // on a bent rail, with a twist of 50 mm, the wagon pushed with 300 kN climbs the rail over 2 m, without falling over
    track.damage = TrackDamage::RAIL_BEND;
    track.uneven_cross = 50.0;
    let mut monitor = Monitor::default();
    let wagon = pushed_wagon(300e3);
    assert_eq!(monitor.update(&wagon, &track, speed, 1.0).outcome, Outcome::None);
    let verdict = monitor.update(&wagon, &track, speed, 1.0);
    assert!(verdict.unloading < 1.0);
    assert_eq!(verdict.outcome, Outcome::OffRails);
}

#[test]
fn the_damage_flags_of_the_track_make_the_ride_rougher_not_the_curve_sharper() {
    // line 107 has damage 31 on every track, for the jolts. a 401Ka wagon creeping at 28 km/h through a 282 m curve with a
    // cant of 179 mm, pulled by a freight train, stays on
    let wagon = VehicleState {
        mass: 23000.0,
        axles: 4,
        length: 14.7,
        axle_base: 1.8,
        centre_of_gravity: default_centre_of_gravity(4.2, VehicleClass::Unpowered),
        ..VehicleState::default()
    };
    let wagon = pushed(wagon, -200e3, 14.7);
    let mut track = TrackState {
        cant: (0.179_f64 / 1.5).asin(),
        ..curve(282.0)
    };
    let speed = 28.0 * KMH;
    let smooth = body_acceleration(&wagon, &track, speed);
    track.damage = TrackDamage(31);
    let rough = body_acceleration(&wagon, &track, speed);
    // the sway grows, by what a rough track adds to the sway at that speed
    assert!(rough > smooth);
    approx(rough - smooth, 1.1 * body_vibration(speed));
    assert!(unloading_ratio(rough, wagon.centre_of_gravity, 1.5, &Suspension::default()) < 0.5);
    assert!(flange_forces(&wagon, &track, speed).ratio() < 0.8);
    // at speed the rough track still lowers the overturning speed some, as the legacy criterion's factor did
    let good = curve(300.0);
    let worn = TrackState {
        damage: TrackDamage(31),
        ..good
    };
    let more = body_acceleration(&eu07_alone(), &worn, 30.0) - body_acceleration(&eu07_alone(), &good, 30.0);
    approx(more, 1.1 * VIBRATION);
}

#[test]
fn the_speed_the_flange_climbs_the_rail_at() {
    let vehicle = VehicleState {
        length: 16.0,
        axle_base: 3.0,
        centre_of_gravity: 1.65,
        ..eu07_alone()
    };
    // a lone vehicle on a good track overturns first: its Y/Q stays under the limit
    let mut track = curve(300.0);
    assert_eq!(climbing_speed(&vehicle, &track), None);
    // on a twisted track it climbs, at the speed Y/Q reaches the limit: 50 mm of cross level takes half the load off
    track.uneven_cross = 50.0;
    let speed = climbing_speed(&vehicle, &track).unwrap();
    assert!(speed > 0.0);
    assert!(flange_forces(&vehicle, &track, speed).ratio() >= CLIMBING_LIMIT);
    assert!(flange_forces(&vehicle, &track, speed - 0.01).ratio() < CLIMBING_LIMIT);
    // the cant moves it up
    track.cant = (0.1_f64 / 1.5).asin();
    assert!(climbing_speed(&vehicle, &track).unwrap() > speed);
    // pushed hard enough it climbs at a standstill, from the speed the cant balances: an empty 3WL between heavy vehicles
    // pushing 1 MN in a curve of 150 m, on 40 mm of cross level
    let wagon = VehicleState {
        mass: 10500.0,
        axles: 2,
        length: 9.0,
        axle_base: 5.0,
        centre_of_gravity: 1.1,
        ..VehicleState::default()
    };
    let track = TrackState {
        uneven_cross: 40.0,
        ..curve(150.0)
    };
    assert_eq!(climbing_speed(&pushed(wagon, 1e6, 16.0), &track), Some(0.0));
}

#[test]
fn the_report_of_the_log() {
    let mut verdict = Verdict {
        outcome: Outcome::Overturned,
        acceleration: 3.31,
        unloading: 1.02,
        flange_ratio: 0.55,
    };
    let mut vehicle = VehicleState {
        mass: 80000.0,
        centre_of_gravity: 1.65,
        ..VehicleState::default()
    };
    vehicle.ends[End::Rear].compression = 50000.0;
    let track = TrackState {
        damage: TrackDamage(31),
        ..curve(-300.0)
    };
    assert_eq!(
        report(&verdict, &vehicle, &track, 113.0 / 3.6, "track_7"),
        "overturned at 113 km/h on track track_7, curve radius 300 m, cant 0 mm: lateral acceleration 3.31 m/s2, wheel \
         unloading 1.02, Y/Q 0.55 (mass 80.0 t, centre of gravity 1.65 m, couplings pushing 0 / 50 kN, track damage 31, \
         cross level 0 mm)"
    );
    verdict.outcome = Outcome::OffRails;
    assert!(
        report(&verdict, &vehicle, &track, 20.0, "")
            .starts_with("derailed, the flange climbed the rail at 72 km/h on track (none),")
    );
}

#[test]
fn what_the_scenery_and_the_test_mode_are_told() {
    // the codes of the causes are public
    let names = [
        "none",
        "flange_climb",
        "overturned",
        "end_of_track",
        "pulled_off",
        "collision",
        "buckle",
        "overriding",
        "pushed_off",
        "overspeed",
        "track_gauge",
        "track_type",
        "trailed_switch",
        "other",
        "run_through",
        "split_switch",
        "flank_collision",
        "road_collision",
    ];
    for (code, name) in (0_u8..).zip(names) {
        let reason = Reason::from_code(code).unwrap();
        assert_eq!((reason.code(), reason.name()), (code, name));
    }
    assert_eq!(Reason::from_code(18), None);

    let mut notice = Notice {
        vehicle: "ep07-424".to_owned(),
        reason: Reason::Overturned,
        track: "tdo_n222".to_owned(),
        velocity: 113.4,
    };
    assert_eq!(notice.cell_text(), "ep07-424 overturned tdo_n222");
    notice.track.clear();
    assert_eq!(notice.cell_text(), "ep07-424 overturned none");
    assert_eq!(derailed_name("ep07-424"), "ep07-424:derailed");

    let mut notice = Notice {
        vehicle: "autotest_x".to_owned(),
        reason: Reason::Buckle,
        track: "tdo_n222".to_owned(),
        velocity: 46.4,
    };
    assert_eq!(
        notice.describe(),
        "autotest_x derailed (buckle) on track tdo_n222 at 46 km/h"
    );
    notice.track.clear();
    notice.velocity = -12.6;
    assert_eq!(
        notice.describe(),
        "autotest_x derailed (buckle) on a track without a name at 13 km/h"
    );
}

/// The verdict of the monitor at the steady speed \[km/h\] once the vehicle ran 3 m on the track.
fn verdict_at(vehicle: &VehicleState, track: &TrackState, speed: f64) -> Verdict {
    let mut monitor = Monitor::default();
    let mut verdict = Verdict::default();
    for _ in 0..3 {
        verdict = monitor.update(vehicle, track, speed * KMH, 1.0);
    }
    verdict
}

/// What goes of that verdict on a track with the limit \[km/h\].
fn limited(vehicle: &VehicleState, track: &TrackState, speed: f64, limit: f64) -> Outcome {
    let verdict = verdict_at(vehicle, track, speed);
    let held = limit_answers_for(&verdict, vehicle, track, speed * KMH, limit);
    limited_verdict(&verdict, held, speed * KMH, limit).outcome
}

#[test]
fn the_trusted_speed_of_a_speed_limit() {
    approx(
        trusted_speed(140.0).unwrap(),
        140.0 * TRUSTED_LIMIT_FACTOR + TRUSTED_LIMIT_MARGIN,
    );
    approx(trusted_speed(140.0).unwrap(), 159.0);
    approx(trusted_speed(40.0).unwrap(), 49.0);
    // a closed track (0) is trusted to a crawl, one without a limit not at all
    approx(trusted_speed(0.0).unwrap(), TRUSTED_LIMIT_MARGIN);
    assert_eq!(trusted_speed(-1.0), None);
}

#[test]
fn a_speed_limit_too_high_for_the_curve_is_trusted_up_to_its_trusted_speed() {
    // a 300 m curve without cant with a limit of 140 km/h, where EU07 overturns at 108 km/h: the data is wrong
    let vehicle = eu07_alone();
    let track = curve(300.0);
    assert!(overturning_speed(300.0, 0.0, eu07(), 1.435) / KMH < 120.0);

    // at 130 km/h, under the limit, it stays on the rails
    let verdict = verdict_at(&vehicle, &track, 130.0);
    assert_eq!(verdict.outcome, Outcome::Overturned);
    assert!(limit_too_high(&vehicle, &track, 130.0 * KMH, 140.0));
    assert!(without_track_faults(&verdict, &vehicle, &track, 130.0 * KMH));
    assert!(limit_answers_for(&verdict, &vehicle, &track, 130.0 * KMH, 140.0));
    let held = limited_verdict(&verdict, true, 130.0 * KMH, 140.0);
    assert_eq!(held.outcome, Outcome::None);
    // with the values of the verdict, for the log
    assert_eq!(held.unloading, verdict.unloading);
    // and so just under the trusted speed of 159 km/h, not over it
    assert_eq!(limited(&vehicle, &track, 158.5, 140.0), Outcome::None);
    assert_eq!(limited(&vehicle, &track, 160.0, 140.0), Outcome::Overturned);
    assert_eq!(limited(&vehicle, &track, 190.0, 140.0), Outcome::Overturned);
    // a track without a limit isn't trusted
    assert_eq!(limited(&vehicle, &track, 130.0, -1.0), Outcome::Overturned);
    // over a limit the curve takes the verdict goes as it was: 100 km/h is trusted up to 115 km/h
    assert_eq!(limited(&vehicle, &track, 130.0, 100.0), Outcome::Overturned);
    assert_eq!(verdict_at(&vehicle, &track, 100.0).outcome, Outcome::None);
    assert_eq!(limited(&vehicle, &track, 100.0, 100.0), Outcome::None);
    // no verdict stays none
    let none = Verdict::default();
    assert_eq!(
        limited_verdict(&none, true, 100.0 * KMH, 140.0).outcome,
        Outcome::None
    );
    assert!(!without_track_faults(&none, &vehicle, &track, 100.0 * KMH));
    assert!(!limit_answers_for(&none, &vehicle, &track, 100.0 * KMH, 140.0));
    // the damage flags of line 107 don't take the trust from a curve the speed alone overturns in
    let worn = TrackState {
        damage: TrackDamage(31),
        ..track
    };
    assert_eq!(limited(&vehicle, &worn, 130.0, 140.0), Outcome::None);
    // the log names the track as a defect of the scenery
    let text = held_back_report(&verdict, &vehicle, &track, 130.0 * KMH, 140.0, "curve_7");
    assert!(text.starts_with(
        "held on the rails on track curve_7 under its trusted speed of 159 km/h (speed limit 140 km/h, too high for the \
         curve: a defect of the scenery): overturned at 130 km/h on track curve_7, curve radius 300 m,"
    ));
}

#[test]
fn what_the_couplings_a_buckle_or_the_damage_of_the_track_bring_about_goes_under_any_limit() {
    // a light wagon pushed with 1 MN in a 190 m curve at 60 km/h, with a limit of 60 km/h: the couplings throw it out of the
    // curve, at a speed the curve alone takes
    let wagon = pushed_wagon(1000e3);
    let track = curve(190.0);
    let verdict = verdict_at(&wagon, &track, 60.0);
    assert_ne!(verdict.outcome, Outcome::None);
    // the curve takes its limit: the wagon alone runs on at the trusted 71 km/h
    assert!(!limit_too_high(&wagon, &track, 60.0 * KMH, 60.0));
    assert!(!limit_answers_for(&verdict, &wagon, &track, 60.0 * KMH, 60.0));
    assert_eq!(limited(&wagon, &track, 60.0, 60.0), verdict.outcome);
    assert_eq!(
        verdict_at(&pushed_wagon(0.0), &track, 60.0).outcome,
        Outcome::None
    );

    // a pushed wagon climbing a bent, twisted rail
    let wagon = pushed_wagon(300e3);
    let track = TrackState {
        damage: TrackDamage::RAIL_BEND,
        uneven_cross: 50.0,
        ..curve(150.0)
    };
    let verdict = verdict_at(&wagon, &track, 20.0);
    assert_eq!(verdict.outcome, Outcome::OffRails);
    assert!(!without_track_faults(&verdict, &wagon, &track, 20.0 * KMH));
    assert!(!limit_answers_for(&verdict, &wagon, &track, 20.0 * KMH, 40.0));
    assert_eq!(limited(&wagon, &track, 20.0, 40.0), Outcome::OffRails);

    // EU07 at 80 km/h over a buckle bending a straight track with a limit of 100 km/h by 1/150 m
    let vehicle = eu07_alone();
    let track = TrackState {
        buckle_curvature: 1.0 / 150.0,
        ..TrackState::default()
    };
    let verdict = verdict_at(&vehicle, &track, 80.0);
    assert_eq!(verdict.outcome, Outcome::Overturned);
    assert!(!without_track_faults(&verdict, &vehicle, &track, 80.0 * KMH));
    assert!(!limit_too_high(&vehicle, &track, 80.0 * KMH, 100.0));
    assert_eq!(limited(&vehicle, &track, 80.0, 100.0), Outcome::Overturned);

    // 3 km/h under the overturning speed of EU07 on a good track the damage flags of line 107 make the sway overturn it: a
    // limit over that speed doesn't hold it on the rails
    let mut track = curve(300.0);
    let speed = overturning_speed(300.0, 0.0, eu07(), 1.435) / KMH - 3.0;
    assert_eq!(verdict_at(&vehicle, &track, speed).outcome, Outcome::None);
    track.damage = TrackDamage(31);
    let verdict = verdict_at(&vehicle, &track, speed);
    assert_eq!(verdict.outcome, Outcome::Overturned);
    assert!(limit_too_high(&vehicle, &track, speed * KMH, 140.0));
    assert!(!without_track_faults(&verdict, &vehicle, &track, speed * KMH));
    assert_eq!(limited(&vehicle, &track, speed, 140.0), Outcome::Overturned);
}

/// EU07 at the head of a train braking or pushing: the force \[N\] in the buffers at both of its ends, coaches 24.5 m long
/// coupled to it.
fn eu07_pushed(compression: f64) -> VehicleState {
    pushed(eu07_alone(), compression, 24.5)
}

/// The least of the forces \[N\] the EU07 is pushed with that overturns it or lets its flange climb on the track at the speed
/// \[km/h\].
fn derailing_compression(track: &TrackState, speed: f64) -> Option<f64> {
    [
        50e3, 100e3, 200e3, 300e3, 400e3, 600e3, 800e3, 1000e3, 1500e3, 2000e3,
    ]
    .into_iter()
    .find(|force| verdict_at(&eu07_pushed(*force), track, speed).outcome != Outcome::None)
}

#[test]
fn on_a_curve_whose_limit_is_too_high_the_couplings_derail_nothing_under_the_trusted_speed() {
    // a 187 m curve without cant signed 120 km/h (trusted up to 137 km/h), where EU07 overturns at about 85 km/h. a train at
    // 120 km/h is held on the rails; one braking or pushing a little under the overturning speed mustn't overturn where it
    // doesn't
    let track = curve(187.0);
    let overturning = overturning_speed(187.0, 0.0, eu07(), 1.435) / KMH;
    assert!(overturning > 83.0 && overturning < 90.0);
    let speed = overturning - 2.0;
    assert_eq!(verdict_at(&eu07_alone(), &track, speed).outcome, Outcome::None);
    let pushed = eu07_pushed(derailing_compression(&track, speed).unwrap());
    let verdict = verdict_at(&pushed, &track, speed);
    assert_ne!(verdict.outcome, Outcome::None);

    assert_eq!(limited(&eu07_alone(), &track, 120.0, 120.0), Outcome::None);
    // a little under the overturning speed, pushed in the buffers: held too, the limit is the defect
    assert!(limit_too_high(&pushed, &track, speed * KMH, 120.0));
    assert!(without_track_faults(&verdict, &pushed, &track, speed * KMH));
    assert_eq!(limited(&pushed, &track, speed, 120.0), Outcome::None);
    // over the trusted speed the couplings derail it as before
    assert_ne!(limited(&pushed, &track, 140.0, 120.0), Outcome::None);
    // with a limit the curve takes, the couplings derail it under the limit: 70 km/h, trusted up to 82 km/h
    let slower = speed - 5.0;
    assert!(!limit_too_high(&pushed, &track, slower * KMH, 70.0));
    let at_limit = derailing_compression(&track, slower).unwrap();
    assert_ne!(
        limited(&eu07_pushed(at_limit), &track, slower, 70.0),
        Outcome::None
    );
    // a buckle in that curve derails it under the limit
    let buckled = TrackState {
        buckle_curvature: 1.0 / 150.0,
        ..track
    };
    let alone = eu07_alone();
    assert_eq!(verdict_at(&alone, &track, 70.0).outcome, Outcome::None);
    let buckle = verdict_at(&alone, &buckled, 70.0);
    assert_ne!(buckle.outcome, Outcome::None);
    assert!(limit_too_high(&alone, &buckled, 70.0 * KMH, 120.0));
    assert!(!without_track_faults(&buckle, &alone, &buckled, 70.0 * KMH));
    assert_eq!(limited(&alone, &buckled, 70.0, 120.0), buckle.outcome);
    // a track without a limit isn't trusted
    assert!(!limit_too_high(&pushed, &track, speed * KMH, -1.0));
    assert_eq!(limited(&pushed, &track, speed, -1.0), verdict.outcome);
}

#[test]
fn the_limit_the_ai_keeps_to_on_a_curve_without_one() {
    // a 220 m curve without cant and without a limit, which overturns an EU07 at about 93 km/h
    let track = curve(220.0);
    let vehicle = eu07_alone();
    let speed = curve_speed(&vehicle, &track, 200.0).unwrap();
    let taken = speed / KMH;
    assert!(taken > 88.0 && taken < 98.0);
    // the lowest speed the criteria derail it at on that curve
    assert_eq!(
        verdict_at(&vehicle, &track, taken + 1.0).outcome,
        Outcome::Overturned
    );
    assert_eq!(verdict_at(&vehicle, &track, taken - 1.0).outcome, Outcome::None);
    // the forces of the couplings aren't the curve's
    approx(curve_speed(&eu07_pushed(200e3), &track, 200.0).unwrap(), speed);

    let limit = curve_limit(taken).unwrap();
    // the highest limit in whole km/h whose trusted speed the curve takes
    approx(
        limit,
        ((taken - TRUSTED_LIMIT_MARGIN) / TRUSTED_LIMIT_FACTOR).floor(),
    );
    assert!(limit > 75.0 && limit < 85.0);
    // a limit the guard of the trusted limits takes for right, and 1 km/h more for one too high
    assert!(!limit_too_high(&vehicle, &track, limit * KMH, limit));
    assert!(limit_too_high(&vehicle, &track, limit * KMH, limit + 1.0));
    // at the limit it takes a harder push in the buffers to overturn it than just under the curve's speed
    let just_under = derailing_compression(&track, taken - 2.0).unwrap();
    assert!(derailing_compression(&track, limit).is_none_or(|at_limit| at_limit > just_under));
    // cant lets it go faster
    let canted = TrackState {
        cant: cant(100.0),
        ..track
    };
    assert!(curve_speed(&vehicle, &canted, 200.0).unwrap() > speed);
    // none where it takes the curve at the fastest it goes, or on a straight track
    assert_eq!(curve_speed(&vehicle, &track, (taken - 2.0) * KMH), None);
    assert!(curve_speed(&vehicle, &track, (taken + 2.0) * KMH).is_some());
    assert_eq!(curve_speed(&vehicle, &TrackState::default(), 200.0), None);
    // no limit for a curve no train gets round
    assert_eq!(curve_limit(TRUSTED_LIMIT_MARGIN), None);
    assert_eq!(curve_limit(6.0), None);
    approx(curve_limit(7.0).unwrap(), 1.0);
    // an absurd top speed comes to an end
    assert!(curve_speed(&vehicle, &track, 1e9).is_some());
}

#[test]
fn the_rails_missing_under_an_axle() {
    let none = TrackDamage::NO_RAIL;
    // a derailer closed: the switch event sets the flag of no rails, on top of the other damage
    assert!(rails_missing(none, true, false));
    assert!(rails_missing(TrackDamage(128 | 2 | 4), true, false));
    // opened again, or a track only worn: the rails are there
    assert!(!rails_missing(TrackDamage(0), true, false));
    assert!(!rails_missing(TrackDamage(127), true, false));
    // the piece past the free end of a track runs the vehicle off only by the axle it is tied to
    assert!(!rails_missing(none, true, true));
    // a road has no rails to miss
    assert!(!rails_missing(none, false, false));
}

#[test]
fn a_derailed_vehicle_slides_with_the_friction_of_the_way_it_left_the_rails() {
    assert_eq!(Outcome::None.sliding_friction(), 0.0);
    assert_eq!(Outcome::OffRails.sliding_friction(), 0.45);
    assert_eq!(Outcome::Overturned.sliding_friction(), 0.7);
}
