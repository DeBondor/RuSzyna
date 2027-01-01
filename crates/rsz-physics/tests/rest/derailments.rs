// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_derailment_vehicle.cpp, tests/unit/test_derail_motion.cpp
//! A vehicle too fast in a curve, and what it comes to off the rails. The criteria have their tests with
//! `rsz_dynamics::derailment`, the motion on the ground with `rsz_physics::offtrack`.

use std::sync::Arc;

use glam::DVec3;
use rsz_core::{End, GRAVITY, TrackId};
use rsz_dynamics::derailment::{
    OVERTURNED_FRICTION, Outcome, Reason, TrackDamage, VehicleClass, contact_spacing,
    default_centre_of_gravity, overturning_speed,
};
use rsz_physics::collisions::{centre_of_gravity, is_road_wreck, leaves_track};
use rsz_physics::commands::WireCommand;
use rsz_physics::commands::run::run_command;
use rsz_physics::offtrack::departure::GUIDED_FRICTION;
use rsz_physics::offtrack::state::{BodyShape, Scatter};
use rsz_physics::offtrack::{self, FlatGround, LeavingCause, Start};
use rsz_physics::settings::DerailmentModel;
use rsz_physics::types::{Damage, DerailReason};
use rsz_physics::{Settings, VehicleCommand, VehicleDefinition};
use rsz_vehicle_def::fiz::Couplings;

use crate::common::{crush, is_derailed, load, step_with, told};
use crate::train::{HOOK_AND_BRAKE_HOSE, Text, Train, always_stepped, assert_near, real};

/// Of the curve of the tests \[m\].
const RADIUS: f64 = 300.0;

/// The centre of gravity of the locomotive over the rail \[m\].
fn height() -> f64 {
    default_centre_of_gravity(4.348, VehicleClass::Powered)
}

/// The speed the locomotive overturns at in the curve \[km/h\].
fn critical() -> f64 {
    overturning_speed(RADIUS, 0.0, height(), 1.435) * 3.6
}

/// Of the size and the mass of the locomotive of the original's tests, as a wagon.
fn locomotive_text() -> Text {
    Text::wagon()
        .set("Param.", "M", 80_000)
        .set("Param.", "Mred", 16_000)
        .set("Dimensions:", "L", 15.915)
        .set("Dimensions:", "H", 4.348)
        .set("Dimensions:", "CoGH", height())
        .set("Wheels:", "Ad", 3.05)
        .set("Wheels:", "Bd", 8.5)
}

fn with(derailment: DerailmentModel) -> Settings {
    Settings {
        derailment,
        ..Settings::default()
    }
}

/// A vehicle at a speed \[km/h\] in the curve, on a track without a limit.
fn in_curve(definition: Arc<VehicleDefinition>, settings: Settings, speed: f64) -> Train {
    let mut train = Train::with(settings);
    train.rig.shape.radius = RADIUS;
    train.rig.track.max_speed = -1.0;
    train.rig.track.friction = 0.15;
    train.rig.track.id = Some(TrackId(1));
    train.add(definition, 0, Couplings::default(), speed);
    train
}

fn locomotive(settings: Settings, speed: f64) -> Train {
    in_curve(locomotive_text().read(), settings, speed)
}

fn steps(train: &mut Train, count: usize) {
    for _ in 0..count {
        train.step();
    }
}

fn outcome(train: &Train) -> Outcome {
    train.state(0).derailment.outcome
}

fn reports(train: &Train) -> i32 {
    train.state(0).derailment.reports
}

/// The share of the weight in the mass which its wheels turn with.
fn weight_share(train: &Train) -> f64 {
    let definition = train.vehicle(0).definition();
    let total = train.state(0).body.mass.total;
    (total - definition.fiz.body.rotating_mass) / total
}

