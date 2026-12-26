// SPDX-License-Identifier: MPL-2.0
//! Walkable vehicles out of triangles: what is guessed, what a file says, and vehicles which are hardly any.

use crate::coach::*;
use crate::scene::*;
use proptest::prelude::*;
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{End, Frame};
use rsz_walk::vehicle::{Access, Leaf, OpeningKind, Side};
use rsz_walk::*;
use std::sync::Arc;

const ORIGIN: DVec3 = DVec3::new(-40_000.0, 110.0, 52_000.0);
const IN: Frame = Frame::Vehicle(TRAIN);

fn count(w: &VehicleWalk, kind: impl Fn(OpeningKind) -> bool) -> usize {
    w.openings.iter().filter(|o| kind(o.kind)).count()
}

/// A vehicle alone on level ground at the height of the rails.
fn alone(w: VehicleWalk) -> Scene {
    let mut s = Scene::new(ORIGIN, 0.0);
    s.vehicle(TRAIN, Arc::new(w), at(ORIGIN.x, ORIGIN.y, ORIGIN.z, 0.0));
    s
}

/// The body of a locomotive with a door on each side of the cab at the front.
fn locomotive() -> Model {
    let mut m = Model::default();
    block(
        m.part("pudlo", PartRole::Exterior),
        (-1.45, 1.45),
        (0.9, 3.8),
        (-7.0, 7.0),
    );
    m
}

/// A cab with a floor, walls and a desk, from z = 5 to 6.8.
fn cab(m: &mut Model, role: PartRole) {
    let p = m.part("kabina", role);
    level(p, (-1.35, 1.35), (5.0, 6.8), 1.5);
    level(p, (-1.35, 1.35), (5.0, 6.8), 3.6);
    for (a, b) in [
        ((-1.35, 5.0), (1.35, 5.0)),
        ((1.35, 5.0), (1.35, 6.8)),
        ((1.35, 6.8), (-1.35, 6.8)),
        ((-1.35, 6.8), (-1.35, 5.0)),
    ] {
        wall(p, a, b, (1.5, 3.6));
    }
    block(m.part("pulpit", role), (-1.3, 1.3), (1.5, 2.4), (6.4, 6.8));
}

fn cab_hints() -> VehicleHints {
    VehicleHints {
        size: Some(DVec3::new(2.9, 3.8, 14.0)),
        drivers: vec![DriverHint {
            cab: 1,
            eyes: DVec3::new(-0.7, 3.0, 6.0),
        }],
        cabs: vec![CabHint {
            cab: 1,
            min: DVec3::new(-1.0, 1.5, 5.3),
            max: DVec3::new(1.0, 3.4, 6.1),
        }],
        ..VehicleHints::default()
    }
}

/// A chair as cabs have them: a hollow cushion between two arms, and a high back.
fn chair(m: &mut Model, x: f64, z: f64, back: bool) {
    let p = m.part("fotel", PartRole::Cab(1));
    block(p, (x - 0.22, x + 0.22), (1.6, 2.06), (z - 0.2, z + 0.25));
    for side in [-0.3, 0.3] {
        block(
            p,
            (x + side - 0.05, x + side + 0.05),
            (1.6, 2.3),
            (z - 0.2, z + 0.25),
        );
    }
    if back {
        block(p, (x - 0.22, x + 0.22), (1.6, 2.8), (z - 0.3, z - 0.2));
    }
}

