// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_derail_motion.cpp
//! One vehicle off the rails, with the numbers and the tolerances of the tests of the original.

use std::f64::consts::PI;

use glam::{DVec2, DVec3};
use proptest::prelude::*;
use rsz_core::{ByEnd, GRAVITY};
use rsz_dynamics::derailment::{
    CLIMBING_LIMIT, OFF_RAILS_FRICTION, OVERTURNED_FRICTION, Suspension, VehicleClass, contact_spacing,
    default_centre_of_gravity, overturning_acceleration,
};

use super::body::ON_ITS_SIDE;
use super::contact::{BUFFER_LENGTH, EndForce};
use super::departure::{
    GUIDED_FRICTION, LATERAL_FRICTION, MOST_DEPARTURE, TYRE_FRICTION, departure_angle, draw_scatter,
    pull_ratio, seed_of, sliding_friction, stopping_distance,
};
use super::ground::{Formation, MeshGround, Site};
use super::state::{BodyShape, OffTrackState, Scatter};
use super::{FlatGround, Ground, LeavingCause, Start};

pub(super) const KMH: f64 = 1.0 / 3.6;
pub(super) const DEGREE: f64 = PI / 180.0;
pub(super) const BALLAST: FlatGround = FlatGround(-0.2);

/// `doctest::Approx(b).epsilon(epsilon)`.
pub(super) fn near_by(a: f64, b: f64, epsilon: f64) -> bool {
    (a - b).abs() < epsilon * (1.0 + a.abs().max(b.abs()))
}

/// `doctest::Approx(b)`.
#[track_caller]
pub(super) fn near(a: f64, b: f64) {
    assert!(near_by(a, b, 1.2e-5), "{a} is not {b}");
}

/// A locomotive of 80 t: its dimensions and the centre of gravity of its body.
fn locomotive() -> BodyShape {
    BodyShape {
        length: 15.915,
        width: 2.903,
        height: 4.348,
        centre_of_gravity: default_centre_of_gravity(4.348, VehicleClass::Powered),
        contact_spacing: contact_spacing(1.435),
        base: 8.0,
        ..BodyShape::default()
    }
}

/// The lateral acceleration the wheels of the locomotive lift at \[m/s2\].
pub(super) fn tipping_acceleration() -> f64 {
    overturning_acceleration(
        locomotive().centre_of_gravity,
        contact_spacing(1.435),
        &Suspension::default(),
    )
}

/// The track along +z at the height 0, its left (+x) the outside of the curve.
pub(super) fn leaving(speed: f64, reason: LeavingCause, outward: i32, acceleration: f64) -> Start {
    Start {
        position: DVec3::ZERO,
        front: DVec3::Z,
        line: DVec3::Z,
        speed,
        reason,
        outward,
        acceleration,
    }
}

fn turned_left(degrees: f64) -> DVec3 {
    let angle = degrees * DEGREE;
    DVec3::new(angle.sin(), 0.0, angle.cos())
}

/// The ground across the track: the top of the ballast 0.2 m under the rails out to 3 m on the right and the left, then on the
/// left a slope (rise per metre outwards) to a depth under the top. As a scenery has it, a level ground lies under it all.
struct Profile {
    slope: f64,
    depth: f64,
}

impl Ground for Profile {
    fn height(&self, x: f64, _z: f64, ceiling: f64) -> Option<f64> {
        const TOP: f64 = -0.2;
        const EDGE: f64 = 3.0;
        let bound = self.depth.abs();
        let floor = TOP.min(TOP + (self.slope * 1e6).clamp(-bound, bound));
        let surface = if x > EDGE {
            TOP + (self.slope * (x - EDGE)).clamp(-bound, bound)
        } else {
            TOP
        };
        Some(if surface <= ceiling { surface } else { floor })
    }
}

/// How a slide came out.
struct Slide {
    body: OffTrackState,
    time: f64,
    /// When it came to lie on its side.
    lying_at: Option<f64>,
}