#[test]
fn below_the_overturning_speed_it_runs_on() {
    let mut train = locomotive(Settings::default(), critical() - 5.0);
    steps(&mut train, 300);
    assert!(!is_derailed(&train, 0));
    assert_eq!(outcome(&train), Outcome::None);
}

#[test]
fn over_it_it_falls_over_and_slides_to_a_stop_on_its_side() {
    let mut train = locomotive(Settings::default(), critical() + 5.0);
    let vehicle = train.vehicle(0);
    assert_near(
        centre_of_gravity(vehicle.definition(), &vehicle.state),
        height(),
        1e-6,
    );
    // 2 m at 113 km/h is 0.07 s
    steps(&mut train, 10);
    assert!(is_derailed(&train, 0));
    assert_eq!(outcome(&train), Outcome::Overturned);
    // not stopped dead as by the model of the original: it slows down at the friction of a vehicle on its side
    let start = train.speed(0) / 3.6;
    assert!(start > 0.95 * (critical() + 5.0) / 3.6);
    steps(&mut train, 100);
    let slowed = start - train.speed(0) / 3.6;
    assert_near(slowed, OVERTURNED_FRICTION * GRAVITY * weight_share(&train), 0.05);
    steps(&mut train, 2000);
    assert_eq!(train.speed(0), 0.0);
}

#[test]
fn a_higher_centre_of_gravity_overturns_it_slower() {
    let high = locomotive_text().set("Dimensions:", "CoGH", 2.2).read();
    let mut train = in_curve(high, Settings::default(), critical() - 5.0);
    steps(&mut train, 50);
    assert_eq!(outcome(&train), Outcome::Overturned);
}

