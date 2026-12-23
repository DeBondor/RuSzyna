// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_collisions.cpp
//! What a hit does along a whole train: who comes off the rails, who crushes and who is only stopped by the others.

use rsz_core::End;
use rsz_dynamics::collision::CRUSH_MARK;
use rsz_dynamics::derailment::TrackDamage;
use rsz_physics::collisions::derail;
use rsz_physics::settings::CouplerModel;
use rsz_physics::types::{CouplingSet as _, DerailReason};
use rsz_physics::{FrameTime, Movement, Settings, VehicleCommand};

use crate::collisions::{KMH, coach, eu07, heated_coach, with_couplers};
use crate::common::{APART, crush, crush_between, is_derailed, load, on_the_line};
use crate::train::{FULL_COUPLING, Train, real};

/// A locomotive with 12 mixed wagons running into the rear of 8 of them standing braked in emergency: the vehicles off the rails
/// and the ends crushed.
fn freight_crash(speed: f64, radius: f64) -> Option<(usize, usize)> {
    let (light, heavy, locomotive) = (real("3wl_v2/3wl")?, real("430w_v2/430w")?, eu07()?);
    let mut train = on_the_line(Settings::default());
    train.rig.shape.radius = radius;
    // every third wagon is an empty one of two axles, the others are loaded full
    let add = |train: &mut Train, place: usize, speed: f64| {
        let empty = place % 3 == 1;
        let definition = if empty { &light } else { &heavy };
        let index = train.add(definition.clone(), 0, FULL_COUPLING, speed);
        if !empty {
            load(train, index, "coal", 59.5);
        }
        index
    };
    for place in (0..8).rev() {
        let index = add(&mut train, place, 0.0);
        train.hold_pipe(index, 5.0);
    }
    train.run(90.0);
    for index in 0..8 {
        train.hold_pipe(index, 0.0);
    }
    train.run(30.0);
    train.add_apart(locomotive, 0, APART, speed, 1.0);
    for place in 0..12 {
        add(&mut train, place, speed);
    }
    train.run(12.0);
    let vehicles = 0..train.ids.len();
    let derailed = vehicles
        .clone()
        .filter(|index| is_derailed(&train, *index))
        .count();
    let crushed = vehicles
        .flat_map(|index| End::BOTH.map(|end| (index, end)))
        .filter(|(index, end)| crush(&train, *index, *end) >= CRUSH_MARK)
        .count();
    println!("{speed} km/h, R {radius}: {derailed} off the rails, {crushed} ends crushed");
    Some((derailed, crushed))
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_freight_train_into_a_standing_one_at_10_kmh_is_taken_by_the_buffers() {
    assert!(matches!(freight_crash(10.0, 0.0), None | Some((0, 0))));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_freight_train_into_a_standing_one_at_40_kmh_is_a_wreck() {
    if let Some((derailed, crushed)) = freight_crash(40.0, 190.0) {
        assert!(derailed > 0 && crushed > 0);
    }
}

/// A train derailed as in the original comes to a stop with its first vehicle, and nothing in it runs into anything.
#[track_caller]
fn assert_no_hit(train: &Train) {
    for index in 0..train.ids.len() {
        let state = train.state(index);
        for end in End::BOTH {
            assert!(state.couplers[end].crush < CRUSH_MARK, "vehicle {index}");
        }
        assert_eq!(state.derailment.collision, DerailReason::None);
        assert!(index + 1 == train.ids.len() || !state.couplers[End::Rear].broken);
        assert_eq!(is_derailed(train, index), index == 0);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_speed_lost_in_a_derailment_of_the_original_is_no_hit_inside_the_train() {
    let (Some(diesel), Some(electric)) = (real("su46_v2/303d"), eu07()) else {
        return;
    };
    for couplers in [CouplerModel::Linear, CouplerModel::All] {
        for (locomotive, speed) in [(&diesel, 95.0), (&electric, 48.0)] {
            for reason in [DerailReason::TooFast, DerailReason::EndOfTrack] {
                let mut train = on_the_line(with_couplers(couplers));
                train.add(locomotive.clone(), 0, APART, speed);
                for _ in 0..3 {
                    train.add(coach(41.0), 0, FULL_COUPLING, speed);
                }
                train.run(2.0);
                train.turn(0, |turn| derail(turn, reason));
                train.step();
                assert!(is_derailed(&train, 0));
                for index in 1..4 {
                    let (own, first) = (train.speed(index), train.speed(0));
                    assert!(
                        (own - first).abs() < 0.03 * (1.0 + first),
                        "{own} of {first} km/h"
                    );
                }
                train.run(15.0);
                assert_no_hit(&train);
            }
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_train_behind_a_vehicle_off_the_end_of_the_track_does_not_crush_into_it() {
    let (Some(pulling), Some(pushing)) = (real("st44_v2/m62-1151"), real("sm42_v1/6d1")) else {
        return;
    };
    let wagon = real("430w_v2/430w").unwrap();
    for couplers in [CouplerModel::Linear, CouplerModel::All] {
        for pushed in [false, true] {
            let speed = if pushed { 33.0 } else { 30.0 };
            let mut train = on_the_line(with_couplers(couplers));
            if !pushed {
                train.add(pulling.clone(), 0, APART, speed);
            }
            for _ in 0..6 {
                let index = train.add(wagon.clone(), 0, FULL_COUPLING, speed);
                if pushed {
                    load(&mut train, index, "coal", 12.0);
                }
            }
            if pushed {
                train.add(pushing.clone(), 0, FULL_COUPLING, speed);
            }
            train.run(2.0);
            crate::common::step_with(&mut train, 0, |input| {
                input.track.damage = TrackDamage::NO_RAIL;
            });
            train.run(20.0);
            assert_no_hit(&train);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_pair_parting_at_the_start_of_the_step_is_not_crushed() {
    let Some(wagon) = real("430w_v2/430w") else { return };
    for parting in [true, false] {
        let mut train = on_the_line(Settings::default());
        train.add(wagon.clone(), 0, APART, 0.0);
        // with the buffers pressed to their stop, moving back away from it, or standing
        train.add_apart(wagon.clone(), 0, APART, if parting { -3.0 } else { 0.0 }, -0.3);
        let time = FrameTime::of_steps(1);
        train.rig.look_around();
        let fleet = &mut train.rig.fleet;
        fleet.begin_frame();
        fleet.run_steps(time);
        for id in fleet.ids() {
            fleet.prepare_movement(id, time);
        }
        assert_eq!(train.state(0).couplers[End::Rear].closing < 0.0, parting);
        // knocked forwards between the forces and the movement, as by a hit of another vehicle in the step
        train.vehicle_mut(1).state.body.velocity = 25.0 * KMH;
        train.rig.fleet.finish_frame(time);
        if parting {
            assert_eq!(crush_between(&train, 0), 0.0);
            // the collision of the original pushed them apart
            assert!(train.state(1).body.velocity < 25.0 * KMH);
        } else {
            // closing in from a stand, the knock is a hit past the energy of the buffers
            assert!(crush_between(&train, 0) > 0.0);
        }
    }
}

/// Moves a vehicle along the line between two steps, as a frame of the game which let it run on unchecked does.
fn shift(train: &mut Train, index: usize, distance: f64) {
    let vehicle = train.ids[index];
    train.rig.carry(&[Movement { vehicle, distance }]);
    // the distances are taken from where the vehicles were in their last step
    train.vehicle_mut(index).state.body.location.z += distance;
}

fn inside(train: &Train) -> bool {
    train.state(0).couplers[End::Rear].inside_reported || train.state(1).couplers[End::Front].inside_reported
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn vehicles_which_ran_into_each_other_are_not_put_down_inside_each_other() {
    let Some(coach) = heated_coach(44.0) else { return };
    let pair = |speed: f64, gap: f64| {
        let mut train = on_the_line(Settings::default());
        train.add(coach.clone(), 0, APART, 0.0);
        train.add_apart(coach.clone(), 0, APART, speed, gap);
        train.run(0.1);
        train
    };
    // seen apart, closing in; then a frame takes the coach behind on into the one ahead, with no crush to tell of a hit
    let mut train = pair(6.0, 0.2);
    shift(&mut train, 1, 1.5);
    train.run(0.1);
    assert!(!inside(&train));
    // put down inside each other
    assert!(inside(&pair(3.0, -1.6)));
    // the repair rebuilds the ends of one vehicle alone, the other one still remembers the pair meeting: it was put down all the
    // same, whichever of the two looks at the pair first
    for repaired in 0..2 {
        let mut train = pair(30.0, 1.5);
        train.command(repaired, VehicleCommand::RepairDamage);
        shift(&mut train, 1, 2.5);
        train.run(0.1);
        assert!(inside(&train), "{repaired}");
        assert_eq!(crush_between(&train, 0), 0.0);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_locomotives_of_a_head_on_collision_crush_for_metres_and_the_last_coaches_stay_on_the_rails() {
    // Szczekociny 2012: two trains on one track at 98 and 40 km/h, both unbraked here
    let (Some(first), Some(second)) = (real("et22_v3/201e-w"), real("ep09_v2/104e")) else {
        return;
    };
    let mut train = on_the_line(Settings::default());
    // the slower one from its last coach to its locomotive, running backwards towards the other one behind it
    for _ in 0..4 {
        train.add(heated_coach(45.0).unwrap(), 0, FULL_COUPLING, -40.0);
    }
    train.add(first, 0, FULL_COUPLING, -40.0);
    train.add_apart(second, 0, APART, 98.0, 1.0);
    for _ in 0..7 {
        train.add(heated_coach(44.0).unwrap(), 0, FULL_COUPLING, 98.0);
    }
    train.run(10.0);
    assert!(crush_between(&train, 4) > 2.0);
    let derailed: Vec<bool> = (0..13).map(|index| is_derailed(&train, index)).collect();
    println!("{derailed:?}");
    // both locomotives, the first coach of the slower train and the first two of the faster one
    assert!([3, 4, 5, 6, 7].iter().all(|index| derailed[*index]));
    // the last three of either train stay on the rails
    assert!([0, 1, 2, 10, 11, 12].iter().all(|index| !derailed[*index]));
    // those of the slower one hardly crush past their buffers
    assert!((0..3).all(|index| crush(&train, index, End::Rear) < 0.1));
    // and the last five of the faster one stay coupled
    assert!((8..12).all(|index| !train.state(index).couplers[End::Rear].couplings.is_none()));
}