#[test]
fn the_assistant_has_a_seat_beside_the_driver() {
    let build = |back: bool| {
        let mut m = locomotive();
        cab(&mut m, PartRole::Cab(1));
        chair(&mut m, -0.7, 5.95, true);
        chair(&mut m, 0.62, 5.95, back);
        m.build(&cab_hints(), "").0
    };
    let w = build(true);
    let seats: Vec<_> = w.seats.iter().filter(|seat| seat.driver.is_none()).collect();
    assert_eq!(seats.len(), 1, "{:?}", w.seats);
    let seat = seats[0];
    assert!(
        (seat.position - DVec3::new(0.62, 1.5, 5.98)).length() < 0.12,
        "{seat:?}"
    );
    assert!((seat.cushion - 0.56).abs() < 0.02 && seat.yaw == 0.0, "{seat:?}");
    // somebody can sit down there from the middle of the cab, and get up again
    let number = w.seats.iter().position(|seat| seat.driver.is_none()).unwrap();
    let mut s = alone(w);
    s.put(ME, IN, DVec3::new(0.0, 1.5, 5.6), 1.0);
    // down at it, for behind it is the door of the cab
    s.people.get_mut(ME).unwrap().pitch = -0.9;
    let seat = SeatRef {
        vehicle: TRAIN,
        seat: number as u16,
    };
    assert_eq!(usable(s.me(), &s.world), Some(Usable::Seat(seat)));
    let sit = WalkInput {
        action: Some(WalkAction::Sit(seat)),
        ..WalkInput::default()
    };
    s.step(&std::collections::BTreeMap::from([(ME, sit)]));
    s.hold(WalkInput::default(), 1.5);
    assert_eq!(s.me().mode, Mode::Sitting(seat));
    // a locker of the same height with nothing to lean on is no seat of an assistant
    let seats = build(false).seats;
    assert!(
        seats.iter().all(|seat| !seat.name.starts_with("beside")),
        "{seats:?}"
    );
}

#[test]
fn a_coach_is_understood() {
    let (w, report) = coach_model().build(&coach_hints(), "");
    if std::env::var_os("RSZ_PICTURE").is_some() {
        println!(
            "{}\n{report:#?}\n{:#?}\n{:#?}",
            picture(&w),
            w.openings,
            w.ladders
        );
    }
    assert_eq!(w.access, Access::Interior);
    let doors = |side| count(&w, |k| k == OpeningKind::Side(side));
    assert_eq!((doors(Side::Left), doors(Side::Right)), (2, 2));
    assert!(w.gangway(End::Front).is_some() && w.gangway(End::Rear).is_some());
    assert_eq!(report.passages, 1, "the shut wall at the rear gets a door");
    assert!(report.reachable > 0.98, "{report:?}");
    assert_eq!(w.seats.len(), 44, "two on each bench");
    for s in &w.seats {
        assert!(s.yaw.abs() < 1e-6 && (s.cushion - 0.45).abs() < 0.02, "{s:?}");
        assert!(
            (s.exit - s.position).length() < 1.2 && s.exit != s.position,
            "{s:?}"
        );
    }
    assert!(report.filled > 0.2 && report.barriers > 20.0, "{report:?}");
}

#[test]
fn the_same_models_give_the_same_vehicle() {
    let json = || serde_json::to_string(&coach_model().build(&coach_hints(), "").0).unwrap();
    let (a, b) = (json(), json());
    assert!(a == b, "two builds differ");
    // and it survives being kept in a file, but for the last digit of a number, which serde_json rounds
    let (back, w) = (serde_json::from_str::<VehicleWalk>(&a).unwrap(), coach());
    assert_eq!(back.mesh.triangles().len(), w.mesh.triangles().len());
    assert_eq!(back.grid.nodes().len(), w.grid.nodes().len());
    assert_eq!(
        (back.openings.len(), back.seats.len()),
        (w.openings.len(), w.seats.len())
    );
    assert!((back.seats[7].position - w.seats[7].position).length() < 1e-9);
    assert!(back.grid.is_inside(DVec3::new(0.0, FLOOR, 0.0)));
}

#[test]
fn passengers_appear_where_there_is_room() {
    let w = coach();
    let places = w.places();
    assert!(places.len() > 500);
    for i in 0..200 {
        let p = w.place_for(i).unwrap();
        assert!(w.grid.is_inside(p) && places.contains(&p), "{p}");
        for o in w.openings.iter().filter(|o| o.closes()) {
            assert!(o.distance(p) > 0.4, "{p} is in the doorway {}", o.name);
        }
    }
}

