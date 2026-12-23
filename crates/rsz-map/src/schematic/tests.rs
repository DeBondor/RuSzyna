// SPDX-License-Identifier: MPL-2.0

use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_track::Train;

use super::*;
use crate::map::VehicleMark;
use crate::shapes::{Role, Shape};
use crate::testing::{World, switch, track};
use crate::under::Thing;

/// A switch the other way round: its points are at `z`, and it leads back to `z - 30`.
fn switch_back(name: &str, x: f64, z: f64) -> String {
    format!(
        "node -1 0 {name} track switch 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
        {x} 0 {z} 0 0 0 0 0 0 0 {x} 0 {zf} 0 0
        {x} 0 {z} 0 0 0 -10 -1 0 10 {xb} 0 {zf} 0 0 endtrack\n",
        zf = z - 30.0,
        xb = x + 3.0,
    )
}

/// A station with a loop on the west and a siding off the loop, between two others.
fn station() -> String {
    let stop = |name: &str, z: f64| {
        format!("event stop_{name} putvalues 0 none -2 0 {z} PassengerStopPoint:{name} 0 102 endevent\n")
    };
    let mut text = track("west", [0.0, -900.0], [0.0, -800.0], "event2 stop_Sadowo")
        + &track("in", [0.0, -800.0], [0.0, 0.0], "")
        + &switch("z1", 0.0, 0.0)
        + &track(
            "main",
            [0.0, 30.0],
            [0.0, 330.0],
            "event2 stop_Lipno event1 b_info",
        )
        + &switch_back("z2", 0.0, 360.0)
        + &track("out", [0.0, 360.0], [0.0, 1400.0], "")
        + &track("east", [0.0, 1400.0], [0.0, 1500.0], "event2 stop_Kepno")
        + &track("loop1", [3.0, 30.0], [3.0, 60.0], "")
        + &switch("z3", 3.0, 60.0)
        + &track("loop2", [3.0, 90.0], [3.0, 330.0], "event2 a_info")
        + &track("siding", [6.0, 90.0], [6.0, 200.0], "");
    text += &(stop("Lipno", 250.0) + &stop("Sadowo", -850.0) + &stop("Kepno", 1450.0));
    text + "node -1 0 a_sem_mem memcell 1.5 0 320 SetVelocity 0 0 none endmemcell event a_info getvalues 0 a_sem_mem endevent
        node -1 0 b_sem_mem memcell 1.5 0 40 SetVelocity -1 0 none endmemcell event b_info getvalues 0 b_sem_mem endevent"
}

fn made(world: &World) -> (Map, Schematic) {
    let map = world.map();
    let at = map
        .stations()
        .iter()
        .position(|station| station.key == "lipno")
        .unwrap();
    let schematic = map.schematic(&world.network, at).unwrap();
    (map, schematic)
}

fn level(world: &World, schematic: &Schematic, name: &str) -> f32 {
    let path = MapPath {
        track: world.track(name),
        path: 0,
    };
    schematic
        .pieces
        .iter()
        .find(|piece| piece.path == path)
        .unwrap()
        .points[0][1]
}

#[test]
fn every_track_has_a_level_beside_the_main_one() {
    let world = World::read(&station());
    let (map, schematic) = made(&world);
    let levels =
        ["in", "main", "out", "loop1", "loop2", "siding"].map(|name| level(&world, &schematic, name));
    // the line goes to the north, so the west is on the left of it, which is up
    assert_eq!(levels, [0.0, 0.0, 0.0, -1.0, -1.0, -2.0]);
    let on = |name: &str, distance| {
        schematic
            .at(
                &world.network,
                MapPath {
                    track: world.track(name),
                    path: 0,
                },
                distance,
            )
            .unwrap()[0]
    };
    let columns = [
        on("in", 790.0),
        on("main", 0.0),
        on("main", 150.0),
        on("main", 300.0),
        on("out", 10.0),
    ];
    assert!(columns.is_sorted() && columns[0] < columns[4], "{columns:?}");
    // 800 m of open line aren't longer than the station
    assert!(schematic.columns < 14.0, "{}", schematic.columns);
    assert!(!schematic.has(MapPath {
        track: world.track("west"),
        path: 0
    }));

    let names: Vec<_> = (schematic.neighbours.iter())
        .map(|neighbour| {
            (
                map.stations()[neighbour.station.unwrap()].key.as_str(),
                neighbour.to_right,
            )
        })
        .collect();
    assert_eq!(names, [("sadowo", false), ("kepno", true)]);
    // the platform is to the right of the trains, which is down
    assert_eq!(
        schematic
            .platforms
            .iter()
            .map(|platform| platform.level)
            .collect::<Vec<_>>(),
        [0.5]
    );
    let signals: Vec<_> = schematic
        .signals
        .iter()
        .map(|signal| (signal.signal, signal.at[1], signal.to_right))
        .collect();
    assert!(
        signals.contains(&(0, -1.0, true)) && signals.contains(&(1, 0.0, false)),
        "{signals:?}"
    );
}

