// SPDX-License-Identifier: MPL-2.0
//! A train of 40 wagons on a chain of couplings: pulled, pushed, braked and struck at the step of the simulation.

mod train;

use proptest::prelude::*;
use rsz_core::{End, PHYSICS_DT, Rng};
use rsz_dynamics::coupler::SpringCurve;
use std::time::Instant;
use train::{Load, Train, Wagon, wagon};

const COUNT: usize = 40;

/// Loaded and empty wagons mixed, no two trains of different names alike.
fn mixed(name: &str) -> Vec<Wagon> {
    let mut rng = Rng::named(1, name);
    (0..COUNT)
        .map(|_| {
            let mass = if rng.unit() < 0.3 {
                rng.range(1.1e4, 2.5e4)
            } else {
                rng.range(6e4, 9e4)
            };
            wagon(mass, rng.range(10.0, 20.0))
        })
        .collect()
}

fn seconds(time: f64) -> usize {
    (time / PHYSICS_DT).round() as usize
}

/// A force on one wagon alone.
fn only(wagon: usize, push: f64) -> impl Fn(usize) -> Load {
    move |index| Load {
        push: if index == wagon { push } else { 0.0 },
        retardation: 0.0,
    }
}

fn mass(train: &Train) -> f64 {
    train.wagons.iter().map(|wagon| wagon.mass).sum()
}

/// The energy of the wagons moving against one another.
fn unrest(train: &Train) -> f64 {
    let momentum = train.momentum();
    train.kinetic_energy() - momentum * momentum / (2.0 * mass(train))
}

/// The mean force in each joint over 20 s more of the load, N. The hysteresis of the springs keeps the wagons of a loaded
/// train chattering a little (some millimetres a second, in the original as well), so a single step tells less.
fn mean_forces(train: &mut Train, load: impl Fn(usize) -> Load) -> Vec<f64> {
    let steps = seconds(20.0);
    let mut sums = vec![0.0; train.joints.len()];
    for _ in 0..steps {
        train.step(&load);
        for (sum, joint) in sums.iter_mut().zip(&train.joints) {
            *sum += joint.force / steps as f64;
        }
    }
    sums
}

fn close(actual: f64, expected: f64, part: f64) {
    let difference = (actual - expected).abs();
    assert!(difference <= part * expected.abs(), "{actual} is not {expected}");
}

#[test]
fn pulled_from_rest_the_train_gains_the_momentum_of_the_pull_and_settles() {
    const PULL: f64 = 300e3;
    let mut train = Train::new(mixed("pulled"), 0.0, 0.02);
    for step in 1..=seconds(120.0) {
        train.step(only(0, PULL));
        assert!(train.is_finite());
        // the acceleration follows the force through a filter of the original, which settles in a few steps
        let impulse = PULL * step as f64 * PHYSICS_DT;
        assert!((train.momentum() - impulse).abs() <= 1.2 * PULL * PHYSICS_DT);
    }
    assert!(train.is_whole());
    assert_eq!(train.crushed(), 0.0);
    // the slack is out and the train moves as one body
    assert!(unrest(&train) < 1e-6 * train.kinetic_energy());
    // each coupling pulls the wagons behind it
    let mut behind = mass(&train);
    let acceleration = PULL / behind;
    let forces = mean_forces(&mut train, only(0, PULL));
    for (wagon, force) in train.wagons.iter().zip(forces) {
        behind -= wagon.mass;
        assert!((force - acceleration * behind).abs() < 0.005 * PULL);
    }
}

#[test]
fn pushed_from_behind_the_buffers_carry_the_train() {
    const PUSH: f64 = 300e3;
    let mut train = Train::new(mixed("pushed"), 0.0, 0.02);
    for _ in 0..seconds(120.0) {
        train.step(only(COUNT - 1, PUSH));
        assert!(train.is_finite());
    }
    assert!(train.is_whole());
    assert_eq!(train.crushed(), 0.0);
    close(train.momentum(), PUSH * 120.0, 1e-3);
    assert!(unrest(&train) < 1e-6 * train.kinetic_energy());
    let mut ahead = 0.0;
    let acceleration = PUSH / mass(&train);
    let forces = mean_forces(&mut train, only(COUNT - 1, PUSH));
    for (wagon, force) in train.wagons.iter().zip(forces) {
        ahead += wagon.mass;
        assert!((force + acceleration * ahead).abs() < 0.005 * PUSH);
    }
}

