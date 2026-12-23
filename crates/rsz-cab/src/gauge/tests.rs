// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_gauge_positions.cpp, tests/unit/test_gauge_scale.cpp, tests/unit/test_gauge_wrap.cpp, tests/unit/test_gauge_duplicates.cpp, tests/unit/test_gauge_load_characterisation.cpp

use std::collections::BTreeMap;

use proptest::prelude::*;
use rsz_vehicle_def::cab::{Control, ControlType, Gauge as GaugeDef, Motion, Shows};

use super::*;

const LEVER: Shows = Shows::Control(Control::MainCtrl);

fn definition(submodel: &str, motion: Motion) -> GaugeDef {
    GaugeDef {
        submodel: submodel.to_owned(),
        motion,
        ..GaugeDef::default()
    }
}

fn gauge(definition: &GaugeDef) -> Gauge {
    Gauge::new(LEVER, definition, &CabParts::of_names(["lever", "lever_on"]), 1.0)
}

fn reached(from: i32, to: i32) -> Option<i32> {
    last_reached([0, 2, 5].into_iter(), from, to)
}

#[test]
fn a_position_with_a_sound_is_reached_or_passed() {
    // put there
    assert_eq!((reached(100, 200), reached(600, 500)), (Some(2), Some(5)));
    // moved smoothly past it
    assert_eq!((reached(190, 205), reached(510, 495)), (Some(2), Some(5)));
    // of those passed in one go the last one
    assert_eq!(
        [reached(50, 520), reached(520, 10), reached(520, 0)],
        [Some(5), Some(2), Some(0)]
    );
    // between them, or leaving one
    assert_eq!(
        [reached(210, 290), reached(200, 230), reached(200, 170)],
        [None; 3]
    );
    // below zero alike
    let brake = [-1, 0];
    assert_eq!(last_reached(brake.into_iter(), 50, -120), Some(-1));
    assert_eq!(last_reached(brake.into_iter(), -150, -90), Some(-1));
    assert_eq!(last_reached(std::iter::empty(), 0, 500), None);
}

#[test]
fn a_table_is_interpolated_between_its_points() {
    let table = [(0.0, 0.0), (1.0, -0.05), (2.0, -0.07), (4.0, -0.08)];
    for (value, shown) in [
        (0.0, 0.0),
        (1.0, -0.05),
        (0.5, -0.025),
        (3.0, -0.075),
        (4.0, -0.08),
        // past the ends it stays at them
        (-1.0, 0.0),
        (9.0, -0.08),
    ] {
        assert!((interpolate(&table, value) - shown).abs() < 1e-6, "{value}");
    }
    // two points of the same value make a step
    let step = [(0.0, 0.0), (1.0, 0.1), (1.0, 0.5), (2.0, 0.6)];
    for (value, shown) in [(0.99, 0.099), (1.0, 0.5), (1.5, 0.55)] {
        assert!((interpolate(&step, value) - shown).abs() < 1e-6, "{value}");
    }
}

#[test]
fn a_knob_turns_on_past_its_end_if_its_positions_make_a_turn() {
    assert_eq!(full_turn(-0.08333, 12), Some(12));
    assert_eq!(full_turn(-0.0625, 16), Some(16));
    assert_eq!(full_turn(-0.167, 6), Some(6));
    // a free position in its turn; the way on is half a turn at most
    assert_eq!(full_turn(0.125, 7), Some(8));
    assert_eq!(full_turn(0.25, 3), Some(4));
    assert_eq!(full_turn(0.125, 4), None);
    // positions which overlap in a turn, 6.67 of them, no motion, nothing to turn to
    for (scale, positions) in [(0.1, 12), (0.15, 6), (0.0, 6), (0.5, 1)] {
        assert_eq!(full_turn(scale, positions), None, "{scale} {positions}");
    }
    assert_eq!(
        (turned_round(6.0, 8, true), turned_round(0.0, 8, false)),
        (-2.0, 8.0)
    );
}

#[test]
fn a_knob_turned_round_sounds_the_position_it_reaches() {
    let mut knob = gauge(&GaugeDef {
        scale: 0.125,
        sound_values: (0..8).map(|value| (value, SoundDef::default())).collect(),
        ..definition("lever", Motion::Rotate)
    });
    knob.put(6.0);
    assert_eq!(knob.aim_round(0.0, true, 7), Aimed::Sounds(GaugeSound::Value(0)));
    // it goes on from two positions before, 90 degrees the way it was turned
    assert_eq!((knob.value(), knob.target()), (-2.0, 0.0));
    knob.put(0.0);
    assert_eq!(knob.aim_round(6.0, false, 7), Aimed::Sounds(GaugeSound::Value(6)));
    assert_eq!(knob.value(), 8.0);
    // one which doesn't make a turn jumps
    knob.put(3.0);
    knob.aim_round(0.0, true, 4);
    assert_eq!(knob.value(), 0.0);
}

#[test]
fn a_needle_goes_to_its_value_by_its_friction() {
    let mut needle = gauge(&GaugeDef {
        friction: 1.0,
        scale: 0.5,
        offset: 0.1,
        ..definition("lever", Motion::Rotate)
    });
    assert_eq!(needle.aim(2.0), Aimed::Silent);
    needle.update(0.1, false);
    assert!((needle.value() - 0.2).abs() < 1e-6);
    let pose = needle.poses().next().unwrap();
    assert_eq!((pose.submodel, pose.visible), ("lever", Some(true)));
    assert!(matches!(pose.movement, Movement::Turn(turns) if (turns - 0.2).abs() < 1e-6));
    for _ in 0..200 {
        needle.update(0.1, false);
    }
    assert_eq!(needle.value(), 2.0);
    // a step longer than half the friction doesn't swing it about
    needle.aim(0.0);
    needle.update(0.5, false);
    assert_eq!(needle.value(), 0.0);
}