#[test]
fn a_locomotive_with_only_a_cab() {
    let mut m = locomotive();
    cab(&mut m, PartRole::Cab(1));
    let (w, report) = m.build(&cab_hints(), "");
    assert_eq!(w.access, Access::Cab, "{report:?}");
    assert!((3.0..4.6).contains(&report.room_area), "{report:?}");
    let (_, seat) = w.driver_seat(1).unwrap();
    assert!(
        (seat.position - DVec3::new(-0.7, 1.5, 6.0)).length() < 0.02,
        "{seat:?}"
    );
    assert!((seat.eye - 1.5).abs() < 0.02);
    assert!(w.driver_seat(2).is_none());
    // the driver gets up, walks about for a while, and is still in the cab
    let mut s = alone(w);
    s.put(ME, IN, DVec3::new(0.5, 1.5, 5.5), 0.0);
    for i in 0..60 {
        s.hold(WalkInput { turn: 1.1, ..W }, DT);
        s.hold(W, 0.4);
        let p = s.me().position;
        assert!(
            p.x.abs() < 1.3 && (5.0..6.5).contains(&p.z) && (p.y - 1.5).abs() < 1e-6,
            "{i}: {p}"
        );
    }
}

#[test]
fn a_cab_without_a_model_is_a_plain_room() {
    let (w, report) = locomotive().build(&cab_hints(), "");
    assert_eq!(w.access, Access::Cab, "{report:?}");
    assert!(w.driver_seat(1).is_some());
    let mut s = alone(w);
    s.put(ME, IN, DVec3::new(0.0, 1.5, 5.7), 0.0);
    s.hold(W, 3.0);
    let p = s.me().position;
    assert!((p.y - 1.5).abs() < 1e-6 && (5.8..6.4).contains(&p.z), "{p}");
}

/// The interior has a plain copy of each cab, which would double everything in it a hand's breadth away.
#[test]
fn the_copy_of_a_cab_is_left_out() {
    let mut m = locomotive();
    cab(&mut m, PartRole::Cab(1));
    let before = m.build(&cab_hints(), "").1;
    let copy = m.part("wnetrze/cab1/bryla", PartRole::Interior);
    block(copy, (-0.6, 0.6), (1.5, 3.5), (5.2, 6.0));
    let after = m.build(&cab_hints(), "").1;
    assert_eq!(after.triangles_in, before.triangles_in + 12);
    assert_eq!(after.room_area, before.room_area);
    // without a model of the cab itself, the copy is all there is
    m.parts.retain(|p| p.1 != PartRole::Cab(1));
    let alone = m.build(&cab_hints(), "").1;
    assert_ne!(alone.triangles_out, after.triangles_out);
}

#[test]
fn a_box_is_walked_around() {
    let mut m = Model::default();
    block(
        m.part("kontener", PartRole::Exterior),
        (-1.4, 1.4),
        (0.6, 3.6),
        (-6.0, 6.0),
    );
    let (w, report) = m.build(&VehicleHints::default(), "");
    assert_eq!((report.room_area, w.seats.len()), (0.0, 0));
    assert!(!w.openings.iter().any(|o| matches!(o.kind, OpeningKind::Side(_))));
    let mut s = alone(w);
    s.put(
        ME,
        Frame::World,
        ORIGIN + DVec3::new(4.0, 0.0, 0.0),
        -std::f64::consts::FRAC_PI_2,
    );
    s.hold(W, 4.0);
    let p = s.me().position - ORIGIN;
    assert!((p.x - 1.62).abs() < 0.02 && s.me().frame == Frame::World, "{p}");
}

/// An open wagon: no room, but one stands on its floor when it is low, and rides along.
#[test]
fn a_flat_wagon_carries_people() {
    let mut m = Model::default();
    block(
        m.part("rama", PartRole::Exterior),
        (-1.3, 1.3),
        (0.3, 0.6),
        (-6.0, 6.0),
    );
    let (w, report) = m.build(&VehicleHints::default(), "");
    assert_eq!(w.access, Access::Outside, "{report:?}");
    let mut s = alone(w);
    s.put(ME, Frame::World, ORIGIN + DVec3::new(0.0, 0.7, 0.0), 0.0);
    s.hold(WalkInput::default(), 0.5);
    assert_eq!(s.me().frame, IN);
    for i in 0..600 {
        s.roll(DVec3::Z * (0.01 * f64::from(i)).min(5.0), DT);
        s.hold(WalkInput::default(), DT);
    }
    let p = s.me().position;
    assert!((p - DVec3::new(0.0, 0.6, 0.0)).length() < 0.05, "{p}");
}

