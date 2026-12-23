// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_derail_motion.cpp
//! Two vehicles, or a train, off the rails, with the numbers and the tolerances of the tests of the original.

use std::f64::consts::{FRAC_PI_2, PI};

use glam::DVec3;
use rsz_core::{ByEnd, End, GRAVITY};
use rsz_dynamics::derailment::{CLIMBING_LIMIT, VehicleClass, contact_spacing, default_centre_of_gravity};

use super::contact::{
    BUFFER_HALF_SPACING, BUFFER_HEAD, BUFFER_HEIGHT, BUFFER_LENGTH, BUFFER_LIMIT, CONTACT_CORRECTION,
    CONTACT_RESTITUTION, CONTACT_SLOP, Contact, ContactBody, EndForce, EndPoint, Footprint, HOOK_DEPTH,
    collide, contact_impulse, footprint_of, force_on, meet,
};
use super::departure::{departure_angle, draw_scatter, pull_ratio, seed_of};
use super::motion_tests::{BALLAST, DEGREE, KMH, drive, leaving, near, near_by, tipping_acceleration};
use super::state::{BodyPose, BodyShape, OffTrackState, Scatter};
use super::{LeavingCause, Start};

/// A coach of 40 t, 24.5 m over the buffers.
fn coach() -> BodyShape {
    BodyShape {
        length: 24.5,
        width: 2.825,
        height: 4.05,
        centre_of_gravity: default_centre_of_gravity(4.05, VehicleClass::Unpowered),
        contact_spacing: contact_spacing(1.435),
        base: 17.2,
        mass: 40e3,
        ..BodyShape::default()
    }
}

fn end_at(point: [f64; 3], outward: DVec3) -> EndPoint {
    EndPoint {
        point: DVec3::from_array(point),
        outward,
        roll: 0.0,
        crush: 0.0,
    }
}

#[test]
fn the_buffers_and_the_coupling_of_two_ends() {
    // two ends facing each other, the second 10 degrees to the left of the axis of the first, the buffers pressed 20 mm
    let first = end_at([0.0, 1.0, 0.0], DVec3::Z);
    let angle = 10.0 * DEGREE;
    let bent = DVec3::new(angle.sin(), 0.0, angle.cos());
    let second = end_at([0.0, 1.0, -0.02], -bent);
    let pressed = meet(&first, &second);
    near(pressed.bend, angle);
    near(pressed.gap, -0.02 * (0.5 * angle).cos());
    near(pressed.overlap, 1.0);
    // the push of the buffers: against the bisector of the bend, through the inner buffer (to the left); less far out once the
    // push is more than a buffer takes
    let light = force_on(&pressed, 200e3);
    near(light.force.z, -200e3 * (0.5 * angle).cos());
    near(light.force.x, -200e3 * (0.5 * angle).sin());
    let inner = BUFFER_HALF_SPACING * (0.5 * angle).cos();
    assert!(near_by(light.point.x, inner, 1e-3));
    let heavy = force_on(&pressed, 4.0 * BUFFER_LIMIT);
    assert!(near_by(heavy.point.x, 0.25 * inner, 1e-3));
    // a body lower by a buffer head misses the buffers of the other one: the push goes through the middle of the beams
    let mut low = second;
    low.point.y -= BUFFER_HEAD;
    near(force_on(&meet(&first, &low), 200e3).point.x, 0.0);
    // the other beam taken 1 m to the side: the gap is between the beams, the coupling pulls hook to hook
    let aside = EndPoint {
        point: DVec3::new(1.0, 1.0, 0.5),
        ..second
    };
    let pulled = meet(&first, &aside);
    assert!(near_by(pulled.gap, 1.0_f64.hypot(0.5), 0.1));
    let pull = force_on(&pulled, -100e3);
    let hooks = DVec3::new(1.0, 0.0, 0.5) + (bent + DVec3::Z) * HOOK_DEPTH;
    near(pull.force.x, 100e3 * hooks.x / hooks.length());
    near(pull.force.z, 100e3 * hooks.z / hooks.length());
    // gone past each other side by side: the coupling stretched, drawing them back between the beams
    let aside = EndPoint {
        point: DVec3::new(3.0, 1.0, -5.0),
        ..second
    };
    let past = meet(&first, &aside);
    assert!(past.gap > 5.0);
    near(past.pull.x, 3.0 / 3.0_f64.hypot(5.0));
    near(past.pull.z, -5.0 / 3.0_f64.hypot(5.0));
    // a body turned about, its end facing the same way as the first one, 5 m behind it: they don't press each other
    near(meet(&first, &end_at([0.0, 1.0, -5.0], DVec3::Z)).gap, 5.0);
}