/// The vehicle slides as its physics drive it: its speed along the heading falls with the friction of the motion and the gravity
/// of the grade under it, the distance of each step goes to the motion.
fn slide_with(start: &Start, ground: &dyn Ground, dt: f64, shape: &BodyShape) -> Slide {
    let mut body = OffTrackState::default();
    body.begin(start, shape, ground, &Scatter::default());
    let mut speed = start.speed;
    let mut time = 0.0;
    let mut lying_at = None;
    while time < 60.0 {
        let direction = if speed >= 0.0 { 1.0 } else { -1.0 };
        let deceleration = GRAVITY * (body.friction() * direction + body.grade);
        let mut next = speed - deceleration * dt;
        if next * speed <= 0.0 && body.grade.abs() <= body.friction() {
            next = 0.0;
        }
        speed = drive(&mut body, dt, speed, next, ground);
        time += dt;
        if body.is_lying() && lying_at.is_none() {
            lying_at = Some(time);
        }
        if body.is_at_rest() {
            break;
        }
    }
    Slide {
        body,
        time,
        lying_at,
    }
}

fn slide(start: &Start, ground: &dyn Ground) -> Slide {
    slide_with(start, ground, 0.01, &locomotive())
}

/// A step from a speed to the next one. Returns the speed the vehicle goes on with, turned round with its heading.
pub(super) fn drive(body: &mut OffTrackState, dt: f64, speed: f64, next: f64, ground: &dyn Ground) -> f64 {
    let reversals = body.reversals;
    body.step(dt, 0.5 * (speed + next) * dt, next, ground);
    if (body.reversals - reversals) % 2 == 0 {
        next
    } else {
        -next
    }
}

#[test]
fn the_distance_it_slides_goes_with_the_square_of_the_speed_and_against_the_friction() {
    let fast = stopping_distance(133.0 * KMH, OFF_RAILS_FRICTION, 0.0).unwrap();
    let slow = stopping_distance(40.0 * KMH, OFF_RAILS_FRICTION, 0.0).unwrap();
    assert!(near_by(fast, 154.6, 0.01));
    assert!(near_by(slow, 14.0, 0.01));
    assert!(near_by(fast / slow, 133.0 * 133.0 / (40.0 * 40.0), 1e-9));
    let on_side = stopping_distance(133.0 * KMH, OVERTURNED_FRICTION, 0.0).unwrap();
    assert!(near_by(
        on_side,
        fast * OFF_RAILS_FRICTION / OVERTURNED_FRICTION,
        1e-9
    ));
    // uphill sooner, downhill further, down a slope steeper than the friction it doesn't stop
    assert!(stopping_distance(40.0 * KMH, OFF_RAILS_FRICTION, 0.05).unwrap() < slow);
    assert!(stopping_distance(40.0 * KMH, OFF_RAILS_FRICTION, -0.05).unwrap() > slow);
    assert_eq!(
        stopping_distance(40.0 * KMH, OFF_RAILS_FRICTION, -(OFF_RAILS_FRICTION + 0.1)),
        None
    );
}

#[test]
fn off_the_end_of_the_track_it_slides_as_far_straight_on_upright() {
    for speed in [133.0, 40.0] {
        let start = leaving(speed * KMH, LeavingCause::EndOfTrack, 0, 0.0);
        let body = slide(&start, &BALLAST).body;
        let expected = stopping_distance(speed * KMH, OFF_RAILS_FRICTION, 0.0).unwrap();
        assert!(near_by(body.travelled, expected, 0.02), "{}", body.travelled);
        assert!(near_by(body.along(), body.travelled, 1e-6));
        assert!(body.across().abs() < 1e-6);
        assert_eq!(body.tipped(), 0.0);
        // on the top of the ballast, not on the rails nor under the ground
        near(body.pose.position.y, -0.2);
    }
}

#[test]
fn the_friction_rises_from_the_wheels_to_the_side() {
    assert_eq!(sliding_friction(0.0, false), OFF_RAILS_FRICTION);
    assert_eq!(sliding_friction(ON_ITS_SIDE, false), OVERTURNED_FRICTION);
    near(
        sliding_friction(0.5 * ON_ITS_SIDE, false),
        0.5 * (OFF_RAILS_FRICTION + OVERTURNED_FRICTION),
    );
    assert_eq!(sliding_friction(0.0, true), GUIDED_FRICTION);
}

#[test]
fn in_a_collision_and_off_the_end_it_goes_straight_on() {
    assert_eq!(departure_angle(LeavingCause::EndOfTrack, 30.0, 10.0), 0.0);
    assert_eq!(departure_angle(LeavingCause::Collision, 30.0, 10.0), 0.0);
    let start = leaving(100.0 * KMH, LeavingCause::Collision, 1, 5.0);
    assert!(slide(&start, &BALLAST).body.across().abs() < 1e-6);
}