#[test]
fn branches_join_the_ends_of_the_tracks_they_lead_to() {
    let world = World::read(&station());
    let (_, schematic) = made(&world);
    let piece = |name: &str, path| {
        let path = MapPath {
            track: world.track(name),
            path,
        };
        &schematic
            .pieces
            .iter()
            .find(|piece| piece.path == path)
            .unwrap()
            .points
    };
    let ends = |points: &[[f32; 2]]| [points[0], points[points.len() - 1]];
    assert_eq!(ends(piece("z1", 1))[0], ends(piece("z1", 0))[0]);
    assert_eq!(ends(piece("z1", 1))[1], ends(piece("loop1", 0))[0]);
    assert_eq!(ends(piece("z2", 1))[1], ends(piece("loop2", 0))[1]);
    assert_eq!(ends(piece("z3", 1))[1], ends(piece("siding", 0))[0]);
    assert_eq!(schematic.pieces.len(), 12);
}

#[test]
fn a_crossover_is_one_line_of_two_halves() {
    // two main tracks and a crossover between them: the branches meet halfway
    let second = |name: &str, x: f64, z: f64| {
        format!(
            "node -1 0 {name} track switch 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
            {x} 0 {z} 0 0 0 0 0 0 0 {x} 0 {zf} 0 0
            {x} 0 {z} 0 0 0 -10 1 0 10 {xb} 0 {zf} 0 0 endtrack\n",
            zf = z - 30.0,
            xb = x - 3.0,
        )
    };
    let text = track("a1", [0.0, -500.0], [0.0, 0.0], "event2 stop")
        + &switch("za", 0.0, 0.0)
        + &track("a2", [0.0, 30.0], [0.0, 500.0], "")
        + &track("b1", [6.0, -500.0], [6.0, 30.0], "")
        + &second("zb", 6.0, 60.0)
        + &track("b2", [6.0, 60.0], [6.0, 500.0], "")
        + "event stop putvalues 0 none 0 0 -20 PassengerStopPoint:Lipno 0 0 endevent";
    let world = World::read(&text);
    let (_, schematic) = made(&world);
    assert_eq!(
        (
            level(&world, &schematic, "a1"),
            level(&world, &schematic, "b1"),
            level(&world, &schematic, "b2")
        ),
        (0.0, -1.0, -1.0)
    );
    let points = |name: &str| {
        let path = MapPath {
            track: world.track(name),
            path: 1,
        };
        schematic
            .pieces
            .iter()
            .find(|piece| piece.path == path)
            .unwrap()
            .points
            .clone()
    };
    let (one, other) = (points("za"), points("zb"));
    assert_eq!(one[1], other[1]);
    assert_eq!((one[0][1], one[1][1], other[0][1]), (0.0, -0.5, -1.0));
}

#[test]
fn it_is_drawn_small_with_what_is_set_and_taken() {
    let mut world = World::read(&station());
    let (map, schematic) = made(&world);
    world
        .network
        .throw(world.track("z1"), 1, 0.0, -1.0, &mut Vec::new());
    world.network.add_vehicle(
        world.track("main"),
        VehicleId(3),
        &Train::default(),
        &mut Vec::new(),
    );
    let vehicles = [VehicleMark {
        id: VehicleId(3),
        position: DVec3::new(0.0, 0.0, 200.0),
        front: DVec3::Z,
        length: 15.0,
        label: Some("os 7".into()),
        speed: 0.0,
    }];
    let live = world.live(&vehicles);
    let marks = live.marks();
    for size in [[300.0, 100.0], [1200.0, 400.0]] {
        let shapes = schematic.draw(&map, &live, &marks, size);
        let has = |wanted: &dyn Fn(&Shape) -> bool| shapes.iter().any(wanted);
        for text in ["Lipno", "< Sadowo", "Kepno >", "os 7"] {
            assert!(
                has(&|shape| matches!(shape, Shape::Text { text: known, .. } if known == text)),
                "{text} at {size:?}"
            );
        }
        for role in [Role::Occupied, Role::Set, Role::Ahead] {
            assert!(
                has(&|shape| matches!(shape, Shape::Line { role: known, .. } if *known == role)),
                "{role:?}"
            );
        }
        for role in [Role::Platform, Role::Stop, Role::Go, Role::Vehicle] {
            assert!(
                has(&|shape| matches!(shape, Shape::Area { role: known, .. } if *known == role)),
                "{role:?}"
            );
        }
        // a click on a switch finds it
        let at = schematic
            .at(
                &world.network,
                MapPath {
                    track: world.track("z1"),
                    path: 0,
                },
                0.0,
            )
            .unwrap();
        let pixel = schematic.to_picture(size, at);
        let Some(Thing::Switch(found)) = schematic.under(&map, size, pixel, 4.0) else {
            panic!("a switch")
        };
        assert_eq!(map.switches()[found].name.as_deref(), Some("z1"));
    }
    for size in [[0.0, 0.0], [f32::NAN, 5.0], [41.0, 41.0]] {
        schematic.draw(&map, &live, &marks, size);
    }
}

