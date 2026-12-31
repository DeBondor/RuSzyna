// SPDX-License-Identifier: MPL-2.0
//! Routes and obstacles on the map: how one is chosen, what is drawn of it, and what can be done with it.

use rsz_net::roles::Permission;
use rsz_net::roles::Role as Player;

use super::*;
use crate::testing::{World, switch, track};
use crate::{DrawOptions, Language, Moment, Shape, View};

/// ```text
///  0        100 a   130 zw       160        300 b      400
///  t1 --------|---- zw ---------- t2 ---------|--- t3 ---
///                      \--------- t4 -------- 300
/// ```
fn world() -> World {
    let signal = |name: &str, z: f64, more: &str| {
        format!(
            "node -1 0 {name}_sem_mem memcell 2.5 0 {z} {more} none endmemcell
            event {name}_info getvalues 0 {name}_sem_mem endevent
            event {name}_s2 updatevalues 0 {name}_sem_mem SetVelocity -1 -1 endevent\n"
        )
    };
    let text = track("t1", [0.0, 0.0], [0.0, 100.0], "event2 a_info")
        + &track("t1b", [0.0, 100.0], [0.0, 130.0], "")
        + &switch("zw", 0.0, 130.0)
        + &track("t2", [0.0, 160.0], [0.0, 300.0], "event2 b_info")
        + &track("t3", [0.0, 300.0], [0.0, 400.0], "")
        + &track("t4", [3.0, 160.0], [3.0, 300.0], "")
        + &signal("a", 100.0, "SetVelocity 0 0")
        + &signal("b", 300.0, "SetVelocity 0 0")
        + &signal("lost", 5000.0, "SetVelocity 0 0");
    World::read(&text)
}

fn cell(map: &Map, name: &str) -> MemCellId {
    let mut all = map.signals().iter();
    all.find(|signal| &*signal.name == name)
        .expect("it is there")
        .cell
}

fn part(world: &World, name: &str, path: u8, from: f64, to: f64) -> RoutePart {
    let path = MapPath {
        track: world.track(name),
        path,
    };
    RoutePart { path, from, to }
}

fn route(world: &World, map: &Map, shunting: bool, state: RouteState) -> LockedRoute {
    LockedRoute {
        number: 7,
        shunting,
        state,
        from: cell(map, "a"),
        to: RouteEnd::Signal(cell(map, "b")),
        parts: vec![
            part(world, "t1b", 0, 0.0, 30.0),
            part(world, "zw", 0, 0.0, 30.0),
            part(world, "t2", 0, 0.0, 140.0),
        ],
    }
}

fn moment(world: &World, map: &Map, dispatched: Dispatched) -> Moment {
    Moment::of(map, &world.live(&[]), &world.network).with(dispatched)
}

#[test]
fn a_route_begins_at_a_signal_of_a_track_and_ends_at_a_signal_or_with_a_track() {
    let world = world();
    let map = world.map();
    let live = world.live(&[]);
    let place = |name: &str| {
        let mut all = map.signals().iter();
        all.position(|signal| &*signal.name == name).expect("it is there")
    };
    let [a, b, lost] = ["a", "b", "lost"].map(place);
    assert_eq!(map.route_start(a, &live), Some(cell(&map, "a")));
    assert_eq!(map.route_start(lost, &live), None, "no driver reads it");
    assert_eq!(map.route_start(99, &live), None);

    let from = cell(&map, "a");
    let of_track = |name| Thing::Track(part(&world, name, 0, 0.0, 0.0).path);
    let end = |things: &[Thing]| {
        map.route_end(from, things.iter().copied())
            .map_err(|told| told.key)
    };
    // a signal counts before the track under it, whatever else is there
    assert_eq!(
        end(&[Thing::Switch(0), Thing::Signal(b), of_track("t2")]),
        Ok(RouteEnd::Signal(cell(&map, "b")))
    );
    assert_eq!(
        end(&[Thing::Station(0), of_track("t4")]),
        Ok(RouteEnd::Track(world.track("t4")))
    );
    assert_eq!(
        end(&[Thing::Signal(a), of_track("t1")]),
        Err("map.route.same_signal")
    );
    assert_eq!(end(&[Thing::Signal(lost)]), Err("map.route.unread"));
    assert_eq!(end(&[Thing::Switch(0)]), Err("map.route.no_end"));
    assert_eq!(end(&[]), Err("map.route.no_end"));
}