#[test]
fn crushed_ends_press_into_each_other_as_deep_as_they_are_crushed() {
    let mut first = end_at([0.0, 1.0, 0.0], DVec3::Z);
    let mut second = end_at([0.0, 1.0, -2.4], -DVec3::Z);
    // not crushed, no buffers press as deep: the ends went past each other
    near(meet(&first, &second).gap, 2.4);
    second.crush = 1.13;
    near(meet(&first, &second).gap, -2.4);
    near(meet(&second, &first).gap, -2.4);
    first.crush = 0.5;
    second.crush = 0.5;
    near(meet(&first, &second).gap, -2.4);
    // but no more than it
    second.point.z = -2.6;
    near(meet(&first, &second).gap, 2.6);
}

#[test]
fn ends_side_by_side_are_drawn_hook_to_hook() {
    let first = end_at([0.0, 1.0, 0.0], DVec3::Z);
    let second = end_at([0.4, 1.0, 0.05], -DVec3::Z);
    let meeting = meet(&first, &second);
    near(meeting.gap, 0.05_f64.hypot(0.4) - 0.4 * 0.5);
    let angle = meeting.pull.x.atan2(meeting.pull.z);
    near(angle, 0.4_f64.atan2(0.05 + 2.0 * HOOK_DEPTH));
    assert!((10.0 * DEGREE..20.0 * DEGREE).contains(&angle));
    // the second end is drawn the other way along the same line
    let back = meet(&second, &first);
    near(back.pull.x, -meeting.pull.x);
    near(back.pull.z, -meeting.pull.z);
    // 150 kN in the coupling: a coach of 40 t on 4 axles stays on the rails; the line between the beams put nearly all of it
    // across, over the climbing limit
    near(
        force_on(&meeting, -150e3).force.x.abs(),
        150e3 * angle.sin(),
    );
    assert!(pull_ratio(150e3, angle, 40e3, 4) < CLIMBING_LIMIT);
    assert!(pull_ratio(150e3, 0.4_f64.atan2(0.05), 40e3, 4) > CLIMBING_LIMIT);
    // in line the hooks change nothing: the pull straight along the axes
    let straight = meet(&first, &end_at([0.0, 1.0, 0.3], -DVec3::Z));
    near(straight.gap, 0.3);
    near(straight.pull.x, 0.0);
    near(straight.pull.z, 1.0);
}

// ---- a train

/// An end of the body at the height of the buffers, over its base.
fn end_of(body: &OffTrackState, end: End) -> EndPoint {
    let outward = body.axis * end.sign();
    EndPoint {
        point: body.position + DVec3::Y * BUFFER_HEIGHT + outward * (0.5 * body.shape.length),
        outward,
        roll: body.tipped(),
        crush: 0.0,
    }
}

struct Car {
    body: OffTrackState,
    speed: f64,
    /// Of the coupling behind it.
    gap: f64,
}