/// The brakes of the wagon come on when the wave of the brake pipe gets to it, 250 m/s, and fill in 4 s.
fn braking(time: f64, index: usize) -> Load {
    let since = time - index as f64 * 15.0 / 250.0;
    Load {
        push: 0.0,
        retardation: 0.02 + 0.9 * (since / 4.0).clamp(0.0, 1.0),
    }
}

#[test]
fn braked_from_the_front_the_wagons_run_up_against_each_other_and_come_to_a_stand() {
    let mut train = Train::new(mixed("braked"), 20.0, 0.02);
    let mut strongest_push = 0.0_f64;
    let mut energy = train.kinetic_energy();
    for step in 0..seconds(60.0) {
        let time = step as f64 * PHYSICS_DT;
        train.step(|index| braking(time, index));
        assert!(train.is_finite());
        for joint in &train.joints {
            strongest_push = strongest_push.max(-joint.force);
        }
        // the brakes only take energy; the couplings give back no more than they took
        let now = train.kinetic_energy();
        assert!(now <= energy * (1.0 + 1e-3) + 1e5);
        energy = now;
    }
    assert!(train.is_whole());
    assert_eq!(train.crushed(), 0.0);
    assert!(
        strongest_push > 50e3,
        "the run in of the train pushed with {strongest_push} N only"
    );
    assert_eq!(train.kinetic_energy(), 0.0);
    // and it stays there, whatever the springs still hold
    let standing = train.clone();
    for _ in 0..seconds(20.0) {
        train.step(|index| braking(60.0, index));
    }
    assert_eq!(train.wagons, standing.wagons);
}

/// The first five wagons run at the speed \[m/s\] into the other 35 standing.
fn struck(speed: f64) -> Train {
    let mut train = Train::new(mixed("struck"), 0.0, 0.02);
    train.part_behind(4, 1.0);
    for wagon in &mut train.wagons[..5] {
        wagon.velocity = -speed;
    }
    train
}

/// Runs the hit for 20 s with nothing else acting: the momentum stays, the kinetic energy doesn't grow.
fn run_hit(train: &mut Train) {
    let momentum = train.momentum();
    let energy = train.kinetic_energy();
    for _ in 0..seconds(20.0) {
        train.step(|_| Load::default());
        assert!(train.is_finite());
        // less what the filter of the acceleration still owes of the forces of the step
        assert!((train.momentum() - momentum).abs() <= 1e-9 * momentum.abs());
        assert!(train.kinetic_energy() <= energy * (1.0 + 1e-9));
    }
}

#[test]
fn struck_at_a_walking_pace_the_buffers_take_the_hit() {
    let mut train = struck(1.0);
    run_hit(&mut train);
    assert_eq!(train.crushed(), 0.0);
    // only the coupling parted before is open
    assert_eq!(train.joints.iter().filter(|joint| !joint.coupled).count(), 1);
    assert!(
        train.wagons[COUNT - 1].velocity < 0.0,
        "the hit went through the whole train"
    );
}

#[test]
fn struck_at_40_kmh_the_ends_at_the_hit_crush_and_take_their_energy() {
    let mut train = struck(40.0 / 3.6);
    let energy = train.kinetic_energy();
    run_hit(&mut train);
    let at_hit = train.wagons[4].crush[End::Rear] + train.wagons[5].crush[End::Front];
    assert!(at_hit > 0.2, "crushed by {at_hit} m only");
    // the wagons far behind keep their ends
    assert_eq!(train.wagons[COUNT - 1].crush[End::Front], 0.0);
    // what went into the frames was in the wagons
    let work: f64 = train
        .wagons
        .iter()
        .flat_map(|wagon| End::BOTH.map(|end| wagon.kind.default_crush().energy(0.0, wagon.crush[end])))
        .sum();
    assert!(work > 0.0 && work < energy - train.kinetic_energy());
}

#[test]
fn a_jerk_on_the_slack_train_breaks_a_coupling_and_the_parts_go_their_own_ways() {
    let mut train = Train::new(mixed("jerked"), 0.0, 0.0);
    for _ in 0..seconds(10.0) {
        train.step(only(0, 2e6));
        assert!(train.is_finite());
    }
    let broken = train
        .joints
        .iter()
        .position(|joint| !joint.coupled)
        .expect("a broken coupling");
    assert!(train.wagons[broken].velocity > train.wagons[broken + 1].velocity + 1.0);
    close(train.momentum(), 2e6 * 10.0, 5e-3);
}