#[test]
fn nothing_at_all_is_no_vehicle_and_no_panic() {
    for parts in [
        vec![],
        vec![("x".to_owned(), PartRole::Exterior, vec![[f32::NAN; 3]; 9])],
    ] {
        let (w, report) = Model { parts }.build(&coach_hints(), "");
        assert_eq!(w.access, Access::None);
        assert!(w.places().is_empty() && w.place_for(3).is_none());
        assert!(!report.notes.is_empty());
    }
}

#[test]
fn the_file_wins_over_every_guess() {
    let model = coach_model();
    let build = |text: &str| model.build(&coach_hints(), &format!("version = 1\n{text}"));

    // no seats, but one which is written down, and the driver's
    let (w, _) = build(
        "[guess]\nseats = false\n[[seat]]\nname = \"fold-down\"\nposition = [0.9, 1.2, 9.8]\nfacing = 90\ncushion = 0.5\n\
         [[seat]]\nposition = [0, 1.2, 10]\nfacing = 0\ndriver = 1\n",
    );
    assert_eq!(w.seats.len(), 2);
    assert_eq!(w.seats[0].name, "fold-down");
    assert!((w.seats[0].yaw - std::f64::consts::FRAC_PI_2).abs() < 1e-9 && w.seats[0].cushion == 0.5);
    assert_eq!(w.driver_seat(1).unwrap().0, 1);

    // a door by its submodel, one by its place, and the gangway of one end
    let (w, _) = build(
        "[guess]\ndoors = false\ngangways = false\npassages = false\n\
         [[door]]\nname = \"front left\"\nsubmodels = [\"door01\"]\nleaf = \"forward\"\n\
         [[door]]\nname = \"compartment\"\nkind = \"interior\"\nposition = [0.4, 1.2, -9.45]\nfacing = \"front\"\nwidth = 0.8\n\
         [[gangway]]\nend = \"rear\"\nwidth = 0.9\n",
    );
    let names: Vec<_> = w.openings.iter().map(|o| (o.name.as_str(), o.kind)).collect();
    assert_eq!(names[0], ("front left", OpeningKind::Side(Side::Left)));
    assert_eq!(names[1], ("compartment", OpeningKind::Interior));
    assert_eq!(names.len(), 3, "{names:?}");
    assert_eq!(w.openings[0].leaf, Leaf::Forward);
    assert!(
        (w.openings[0].center - DVec3::new(1.4, FLOOR, 11.0)).length() < 0.35,
        "{:?}",
        w.openings[0]
    );
    assert!(w.gangway(End::Front).is_none());
    assert!((w.gangway(End::Rear).unwrap().1.width - 0.9).abs() < 1e-9);

    // nothing guessed but the surfaces
    let (w, report) = build("mode = \"manual\"\n");
    assert!(w.openings.is_empty() && w.seats.is_empty() && w.ladders.is_empty());
    assert!(report.room_area > 20.0 && report.reachable < 0.95, "{report:?}");
}