#[test]
fn a_route_is_named_by_its_ends_and_ordered_by_who_works_the_signals() {
    let world = world();
    let map = world.map();
    let (from, to) = (cell(&map, "a"), RouteEnd::Track(world.track("t4")));
    assert_eq!(map.route_name(&world.network, from, to), "a \u{2192} t4");
    let nowhere = RouteEnd::Track(TrackId(9999));
    assert_eq!(
        map.route_name(&world.network, MemCellId(9999), nowhere),
        "? \u{2192} ?"
    );
    let order = Order::set_route(true, from, to);
    assert_eq!(
        order.doing,
        Doing::SetRoute {
            shunting: true,
            from,
            to
        }
    );
    assert_eq!(
        (order.permission(), order.change()),
        (Some(Permission::Signals), None)
    );
    let may = |player: Player| order.is_allowed(player.permissions());
    assert_eq!(
        [
            Player::Passenger,
            Player::Driver,
            Player::Dispatcher,
            Player::Moderator
        ]
        .map(may),
        [false, false, true, true]
    );
    assert_ne!(order.label, Order::set_route(false, from, to).label);
}

#[test]
fn what_is_locked_says_so_and_is_taken_back_from_its_signal_and_its_tracks() {
    let world = world();
    let map = world.map();
    let under = |state, z: f64| {
        let routes = vec![route(&world, &map, false, state)];
        let moment = moment(
            &world,
            &map,
            Dispatched {
                routes,
                ..Default::default()
            },
        );
        let live = Live::at(&world.network, &world.wires, &world.events, &moment);
        map.under(DVec2::new(0.0, z), 4.0, &live)
    };
    let found = under(RouteState::Set, 101.0);
    let signal = &found[0];
    assert!(matches!(signal.thing, Thing::Signal(_)));
    let words: Vec<_> = signal
        .details
        .iter()
        .map(|label| label.render(Language::English))
        .collect();
    assert_eq!(
        words,
        [
            "Stop",
            "Route 7 for a train: a \u{2192} b",
            "set, the signal is cleared"
        ]
    );
    assert_eq!(signal.orders.last().expect("an order").doing, Doing::TakeBack(7));
    let of_track = |found: &[crate::Found]| found.last().expect("the track").orders.len();
    assert_eq!(of_track(&under(RouteState::Entered, 200.0)), 1);
    assert_eq!(
        of_track(&under(RouteState::Entered, 50.0)),
        0,
        "before the signal"
    );
    // it can't be taken back twice
    assert_eq!(of_track(&under(RouteState::TakenBack, 200.0)), 0);
}

/// Everything of a picture but the colours: the form of each shape, with whether it is of the paper.
fn forms(shapes: &[Shape]) -> Vec<String> {
    let form = |shape: &Shape| match shape {
        Shape::Line {
            points,
            role,
            width,
            dash,
        } => {
            format!("{} {width} {dash:?} {}", points.len(), *role == Role::Paper)
        }
        Shape::Area { points, role } => format!("{points:?} {}", *role == Role::Paper),
        Shape::Text { text, .. } => text.clone(),
    };
    shapes.iter().map(form).collect()
}

fn drawn(world: &World, map: &Map, dispatched: Dispatched) -> Vec<Shape> {
    let moment = moment(world, map, dispatched);
    let live = Live::at(&world.network, &world.wires, &world.events, &moment);
    let view = View::new(DVec2::new(0.0, 200.0), 0.5, [400.0, 800.0]);
    map.draw(&view, &live, moment.marks(), &DrawOptions::default())
}

#[test]
fn the_kinds_of_routes_differ_without_their_colours() {
    let world = world();
    let map = world.map();
    let locked = |shunting, state| {
        let routes = vec![route(&world, &map, shunting, state)];
        forms(&drawn(
            &world,
            &map,
            Dispatched {
                routes,
                ..Default::default()
            },
        ))
    };
    let proposed = |allowed| {
        let parts = route(&world, &map, false, RouteState::Set).parts;
        let proposed = Some(ProposedRoute { parts, allowed });
        forms(&drawn(
            &world,
            &map,
            Dispatched {
                proposed,
                ..Default::default()
            },
        ))
    };
    let all = [
        forms(&drawn(&world, &map, Dispatched::default())),
        locked(false, RouteState::Set),
        locked(true, RouteState::Set),
        locked(false, RouteState::Throwing),
        locked(true, RouteState::TakenBack),
        proposed(true),
        proposed(false),
    ];
    for (at, one) in all.iter().enumerate() {
        for other in &all[at + 1..] {
            assert_ne!(one, other);
        }
    }
    // the arrows point the way it goes: up, to the north
    let routes = vec![route(&world, &map, false, RouteState::Set)];
    let shapes = drawn(
        &world,
        &map,
        Dispatched {
            routes,
            ..Default::default()
        },
    );
    let arrows: Vec<&Vec<[f32; 2]>> = shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Area {
                points,
                role: Role::Route,
            } => Some(points),
            _ => None,
        })
        .collect();
    assert!(arrows.len() > 2, "{}", arrows.len());
    assert!(arrows.iter().all(|corners| corners[0][1] < corners[1][1]));
}