#[test]
fn a_road_wreck_slides_on_its_tyres() {
    assert_eq!(departure_angle(LeavingCause::Road, 30.0, 10.0), 0.0);
    let car = BodyShape {
        length: 4.1 + 2.0 * BUFFER_LENGTH,
        width: 1.7,
        height: 1.45,
        centre_of_gravity: 0.55,
        contact_spacing: 1.45,
        base: 2.5,
        mass: 1000.0,
        ..BodyShape::default()
    };
    let road = FlatGround(0.0);
    let start = leaving(50.0 * KMH, LeavingCause::Road, 0, 0.0);
    let result = slide_with(&start, &road, 0.01, &car);
    let expected = stopping_distance(50.0 * KMH, TYRE_FRICTION, 0.0).unwrap();
    assert!(near_by(result.body.travelled, expected, 0.02));
    assert!(result.body.across().abs() < 1e-6);
    assert!(!result.body.is_lying());
    // thrown sideways by the hit and spinning it slides to a stop on its wheels
    let mut body = OffTrackState::default();
    body.begin(&start, &car, &road, &Scatter::default());
    body.kick(DVec3::new(8.0, 0.0, -5.0), -2.0);
    slide_to_rest(&mut body, &road);
    assert!(body.is_at_rest());
    assert!(!body.is_lying());
}

/// A road wreck slides on level ground till it rests, 30 s at most. Returns the most it tipped.
fn slide_to_rest(body: &mut OffTrackState, ground: &dyn Ground) -> f64 {
    let mut speed = body.speed;
    let mut most = 0.0_f64;
    for _ in 0..3000 {
        if body.is_at_rest() {
            break;
        }
        let direction = if speed >= 0.0 { 1.0 } else { -1.0 };
        let mut next = speed - GRAVITY * body.friction() * direction * 0.01;
        if next * speed <= 0.0 {
            next = 0.0;
        }
        speed = drive(body, 0.01, speed, next, ground);
        most = most.max(body.tipped().abs());
    }
    most
}

#[test]
fn climbing_the_rail_it_leaves_out_of_the_curve_upright() {
    for outward in [1, -1] {
        let start = leaving(100.0 * KMH, LeavingCause::OffRails, outward, 3.0);
        let body = slide(&start, &BALLAST).body;
        assert!(body.across() * f64::from(outward) > 1.0);
        assert_eq!(body.tipped(), 0.0);
        assert!(!body.is_lying());
    }
    // the faster the speed against the sideways one, the smaller the angle
    assert!(
        departure_angle(LeavingCause::OffRails, 40.0, 3.0)
            < departure_angle(LeavingCause::OffRails, 10.0, 3.0)
    );
    assert_eq!(
        departure_angle(LeavingCause::OffRails, 0.1, 1000.0),
        MOST_DEPARTURE
    );
    // backwards, out of the curve as well
    let body = slide(
        &leaving(-100.0 * KMH, LeavingCause::OffRails, 1, 3.0),
        &BALLAST,
    )
    .body;
    assert!(body.along() < -10.0);
    assert!(body.across() > 1.0);
    // pulled off by a coupling: to the side it is pulled to
    let body = slide(
        &leaving(50.0 * KMH, LeavingCause::PulledOff, -1, 2.0),
        &BALLAST,
    )
    .body;
    assert!(body.across() < -0.1);
}

#[test]
fn overturned_it_falls_on_its_side_out_of_the_curve() {
    for outward in [1, -1] {
        let start = leaving(
            120.0 * KMH,
            LeavingCause::Overturned,
            outward,
            2.0 * tipping_acceleration(),
        );
        let body = slide(&start, &BALLAST).body;
        let out = f64::from(outward);
        assert!(body.across() * out > 1.0);
        assert!(body.is_lying());
        near(body.tipped() * out, ON_ITS_SIDE);
        near(body.roll() * out, ON_ITS_SIDE);
        // lying on its side on the top of the ballast, the origin of its model is half the width of its body up
        near(body.pose.position.y, -0.2 + 0.5 * locomotive().width);
    }
}

