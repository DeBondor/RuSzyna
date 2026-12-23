// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_flank_contact.cpp
use rsz_core::math;

use super::*;
use crate::num::near;
use rsz_physics::offtrack::contact::{collide, footprint_of};
use rsz_physics::offtrack::state::BodyPose;

const KMH: f64 = 1.0 / 3.6;

/// A vehicle on a straight track: where its middle is and the way it runs, its speed and how it brakes.
#[derive(Clone, Copy)]
struct Runner {
    start: DVec3,
    way: DVec3,
    travelled: f64,
    speed: f64,
    /// \[m/s2\], from the first contact on.
    braking: f64,
    size: [f64; 3],
    body: Body,
    climb: Climb,
}

impl Runner {
    fn print(&self) -> Footprint {
        let pose = BodyPose {
            position: self.start + self.way * self.travelled,
            front: self.way,
            left: left_of(self.way),
            up: DVec3::Y,
            crushed_front: 0.0,
            crushed_rear: 0.0,
        };
        footprint_of(&pose, self.size[0], self.size[1], self.size[2])
    }

    fn now(&self) -> Body {
        Body {
            print: self.print(),
            guide: self.way,
            speed: self.speed,
            ..self.body
        }
    }
}

fn runner(size: [f64; 3], mass: f64, wheel_mass: f64, pivots: f64) -> Runner {
    Runner {
        start: DVec3::ZERO,
        way: DVec3::Z,
        travelled: 0.0,
        speed: 0.0,
        braking: 0.0,
        size,
        body: Body {
            mass,
            wheel_mass,
            axles: 4,
            pivots,
            print: footprint_of(&BodyPose::default(), size[0], size[1], size[2]),
            guide: DVec3::Z,
            speed: 0.0,
        },
        climb: Climb::default(),
    }
}

/// The striking locomotive of Skierniewice 2023: a unit of 83.5 t, 12 t of it rotating, pushed on by its train of 1007 t.
fn locomotive() -> Runner {
    runner([15.93, 2.9, 4.34], 83.5e3 + 1007e3, 83.5e3 - 12e3, 8.55)
}

/// A motor car of an electric unit (57 t, 8 t of it rotating) in its train of some 125 t.
fn unit() -> Runner {
    runner([21.85, 2.96, 4.0], 125e3, 57e3 - 8e3, 15.0)
}

/// A turnout of 1:9: the branch runs into the main track (along z, x 0) at the frog, z 0, from the left.
fn branch() -> DVec3 {
    DVec3::new(1.0, 0.0, 9.0).normalize()
}

#[derive(Default, Debug)]
struct Outcome {
    contact: bool,
    striker: bool,
    struck: bool,
    depth: f64,
    /// How far the striker went when it derailed \[m\].
    at: f64,
    /// The most Y/Q of the struck one.
    ratio: f64,
}

/// Both running towards z, until 6 s, or the striker derails.
fn run(mut striker: Runner, mut struck: Runner, dt: f64) -> Outcome {
    let mut result = Outcome::default();
    let mut braking = false;
    for _ in 0..(6.0 / dt).round() as i32 {
        if result.striker {
            break;
        }
        for vehicle in [&mut striker, &mut struck] {
            vehicle.travelled += vehicle.speed * dt;
            if braking {
                vehicle.speed = (vehicle.speed - vehicle.braking * dt).max(0.0);
            }
        }
        let Some(hit) = collide(&striker.print(), &struck.print()) else {
            striker.climb = Climb::default();
            struck.climb = Climb::default();
            continue;
        };
        let (one, two) = (striker.now(), struck.now());
        let response = respond(&hit, &one, &two, dt);
        if response.force > 0.0 {
            result.contact = true;
            braking = true;
        }
        result.depth = result.depth.max(hit.depth);
        result.ratio = result.ratio.max(response.second.ratio);
        striker.speed += response.first.along * dt / one.mass;
        struck.speed += response.second.along * dt / two.mass;
        if striker.climb.update(&response.first, striker.speed.abs() * dt) {
            result.striker = true;
            result.at = striker.travelled;
        }
        result.struck |= struck.climb.update(&response.second, struck.speed.abs() * dt);
    }
    result
}

/// The striker at 25 km/h on the branch, its front 32 m short of the frog; the struck one at 53 km/h with its middle 43 m
/// behind the frog, so that the corner of the striker meets it in its front half.
fn skierniewice(dt: f64) -> Outcome {
    let mut striker = locomotive();
    striker.way = branch();
    striker.start = -branch() * (32.0 + 0.5 * striker.size[0]);
    striker.speed = 25.0 * KMH;
    let mut struck = unit();
    struck.start = DVec3::new(0.0, 0.0, -43.0);
    struck.speed = 53.0 * KMH;
    run(striker, struck, dt)
}