/// The train of bodies off the track on level ground as their physics drive it: their buffers and couplings a spring of 2 MN/m
/// with its damping, the longitudinal motion of each from the forces of its couplings along its heading and the friction of its
/// motion; the forces across turn them. Till all stop, or 30 s.
fn run_train(starts: &[(Start, Scatter)], shape: &BodyShape, dt: f64) -> Vec<Car> {
    const STIFFNESS: f64 = 2e6;
    const SLACK: f64 = 0.05;
    let damping = 0.3 * 2.0 * (STIFFNESS * shape.mass).sqrt();
    let mut train: Vec<Car> = starts
        .iter()
        .map(|(start, scatter)| {
            let mut body = OffTrackState::default();
            body.begin(start, shape, &BALLAST, scatter);
            Car {
                body,
                speed: start.speed,
                gap: 0.0,
            }
        })
        .collect();
    let gap_behind = |train: &[Car], index: usize| {
        let ahead = end_of(&train[index].body, End::Rear);
        let behind = end_of(&train[index + 1].body, End::Front);
        (meet(&ahead, &behind), meet(&behind, &ahead))
    };
    for index in 0..train.len() - 1 {
        train[index].gap = gap_behind(&train, index).0.gap;
    }
    let mut time = 0.0;
    while time < 30.0 {
        time += dt;
        let mut ends = vec![ByEnd::<EndForce>::default(); train.len()];
        for index in 0..train.len() - 1 {
            let (rear, front) = gap_behind(&train, index);
            let closing = (train[index].gap - rear.gap) / dt;
            train[index].gap = rear.gap;
            let compression = if rear.gap < 0.0 {
                (-STIFFNESS * rear.gap + damping * closing).max(0.0)
            } else if rear.gap > SLACK {
                (-STIFFNESS * (rear.gap - SLACK) + damping * closing).min(0.0)
            } else {
                0.0
            };
            ends[index][End::Rear] = force_on(&rear, compression);
            ends[index + 1][End::Front] = force_on(&front, compression);
        }
        let mut moving = false;
        for (car, ends) in train.iter_mut().zip(&ends) {
            let push = (ends[End::Front].force + ends[End::Rear].force).dot(car.body.heading) / shape.mass;
            let next = braked(car.speed + push * dt, car.body.friction(), dt);
            car.body.load_ends(ends);
            car.speed = drive(&mut car.body, dt, car.speed, next, &BALLAST);
            moving |= !car.body.is_at_rest();
        }
        if !moving {
            break;
        }
    }
    train
}

/// The speed after a friction, which stops a vehicle and doesn't push it back.
fn braked(speed: f64, friction: f64, dt: f64) -> f64 {
    let most = GRAVITY * friction * dt;
    if speed.abs() <= most {
        0.0
    } else {
        speed - speed.signum() * most
    }
}

/// A train of four coaches at 133 km/h overturning out of the curve to the left, the leading one ploughing into the ground; each
/// scattered by the seed, or none of them.
fn overturning_train(seed: Option<u32>) -> Vec<(Start, Scatter)> {
    (0..4)
        .map(|index| {
            let mut start = leaving(
                133.0 * KMH,
                LeavingCause::Overturned,
                1,
                2.0 * tipping_acceleration(),
            );
            // one after the other along the way they leave the track
            let angle = departure_angle(start.reason, start.speed, start.acceleration);
            start.position =
                -f64::from(index) * coach().length * DVec3::new(angle.sin(), 0.0, angle.cos());
            let mut scatter = seed.map_or_else(Scatter::default, |seed| {
                draw_scatter(seed_of(seed, format!("coach{index}").as_bytes()))
            });
            if index == 0 && seed.is_some() {
                scatter.friction_front *= 1.5;
                scatter.friction_rear *= 1.5;
            }
            (start, scatter)
        })
        .collect()
}

/// The bends between the bodies of the train, from the front \[rad\].
fn bends(train: &[Car]) -> Vec<f64> {
    train
        .windows(2)
        .map(|pair| {
            let bend = pair[1].body.yaw() - pair[0].body.yaw();
            bend - 2.0 * PI * (bend / (2.0 * PI)).round_ties_even()
        })
        .collect()
}

#[test]
fn a_train_pushed_from_behind_folds_into_a_zigzag() {
    const SEEDS: u32 = 32;
    let (mut folded, mut pairs, mut zigzags) = (0, 0, 0);
    for seed in 1..=SEEDS {
        let train = run_train(&overturning_train(Some(seed)), &coach(), 0.01);
        assert!(train.iter().all(|car| car.body.is_at_rest()), "seed {seed}");
        let bent = bends(&train);
        let folds = |bend: f64| bend.abs() > 10.0 * DEGREE;
        folded += u32::from(bent.iter().any(|bend| folds(*bend)));
        for pair in bent.windows(2) {
            if folds(pair[0]) && folds(pair[1]) {
                pairs += 1;
                zigzags += i32::from(pair[0] * pair[1] < 0.0);
            }
        }
    }
    // the bounds of the original. Which trains fold hangs on the last bits of the sines: the original compiled with ours
    // gives the same 18 trains, 10 pairs of neighbouring folds and 8 of them opposite ways, to the bit
    assert!(folded * 2 >= SEEDS);
    assert!(pairs >= 8);
    assert!(zigzags * 2 >= pairs);
    assert_eq!((folded, pairs, zigzags), (18, 10, 8));
    // without the bite and the scatter it stays in line
    let straight = run_train(&overturning_train(None), &coach(), 0.01);
    assert!(bends(&straight).iter().all(|bend| bend.abs() < DEGREE));
}