#[test]
fn tipping_over_goes_as_far_as_the_overturning_went_over_its_limit() {
    let lying_at = |over: f64| {
        let start = leaving(
            120.0 * KMH,
            LeavingCause::Overturned,
            1,
            over * tipping_acceleration(),
        );
        slide(&start, &BALLAST).lying_at.unwrap()
    };
    let (barely, well, hard) = (lying_at(1.2), lying_at(2.0), lying_at(5.0));
    assert!(barely > well);
    assert!(well > hard);
    // it takes its time to fall over, it doesn't jump onto its side
    assert!(hard > 0.3);
    let upright = leaving(
        120.0 * KMH,
        LeavingCause::OffRails,
        1,
        2.0 * tipping_acceleration(),
    );
    assert_eq!(slide(&upright, &BALLAST).body.tipped(), 0.0);
}

#[test]
fn slowing_down_below_the_limit_the_curve_doesnt_tip_it_any_more() {
    let mut body = OffTrackState::default();
    let start = leaving(
        30.0 * KMH,
        LeavingCause::Overturned,
        1,
        1.05 * tipping_acceleration(),
    );
    body.begin(&start, &locomotive(), &BALLAST, &Scatter::default());
    for _ in 0..301 {
        body.step(0.01, 0.0, 0.0, &BALLAST);
    }
    assert!(!body.guided);
    assert_eq!(body.tipped(), 0.0);
}

#[test]
fn down_an_embankment_it_slides_and_falls_towards_the_bottom() {
    let embankment = Profile {
        slope: -1.0 / 1.5,
        depth: 4.0,
    };
    let start = Start {
        front: turned_left(4.0),
        ..leaving(90.0 * KMH, LeavingCause::OffRails, 0, 0.0)
    };
    let body = slide(&start, &embankment).body;
    assert!(body.across() > 4.0);
    assert!(body.pose.position.y < -1.5);
    assert!(body.is_lying());
    assert!(body.tipped() > 0.0);
}

#[test]
fn on_a_gentle_slope_it_leans_with_the_ground() {
    let gentle = Profile {
        slope: -1.0 / 6.0,
        depth: 4.0,
    };
    let start = Start {
        front: turned_left(6.0),
        ..leaving(80.0 * KMH, LeavingCause::OffRails, 0, 0.0)
    };
    let body = slide(&start, &gentle).body;
    assert!(!body.is_lying());
    assert_eq!(body.tipped(), 0.0);
    assert!(near_by(body.roll(), (1.0_f64 / 6.0).atan(), 0.05));
}

#[test]
fn a_lower_centre_of_gravity_tips_over_on_a_steeper_slope_only() {
    let slope = Profile {
        slope: -1.0 / 2.2,
        depth: 6.0,
    };
    let start = Start {
        front: turned_left(10.0),
        ..leaving(50.0 * KMH, LeavingCause::OffRails, 0, 0.0)
    };
    let low = BodyShape {
        centre_of_gravity: 0.9,
        height: 2.0,
        ..locomotive()
    };
    assert!(slide(&start, &slope).body.is_lying());
    assert!(!slide_with(&start, &slope, 0.01, &low).body.is_lying());
}

#[test]
fn in_a_cutting_it_climbs_the_bank_and_stops_sooner() {
    let cutting = Profile {
        slope: 1.0 / 1.5,
        depth: 4.0,
    };
    let start = Start {
        front: turned_left(4.0),
        ..leaving(60.0 * KMH, LeavingCause::OffRails, 0, 0.0)
    };
    let level = slide(&start, &BALLAST).body;
    let body = slide(&start, &cutting).body;
    assert!(body.travelled < level.travelled);
    assert!(body.pose.position.y > -0.2);
    assert!(body.roll() < 0.0);
}

#[test]
fn it_doesnt_sink_into_the_ground_it_falls_off_a_step() {
    let wall = Profile {
        slope: -100.0,
        depth: 3.0,
    };
    let start = Start {
        front: turned_left(20.0),
        ..leaving(40.0 * KMH, LeavingCause::OffRails, 0, 0.0)
    };
    let mut body = OffTrackState::default();
    body.begin(&start, &locomotive(), &wall, &Scatter::default());
    let mut lowest = 0.0_f64;
    let mut speed = start.speed;
    for _ in 0..1000 {
        let next = (speed - GRAVITY * body.friction() * 0.01).max(0.0);
        body.step(0.01, 0.5 * (speed + next) * 0.01, next, &wall);
        speed = next;
        let position = body.pose.position;
        let ground = wall.height(position.x, position.z, 1e9).unwrap();
        assert!(position.y >= ground - 1e-9);
        lowest = lowest.min(position.y);
    }
    assert!(lowest < -3.0);
}

