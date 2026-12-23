// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_couplers.cpp, tests/unit/test_coupler_physics.cpp
//! Vehicles which hit each other or jerk their couplers, with the couplers of both models. The old rule of the collisions
//! derails them by the speed and the ratio of the masses; the crush of the new one has its tests in `rest/collisions.rs`.

use rsz_core::{End, VehicleId};
use rsz_dynamics::coupler::Stop;
use rsz_physics::rig::Rig;
use rsz_physics::settings::{CollisionModel, CouplerModel};
use rsz_physics::types::{CouplingSet, Damage};
use rsz_physics::{FrameTime, Neighbour, Settings, VehicleCommand};
use rsz_vehicle_def::fiz::{CouplerKind, FizDef};

use super::{HOOK, HOOK_AND_HOSE, automatic, joined, pair, passenger};

fn old() -> Settings {
    Settings {
        collisions: CollisionModel::Old,
        ..Settings::default()
    }
}

fn physical(crash_damage: bool) -> Settings {
    Settings {
        couplers: CouplerModel::All,
        crash_damage,
        ..Settings::default()
    }
}

/// Twice as heavy.
fn heavy(fiz: &mut FizDef) {
    automatic(HOOK_AND_HOSE)(fiz);
    fiz.body.empty_mass *= 2.0;
}

/// Its speed towards its front \[km/h\].
fn speed(rig: &Rig, id: VehicleId) -> f64 {
    rig.state(id).body.velocity * 3.6
}

fn derailed(rig: &Rig, id: VehicleId) -> bool {
    rig.state(id).body.damage.has(Damage::DERAILED)
}

fn torn(rig: &Rig, id: VehicleId) -> bool {
    rig.state(id).body.damage.has(Damage::COUPLING)
}

/// The distance between the two \[m\].
fn gap(rig: &Rig, ahead: VehicleId, behind: VehicleId) -> f64 {
    rig.position(ahead) - rig.position(behind) - 26.8
}

/// Goes on for so many seconds; whether the front end of a vehicle was coupled at any time.
fn coupled_during(rig: &mut Rig, id: VehicleId, seconds: f64) -> bool {
    let mut coupled = false;
    for _ in 0..(seconds * 100.0) as usize {
        rig.step(FrameTime::of_steps(1));
        coupled |= !joined(rig, id, End::Front).is_none();
    }
    coupled
}

#[test]
fn a_hit_too_fast_locks_the_couplers_as_long_as_they_touch() {
    let kind = automatic(HOOK_AND_HOSE);
    let (mut rig, standing, moving) = pair(old(), (&kind, 0.0), (&kind, 30.0), 1.0, false);
    let (mut touched, mut parted, mut coupled) = (false, false, false);
    for _ in 0..1000 {
        rig.step(FrameTime::of_steps(1));
        let distance = rig.state(moving).neighbours[End::Front].unwrap().distance;
        touched |= distance < 0.0;
        parted |= touched && distance > 0.05;
        coupled |= !joined(&rig, moving, End::Front).is_none();
        if touched && !parted {
            assert!(!rig.state(moving).couplers[End::Front].automatic_allowed);
            assert!(!rig.state(standing).couplers[End::Rear].automatic_allowed);
        }
    }
    // the hit derailed and stopped them, the couplers next to each other
    assert!(touched && !coupled && !parted);
    for id in [moving, standing] {
        assert!(
            derailed(&rig, id) && speed(&rig, id).abs() < 3.0,
            "{}",
            speed(&rig, id)
        );
    }
    assert!(!coupled_during(&mut rig, moving, 5.0));
}

#[test]
fn a_hit_a_little_too_fast_bounces_them_apart_on_the_rails() {
    let kind = automatic(HOOK_AND_HOSE);
    let (mut rig, standing, moving) = pair(old(), (&kind, 0.0), (&kind, 20.0), 1.0, false);
    assert!(!coupled_during(&mut rig, moving, 3.0));
    assert!(!derailed(&rig, moving) && !derailed(&rig, standing));
    assert!(gap(&rig, standing, moving) > 0.5);
    assert!(speed(&rig, standing) > speed(&rig, moving));
}