/// What the original gives, compiled with the sines of `rsz_core::math`: the distance on the ground, across, the yaw and the
/// friction at rest, to the bit.
#[test]
fn a_scattered_vehicle_goes_as_the_original_to_the_bit() {
    let original = [
        [
            94.562354199950477,
            3.5100483445347064,
            0.013016534312867794,
            1.0530429881141752,
        ],
        [
            90.487025862241325,
            3.219356916999645,
            0.11054753170328317,
            1.0798053274629638,
        ],
        [
            99.444431901107777,
            3.3948089003845054,
            0.021451611406750948,
            1.0168056387396065,
        ],
        [
            100.66817078534376,
            2.5999203812706129,
            -0.0020837524440847099,
            0.95501652443956098,
        ],
    ];
    for (seed, expected) in (1..).zip(original) {
        let body = &run_train(&overturning_train(Some(seed))[..1], &coach(), 0.01)[0].body;
        let found = [
            body.travelled,
            body.across(),
            body.yaw(),
            body.friction(),
        ];
        assert_eq!(found, expected, "seed {seed}");
    }
}

#[test]
fn the_same_seed_folds_the_train_the_same_way() {
    let folded = |seed| bends(&run_train(&overturning_train(Some(seed)), &coach(), 0.01));
    let one = folded(1);
    assert_eq!(one, folded(1));
    let other = folded(2);
    let apart = one
        .iter()
        .zip(&other)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(apart > 2.0 * DEGREE);
}

#[test]
fn the_step_changes_nothing_of_a_scattered_vehicle() {
    let starts = &overturning_train(Some(3))[..1];
    let fine = &run_train(starts, &coach(), 0.01)[0].body;
    for dt in [0.03, 0.05] {
        let coarse = &run_train(starts, &coach(), dt)[0].body;
        assert!(near_by(coarse.travelled, fine.travelled, 0.02));
        assert!(near_by(coarse.across(), fine.across(), 0.05));
        assert!(near_by(coarse.yaw(), fine.yaw(), 0.05));
    }
}

// ---- the bodies running into each other

struct Slider {
    body: OffTrackState,
    speed: f64,
}

fn slider(start: &Start) -> Slider {
    let mut body = OffTrackState::default();
    body.begin(start, &coach(), &BALLAST, &Scatter::default());
    Slider {
        body,
        speed: start.speed,
    }
}

impl Slider {
    fn print(&self) -> Footprint {
        let shape = &self.body.shape;
        footprint_of(&self.body.pose, shape.length, shape.width, shape.height)
    }

    fn contact(&self) -> ContactBody {
        ContactBody {
            mass: self.body.shape.mass,
            base: self.body.position,
            velocity: self.body.velocity(),
            yaw_rate: self.body.yaw_rate,
            gyration: self.body.yaw_gyration,
            guide: None,
        }
    }

    fn slide_on(&mut self, dt: f64) {
        let next = braked(self.speed, self.body.friction(), dt);
        self.speed = drive(&mut self.body, dt, self.speed, next, &BALLAST);
    }
}

/// The hit of two bodies as the world takes it: the impulse, the kick of each, the two moved apart by the overlap. Returns the
/// depth of it \[m\].
fn touch(first: &mut Slider, second: &mut Slider) -> f64 {
    let Some(hit) = collide(&first.print(), &second.print()) else {
        return 0.0;
    };
    let (one, other) = (first.contact(), second.contact());
    let impulse = contact_impulse(&hit, &one, &other, CONTACT_RESTITUTION);
    if impulse.length() > 0.0 {
        for (slider, body, impulse) in [(&mut *first, one, -impulse), (&mut *second, other, impulse)] {
            let (velocity, yaw_rate) = body.impulse_change(impulse, hit.point);
            slider.body.kick(velocity, yaw_rate);
            slider.speed = slider.body.speed;
        }
    }
    let correction = CONTACT_CORRECTION * (hit.depth - CONTACT_SLOP).max(0.0);
    first.body.nudge(-hit.normal * (0.5 * correction));
    second.body.nudge(hit.normal * (0.5 * correction));
    hit.depth
}

struct HitOutcome {
    /// The deepest the two went into each other \[m\].
    most: f64,
    /// At rest.
    resting: f64,
    /// The furthest the first one got along +z \[m\].
    furthest: f64,
    first: DVec3,
    second: DVec3,
}