#[test]
fn surfaces_by_name_and_by_hand() {
    let model = coach_model();
    let area = |text: &str| {
        model
            .build(&coach_hints(), &format!("version = 1\n{text}"))
            .1
            .room_area
    };
    let plain = area("");
    // without the seats there is more room, and without the wall there is no compartment
    let more = area("[surfaces]\nignore = [\"fotele\"]\n");
    assert!(more > plain + 5.0, "{more} against {plain}");
    // a wall across the saloon parts it, and the guessed door is off
    let (w, report) = model.build(
        &coach_hints(),
        "version = 1\n[guess]\npassages = false\n[[wall]]\nfrom = [-1.4, 1.2, 0.3]\nto = [1.4, 1.2, 0.3]\nheight = 2.1\n",
    );
    assert!(report.reachable < 0.7, "{report:?}");
    // the names on both lists are ignored
    let both = area("[surfaces]\nignore = [\"fotele\"]\nwalls = [\"fotele\"]\n");
    assert_eq!(both, more);
    let mut s = alone(w);
    s.put(ME, IN, DVec3::new(0.0, FLOOR, 4.0), std::f64::consts::PI);
    s.hold(W, 5.0);
    assert!(
        (s.me().position.z - 0.52).abs() < 0.02,
        "stopped by the wall: {}",
        s.me().position
    );
    // a hole takes the rear partition away
    let (_, report) = model.build(
        &coach_hints(),
        "version = 1\n[guess]\npassages = false\n[[hole]]\nmin = [-0.5, 1.21, -9.6]\nmax = [0.5, 3.3, -9.3]\n",
    );
    assert!(report.reachable > 0.98, "{report:?}");
    // a floor where there is none, over the steps of a door
    let steps =
        "[[floor]]\ncorners = [[0.9, 1.2, 10.5], [1.4, 1.2, 10.5], [1.4, 1.2, 11.5], [0.9, 1.2, 11.5]]\n";
    let (w, _) = model.build(&coach_hints(), &format!("version = 1\n{steps}"));
    let node = w.grid.node_near(DVec3::new(1.15, FLOOR, 11.0), 0.05);
    assert!(node.is_some_and(|n| n.inside), "{node:?}");
    let without = coach().grid.node_near(DVec3::new(1.15, FLOOR, 11.0), 0.05);
    assert!(without.is_none(), "{without:?}");
}

/// Up a ladder which is written down onto the roof, and into a coach by the guessed steps from the ballast.
#[test]
fn ladders_of_a_vehicle() {
    let text = "version = 1\n[[ladder]]\nname = \"roof\"\nbottom = [0, 0.1, -12.3]\ntop = [0, 3.6, -11.5]\n";
    let (w, _) = coach_model().build(&coach_hints(), text);
    let roof = w.ladders.iter().position(|l| l.name == "roof").unwrap();
    assert_eq!(w.ladders[roof].opening, None);
    let mut s = alone(w);
    s.put(ME, Frame::World, ORIGIN + DVec3::new(0.0, 0.0, -13.5), 0.0);
    let up = s.hold_until(W, 15.0, |p| {
        p.is_grounded() && p.frame == IN && p.position.y > 3.5
    });
    assert!(up, "{:?}", s.me());
    assert_eq!(s.count(|e| *e == WalkEvent::LadderLeft), 1);
}

#[test]
fn what_the_use_key_would_do() {
    let mut s = alone((*coach()).clone());
    let seat = coach().seats[10].clone();
    s.put(ME, IN, seat.exit, 0.0);
    let to = seat.position - seat.exit;
    let away = DVec2::new(to.x, to.z);
    s.face(away);
    s.people.get_mut(ME).unwrap().pitch = -(1.63 - seat.cushion).atan2(away.length());
    let Some(Usable::Seat(found)) = usable(s.me(), &s.world) else {
        panic!("no seat within reach of {}", seat.exit);
    };
    let there = s.world.seat(found).unwrap();
    assert_eq!(there.name, seat.name);
    s.hold(
        WalkInput {
            action: Some(WalkAction::Sit(found)),
            ..WalkInput::default()
        },
        1.0,
    );
    assert_eq!(s.me().seat(), Some(found));
    // nothing to use on the ground far away
    s.put(ME, Frame::World, ORIGIN + DVec3::new(30.0, 0.0, 0.0), 0.0);
    assert_eq!(usable(s.me(), &s.world), None);
}