#[test]
fn the_step_of_the_simulation_changes_nothing() {
    let embankment = Profile {
        slope: -1.0 / 1.5,
        depth: 4.0,
    };
    let down = Start {
        front: turned_left(4.0),
        ..leaving(60.0 * KMH, LeavingCause::OffRails, 0, 0.0)
    };
    let overturning = leaving(
        120.0 * KMH,
        LeavingCause::Overturned,
        -1,
        2.0 * tipping_acceleration(),
    );
    let climbing = leaving(100.0 * KMH, LeavingCause::OffRails, 1, 3.0);
    let at = |start: &Start, ground: &dyn Ground, dt| slide_with(start, ground, dt, &locomotive());
    let fine = at(&down, &embankment, 0.01);
    let fine_tip = at(&overturning, &BALLAST, 0.01);
    let fine_climb = at(&climbing, &BALLAST, 0.01);
    for dt in [0.03, 0.05] {
        let coarse = at(&down, &embankment, dt);
        assert!(near_by(coarse.body.travelled, fine.body.travelled, 0.02));
        assert!(near_by(coarse.body.across(), fine.body.across(), 0.05));
        assert_eq!(coarse.body.is_lying(), fine.body.is_lying());
        let coarse = at(&overturning, &BALLAST, dt);
        assert!(near_by(coarse.body.travelled, fine_tip.body.travelled, 0.02));
        assert!(near_by(coarse.body.across(), fine_tip.body.across(), 0.02));
        assert!(near_by(
            coarse.lying_at.unwrap(),
            fine_tip.lying_at.unwrap(),
            0.1
        ));
        let coarse = at(&climbing, &BALLAST, dt);
        assert!(near_by(coarse.body.across(), fine_climb.body.across(), 0.02));
        assert!(coarse.time > 0.0);
    }
}

#[test]
fn the_triangles_of_the_terrain() {
    let v = DVec3::new;
    // a square 10 m wide at 2 m rising to 4 m along x, and a roof over half of it at 10 m
    let triangles = [
        [v(0.0, 2.0, 0.0), v(10.0, 4.0, 0.0), v(10.0, 4.0, 10.0)],
        [v(0.0, 2.0, 0.0), v(10.0, 4.0, 10.0), v(0.0, 2.0, 10.0)],
        [v(0.0, 10.0, 0.0), v(5.0, 10.0, 0.0), v(0.0, 10.0, 10.0)],
    ];
    let terrain = MeshGround::new(&triangles, DVec2::splat(-5.0), DVec2::splat(15.0), 2.0);
    assert_eq!(terrain.len(), 3);
    near(terrain.height(5.0, 5.0, 8.0).unwrap(), 3.0);
    near(terrain.height(7.5, 2.5, 8.0).unwrap(), 3.5);
    // under the roof the ground, over it the roof
    near(terrain.height(1.0, 1.0, 8.0).unwrap(), 2.2);
    near(terrain.height(1.0, 1.0, 12.0).unwrap(), 10.0);
    assert_eq!(terrain.height(12.0, 5.0, 8.0), None);
    assert_eq!(terrain.height(50.0, 5.0, 8.0), None);
    assert!(terrain.covers(14.0, -4.0));
    assert!(!terrain.covers(16.0, 0.0));
    let covers = |a, b, c, d| terrain.covers_area(DVec2::new(a, b), DVec2::new(c, d));
    assert!(covers(-5.0, -5.0, 15.0, 15.0));
    assert!(covers(0.0, 2.0, 10.0, 12.0));
    assert!(!covers(0.0, 2.0, 10.0, 16.0));
    assert!(!covers(-6.0, 0.0, 0.0, 1.0));
    // cut down to the ground under a vehicle at rest
    let under = terrain.cropped(DVec2::new(6.0, 0.0), DVec2::new(9.0, 4.0));
    assert_eq!(under.len(), 2);
    near(under.height(7.5, 2.5, 8.0).unwrap(), 3.5);
    assert!(under.covers(6.0, 4.0));
    assert!(!under.covers(5.0, 2.0));
    assert_eq!(under.height(5.0, 2.0, 8.0), None);
    assert_eq!(terrain.cropped(DVec2::splat(0.5), DVec2::ONE).len(), 3);
    assert!(
        terrain
            .cropped(DVec2::splat(20.0), DVec2::splat(30.0))
            .is_empty()
    );
}

