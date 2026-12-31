// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_signalling_shunting.cpp
//! The permission and the order, the steps of the old command, and the rules of Ir-9.

use proptest::prelude::*;

use super::*;

const RULES: PolishShunting = PolishShunting;

#[test]
fn a_movement_needs_a_permission_and_an_order() {
    let given = ShuntPermission::default();
    // a signal at proceed alone doesn't move the shunting train
    assert!(!may_move(Some(&given), None));
    for order in [
        ShuntOrder::AwayFromGiver,
        ShuntOrder::TowardsGiver,
        ShuntOrder::PressUp,
    ] {
        assert!(may_move(Some(&given), Some(order)));
    }
    assert!(!may_move(None, Some(ShuntOrder::AwayFromGiver)));
    let alone = ShuntPermission {
        without_crew: true,
        ..ShuntPermission::default()
    };
    assert!(may_move(Some(&alone), None));
    // these never start a movement, whoever gives them
    assert!(!may_move(Some(&alone), Some(ShuntOrder::Stop)));
    assert!(!may_move(Some(&given), Some(ShuntOrder::Release)));
    assert!(!may_move(Some(&given), Some(ShuntOrder::SlowDown)));
}

#[test]
fn shunting_is_broken_off_only_with_all_four() {
    let mut broken = ShuntingBreak {
        off_train_route: true,
        stopped_safely: true,
        signals_forbid: true,
        reported: false,
    };
    assert!(!broken.is_done());
    broken.reported = true;
    assert!(broken.is_done());
}

#[test]
fn the_rules_are_found_by_their_name_and_the_day() {
    let newest = shunting_rules("pl.ir9").expect("they are known");
    assert_eq!(newest.valid_from(), Day(2026, 7, 19));
    assert!(shunting_rules("de.ril408").is_none());
    // of one edition every day gets it
    let old = shunting_rules_on("pl.ir9", Day(1995, 1, 1)).expect("the oldest one");
    assert_eq!(old.valid_from(), newest.valid_from());
}

#[test]
fn the_speeds_of_shunting() {
    let speed = |change: fn(&mut Movement)| {
        let mut moving = Movement::default();
        change(&mut moving);
        RULES.speed(&moving)
    };
    assert_eq!(speed(|_| ()), 25.0);
    assert_eq!(speed(|moving| moving.free_track = true), 40.0);
    assert_eq!(
        speed(|moving| (moving.free_track, moving.over_points) = (true, true)),
        25.0
    );
    assert_eq!(
        speed(|moving| (moving.free_track, moving.unprotected_crossing) = (true, true)),
        20.0
    );
    let mut pushed = Movement {
        pushing: true,
        free_track: true,
        ..Movement::default()
    };
    assert_eq!(RULES.speed(&pushed), 15.0);
    pushed.preceded_on_foot = true;
    assert_eq!(RULES.speed(&pushed), 5.0);
    pushed.approaching_standing = true;
    assert_eq!(RULES.speed(&pushed), 3.0);
    assert_eq!(speed(|moving| moving.passengers = true), 10.0);
    assert_eq!(speed(|moving| moving.steep_main_track = true), 10.0);
    assert_eq!(speed(|moving| moving.behind_train = true), 20.0);
    assert_eq!(speed(|moving| moving.local_limit = Some(10)), 10.0);
    assert_eq!(speed(|moving| moving.road_vehicle = true), 5.0);
    assert_eq!(speed(|moving| moving.mechanical = true), 3.0);
    for (bids, wanted) in [
        (Hump::CloseUp, 10.0),
        (Hump::PushModerately, 5.0),
        (Hump::PushSlowly, 3.0),
        (Hump::PushForbidden, 0.0),
        (Hump::PullBack, 15.0),
    ] {
        let moving = Movement {
            pushing: true,
            hump: Some(bids),
            ..Movement::default()
        };
        assert_eq!(RULES.speed(&moving), wanted, "{bids:?}");
    }
    assert_eq!([false, true].map(|own| RULES.cut_arrival(own)), [3.6, 5.4]);
}

#[test]
fn what_may_roll_off_on_its_own() {
    use ReleaseVerdict::*;
    let coal = [CutVehicle::default(); 2];
    let sorting = ReleaseTarget::default();
    let of = |change: fn(&mut CutVehicle)| {
        let mut cut = coal;
        change(&mut cut[1]);
        RULES.may_release(&cut, ReleaseWay::Hump, &sorting)
    };
    assert_eq!(of(|_| ()), Allowed);
    assert_eq!(of(|vehicle| vehicle.caution_mark = true), Braked);
    assert_eq!(of(|vehicle| vehicle.gross_tonnes = 120), Allowed);
    assert_eq!(of(|vehicle| vehicle.gross_tonnes = 125), Forbidden);
    assert_eq!(of(|vehicle| vehicle.no_release_mark = true), Forbidden);
    assert_eq!(of(|vehicle| vehicle.passengers = true), Forbidden);
    let onto = |target| RULES.may_release(&coal, ReleaseWay::Fling, &target);
    let sloping = |gradient, siding| {
        onto(ReleaseTarget {
            gradient,
            siding,
            ..sorting
        })
    };
    assert_eq!(sloping(3.0, false), Forbidden);
    assert_eq!(sloping(3.0, true), Allowed);
    assert_eq!(sloping(-3.5, false), Allowed);
    assert_eq!(sloping(-4.0, false), Forbidden);
    assert_eq!(
        onto(ReleaseTarget {
            people_working: true,
            ..sorting
        }),
        Forbidden
    );
    assert_eq!(
        onto(ReleaseTarget {
            loading_track: true,
            ..sorting
        }),
        Forbidden
    );
    assert_eq!(RULES.unbraked_cut(ReleaseWay::Fling), 3);
}