#[test]
fn it_overturns_at_the_same_speed_with_any_step() {
    for dt in [0.01, 0.05] {
        for (speed, wanted) in [(2.0, Outcome::Overturned), (-2.0, Outcome::None)] {
            let mut train = locomotive(Settings::default(), critical() + speed);
            train.dt = dt;
            train.run(1.0);
            assert_eq!(outcome(&train), wanted, "{speed} km/h over, {dt} s");
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn real_vehicles_have_their_centres_of_gravity() {
    let (Some(locomotive), Some(wagon)) = (real("4e_v1/4e"), real("430w_v2/430w")) else {
        return;
    };
    let of = |train: &Train| centre_of_gravity(train.vehicle(0).definition(), train.state(0));
    assert_near(of(&Train::of(locomotive.clone())), height(), 1e-5);
    let mut train = Train::of(wagon);
    let empty = of(&train);
    assert_near(
        empty,
        default_centre_of_gravity(3.235, VehicleClass::Unpowered),
        1e-5,
    );
    load(&mut train, 0, "coal", 59.5);
    assert!(of(&train) > empty + 0.5);
    // the real locomotive opens its line breaker as it falls over
    let mut train = in_curve(locomotive, Settings::default(), critical() + 5.0);
    train.vehicle_mut(0).state.traction.main.line_breaker.closed = true;
    steps(&mut train, 10);
    assert_eq!(outcome(&train), Outcome::Overturned);
    assert!(!train.state(0).traction.main.line_breaker.closed);
}

#[test]
fn without_the_derailments_no_speed_is_too_high() {
    let mut train = locomotive(with(DerailmentModel::Off), 160.0);
    steps(&mut train, 300);
    assert!(!is_derailed(&train, 0));
}

#[test]
fn the_draw_of_the_original_stops_it_dead() {
    for model in [DerailmentModel::Old, DerailmentModel::Monitor] {
        let mut train = locomotive(with(model), 160.0);
        steps(&mut train, 600);
        // far over its threshold the draw comes out at once
        assert!(is_derailed(&train, 0));
        assert_eq!(outcome(&train), Outcome::None);
        assert!(train.speed(0).abs() < 0.04);
        assert!(!train.turn(0, |turn| leaves_track(turn)));
        // at the end of the track it stays on it as well, and nothing pulls it off
        let mut ending = locomotive(with(model), 40.0);
        ending.rig.shape.radius = 0.0;
        step_with(&mut ending, 0, |input| input.track.damage = TrackDamage::NO_RAIL);
        assert!(is_derailed(&ending, 0));
        assert_eq!(outcome(&ending), Outcome::None);
        assert!(!ending.turn(0, |turn| leaves_track(turn)));
        let mut pulled = locomotive(with(model), 40.0);
        let pull = VehicleCommand::PullOff {
            side: 1,
            acceleration: 5.0,
            why: "test".to_owned(),
        };
        assert!(!pulled.command(0, pull));
        assert!(!is_derailed(&pulled, 0));
    }
}

#[test]
fn the_brake_hoses_tear() {
    let mut train = locomotive(Settings::default(), 150.0);
    train.vehicle_mut(0).state.couplers[End::Rear].couplings = HOOK_AND_BRAKE_HOSE;
    steps(&mut train, 20);
    assert_eq!(outcome(&train), Outcome::Overturned);
    assert!(train.state(0).air.brakes.alarm_chain);
}

#[test]
fn stopped_off_the_rails_it_stays_put_on_a_slope() {
    let mut train = locomotive(always_stepped(), 150.0);
    train.rig.shape.slope = 0.01;
    steps(&mut train, 2000);
    assert_eq!((outcome(&train), train.speed(0)), (Outcome::Overturned, 0.0));
    for _ in 0..500 {
        train.step();
        let body = &train.state(0).body;
        assert_eq!((body.velocity, body.acceleration), (0.0, 0.0));
    }
}

#[test]
fn back_on_the_rails_the_torn_hoses_are_whole_again() {
    for broken in [false, true] {
        let mut train = locomotive(Settings::default(), 150.0);
        train.vehicle_mut(0).state.couplers[End::Rear].couplings = HOOK_AND_BRAKE_HOSE;
        steps(&mut train, 20);
        assert!(train.state(0).air.brakes.alarm_chain);
        // those of a broken coupler wait for its repair
        train.vehicle_mut(0).state.couplers[End::Rear].broken = broken;
        train.command(0, VehicleCommand::Rerail);
        assert_eq!(outcome(&train), Outcome::None);
        assert_eq!(train.state(0).air.brakes.alarm_chain, broken);
    }
    // a handle pulled by hand in a vehicle which stands on the rails stays so
    let mut train = locomotive(Settings::default(), 0.0);
    train.vehicle_mut(0).state.air.brakes.alarm_chain = true;
    train.command(0, VehicleCommand::Rerail);
    assert!(train.state(0).air.brakes.alarm_chain);
}

/// Fallen over in the curve on a slope, stopped, and repaired.
fn repaired() -> Train {
    let mut train = locomotive(Settings::default(), 150.0);
    train.rig.shape.slope = 0.02;
    steps(&mut train, 2000);
    assert_eq!((outcome(&train), train.speed(0)), (Outcome::Overturned, 0.0));
    train.command(0, VehicleCommand::RepairDamage);
    let state = train.state(0);
    assert!(state.body.damage == Damage::NONE);
    assert_eq!((outcome(&train), state.derailment.distance), (Outcome::None, 0.0));
    assert_eq!((state.body.offset_across, state.body.offset_up), (0.0, 0.0));
    train
}

#[test]
fn repaired_it_derails_as_one_which_never_did() {
    let mut train = repaired();
    train.rig.shape = rsz_physics::TrackShape::default();
    let mut fresh = locomotive(Settings::default(), 60.0);
    fresh.rig.shape = train.rig.shape;
    train.vehicle_mut(0).state.body.velocity = 60.0 / 3.6;
    train.vehicle_mut(0).state.body.acceleration = 0.0;
    for train in [&mut train, &mut fresh] {
        let reason = DerailReason::TooFast;
        train.command(0, VehicleCommand::Derail { reason });
        assert_eq!(outcome(train), Outcome::None);
        assert!(train.speed(0) > 36.0);
        // stopped dead in 1.1 s from 39 km/h; with the friction of the overturned one it would still go at 23 km/h
        steps(train, 150);
        assert!(train.speed(0).abs() < 0.04, "{}", train.speed(0));
    }
}

#[test]
fn repaired_it_rolls_away_down_the_slope() {
    let mut train = repaired();
    train.rig.shape.radius = 0.0;
    steps(&mut train, 300);
    let speed = train.speed(0).abs() / 3.6;
    assert!(speed > 0.4 && speed < 3.0 * 0.02 * GRAVITY, "{speed}");
}

#[test]
fn repaired_and_too_fast_again_it_falls_over_again() {
    let mut train = repaired();
    train.rig.shape.slope = 0.0;
    train.vehicle_mut(0).state.body.velocity = 150.0 / 3.6;
    steps(&mut train, 20);
    assert_eq!(outcome(&train), Outcome::Overturned);
}

#[test]
fn the_damage_taken_off_by_a_scenery_puts_it_back_on_the_rails() {
    let set = |train: &mut Train, damage: Damage, way: f64| {
        let number = f64::from(damage.0);
        train.turn(0, |turn| {
            run_command(
                turn,
                WireCommand::SetDamage,
                number,
                way,
                Couplings::default(),
                "",
            )
        })
    };
    let mut train = locomotive(Settings::default(), 150.0);
    steps(&mut train, 20);
    assert_eq!(outcome(&train), Outcome::Overturned);
    // another flag taken off leaves it off them
    set(&mut train, Damage::ENGINE, 1.0);
    set(&mut train, Damage::ENGINE, -1.0);
    assert_eq!(outcome(&train), Outcome::Overturned);
    assert!(set(&mut train, Damage::DERAILED, -1.0));
    assert!(!is_derailed(&train, 0));
    assert_eq!(outcome(&train), Outcome::None);
    // and what a collision did with it
    let flank = VehicleCommand::DerailFlank {
        side: 1,
        acceleration: 2.0,
        why: String::new(),
    };
    assert!(train.command(0, flank));
    assert_eq!(train.state(0).derailment.reason, Reason::FlankCollision);
    set(&mut train, Damage::DERAILED, -1.0);
    let derailment = &train.state(0).derailment;
    assert_eq!(
        (derailment.outcome, derailment.reason),
        (Outcome::None, Reason::None)
    );
    assert_eq!(derailment.collision, DerailReason::None);
}

#[test]
fn the_monitor_tells_once_on_a_track_what_the_criteria_would_do() {
    // over the speed the criteria overturn it at, under the threshold of the draw of the original
    let mut train = locomotive(with(DerailmentModel::Monitor), critical() + 2.0);
    train.rig.fleet.take_events();
    steps(&mut train, 100);
    assert!(!is_derailed(&train, 0));
    assert_eq!((outcome(&train), reports(&train)), (Outcome::None, 1));
    assert_eq!(train.state(0).derailment.reported_track, Some(Some(TrackId(1))));
    assert_eq!(told(&mut train.rig), ["physics.derailment.monitor_overturned"]);
    // and once more on the next one
    train.rig.track.id = Some(TrackId(2));
    steps(&mut train, 100);
    assert_eq!(reports(&train), 2);
    // and again on the same one after a repair
    train.command(0, VehicleCommand::RepairDamage);
    assert_eq!(train.state(0).derailment.reported_track, None);
    steps(&mut train, 100);
    assert_eq!(reports(&train), 3);
    assert!(!is_derailed(&train, 0));
    // under the criteria nothing is told
    let mut slower = locomotive(with(DerailmentModel::Monitor), critical() - 5.0);
    steps(&mut slower, 100);
    assert_eq!(reports(&slower), 0);
}

#[test]
fn the_speed_limit_of_the_track_is_trusted() {
    // a limit of 140 km/h, trusted up to 159 km/h, where the locomotive overturns at 108 km/h
    let on = |limit: f64, trusted: bool, speed: f64, count: usize| {
        let settings = Settings {
            derailment_trust_limits: trusted,
            ..Settings::default()
        };
        let mut train = locomotive(settings, speed);
        train.rig.track.max_speed = limit;
        steps(&mut train, count);
        (outcome(&train), reports(&train))
    };
    // under it, it stays on the rails and the track is named once
    assert_eq!(on(140.0, true, 130.0, 300), (Outcome::None, 1));
    assert_eq!(on(140.0, true, 165.0, 20), (Outcome::Overturned, 0));
    assert_eq!(on(-1.0, true, 130.0, 20).0, Outcome::Overturned);
    assert_eq!(on(140.0, false, 130.0, 20), (Outcome::Overturned, 0));
    for dt in [0.01, 0.05] {
        for (speed, wanted) in [(155.0, Outcome::None), (163.0, Outcome::Overturned)] {
            let mut train = locomotive(Settings::default(), speed);
            train.rig.track.max_speed = 140.0;
            train.dt = dt;
            train.run(1.0);
            assert_eq!(outcome(&train), wanted, "{speed} km/h, {dt} s");
        }
    }
    // the monitor tells what the criteria find, as without the trust
    let mut train = locomotive(with(DerailmentModel::Monitor), 110.0);
    train.rig.track.max_speed = 140.0;
    steps(&mut train, 100);
    assert!(!is_derailed(&train, 0));
    assert_eq!(reports(&train), 1);
}

#[test]
fn derailed_by_the_criteria_it_leaves_the_track_and_slides_on_the_ground() {
    let mut train = locomotive(Settings::default(), critical() + 20.0);
    steps(&mut train, 10);
    let derailment = train.state(0).derailment.clone();
    assert_eq!(derailment.outcome, Outcome::Overturned);
    assert_eq!(derailment.cause, LeavingCause::Overturned);
    assert!(derailment.acceleration > 0.0);
    assert!(train.turn(0, |turn| leaves_track(turn)));
    let start = Start {
        position: DVec3::ZERO,
        front: DVec3::Z,
        line: DVec3::Z,
        speed: train.speed(0) / 3.6,
        reason: derailment.cause,
        outward: 1,
        acceleration: derailment.acceleration,
    };
    let shape = BodyShape {
        length: 15.915,
        width: 2.903,
        height: 4.348,
        centre_of_gravity: height(),
        contact_spacing: contact_spacing(1.435),
        base: 8.0,
        ..BodyShape::default()
    };
    train.turn(0, |turn| {
        offtrack::begin(turn, &start, &shape, &FlatGround(-0.6), &Scatter::default());
        assert!(!leaves_track(turn));
    });
    // tipping over on its outer wheels it hardly slows down
    let before = train.speed(0) / 3.6;
    steps(&mut train, 20);
    let slowed = (before - train.speed(0) / 3.6) / 0.2;
    assert_near(slowed, GUIDED_FRICTION * GRAVITY * weight_share(&train), 0.1);
    // back on the rails, not off the track any more, and what derailed it forgotten
    train.command(0, VehicleCommand::RepairDamage);
    assert!(!train.turn(0, |turn| leaves_track(turn)));
    let state = train.state(0);
    assert!(!state.off_track.active);
    assert_eq!(state.derailment.cause, LeavingCause::OffRails);
    assert_eq!(state.derailment.acceleration, 0.0);
}

#[test]
fn off_the_end_of_the_track_it_slides_straight_on_on_its_wheels() {
    let mut train = locomotive(Settings::default(), 40.0);
    train.rig.shape.radius = 0.0;
    step_with(&mut train, 0, |input| input.track.damage = TrackDamage::NO_RAIL);
    let derailment = &train.state(0).derailment;
    assert!(is_derailed(&train, 0));
    assert_eq!(
        (derailment.outcome, derailment.cause),
        (Outcome::OffRails, LeavingCause::EndOfTrack)
    );
    assert!(train.turn(0, |turn| leaves_track(turn)));
}

#[test]
fn a_coupling_pulls_it_off_upright_to_its_side() {
    let mut train = locomotive(Settings::default(), 40.0);
    let pull = || VehicleCommand::PullOff {
        side: -1,
        acceleration: 5.0,
        why: "test".to_owned(),
    };
    assert!(train.command(0, pull()));
    let derailment = &train.state(0).derailment;
    assert_eq!(
        (
            derailment.outcome,
            derailment.cause,
            derailment.side,
            derailment.acceleration
        ),
        (Outcome::OffRails, LeavingCause::PulledOff, -1, 5.0)
    );
    assert!(train.turn(0, |turn| leaves_track(turn)));
    // it is off the rails already
    assert!(!train.command(0, pull()));
    train.command(0, VehicleCommand::Rerail);
    let derailment = &train.state(0).derailment;
    assert_eq!(
        (
            derailment.outcome,
            derailment.cause,
            derailment.side,
            derailment.acceleration
        ),
        (Outcome::None, LeavingCause::OffRails, 0, 0.0)
    );
}

#[test]
fn at_a_switch_it_leaves_to_the_other_way() {
    let mut train = locomotive(Settings::default(), 40.0);
    let forked = VehicleCommand::DerailForked {
        side: 1,
        why: String::new(),
    };
    assert!(train.command(0, forked));
    let derailment = &train.state(0).derailment;
    assert_eq!((derailment.outcome, derailment.side), (Outcome::OffRails, 1));
    // the original gives no reason for it
    assert_eq!(derailment.reason, Reason::None);
    let mut train = locomotive(Settings::default(), 40.0);
    let trailed = VehicleCommand::DerailAtSwitch {
        side: -1,
        reason: Reason::TrailedSwitch,
        why: String::new(),
    };
    assert!(train.command(0, trailed));
    let derailment = &train.state(0).derailment;
    assert_eq!((derailment.side, derailment.reason), (-1, Reason::TrailedSwitch));
    assert_near(derailment.speed, 40.0, 1e-9);
}

#[test]
fn a_wreck_on_the_road_leaves_its_lane_with_the_new_derailments_only() {
    for (model, cause) in [
        (DerailmentModel::Physical, LeavingCause::Road),
        (DerailmentModel::Old, LeavingCause::OffRails),
    ] {
        let mut train = Train::with(with(model));
        let car = Text::wagon().set("Param.", "Category", "road").read();
        train.add(car, 0, Couplings::default(), 30.0);
        train.vehicle_mut(0).state.body.offset_across = 1.5;
        assert!(train.command(0, VehicleCommand::WreckOnRoad { why: String::new() }));
        assert!(is_road_wreck(train.state(0)));
        assert_eq!(train.state(0).derailment.cause, cause);
        // back on its wheels it keeps its place on the road
        train.command(0, VehicleCommand::Rerail);
        assert!(!is_road_wreck(train.state(0)));
        assert_eq!(train.state(0).body.offset_across, 1.5);
    }
}

#[test]
fn an_end_crushes_in_a_road_collision_up_to_its_limit() {
    let mut train = Train::of(Text::wagon().read());
    let mut press = |depth: f64| {
        let (end, why) = (End::Front, "test".to_owned());
        let done = train.command(0, VehicleCommand::CrushEnd { end, depth, why });
        (done, crush(&train, 0, End::Front))
    };
    assert_eq!(press(0.25), (true, 0.25));
    // nothing it can be crushed by
    assert_eq!(press(0.0), (false, 0.25));
    assert_eq!(press(-1.0), (false, 0.25));
    assert_eq!(press(100.0), (true, 4.0));
    assert_eq!(press(1.0), (false, 4.0));
    assert_eq!(crush(&train, 0, End::Rear), 0.0);
}