#[test]
fn the_bed_of_the_track_lies_over_the_terrain() {
    let bed = Formation {
        point: DVec3::new(0.0, 10.0, 0.0),
        ..Formation::default()
    };
    near(bed.height(1.5, 100.0), 9.8);
    near(bed.height(-2.0, -50.0), 9.8);
    near(bed.height(3.5, 0.0), 9.8 - 1.0);
    let low = FlatGround(7.0);
    let embankment = Site {
        terrain: Some(&low),
        bed,
    };
    near(embankment.height(0.0, 0.0, 12.0).unwrap(), 9.8);
    near(embankment.height(4.0, 0.0, 12.0).unwrap(), 9.8 - 2.0 / 1.5);
    near(embankment.height(20.0, 0.0, 12.0).unwrap(), 7.0);
    let bare = Site { terrain: None, bed };
    near(bare.height(20.0, 0.0, 12.0).unwrap(), 9.8);
    // an embankment higher than the toe of the bed: the slope goes on down to the field
    let deep = FlatGround(4.8);
    let high = Site {
        terrain: Some(&deep),
        bed,
    };
    near(high.height(8.0, 0.0, 12.0).unwrap(), 9.8 - 6.0 / 1.5);
    near(high.height(20.0, 0.0, 12.0).unwrap(), 4.8);
    assert!(bed.reaches(2.0 + 3.0 * 1.5, 0.0));
    assert!(!bed.reaches(2.0 + 3.0 * 1.5 + 0.1, 0.0));
}

#[test]
fn where_the_terrain_has_no_ground_there_is_none_past_the_bed() {
    let bed = Formation {
        point: DVec3::new(0.0, 10.0, 0.0),
        ..Formation::default()
    };
    let v = |x, z| DVec3::new(x, 8.8, z);
    let field = [
        [v(-20.0, -20.0), v(20.0, -20.0), v(20.0, 20.0)],
        [v(-20.0, -20.0), v(20.0, 20.0), v(-20.0, 20.0)],
    ];
    let terrain = MeshGround::new(
        &field,
        DVec2::splat(-20.0),
        DVec2::splat(20.0),
        MeshGround::CELL,
    );
    let ground = Site {
        terrain: Some(&terrain),
        bed,
    };
    near(ground.height(10.0, 0.0, 12.0).unwrap(), 8.8);
    near(ground.height(3.0, 0.0, 12.0).unwrap(), 9.8 - 1.0 / 1.5);
    // past the field, on the slope of the bed: the slope, down to its toe
    near(ground.height(4.0, 30.0, 12.0).unwrap(), 9.8 - 2.0 / 1.5);
    assert_eq!(ground.height(100.0, 0.0, 12.0), None);
    assert_eq!(ground.height(30.0, 30.0, 12.0), None);
}

#[test]
fn a_coupling_pulling_sideways_against_the_load_of_a_wheel() {
    assert_eq!(pull_ratio(300e3, 0.0, 80e3, 4), 0.0);
    near(
        pull_ratio(300e3, 30.0 * DEGREE, 80e3, 4),
        0.5 * 150e3 / (80e3 * GRAVITY / 8.0),
    );
    assert_eq!(
        pull_ratio(-300e3, -30.0 * DEGREE, 80e3, 4),
        pull_ratio(300e3, 30.0 * DEGREE, 80e3, 4)
    );
    assert!(pull_ratio(300e3, 30.0 * DEGREE, 20e3, 4) > CLIMBING_LIMIT);
    assert!(pull_ratio(300e3, 30.0 * DEGREE, 80e3, 4) < CLIMBING_LIMIT);
}

/// A push of 1 N times the numbers across, or along, at the front end of the body.
fn at_front(shape: &BodyShape, force: DVec3) -> ByEnd<EndForce> {
    let point = DVec3::new(0.0, 1.0, 0.5 * shape.length);
    ByEnd::new(EndForce { force, point }, EndForce::default())
}