/// A coach upright at a speed along +z into another one standing 40 m ahead of it, turned by an angle, aside by so much.
fn run_into(speed: f64, angle: f64, across: f64, dt: f64) -> HitOutcome {
    let mut first = slider(&leaving(speed, LeavingCause::EndOfTrack, 0, 0.0));
    let mut second = slider(&Start {
        position: DVec3::new(across, 0.0, 40.0),
        front: DVec3::new(angle.sin(), 0.0, angle.cos()),
        ..leaving(0.0, LeavingCause::EndOfTrack, 0, 0.0)
    });
    let (mut most, mut furthest) = (0.0_f64, 0.0_f64);
    let mut time = 0.0;
    while time < 30.0 {
        time += dt;
        most = most.max(touch(&mut first, &mut second));
        first.slide_on(dt);
        second.slide_on(dt);
        furthest = furthest.max(first.body.position.z);
        if first.body.is_at_rest() && second.body.is_at_rest() {
            break;
        }
    }
    HitOutcome {
        most,
        resting: touch(&mut first, &mut second),
        furthest,
        first: first.body.position,
        second: second.body.position,
    }
}

#[test]
fn the_footprint_of_a_body_and_two_bodies_in_each_other() {
    let upright = BodyPose::default();
    let print = footprint_of(&upright, 24.5, 2.8, 4.0);
    near(print.half_length, 12.25 - BUFFER_LENGTH);
    near(print.half_width, 1.4);
    near(print.low, 0.0);
    near(print.high, 4.0);
    // its front crushed by 2 m: shorter by that, its middle 1 m back from the crushed end, the rear where it was
    let crushed = BodyPose {
        crushed_front: 2.0,
        ..upright
    };
    let short = footprint_of(&crushed, 24.5, 2.8, 4.0);
    near(short.half_length, 12.25 - 1.0 - BUFFER_LENGTH);
    near(short.centre.z, -1.0);
    near(
        short.centre.z - short.half_length,
        print.centre.z - print.half_length,
    );
    // on its side to the left: as wide on the ground as it is high, all of it to the left, as low as it is wide
    let lying = BodyPose {
        left: -DVec3::Y,
        up: DVec3::X,
        position: DVec3::Y * 1.4,
        ..upright
    };
    let side = footprint_of(&lying, 24.5, 2.8, 4.0);
    near(side.half_width, 2.0);
    near(side.centre.x, 2.0);
    near(side.high - side.low, 2.8);
    // side by side 2.5 m apart: 0.3 m in each other, out of the first to the left
    let mut beside = print;
    beside.centre.x = 2.5;
    let hit = collide(&print, &beside).unwrap();
    near(hit.depth, 0.3);
    near(hit.normal.x, 1.0);
    // apart, or one over the other: no contact
    beside.centre.x = 3.0;
    assert_eq!(collide(&print, &beside), None);
    beside.centre.x = 2.5;
    beside.low = 3.9;
    beside.high = 7.0;
    assert_eq!(collide(&print, &beside), None);
    // the lying one beside the upright one, low as it is: they hit
    assert!(collide(&print, &side).is_some());
}

/// The kinetic energy of the body per its motion along and about the vertical \[J\].
fn energy_of(body: &ContactBody) -> f64 {
    0.5 * body.mass * (body.velocity.dot(body.velocity) + body.gyration * body.yaw_rate * body.yaw_rate)
}

#[test]
fn an_impulse_never_adds_energy() {
    for index in 0..400 {
        let draw = |which: i32| (f64::from(index) * 12.9898 + f64::from(which) * 78.233).sin() * 0.5 + 0.5;
        let angle = draw(1) * 2.0 * PI;
        let hit = Contact {
            normal: DVec3::new(angle.cos(), 0.0, angle.sin()),
            point: DVec3::new(draw(2) * 20.0 - 10.0, 0.0, draw(3) * 6.0 - 3.0),
            depth: 0.1,
        };
        let mut first = ContactBody {
            mass: 40e3,
            base: DVec3::ZERO,
            velocity: DVec3::new(draw(4) * 40.0 - 20.0, 0.0, draw(5) * 40.0 - 20.0),
            yaw_rate: draw(6) - 0.5,
            gyration: 50.0,
            guide: None,
        };
        let mut second = ContactBody {
            mass: 80e3,
            base: DVec3::new(draw(7) * 6.0, 0.0, draw(8) * 6.0),
            velocity: DVec3::new(draw(9) * 10.0 - 5.0, 0.0, 0.0),
            yaw_rate: draw(10) - 0.5,
            gyration: 22.0,
            guide: None,
        };
        if index % 3 == 0 {
            second.guide = Some(DVec3::X);
            second.yaw_rate = 0.0;
        }
        let before = energy_of(&first) + energy_of(&second);
        let impulse = contact_impulse(&hit, &first, &second, CONTACT_RESTITUTION);
        for (body, impulse) in [(&mut first, -impulse), (&mut second, impulse)] {
            let (velocity, yaw_rate) = body.impulse_change(impulse, hit.point);
            body.velocity += velocity;
            body.yaw_rate += yaw_rate;
        }
        let after = energy_of(&first) + energy_of(&second);
        assert!(after <= before * (1.0 + 1e-9) + 1e-6, "{index}: {after} > {before}");
    }
}