#[test]
fn a_hit_derails_by_the_ratio_of_the_masses() {
    let kind = automatic(HOOK_AND_HOSE);
    type Kind<'a> = &'a dyn Fn(&mut FizDef);
    // the standing one, the speed of the other, whether they couple, and which of them derails: the standing, the moving one
    let cases: [(Kind<'_>, f64, bool, (bool, bool)); 4] = [
        (&kind, 30.0, false, (true, true)),
        // between the safe speed and twice that, only the lighter one
        (&heavy, 27.0, false, (false, true)),
        (&heavy, 45.0, false, (true, true)),
        (&heavy, 12.0, true, (false, false)),
    ];
    for (other, fast, coupled, off) in cases {
        let (mut rig, standing, moving) = pair(old(), (other, 0.0), (&kind, fast), 1.0, false);
        assert_eq!(coupled_during(&mut rig, moving, 5.0), coupled, "{fast} km/h");
        assert_eq!(
            (derailed(&rig, standing), derailed(&rig, moving)),
            off,
            "{fast} km/h"
        );
    }
}

#[test]
fn head_on_they_couple_up_to_the_safe_closing_speed() {
    let kind = automatic(HOOK_AND_HOSE);
    for (each, coupled, off) in [(7.0, true, false), (8.0, false, false), (15.0, false, true)] {
        // the first one is turned round and comes the other way
        let (mut rig, first, second) = pair(old(), (&kind, -each), (&kind, each), 1.0, true);
        assert!(speed(&rig, first) > 0.0 && speed(&rig, second) > 0.0);
        assert_eq!(coupled_during(&mut rig, second, 3.0), coupled, "{each} km/h");
        for id in [first, second] {
            assert_eq!(derailed(&rig, id), off, "{each} km/h");
            if !coupled && !off {
                // both backwards, away from each other
                assert!(speed(&rig, id) < 0.0);
            }
        }
    }
}

#[test]
fn a_wagon_hit_head_on_runs_off_as_one_hit_from_behind() {
    let after = |turned: bool| {
        let settings = Settings {
            crash_damage: false,
            ..Settings::default()
        };
        let (mut rig, struck, moving) = pair(settings, (&passenger, 0.0), (&passenger, 20.0), 0.5, turned);
        let mut touched = false;
        for _ in 0..300 {
            rig.step(FrameTime::of_steps(1));
            let apart = gap(&rig, struck, moving);
            touched |= apart < 0.0;
            if touched && apart > 0.3 {
                return (speed(&rig, moving), speed(&rig, struck));
            }
        }
        panic!("they didn't bounce off: touched {touched}");
    };
    let (from_behind, struck_from_behind) = after(false);
    let (head_on, struck_head_on) = after(true);
    assert!(struck_from_behind > 10.0 && from_behind < struck_from_behind);
    // backwards, as fast
    assert!(
        (struck_head_on / -struck_from_behind - 1.0).abs() < 0.02,
        "{struck_head_on}"
    );
    assert!(
        (head_on - from_behind).abs() < 0.05 * (1.0 + from_behind.abs()),
        "{head_on}"
    );
}

#[test]
fn the_force_of_a_pair_lands_on_the_couplers_which_hold_it() {
    let kind = automatic(HOOK_AND_HOSE);
    for turned in [false, true] {
        let (mut rig, first, second) = pair(Settings::default(), (&kind, 0.0), (&kind, 5.0), 1.0, turned);
        rig.run(5.0);
        assert!(!joined(&rig, second, End::Front).is_none());
        rig.step(FrameTime::of_steps(1));
        let force = |id, end| rig.state(id).couplers[end].force;
        let (held, free) = if turned {
            (End::Front, End::Rear)
        } else {
            (End::Rear, End::Front)
        };
        // along the axis of each: with the same sign when they face each other
        let there = force(first, held) * if turned { 1.0 } else { -1.0 };
        let here = force(second, End::Front);
        assert!(
            here != 0.0 && (here / there - 1.0).abs() < 1e-5,
            "{here}, {there}"
        );
        assert_eq!((force(first, free), force(second, End::Rear)), (0.0, 0.0));
    }
}

#[test]
fn a_jerk_past_the_travel_keeps_the_momentum_of_the_pair() {
    let articulated = |fiz: &mut FizDef| {
        passenger(fiz);
        fiz.body.empty_mass = 60_000.0;
        for coupler in &mut fiz.couplers.0 {
            coupler.kind = CouplerKind::Articulated;
        }
    };
    type Kind<'a> = &'a dyn Fn(&mut FizDef);
    let cases: [(Kind<'_>, f64, f64); 2] = [(&articulated, 20.0, 9.0), (&passenger, 30.0, 13.5)];
    for (kind, fast, least) in cases {
        let (mut rig, ahead, behind) = pair(Settings::default(), (kind, fast), (kind, 0.1), 0.0, false);
        assert!(rig.join_last(HOOK));
        rig.run(3.0);
        let mean = 0.5 * (speed(&rig, ahead) + speed(&rig, behind));
        // the resistance takes a little; the hits used to take most of it
        assert!(mean > least && mean < 0.5 * (fast + 0.1) + 1e-6, "{mean}");
        assert!(!joined(&rig, behind, End::Front).is_none());
    }
}

/// With the play of its couplings \[m\].
fn loose(fiz: &mut FizDef) {
    passenger(fiz);
    for coupler in &mut fiz.couplers.0 {
        coupler.given.slack = Some(0.05);
    }
}

#[test]
fn a_coupling_with_play_pulls_once_the_play_is_taken_up() {
    let (mut rig, ahead, behind) = pair(physical(true), (&loose, 3.0), (&loose, 0.1), 0.0, false);
    rig.join_last(HOOK);
    let mut steps = 0;
    while gap(&rig, ahead, behind) < 0.09 {
        rig.step(FrameTime::of_steps(1));
        assert_eq!(rig.state(behind).couplers[End::Front].force, 0.0);
        steps += 1;
        assert!(steps < 300);
    }
    assert!((speed(&rig, behind) - 0.1).abs() < 0.05);
    rig.run(3.0);
    // a gentle pull doesn't hurt it, and the wagon ahead took the other one along
    assert!(!joined(&rig, behind, End::Front).is_none());
    assert!(!torn(&rig, ahead) && !torn(&rig, behind));
    assert_eq!(rig.state(behind).couplers[End::Front].pair.elongation, 0.0);
    assert!(speed(&rig, behind) > 1.0 && speed(&rig, ahead) < 2.5);
}

#[test]
fn a_jerk_on_a_coupling_with_play_breaks_it_with_the_hoses() {
    for damage in [true, false] {
        let (mut rig, ahead, behind) = pair(physical(damage), (&loose, 20.0), (&loose, 0.1), 0.0, false);
        rig.join_last(HOOK_AND_HOSE);
        rig.run(if damage { 1.0 } else { 3.0 });
        let (front, rear) = (speed(&rig, ahead), speed(&rig, behind));
        assert_eq!(joined(&rig, behind, End::Front).is_none(), damage);
        assert_eq!(torn(&rig, ahead) || torn(&rig, behind), damage);
        if damage {
            // both parts brake, their pipes vented through the torn hoses
            for id in [ahead, behind] {
                assert!(rig.state(id).air.brakes.alarm_chain);
            }
            assert!(front > rear + 5.0 && gap(&rig, ahead, behind) > 0.3);
        } else {
            assert!((front / rear - 1.0).abs() < 0.2, "{front} and {rear}");
        }
    }
}

#[test]
fn buffers_hit_at_a_walking_pace_give_back_less_than_they_took() {
    let (mut rig, standing, moving) = pair(physical(true), (&passenger, 0.1), (&passenger, 5.0), 0.3, false);
    let mut touched = false;
    let mut steps = 0;
    while !(touched && gap(&rig, standing, moving) > 0.3) {
        rig.step(FrameTime::of_steps(1));
        touched |= gap(&rig, standing, moving) < 0.0;
        // within their travel, nothing collided
        assert_eq!(rig.state(moving).couplers[End::Front].pair.stop, Stop::None);
        steps += 1;
        assert!(steps < 500);
    }
    let (front, rear) = (speed(&rig, standing), speed(&rig, moving));
    assert!((front + rear - 5.1).abs() < 0.05 * 5.1, "{front} and {rear}");
    let restitution = (front - rear) / (5.0 - 0.1);
    assert!(restitution > 0.3 && restitution < 0.95, "{restitution}");
}

#[test]
fn a_coupled_pair_at_rest_stays_there() {
    let (mut rig, first, second) = pair(physical(true), (&passenger, 0.0), (&passenger, 0.0), 0.0, false);
    rig.join_last(HOOK);
    rig.run(5.0);
    assert!(speed(&rig, first).abs() < 0.01 && speed(&rig, second).abs() < 0.01);
    assert!(gap(&rig, first, second).abs() < 0.001);
}

#[test]
fn off_the_track_ends_gone_past_each_other_pull_the_coupling_taut() {
    for damage in [true, false] {
        let (mut rig, lying, running) = pair(physical(damage), (&loose, 0.0), (&loose, 30.0), 0.0, false);
        rig.join_last(HOOK);
        let start = rig.position(running) - rig.position(lying);
        let apart = |rig: &Rig| rig.position(running) - rig.position(lying) - start;
        let (mut pulled, mut widest) = (false, 0.0_f64);
        for _ in 0..if damage { 100 } else { 300 } {
            rig.look_around();
            // the run of the one on the rails opens the gap to the one beside the track
            for (id, end, other, other_end, share) in [
                (running, End::Front, lying, End::Rear, 1.0),
                (lying, End::Rear, running, End::Front, -1.0),
            ] {
                let mut neighbours = rig.state(id).neighbours;
                neighbours[end] = Some(Neighbour {
                    off_track: true,
                    own_share: share,
                    other_share: -share,
                    ..Neighbour::along(other, other_end, apart(&rig) as f32)
                });
                rig.fleet.set_neighbours(id, neighbours);
            }
            let moves = rig.fleet.step(FrameTime::of_steps(1));
            rig.carry(&moves);
            pulled |= rig.state(running).couplers[End::Front].force != 0.0;
            widest = widest.max(apart(&rig));
        }
        assert_eq!(joined(&rig, running, End::Front).is_none(), damage);
        assert_eq!(torn(&rig, running) || torn(&rig, lying), damage);
        if !damage {
            assert!(pulled && widest < 0.5, "{widest} m");
            let ratio = speed(&rig, running) / speed(&rig, lying);
            assert!((ratio - 1.0).abs() < 0.2, "{ratio}");
        }
    }
}

#[test]
fn a_hit_runs_through_a_braked_train_as_a_wave() {
    const WAGONS: usize = 8;
    let mut rig = Rig::with(physical(true), 1);
    let braked = |fiz: &mut FizDef| {
        passenger(fiz);
        fiz.brakes.max_force = 20.0; // [kN] on an axle
    };
    let train: Vec<VehicleId> = (0..WAGONS)
        .map(|wagon| rig.add_with(&format!("wagon{wagon}"), braked))
        .collect();
    rig.fleet.join_line(&train, HOOK);
    for id in &train {
        let brake = VehicleCommand::IncManualBrakeLevel { speed: 20 };
        rig.fleet.command(*id, brake).unwrap();
    }
    let last = rig.add_with("rolling", passenger);
    rig.vehicle_mut(last).state.body.velocity = 15.0 / 3.6;

    let mut peak = [0.0_f64; WAGONS];
    let mut started = [None; WAGONS];
    for step in 0..400 {
        rig.step(FrameTime::of_steps(1));
        for (place, id) in train.iter().enumerate() {
            let speed = speed(&rig, *id);
            peak[place] = peak[place].max(speed);
            if speed > 0.5 {
                started[place].get_or_insert(step);
            }
        }
    }
    assert!(train.iter().all(|id| !derailed(&rig, *id)));
    // the one hit takes less than the hit, the one at the far end the least
    assert!(peak[WAGONS - 1] < 12.0 && peak[0] < 0.25 * 15.0, "{peak:?}");
    assert!(peak.windows(2).all(|pair| pair[0] < pair[1] + 0.3), "{peak:?}");
    // it takes time to get there, if it does
    let first = started[WAGONS - 1].unwrap();
    assert!(started[0].is_none_or(|last| last > first + 50), "{started:?}");
    assert!(train.iter().all(|id| speed(&rig, *id).abs() < 0.5));
}

#[test]
fn automatic_couplers_of_the_physical_model_catch_too() {
    let kind = automatic(HOOK_AND_HOSE);
    let (mut rig, standing, moving) = pair(physical(true), (&kind, 0.0), (&kind, 5.0), 1.0, false);
    rig.run(5.0);
    assert_eq!(joined(&rig, moving, End::Front), HOOK_AND_HOSE);
    assert!((speed(&rig, moving) / speed(&rig, standing) - 1.0).abs() < 0.1);
    assert!(!derailed(&rig, moving));
    assert_eq!(joined(&rig, standing, End::Rear), HOOK_AND_HOSE);
}