#[test]
fn on_a_switch_the_vehicles_on_its_two_ways_beside_each_other_are_not_neighbours() {
    // a turnout with a curve of 190 m: one vehicle on the straight way, the other on the curved one 15 m further on
    let curved = |along: f64| {
        let angle = along / 190.0;
        let (sin, cos) = (math::sin(angle), math::cos(angle));
        Placed {
            position: DVec3::new(190.0 * (1.0 - cos), 0.0, 190.0 * sin),
            front: DVec3::new(sin, 0.0, cos),
            length: 20.0,
        }
    };
    let straight = Placed {
        position: DVec3::Z * 10.0,
        front: DVec3::Z,
        length: 20.0,
    };
    let other = curved(25.0);
    assert!(!ends_meet(&straight, &other));
    assert!(passes_by(Some(0), Some(1), &straight, &other));
    assert!(passes_by(Some(1), Some(0), &other, &straight));
    // on the same way they are in line, one ahead of the other
    assert!(!passes_by(Some(0), Some(0), &straight, &other));
    assert!(!passes_by(Some(1), Some(1), &other, &straight));
    // a way not known: as before, ahead
    assert!(!passes_by(None, Some(1), &straight, &other));
    assert!(!passes_by(Some(0), None, &straight, &other));
    // near the points the two ways run together: a vehicle on each, end to end, still meet by their ends
    let next = curved(31.0);
    assert!(ends_meet(&straight, &next));
    assert!(!passes_by(Some(0), Some(1), &straight, &next));
    // ends 1.8 m apart across still meet by a pair of buffers, 2.5 m apart only by their corners
    let buffers = Placed {
        position: DVec3::new(1.8, 0.0, 30.5),
        ..straight
    };
    let corners = Placed {
        position: DVec3::new(2.5, 0.0, 30.5),
        front: DVec3::NEG_Z,
        ..straight
    };
    assert!(ends_meet(&straight, &buffers) && ends_meet(&buffers, &straight));
    assert!(!ends_meet(&straight, &corners) && !ends_meet(&corners, &straight));
}

#[test]
fn the_side_of_a_body_gives_way_before_its_end_does_and_a_graze_pushes_little() {
    let first = locomotive().now();
    let mut struck = unit();
    struck.start = DVec3::new(2.0, 0.0, 5.0);
    let second = struck.now();
    let hit = |normal, depth| Contact {
        depth,
        normal,
        point: DVec3::new(1.0, 0.0, 5.0),
    };
    // across the second one: its side
    let across = |depth| crush_force(&hit(DVec3::X, depth), &first, &second);
    assert!(near(across(0.2), SIDE_CRUSH));
    assert!(near(across(0.02), 0.2 * SIDE_CRUSH));
    // past the side wall the floor takes more
    assert!(near(across(0.75), 0.5 * (SIDE_CRUSH + END_CRUSH)));
    // along both: their ends
    assert!(near(crush_force(&hit(DVec3::Z, 0.2), &first, &second), END_CRUSH));
    // side by side on tracks too close together, neither closing in: no force
    let (one, two) = (
        Body { speed: 10.0, ..first },
        Body {
            speed: 20.0,
            ..second
        },
    );
    let response = respond(&hit(DVec3::X, 0.2), &one, &two, 0.01);
    assert_eq!((response.force, response.first.ratio), (0.0, 0.0));
}

#[test]
fn the_corner_that_strikes_derails_and_the_train_struck_along_its_side_stays_on() {
    let result = skierniewice(0.01);
    assert!(result.contact && result.striker && !result.struck, "{result:?}");
    // at Nadal's limit held over the window, not at once, and before the side wall gave way to the floor
    assert!(result.ratio < 3.0 * CLIMBING_LIMIT, "{result:?}");
    assert!(result.depth < SIDE_DEPTH, "{result:?}");
}

#[test]
fn a_graze_at_5_km_h_with_the_driver_braking_derails_neither() {
    let mut striker = locomotive();
    striker.way = branch();
    striker.start = -branch() * (32.0 + 0.5 * striker.size[0]);
    striker.speed = 5.0 * KMH;
    striker.braking = 1.0;
    let mut struck = unit();
    // standing foul with its middle at the corner of the striker as it comes
    struck.start = DVec3::Z * -29.0;
    let result = run(striker, struck, 0.01);
    assert!(result.contact && !result.striker && !result.struck, "{result:?}");
}

#[test]
fn it_is_the_same_with_a_step_of_1_3_and_5_hundredths() {
    let reference = skierniewice(0.01);
    for dt in [0.03, 0.05] {
        let result = skierniewice(dt);
        assert_eq!(
            (result.striker, result.struck),
            (reference.striker, reference.struck)
        );
        // where it derails: within two steps of the striker, and the overlap by as much as it closes in over them
        let within = 2.0 * 25.0 * KMH * dt + 0.05;
        assert!(
            (result.at - reference.at).abs() < within,
            "{dt}: {result:?} {reference:?}"
        );
        assert!((result.depth - reference.depth).abs() < within / 9.0 + 0.01);
    }
}

#[test]
fn the_climbing_of_the_wheels_goes_on_where_a_snapshot_left_it() {
    let climbing = Load {
        along: 0.0,
        across: 1.0e5,
        ratio: CLIMBING_LIMIT * 1.1,
        corner: true,
    };
    let mut climb = Climb::default();
    assert!(!climb.update(&climbing, 0.5));
    assert!(near(climb.distance(), 0.5));
    assert!(!climb.update(&climbing, WINDOW - 0.75));
    let kept = postcard::to_stdvec(&climb).expect("it can be written");
    let mut restored: Climb = postcard::from_bytes(&kept).expect("and read");
    assert!(near(restored.distance(), WINDOW - 0.25));
    assert!(restored.update(&climbing, 0.5));
    // below the limit it starts over
    assert!(!climb.update(
        &Load {
            ratio: 0.5,
            ..climbing
        },
        0.5
    ));
    assert_eq!(climb.distance(), 0.0);
    // hit along its side only three times the limit takes a vehicle off, at once
    let aside = Load {
        corner: false,
        ..climbing
    };
    assert!(!climb.update(&aside, 10.0));
    assert!(climb.update(
        &Load {
            ratio: 3.0 * CLIMBING_LIMIT,
            ..aside
        },
        0.0
    ));
}