#[test]
fn a_body_running_into_another_one_doesnt_go_through_it() {
    let fine = run_into(20.0, FRAC_PI_2, 0.0, 0.01);
    assert!(fine.most < 0.6);
    assert!(fine.resting < 0.05);
    // the first one stays behind the other one, which is pushed on
    assert!(fine.furthest < fine.second.z);
    assert!(fine.second.z > 40.5);
    // glancing off the end of one standing in line, 2 m aside: it goes past it
    let glancing = run_into(15.0, 0.0, 2.0, 0.01);
    assert!(glancing.resting < 0.05);
    assert!(glancing.most < 0.6);
    for dt in [0.03, 0.05] {
        let coarse = run_into(20.0, FRAC_PI_2, 0.0, dt);
        assert!(near_by(coarse.second.z, fine.second.z, 0.03));
        assert!(near_by(coarse.first.z, fine.first.z, 0.03));
        assert!(coarse.resting < 0.05);
    }
}

#[test]
fn two_bodies_folded_past_a_right_angle_stay_apart() {
    let mut first = slider(&leaving(10.0, LeavingCause::EndOfTrack, 0, 0.0));
    let angle = 100.0 * DEGREE;
    let front = DVec3::new(angle.sin(), 0.0, angle.cos());
    let half = 0.5 * coach().length;
    let mut second = slider(&Start {
        front,
        position: DVec3::Z * -half - front * (half - 1.0),
        ..leaving(5.0, LeavingCause::EndOfTrack, 0, 0.0)
    });
    let mut most = 0.0_f64;
    for step in 0..2000 {
        let depth = touch(&mut first, &mut second);
        if step > 50 {
            most = most.max(depth);
        }
        first.slide_on(0.01);
        second.slide_on(0.01);
    }
    assert!(touch(&mut first, &mut second) < 0.05);
    assert!(most < 0.1);
}

#[test]
fn a_body_hits_one_on_the_rails_from_the_side() {
    let mut hit = Contact {
        depth: 0.05,
        normal: DVec3::Z,
        point: DVec3::ZERO,
    };
    let mut first = ContactBody {
        mass: 40e3,
        base: DVec3::Z * -10.0,
        velocity: DVec3::Z * 10.0,
        yaw_rate: 0.0,
        gyration: 50.0,
        guide: None,
    };
    let second = ContactBody {
        mass: 40e3,
        base: DVec3::Z * 1.4,
        velocity: DVec3::ZERO,
        guide: Some(DVec3::X),
        ..first
    };
    let impulse = contact_impulse(&hit, &first, &second, CONTACT_RESTITUTION);
    // the one on the rails takes none of it along them, the first bounces off it
    near(second.impulse_change(impulse, hit.point).0.length(), 0.0);
    let (velocity, _) = first.impulse_change(-impulse, hit.point);
    near(first.velocity.z + velocity.z, -10.0 * CONTACT_RESTITUTION);
    // the push across the rails over a frame of 0.05 s against the wheels of a coach of 40 t on 4 axles
    assert!(pull_ratio(impulse.z.abs() / 0.05, FRAC_PI_2, 40e3, 4) > 3.0 * CLIMBING_LIMIT);
    // a hit at an angle along the rails pushes it along them
    hit.normal = DVec3::new(1.0, 0.0, 1.0).normalize();
    first.velocity = DVec3::new(10.0, 0.0, 10.0);
    let slanted = contact_impulse(&hit, &first, &second, CONTACT_RESTITUTION);
    assert!(second.impulse_change(slanted, hit.point).0.x > 0.5);
}