#[test]
fn the_brakes_of_a_shunting_train_and_the_way_onto_the_line() {
    for (wagons, gradient, brakes) in [
        (20, 0.0, 0),
        (21, 0.0, 1),
        (40, 0.5, 1),
        (41, 1.0, 2),
        (15, 2.5, 0),
        (16, -2.0, 1),
        (12, 4.0, 0),
        (11, 9.0, 2),
        (4, 12.0, 1),
    ] {
        assert_eq!(
            RULES.brakes_needed(wagons, gradient),
            brakes,
            "{wagons} on {gradient}"
        );
    }
    assert_eq!(RULES.onto_line(LineTrack::WithDirectionOneWay), LineAccess::Oral);
    for track in [
        LineTrack::Single,
        LineTrack::AgainstDirection,
        LineTrack::WithDirectionBothWays,
    ] {
        assert_eq!(RULES.onto_line(track), LineAccess::WrittenOrder);
    }
}

#[test]
fn the_list_of_cuts_reads_as_the_example_of_the_annex() {
    let cut = |line: &str| {
        RULES
            .read_cut(line)
            .unwrap_or_else(|| panic!("{line} has to be read"))
    };
    let one = cut("/ 36 45");
    assert_eq!(
        (one.wagons, one.loaded, one.gross_tonnes, one.track),
        (1, 1, 36, Some(45))
    );
    for (line, wagons, loaded) in [
        ("/// 108 52", 3, 3),
        ("000 30 44", 3, 0),
        ("//X 144 78", 3, 3),
        ("v 20 63", 1, 0),
        ("VV 40 63", 2, 0),
        ("4 144 72", 4, 4),
        ("04 40 44", 4, 0),
        ("05 50 44", 5, 0),
        ("/000 66 53", 4, 1),
        ("/4 144 72", 4, 4),
    ] {
        let read = cut(line);
        assert_eq!((read.wagons, read.loaded), (wagons, loaded), "{line}");
    }
    let braked = cut("12h3 432 76");
    assert_eq!((braked.wagons, braked.hand_brakes), (12, 3));
    assert_eq!(cut("/h 36 77").hand_brakes, 1);
    assert!(cut("//u 72 62").two_skids);
    assert!(cut("Xz 72 64").no_release);
    let out = cut("/zp 36");
    assert!(out.off_before_crest && !out.no_release && out.track.is_none());
    assert!(cut("Xdł 72 64").long_wagon);
    for line in ["K", "/ 36 45 9", "/? 36 45", "/ t 45", "h 10 45", "", "/ 36 x"] {
        assert!(RULES.read_cut(line).is_none(), "{line}");
    }
}

#[test]
fn the_command_of_today_reads_as_steps() {
    use ShuntStepKind::*;
    let kinds = |vehicles, couplings, loose| -> Vec<ShuntStepKind> {
        let steps = legacy_shunt(vehicles, couplings, loose);
        steps.iter().map(|step| step.kind).collect()
    };
    assert!(kinds(-1.0, 0.0, false).is_empty());
    let two = legacy_shunt(2.0, 0.0, false);
    assert_eq!((two.len(), two[0].kind, two[0].keep), (1, Uncouple, 2));
    assert_eq!(legacy_shunt(-1.0, 3.0, false)[0].couplings, 3);
    assert_eq!(kinds(-1.0, 3.0, false), [Couple]);
    assert_eq!(kinds(-1.0, -3.0, false), [Couple, Reverse]);
    assert_eq!(kinds(-2.0, 3.0, false), [Couple, Wait]);
    assert_eq!(kinds(-2.0, -3.0, false), [Couple, Reverse, Wait]);
    assert_eq!(kinds(-3.0, -3.0, false), [Couple, Reverse, Wait, BecomeTrain]);
    assert_eq!(kinds(-2.0, 0.0, false), [Wait]);
    let take = legacy_shunt(4.0, -3.0, false);
    assert_eq!(kinds(4.0, -3.0, false), [Couple, Reverse, Uncouple]);
    assert_eq!(take[2].keep, 4);
    assert_eq!(kinds(4.0, 3.0, true), [Couple, Reverse, Uncouple, Reverse]);
    assert_eq!(kinds(4.0, 3.0, false), [Couple, Reverse, Uncouple]);
    assert!(legacy_shunt(4.0, 3.0, true)[0].loose);
}

proptest! {
    #[test]
    fn a_list_of_garbage_is_read_or_refused(line in "[/0-9NXzphudł ]{0,24}|\\PC{0,24}") {
        if let Some(cut) = RULES.read_cut(&line) {
            prop_assert!(cut.wagons > 0 && cut.loaded <= cut.wagons);
        }
    }
}