#[test]
fn a_stop_at_no_track_and_a_ring_do_no_harm() {
    let world = World::read("event s putvalues 0 none 0 0 0 PassengerStopPoint:Lipno 0 0 endevent");
    assert!(
        world.map().schematic(&world.network, 0).is_none()
            && world.map().schematic(&world.network, 5).is_none()
    );
    let ring = track("a", [0.0, 0.0], [0.0, 100.0], "event2 s")
        + &track("b", [0.0, 100.0], [50.0, 100.0], "")
        + &track("c", [50.0, 100.0], [0.0, 0.0], "")
        + "event s putvalues 0 none 0 0 50 PassengerStopPoint:Lipno 0 0 endevent";
    let world = World::read(&ring);
    let map = world.map();
    if let Some(schematic) = map.schematic(&world.network, 0) {
        assert!(schematic.columns.is_finite());
    }
}

#[test]
fn columns_keep_the_order_and_the_room() {
    let rooms = [
        Room {
            from: 10.0,
            to: 20.0,
            columns: 3.0,
        },
        Room {
            from: 20.0,
            to: 10.0,
            columns: 1.0,
        },
    ];
    let columns = Columns::new(vec![20.0, 0.0, 10.0, f64::NAN, 5000.0, 10.2], &rooms);
    let at = [0.0, 10.0, 15.0, 20.0, 5000.0, 9000.0].map(|along| columns.at(along));
    assert!(
        at.is_sorted() && (at[3] - at[1] - 3.0).abs() < 1e-5 && (at[2] - at[1] - 1.5).abs() < 1e-5,
        "{at:?}"
    );
    assert!((at[4] - at[3] - MOST).abs() < 1e-5 && at[5] == at[4]);
}

#[test]
fn a_short_track_between_two_branches_takes_no_level() {
    // the crossover of two main tracks which lie 9 m from each other, with a track of its own in the middle
    let text = track("a1", [0.0, -500.0], [0.0, 0.0], "event2 stop")
        + &switch("za", 0.0, 0.0)
        + &track("a2", [0.0, 30.0], [0.0, 500.0], "")
        + &track("middle", [6.0, 60.0], [3.0, 30.0], "")
        + &track("b1", [9.0, -500.0], [9.0, 60.0], "")
        + "node -1 0 zb track switch 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
            9 0 90 0 0 0 0 0 0 0 9 0 60 0 0
            9 0 90 0 0 0 -10 1 0 10 6 0 60 0 0 endtrack
        event stop putvalues 0 none 0 0 -20 PassengerStopPoint:Lipno 0 0 endevent "
        + &track("b2", [9.0, 90.0], [9.0, 500.0], "");
    let world = World::read(&text);
    let (_, schematic) = made(&world);
    assert_eq!(schematic.levels[0], -1.0);
    let points = |name: &str, path| {
        let path = MapPath {
            track: world.track(name),
            path,
        };
        schematic
            .pieces
            .iter()
            .find(|piece| piece.path == path)
            .unwrap()
            .points
            .clone()
    };
    let (one, middle, other) = (points("za", 1), points("middle", 0), points("zb", 1));
    // the middle one is written from the other side
    assert_eq!((one[1], other[1]), (middle[1], middle[0]));
    assert_eq!((one[0][1], other[0][1]), (0.0, -1.0));
    assert!(middle[0][1] < middle[1][1]);
}

#[test]
fn a_part_of_a_line_has_its_corners() {
    let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 3.0]].map(Vec2::from);
    assert_eq!(
        part_of_line(&corners, [0.0, 0.125]),
        [Vec2::ZERO, Vec2::new(0.5, 0.0)]
    );
    assert_eq!(
        part_of_line(&corners, [0.125, 0.5]),
        [[0.5, 0.0], [1.0, 0.0], [1.0, 1.0]].map(Vec2::from)
    );
}