#[test]
fn a_push_off_the_middle_turns_the_body() {
    let shape = BodyShape {
        mass: 80e3,
        ..locomotive()
    };
    let start = leaving(0.0, LeavingCause::OffRails, 0, 0.0);
    for side in [1.0, -1.0] {
        let mut body = OffTrackState::default();
        body.begin(&start, &shape, &BALLAST, &Scatter::default());
        for _ in 0..50 {
            body.load_ends(&at_front(&shape, DVec3::X * (side * 300e3)));
            body.step(0.01, 0.0, 0.0, &BALLAST);
        }
        assert!(body.yaw_rate * side > 0.0);
        assert!(body.yaw() * side > 0.0);
        // through the middle along the body it doesn't turn it
        let mut straight = OffTrackState::default();
        straight.begin(&start, &shape, &BALLAST, &Scatter::default());
        straight.load_ends(&at_front(&shape, DVec3::Z * -300e3));
        straight.step(0.5, 0.0, 0.0, &BALLAST);
        assert_eq!(straight.yaw(), 0.0);
        // 30 kN across: the friction holds it, once it stands on the ground
        let rails = FlatGround(0.0);
        let mut held = OffTrackState::default();
        held.begin(&start, &shape, &rails, &Scatter::default());
        held.load_ends(&at_front(&shape, DVec3::X * (side * 30e3)));
        held.step(0.5, 0.0, 0.0, &rails);
        assert_eq!(held.yaw(), 0.0);
        assert!(held.is_at_rest());
    }
}

#[test]
fn the_friction_stops_the_turning() {
    let shape = BodyShape {
        mass: 80e3,
        ..locomotive()
    };
    let spin = Scatter {
        yaw_rate: 0.5,
        ..Scatter::default()
    };
    for speed in [0.0, 30.0] {
        let mut body = OffTrackState::default();
        body.begin(
            &leaving(speed, LeavingCause::OffRails, 0, 0.0),
            &shape,
            &BALLAST,
            &spin,
        );
        let mut current = speed;
        let mut most = 0.0_f64;
        let mut halfway = 0.0;
        for _ in 0..3000 {
            if body.is_at_rest() {
                break;
            }
            let next = (current - GRAVITY * body.friction() * 0.01).max(0.0);
            body.step(0.01, 0.5 * (current + next) * 0.01, next, &BALLAST);
            if current > 0.5 * speed && next <= 0.5 * speed {
                halfway = body.yaw_rate;
            }
            current = next;
            most = most.max(body.yaw_rate.abs());
        }
        assert!(body.is_at_rest());
        assert_eq!(body.yaw_rate, 0.0);
        assert!(most <= 0.5 + 1e-9);
        assert!(body.yaw() > 0.0);
        if speed > 0.0 {
            assert!(halfway < 0.4);
            assert!(body.yaw() < 180.0 * DEGREE);
        } else {
            assert!(body.yaw() < 15.0 * DEGREE);
        }
    }
}

#[test]
fn a_body_going_askew_slides_harder_and_its_way_turns_to_it() {
    let shape = BodyShape {
        mass: 80e3,
        ..locomotive()
    };
    let askew = Scatter {
        yaw: 20.0 * DEGREE,
        ..Scatter::default()
    };
    let mut body = OffTrackState::default();
    body.begin(
        &leaving(30.0, LeavingCause::OffRails, 0, 0.0),
        &shape,
        &BALLAST,
        &askew,
    );
    assert!(body.friction() > OFF_RAILS_FRICTION);
    assert!(body.friction() < LATERAL_FRICTION);
    let off = |body: &OffTrackState| (body.heading.x.atan2(body.heading.z) - body.yaw()).abs();
    let before = off(&body);
    let mut current = 30.0;
    for _ in 0..100 {
        let next = current - GRAVITY * body.friction() * 0.01;
        body.step(0.01, 0.5 * (current + next) * 0.01, next, &BALLAST);
        current = next;
    }
    assert!(off(&body) < before);
}

#[test]
fn the_same_seed_gives_the_same_scatter() {
    let one = draw_scatter(seed_of(7, b"coach1"));
    assert_eq!(one, draw_scatter(seed_of(7, b"coach1")));
    assert_ne!(one.yaw, draw_scatter(seed_of(8, b"coach1")).yaw);
    assert_ne!(one.yaw, draw_scatter(seed_of(7, b"coach2")).yaw);
    let mut bites = 0;
    for seed in 0..300 {
        let scatter = draw_scatter(seed);
        assert!(scatter.departure.abs() <= 0.01);
        assert!(scatter.yaw.abs() <= 0.02);
        assert!(scatter.yaw_rate.abs() <= 0.02);
        assert!(scatter.friction_front >= 0.85);
        assert!(scatter.friction_rear <= 1.15);
        assert!(scatter.dig_in < 0.0 || (0.2..=1.5).contains(&scatter.dig_in));
        bites += i32::from(scatter.dig_in >= 0.0);
    }
    assert!((151..250).contains(&bites));
}