/// 32 cm between two cupboards: turned sideways, and then ahead again.
#[test]
fn a_narrow_place_is_passed_sideways() {
    let mut m = Model::default();
    let p = m.part("wnetrze", PartRole::Interior);
    level(p, (-1.4, 1.4), (-5.0, 5.0), 1.0);
    level(p, (-1.4, 1.4), (-5.0, 5.0), 3.2);
    for x in [-1.4, 1.4] {
        wall(p, (x, -5.0), (x, 5.0), (1.0, 3.2));
    }
    for z in [-5.0, 5.0] {
        wall(p, (-1.4, z), (1.4, z), (1.0, 3.2));
    }
    for x in [-1.0, 1.0] {
        let x: (f64, f64) = (0.16 * x, 1.4 * x);
        block(p, (x.0.min(x.1), x.0.max(x.1)), (1.0, 3.2), (0.0, 1.0));
    }
    let (w, report) = m.build(
        &VehicleHints::default(),
        "version = 1\n[guess]\npassages = false\n",
    );
    assert!(report.reachable > 0.98, "{report:?}");
    let mut s = alone(w);
    s.put(ME, IN, DVec3::new(0.0, 1.0, -2.0), 0.0);
    let through = s.hold_until(W, 5.0, |p| p.position.z > 2.0);
    assert!(through, "{:?}", s.me());
    // wide again behind it: the wall is as far as for anybody
    s.hold(W, 3.0);
    assert!((s.me().position.z - 4.78).abs() < 0.01, "{}", s.me().position);
}

fn word() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("podloga".to_owned()),
        Just("door01".to_owned()),
        Just("wnetrze/cab1".to_owned()),
        "[a-z/*]{0,8}",
    ]
}

fn number() -> impl Strategy<Value = f32> {
    prop_oneof![
        8 => -4.0..4.0_f32,
        2 => (-8..8_i8).prop_map(|v| f32::from(v) * 0.5),
        1 => any::<f32>(),
    ]
}

fn role() -> impl Strategy<Value = PartRole> {
    prop_oneof![
        Just(PartRole::Exterior),
        Just(PartRole::Interior),
        (0..4_u8).prop_map(PartRole::Cab)
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(60))]

    /// Whatever the triangles, indices and hints are, there is a vehicle, and somebody put into it stays finite.
    #[test]
    fn garbage_gives_a_vehicle(
        parts in prop::collection::vec(
            (word(), role(), prop::collection::vec(prop::array::uniform3(number()), 0..60), prop::collection::vec(0..70_u32, 0..90)),
            0..6,
        ),
        size in prop::option::of(prop::array::uniform3(prop_oneof![5 => 0.0..12.0_f64, 1 => any::<f64>()])),
        eyes in prop::array::uniform3(prop_oneof![5 => -3.0..3.0_f64, 1 => any::<f64>()]),
        door in (prop_oneof![5 => -5.0..5.0_f64, 1 => any::<f64>()], any::<bool>()),
        prefix in prop::option::of(word()),
    ) {
        let raw: Vec<RawPart> = parts
            .iter()
            .map(|(name, role, points, indices)| RawPart { name, role: *role, points, indices })
            .collect();
        let hints = VehicleHints {
            size: size.map(DVec3::from_array),
            drivers: vec![DriverHint { cab: 1, eyes: DVec3::from_array(eyes) }],
            cabs: vec![CabHint { cab: 1, min: DVec3::from_array(eyes) - 1.0, max: DVec3::from_array(eyes) + 1.0 }],
            door_prefix: prefix,
            doors: vec![(door.0, if door.1 { Side::Left } else { Side::Right })],
        };
        let (w, report) = build_vehicle(&raw, &hints, &WalkConfig::default());
        prop_assert!(report.room_area.is_finite() && report.barriers.is_finite());
        let start = w.place_for(1).unwrap_or(DVec3::new(0.0, 1.0, 0.0));
        let mut s = alone(w);
        s.put(ME, IN, start, 0.3);
        for i in 0..40 {
            s.hold(WalkInput { turn: 0.7, jump: i % 9 == 0, ..W }, 0.1);
            prop_assert!(s.me().position.is_finite() && s.me().velocity.is_finite());
        }
    }
}