#[test]
fn a_route_is_drawn_from_its_signal_on_and_not_over_all_of_a_track() {
    let world = world();
    let map = world.map();
    let lines = |parts: &[RoutePart]| map.route_lines(&world.network, parts);
    let there = lines(&[
        part(&world, "t2", 0, 40.0, 140.0),
        part(&world, "t3", 0, 0.0, 100.0),
    ]);
    let ends = |line: &[DVec2]| [line[0].y.round(), line[line.len() - 1].y.round()];
    assert_eq!((there.len(), ends(&there[0])), (1, [200.0, 400.0]));
    let back = lines(&[
        part(&world, "t3", 0, 100.0, 0.0),
        part(&world, "t2", 0, 140.0, 40.0),
    ]);
    assert_eq!((back.len(), ends(&back[0])), (1, [400.0, 200.0]));
    // tracks which don't meet are two lines, and one which isn't there is none
    let apart = lines(&[part(&world, "t1", 0, 0.0, 50.0), part(&world, "t3", 0, 0.0, 9.0)]);
    assert_eq!(apart.len(), 2);
    let missing = RoutePart {
        path: MapPath {
            track: TrackId(9999),
            path: 3,
        },
        from: f64::NAN,
        to: 1.0,
    };
    assert!(lines(&[missing]).is_empty());
}

#[test]
fn a_huge_picture_of_a_route_has_few_arrows() {
    let mut sheet = Sheet::new([100.0, 100.0]);
    let look = RouteLook::Locked {
        shunting: false,
        cleared: true,
    };
    let line = [Vec2::new(-1e6, 50.0), Vec2::new(1e6, 50.0)];
    sheet.route(&line, look, 1.0);
    let arrows = |sheet: &Sheet| {
        let is_arrow = |shape: &&Shape| {
            matches!(
                shape,
                Shape::Area {
                    role: Role::Route,
                    ..
                }
            )
        };
        sheet.shapes.iter().filter(is_arrow).count()
    };
    assert!((1..=4).contains(&arrows(&sheet)), "{}", arrows(&sheet));
    let mut sheet = Sheet::new([100.0, 100.0]);
    sheet.route(&[Vec2::NAN, Vec2::ZERO], look, 1.0);
    sheet.route(&[], look, 1.0);
    sheet.route(&line, look, 0.0);
    assert_eq!(arrows(&sheet), 0);
}

#[test]
fn an_obstacle_is_seen_named_and_found_on_the_rails() {
    let world = world();
    let map = world.map();
    let path = part(&world, "t2", 0, 0.0, 0.0).path;
    let on = map
        .on_rail(&world.network, path, DVec2::new(2.0, 200.0))
        .expect("a place");
    // the rails are 0.18 m over the points of the track, as in the original
    assert!(on.distance(DVec3::new(0.0, 0.18, 200.0)) < 1e-6, "{on}");
    let nowhere = MapPath {
        track: TrackId(9999),
        path: 0,
    };
    assert_eq!(map.on_rail(&world.network, nowhere, DVec2::ZERO), None);
    let with = |hit| Dispatched {
        obstacles: vec![ObstacleMark {
            number: 3,
            name: "Car".into(),
            position: on,
            hit,
        }],
        ..Default::default()
    };
    let shapes = drawn(&world, &map, with(false));
    assert!(forms(&shapes).contains(&"Car".to_owned()));
    assert_ne!(forms(&shapes), forms(&drawn(&world, &map, with(true))));
    let moment = moment(&world, &map, with(true));
    let live = Live::at(&world.network, &world.wires, &world.events, &moment);
    let found = map.under(DVec2::new(0.0, 201.0), 3.0, &live);
    assert_eq!(found[0].thing, Thing::Obstacle(3));
    assert_eq!(found[0].title.render(Language::Polish), "Przeszkoda: Car");
    assert_eq!(found[0].details.len(), 1);
}