#[test]
fn a_train_pulled_for_a_long_time_and_left_alone_calms_down() {
    let mut train = Train::new(mixed("calming"), 0.0, 0.02);
    let mut most = 0.0_f64;
    for step in 0..seconds(600.0) {
        train.step(only(0, 150e3));
        // the slack run out, the chatter of the springs doesn't grow however long it goes on: the step feeds in nothing
        if step > seconds(60.0) {
            most = most.max(unrest(&train));
        }
    }
    assert!(train.is_whole());
    assert!(most < 3e3, "{most} J between the wagons");
    for _ in 0..seconds(120.0) {
        train.step(|_| Load::default());
    }
    assert!(train.is_whole());
    assert!(unrest(&train) < 100.0, "{} J left", unrest(&train));
}

#[test]
fn a_train_saved_in_the_middle_of_a_hit_goes_on_the_same_to_the_bit() {
    let mut train = struck(8.0);
    for _ in 0..seconds(0.5) {
        train.step(|_| Load::default());
    }
    assert!(train.crushed() > 0.0);
    let saved = postcard::to_allocvec(&train).unwrap();
    let mut loaded: Train = postcard::from_bytes(&saved).unwrap();
    for _ in 0..seconds(10.0) {
        train.step(|_| Load::default());
        loaded.step(|_| Load::default());
    }
    assert_eq!(
        postcard::to_allocvec(&train).unwrap(),
        postcard::to_allocvec(&loaded).unwrap()
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn any_train_stays_finite_and_keeps_its_momentum(
        seed: u64, speed in 0.0_f64..40.0, gap in -0.05_f64..0.5, spread in 0.0_f64..5.0,
        stiffness in 1e6_f64..1.5e7, damping in 0.0_f64..1e5,
    ) {
        let mut rng = Rng::named(seed, "any");
        let mut wagons = mixed("any");
        for wagon in &mut wagons {
            for end in End::BOTH {
                let ends = &mut wagon.ends[end];
                ends.buffers = SpringCurve::new(stiffness * rng.range(0.7, 1.3), rng.range(0.05, 0.12), 0.5);
                ends.damping = damping;
            }
        }
        let mut train = Train::new(wagons, speed, gap);
        for wagon in &mut train.wagons {
            wagon.velocity += rng.range(-spread, spread);
        }
        let momentum = train.momentum();
        let mass = mass(&train);
        for _ in 0..1500 {
            train.step(|_| Load::default());
            prop_assert!(train.is_finite());
            prop_assert!((train.momentum() - momentum).abs() <= 1e-6 * mass);
        }
    }
}

/// How many vehicles one core steps in real time: the couplings, the movement and the hits, nothing else of a vehicle.
#[test]
#[ignore = "a measurement, run it alone"]
fn vehicles_per_core_in_real_time() {
    let alike = mixed("alike");
    let mut unlike = mixed("unlike");
    // no two ends the same: the force of a pair is searched for, not halved
    let mut rng = Rng::named(1, "springs");
    for wagon in &mut unlike {
        for end in End::BOTH {
            let ends = &mut wagon.ends[end];
            ends.buffers =
                SpringCurve::new(rng.range(5e6, 1.2e7), rng.range(0.07, 0.12), rng.range(0.1, 0.8));
            ends.draw_gear =
                SpringCurve::new(rng.range(3e6, 6e6), rng.range(0.07, 0.12), rng.range(0.1, 0.8));
        }
    }
    let pull: fn(f64, usize) -> Load = |_, index| only(0, 300e3)(index);
    let brake: fn(f64, usize) -> Load = braking;
    for (name, wagons, load) in [
        ("alike ends, pulled", &alike, pull),
        ("unlike ends, pulled", &unlike, pull),
        ("unlike ends, braked", &unlike, brake),
    ] {
        let mut trains = vec![Train::new(wagons.clone(), 20.0, 0.02); 25];
        let steps = seconds(30.0);
        let start = Instant::now();
        for step in 0..steps {
            let time = step as f64 * PHYSICS_DT;
            for train in &mut trains {
                train.step(|index| load(time, index));
            }
        }
        let spent = start.elapsed().as_secs_f64();
        assert!(trains.iter().all(Train::is_finite));
        let vehicles = (trains.len() * COUNT) as f64;
        let simulated = steps as f64 * PHYSICS_DT;
        println!(
            "{name}: {:.0} ns a vehicle and step, {:.0} vehicles in real time",
            spent * 1e9 / (steps as f64 * vehicles),
            vehicles * simulated / spent
        );
        assert!(vehicles * simulated / spent > 1000.0, "too slow for a scenery");
    }
}