#[test]
fn a_scale_which_changes_reaches_its_end() {
    let gauge = gauge(&GaugeDef {
        scale: 1.0,
        end: Some((10.0, 0.5)),
        ..definition("lever", Motion::Move)
    });
    let look = &gauge.looks[0];
    assert_eq!(
        [0.0, 5.0, 10.0, 20.0].map(|value| look.scaled(value)),
        [0.0, 3.75, 5.0, 10.0]
    );
    let table = GaugeDef {
        scale_table: vec![(0.0, 0.0), (1.0, 1.0)],
        ..definition("lever", Motion::Move)
    };
    // a pressure of 5 bar is 0.5 MPa in the table of a manometer
    let manometer = Gauge::new(LEVER, &table, &CabParts::everything(), 0.1);
    assert!((manometer.looks[0].scaled(5.0) - 0.5).abs() < 1e-6 && manometer.has_table());
}

#[test]
fn a_counter_turns_the_drums_of_its_digits() {
    let mut counter = gauge(&definition("lever", Motion::Digits));
    counter.put(1204.9);
    let Movement::Digits(turns) = counter.poses().next().unwrap().movement else {
        panic!("no digits");
    };
    let digits: Vec<i32> = turns.iter().map(|turns| (turns * -10.0).round() as i32).collect();
    assert_eq!(digits, [4, 0, 2, 1, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn a_lit_button_shows_its_other_submodel_and_sounds() {
    let mut button = gauge(&GaugeDef {
        sound_on: Some(SoundDef::single("a")),
        control_type: Some(ControlType::Push),
        ..definition("lever", Motion::Move)
    });
    assert!(button.is_push() && button.is_plain_push() && !button.is_toggle() && button.declares_kind());
    assert_eq!(button.update(0.02, true), Some(GaugeSound::On));
    assert_eq!(button.update(0.02, true), None);
    let seen: BTreeMap<_, _> = button
        .poses()
        .map(|pose| (pose.submodel.to_owned(), pose.visible))
        .collect();
    assert_eq!((seen["lever"], seen["lever_on"]), (Some(false), Some(true)));
    // it has no sound for that
    assert_eq!(button.update(0.02, false), None);
}

#[test]
fn a_control_sounds_its_own_way() {
    let mut lever = gauge(&GaugeDef {
        sound_increase: Some(SoundDef::single("a")),
        sound_values: BTreeMap::from([(2, SoundDef::default())]),
        ..definition("lever", Motion::Rotate)
    });
    assert_eq!(lever.aim(1.0), Aimed::Sounds(GaugeSound::Increase));
    assert_eq!(lever.aim(1.004), Aimed::Still);
    assert!(!lever.is_smooth());
    assert_eq!(lever.aim(2.5), Aimed::Sounds(GaugeSound::Value(2)));
    assert!(lever.is_smooth());
    lever.update(0.02, false);
    assert_eq!(lever.aim(2.2), Aimed::Silent);
    assert_eq!(lever.aim(f32::NAN), Aimed::Sounds(GaugeSound::Value(2)));
}

#[test]
fn a_copy_moves_along_and_one_without_a_submodel_is_none() {
    let mut lever = gauge(&definition("lever", Motion::Rotate));
    let parts = CabParts::of_names(["second"]);
    assert!(!lever.add_copy(&definition("third", Motion::Rotate), &parts, 1.0));
    assert!(lever.add_copy(
        &GaugeDef {
            scale: 2.0,
            ..definition("second", Motion::Rotate)
        },
        &parts,
        1.0
    ));
    lever.put(1.0);
    let poses: Vec<_> = lever.poses().map(|pose| (pose.submodel, pose.movement)).collect();
    assert_eq!(poses[0], ("lever", Movement::Turn(1.0)));
    assert_eq!(poses.last(), Some(&("second", Movement::Turn(2.0))));
    assert_eq!(lever.submodels().count(), 3);
    // the usual submodel may be named with _off
    let off = Gauge::new(
        LEVER,
        &definition("a", Motion::Move),
        &CabParts::of_names(["a_off", "a_on"]),
        1.0,
    );
    assert!(off.is_present() && off.submodels().eq(["a_off", "a_on"]));
    let missing = Gauge::new(LEVER, &definition("b", Motion::Move), &CabParts::default(), 1.0);
    assert!(!missing.is_present() && missing.is_defined());
}

proptest! {
    #[test]
    fn no_numbers_upset_a_gauge(
        scale in any::<f32>(), offset in any::<f32>(), friction in any::<f32>(), end in any::<Option<(f32, f32)>>(),
        table in proptest::collection::vec(any::<(f32, f32)>(), 0..5), values in proptest::collection::vec(any::<f32>(), 1..8),
        dt in any::<f32>(), motion in 0..5_usize, positions in any::<i32>(),
    ) {
        let motion = [Motion::None, Motion::Rotate, Motion::Move, Motion::Wiper, Motion::Digits][motion];
        let mut gauge = gauge(&GaugeDef {
            scale, offset, friction, end, scale_table: table, sound_values: BTreeMap::from([(i32::MIN, SoundDef::default()), (i32::MAX, SoundDef::default())]),
            ..definition("lever", motion)
        });
        for value in values {
            gauge.aim(value);
            gauge.aim_round(value, true, positions);
            gauge.update(dt, value > 0.0);
            prop_assert!(gauge.poses().count() == 2);
        }
    }
}