/// A car of the usual shape, as a road wreck.
fn car() -> BodyShape {
    BodyShape {
        length: 4.2 + 2.0 * BUFFER_LENGTH,
        width: 1.75,
        height: 1.45,
        centre_of_gravity: 0.38 * 1.45,
        contact_spacing: 0.85 * 1.75,
        base: 2.5,
        mass: 1200.0,
        ..BodyShape::default()
    }
}

/// A road wreck on the axis of a road along +z, thrown across it at a speed.
fn throw_across(speed: f64, ground: &dyn Ground) -> OffTrackState {
    let mut body = OffTrackState::default();
    let start = leaving(0.0, LeavingCause::Road, 0, 0.0);
    body.begin(&start, &car(), ground, &Scatter::default());
    body.kick(DVec3::X * speed, 0.0);
    slide_to_rest(&mut body, ground);
    body
}

#[test]
fn a_road_wreck_trips_over_off_the_road() {
    let field = FlatGround(0.0);
    let road = Formation {
        depth: 0.0,
        half_width: 3.0,
        slope: 3.0,
        ..Formation::default()
    };
    let verge = Site {
        terrain: Some(&field),
        bed: road,
    };
    let bare = Site {
        terrain: None,
        bed: road,
    };
    assert!(verge.is_firm(2.9, 0.0));
    assert!(!verge.is_firm(3.1, 0.0));
    assert!(bare.is_firm(10.0, 0.0));
    // thrown from the edge of the road: at the speed it reaches the field with
    let kerb = Site {
        terrain: Some(&field),
        bed: Formation {
            half_width: 0.0,
            ..road
        },
    };
    let tripping = (2..=40)
        .map(|step| 0.5 * f64::from(step))
        .find(|speed| throw_across(*speed, &kerb).is_lying())
        .unwrap();
    // the order of the critical sliding velocity of the cars: not at walking speed, by 30 km/h
    assert!((3.0..=30.0 * KMH).contains(&tripping), "{tripping}");
    let walking = throw_across(5.0 * KMH, &verge);
    assert!(!walking.is_lying());
    assert!(walking.is_at_rest());
    assert!(!throw_across(50.0 * KMH, &bare).is_lying());
    let tripped = throw_across(40.0 * KMH, &verge);
    assert!(tripped.is_lying());
    assert!(tripped.is_at_rest());
}

proptest! {
    #[test]
    fn no_motion_ever_ends_in_no_number(
        speed in -200.0_f64..200.0,
        acceleration in -50.0_f64..50.0,
        dt in prop_oneof![Just(f64::NAN), Just(f64::INFINITY), -1.0_f64..5.0],
        force in prop_oneof![Just(f64::NAN), -1e7_f64..1e7],
        height in prop_oneof![Just(f64::NAN), Just(f64::INFINITY), -100.0_f64..100.0],
        seed: u32,
    ) {
        let shape = BodyShape { mass: 80e3, ..locomotive() };
        let ground = FlatGround(height);
        let mut body = OffTrackState::default();
        let start = leaving(speed, LeavingCause::Overturned, 1, acceleration);
        body.begin(&start, &shape, &ground, &draw_scatter(seed));
        for _ in 0..20 {
            body.load_ends(&at_front(&shape, DVec3::X * force));
            body.step(dt, speed * 0.01, speed, &ground);
        }
        prop_assert!(body.pose.position.is_finite());
        prop_assert!(body.friction().is_finite());
        prop_assert!(body.speed.is_finite());
    }

    #[test]
    fn no_terrain_is_too_much(
        corners in prop::collection::vec(prop::array::uniform3(
            prop::array::uniform3(prop_oneof![Just(f64::NAN), Just(1e300), -1e6_f64..1e6])), 0..40),
        low in prop::array::uniform2(prop_oneof![Just(f64::INFINITY), Just(-1e12), -1e6_f64..1e6]),
        size in prop::array::uniform2(prop_oneof![Just(f64::NAN), Just(1e12), -10.0_f64..1e5]),
        x in -1e6_f64..1e6,
    ) {
        let triangles: Vec<_> = corners.iter().map(|triangle| triangle.map(DVec3::from_array)).collect();
        let low = DVec2::from_array(low);
        let ground = MeshGround::new(&triangles, low, low + DVec2::from_array(size), 8.0);
        if let Some(height) = ground.height(x, x, 1e300) {
            prop_assert!(height.is_finite());
        }
    }
}
