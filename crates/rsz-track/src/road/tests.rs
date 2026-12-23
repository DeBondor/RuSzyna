// SPDX-License-Identifier: MPL-2.0
//! Small layouts of roads, driven along by cars which obey the orders they see.

use std::collections::{BTreeMap, HashSet};

use rsz_core::glam::DVec3;
use rsz_core::{MemCellId, TrackId, VehicleId};
use rsz_scenery::Item;
use rsz_text::Diagnostics;

use super::*;
use crate::tests::{Layout, at};
use crate::{Follower, Names, Network, NoNames, Run, Settings, State, Train};

fn other(layout: &mut Layout, kind: &str, name: &str, text: &str) {
    layout.item(Item::Other {
        kind: kind.into(),
        node: rsz_scenery::Node {
            name: Some(name.into()),
            ..Default::default()
        },
        place: Default::default(),
        words: text.split_whitespace().map(str::to_owned).collect(),
    });
}

/// A straight road between two points of the plan.
fn road(layout: &mut Layout, name: &str, from: [f64; 2], to: [f64; 2], more: &str) {
    let text = format!(
        "{} 0 {} 0 0 0 0 0 0 0 {} 0 {} 0 0 {more}",
        from[0], from[1], to[0], to[1]
    );
    other(layout, "road", name, &text);
}

struct Cells;

impl Names for Cells {
    fn event(&self, _name: &str) -> Option<rsz_core::EventId> {
        None
    }

    fn cell(&self, name: &str) -> Option<MemCellId> {
        (name == "gate").then_some(MemCellId(4))
    }
}

fn build(layout: &Layout) -> (Network, Roads) {
    let diagnostics = Diagnostics::default();
    let plan = RoadPlan::read(&layout.entries, &diagnostics);
    let made = Network::with_roads(&layout.entries, &plan, &Cells, Settings::default(), &diagnostics);
    assert!(diagnostics.is_empty(), "{:?}", diagnostics.list());
    made
}

/// Four roads of 100 m from a junction at the zero: to the north (+z), the east (+x), the south and the west.
fn crossroads(more: &str) -> Layout {
    let mut layout = Layout::default();
    for (name, [x, z]) in ARMS {
        road(
            &mut layout,
            name,
            [10.0 * x, 10.0 * z],
            [110.0 * x, 110.0 * z],
            "velocity 50",
        );
    }
    let arms: String = (ARMS.iter())
        .map(|(_, [x, z])| format!("arm {} 0 {} {x} {z} 1 1 3.5 ", 10.0 * x, 10.0 * z))
        .collect();
    other(&mut layout, "junction", "middle", &format!("0 0 0 {arms} {more}"));
    layout
}

const ARMS: [(&str, [f64; 2]); 4] = [
    ("north", [0.0, 1.0]),
    ("east", [1.0, 0.0]),
    ("south", [0.0, -1.0]),
    ("west", [-1.0, 0.0]),
];

/// A car going along the lanes.
struct Car {
    follower: Follower,
    speed: f64,
    length: f64,
    /// Which way it goes at the junctions, one after another; straight on, or the only way, past them.
    plan: Vec<WayKind>,
    on_road: bool,
}

/// The ways over a crossing with the numbers of the drivers.
type Ways = Vec<(WayKind, Option<Over>)>;

/// The cars and the trains.
#[derive(Default)]
struct Cars {
    cars: BTreeMap<VehicleId, Car>,
    ways: Vec<(TrackId, Ways)>,
    control: f64,
}

impl Cars {
    fn new(roads: &Roads) -> Self {
        let gates = roads.junctions().iter().flat_map(|junction| &junction.gates);
        let ways = gates
            .map(|gate| {
                (
                    gate.link,
                    gate.ways.iter().map(|way| (way.kind, way.over)).collect(),
                )
            })
            .collect();
        Self {
            ways,
            ..Self::default()
        }
    }

    fn pick(&self, plan: &[WayKind], crossing: TrackId) -> Option<Over> {
        let (_, ways) = self.ways.iter().find(|(link, _)| *link == crossing)?;
        let wanted = plan.first().copied().unwrap_or(WayKind::Straight);
        ways.iter().find(|(kind, _)| *kind == wanted).or(ways.first())?.1
    }

    fn put(
        &mut self,
        network: &mut Network,
        id: u32,
        track: &str,
        distance: f64,
        speed: f64,
        plan: &[WayKind],
    ) {
        let track = network.find(track).unwrap();
        self.put_on(network, VehicleId(id), track, distance, speed, plan);
    }

    fn put_on(
        &mut self,
        network: &mut Network,
        id: VehicleId,
        track: TrackId,
        distance: f64,
        speed: f64,
        plan: &[WayKind],
    ) {
        let mut follower = Follower::default();
        let on_road = network.track(track).unwrap().way == rsz_scenery::Way::Road;
        with_run(id, None, |run| {
            follower.put(network, track, true, run, &mut Vec::new());
            network.add_vehicle(track, id, &run.train, &mut Vec::new());
            follower.advance(network, distance, run, &mut Vec::new());
        });
        self.cars.insert(
            id,
            Car {
                follower,
                speed,
                length: 4.0,
                plan: plan.to_vec(),
                on_road,
            },
        );
    }

    /// Moves a car. The junctions it has gone over are taken off its plan.
    fn go(&mut self, network: &mut Network, id: VehicleId, by: f64) {
        let mut car = self.cars.remove(&id).unwrap();
        let before = car.follower.track();
        let link = before.and_then(|before| network.onward(before, 0, 1));
        let wish = link.and_then(|(link, _)| self.pick(&car.plan, link.track));
        with_run(id, wish, |run| {
            assert!(car.follower.advance(network, by, run, &mut Vec::new()));
        });
        let on_link = |track: Option<TrackId>| self.ways.iter().any(|(link, _)| Some(*link) == track);
        if on_link(before) && !on_link(car.follower.track()) && !car.plan.is_empty() {
            car.plan.remove(0);
        }
        self.cars.insert(id, car);
    }

    fn position(&self, id: u32) -> DVec3 {
        self.cars[&VehicleId(id)].follower.placement().position
    }
}

impl Vehicles for Cars {
    fn vehicle(&self, vehicle: VehicleId) -> Option<RoadVehicle> {
        let car = self.cars.get(&vehicle)?;
        Some(RoadVehicle {
            position: car.follower.placement().position,
            velocity: car.speed,
            length: car.length,
            on_road: car.on_road,
            by_player: false,
        })
    }

    fn way_over(&self, vehicle: VehicleId, crossing: TrackId) -> Option<Over> {
        self.pick(&self.cars.get(&vehicle)?.plan, crossing)
    }

    fn cell(&self, cell: MemCellId) -> f64 {
        assert_eq!(cell, MemCellId(4));
        self.control
    }
}

fn with_run<T>(vehicle: VehicleId, wish: Option<Over>, act: impl FnOnce(&mut Run<'_>) -> T) -> T {
    act(&mut Run {
        vehicle,
        train: Train {
            speed_kmh: 30.0,
            ..Train::default()
        },
        primary: true,
        on_rails: false,
        driver: true,
        cab_occupied: true,
        intended: None,
        others: &[],
        wish: &mut |_, _| wish,
    })
}

#[test]
fn a_way_through_each_pair_of_roads() {
    use WayKind::{Left, Right, Straight};
    let (mut network, roads) = build(&crossroads(""));
    let junction = &roads.junctions()[0];
    assert_eq!((junction.gates.len(), roads.roads().len()), (4, 4));
    // who comes from the north goes along -z: to the left is -x
    for (from, exits) in [
        ("north", ["west", "south", "east"]),
        ("west", ["south", "east", "north"]),
    ] {
        for (kind, exit) in [Left, Straight, Right].into_iter().zip(exits) {
            let mut cars = Cars::new(&roads);
            cars.put(&mut network, 1, &format!("{from}:b1"), 90.0, 10.0, &[kind]);
            let mut last = cars.position(1);
            for _ in 0..120 {
                cars.go(&mut network, VehicleId(1), 0.5);
                let next = cars.position(1);
                assert!(
                    (next - last).length() < 0.6,
                    "a jump by {}",
                    (next - last).length()
                );
                last = next;
            }
            let car = &cars.cars[&VehicleId(1)];
            let lane = car.follower.track().unwrap();
            let road = roads.road_of(lane).unwrap();
            assert_eq!(
                (&*road.name, road.lanes[0][1]),
                (exit, Some(lane)),
                "{from} {kind:?}"
            );
            // in the middle of the right lane
            let aside = if exit == "north" || exit == "south" {
                last.x
            } else {
                last.z
            };
            assert!((aside.abs() - 1.75).abs() < 1e-6 && car.follower.forwards());
            network.remove_vehicle(lane, VehicleId(1));
        }
    }
    let track = network.track(junction.links[0]).unwrap();
    assert!(track.lane && track.look.is_none() && network.velocity(junction.links[0]) == 30.0);
}

#[test]
fn a_loose_end_turns_the_cars_back() {
    let (mut network, roads) = build(&crossroads(""));
    let mut cars = Cars::new(&roads);
    cars.put(&mut network, 1, "north:f1", 80.0, 10.0, &[]);
    assert_eq!(roads.roads()[0].turns.len(), 1);
    let turn = network.track(roads.roads()[0].turns[0]).unwrap();
    assert_eq!(
        (turn.name.as_deref(), network.velocity(roads.roads()[0].turns[0])),
        (Some("north:endturn1"), 10.0)
    );
    let length = turn.path(0).length();
    cars.go(&mut network, VehicleId(1), 20.0 + length + 30.0);
    let position = cars.position(1);
    assert!(
        (position - DVec3::new(1.75, 0.0, 80.0)).length() < 0.01,
        "{position}"
    );
    // nothing was made for who runs off a road
    assert!(network.save().added.is_empty());
}

fn looked(roads: &Roads, network: &Network, cars: &Cars) -> Traffic {
    let (mut traffic, _) = Traffic::new(roads, 1);
    roads.update(&mut traffic, network, cars, 0.01, &mut Vec::new());
    traffic
}

/// Which of the cars are told to wait, by the names of their roads.
fn waiting(more: &str, cars: &[(&str, WayKind)]) -> Vec<String> {
    let (mut network, roads) = build(&crossroads(more));
    let mut there = Cars::new(&roads);
    for (id, (name, kind)) in (0..).zip(cars) {
        there.put(&mut network, id, &format!("{name}:b1"), 80.0, 8.0, &[*kind]);
    }
    let traffic = looked(&roads, &network, &there);
    let held = |lane: TrackId| roads.orders(&traffic, lane).any(|order| order.stop);
    (cars.iter())
        .filter(|(name, _)| held(network.find(&format!("{name}:b1")).unwrap()))
        .map(|(name, _)| (*name).to_owned())
        .collect()
}

#[test]
fn who_waits_for_whom() {
    use WayKind::{Left, Right, Straight};
    let nobody: [&str; 0] = [];
    // from the right: who comes from the north has the east on its right
    assert_eq!(waiting("", &[("north", Straight), ("west", Straight)]), ["west"]);
    assert_eq!(waiting("", &[("north", Straight), ("east", Straight)]), ["north"]);
    // against each other only who turns left waits
    assert_eq!(waiting("", &[("north", Straight), ("south", Straight)]), nobody);
    assert_eq!(waiting("", &[("north", Left), ("south", Straight)]), ["north"]);
    assert_eq!(waiting("", &[("north", Left), ("south", Left)]), nobody);
    // their ways don't meet
    assert_eq!(waiting("", &[("north", Right), ("east", Right)]), nobody);
    // the road with the right of way, whatever is on the right
    let main = "priority 1 main priority 3 main priority 2 yield priority 4 yield";
    assert_eq!(
        waiting(main, &[("north", Straight), ("west", Straight)]),
        ["west"]
    );
    // a stop sign holds even who is alone
    assert_eq!(waiting("priority 1 stop", &[("north", Straight)]), ["north"]);
    assert_eq!(waiting("", &[("north", Straight)]), nobody);
}

#[test]
fn a_stop_is_made_and_one_who_does_not_go_is_not_waited_for() {
    use WayKind::Straight;
    let (mut network, roads) = build(&crossroads("priority 1 stop"));
    let mut cars = Cars::new(&roads);
    cars.put(&mut network, 1, "north:b1", 97.0, 0.0, &[Straight]);
    let (mut traffic, _) = Traffic::new(&roads, 1);
    let step = |traffic: &mut Traffic, cars: &Cars, network: &Network, seconds: f64| {
        for _ in 0..(seconds / 0.1).round() as u32 {
            roads.update(traffic, network, cars, 0.1, &mut Vec::new());
        }
    };
    step(&mut traffic, &cars, &network, 0.5);
    let gate = *traffic.gate(0, 0).unwrap();
    assert!(!gate.blocked && gate.committed && gate.first == Some(VehicleId(1)));
    assert!((gate.distance - 3.0).abs() < 0.01);
    // another one from its right waits for the one let in, which doesn't go
    cars.put(&mut network, 2, "west:b1", 97.0, 0.0, &[Straight]);
    step(&mut traffic, &cars, &network, 1.0);
    let blocked = |traffic: &Traffic| [0, 3].map(|gate| traffic.gate(0, gate).unwrap().blocked);
    assert_eq!(blocked(&traffic), [false, true]);
    step(&mut traffic, &cars, &network, 6.0);
    assert_eq!(blocked(&traffic), [true, false]);
    // the state goes on as it was after it was saved
    let bytes = postcard::to_stdvec(&traffic).unwrap();
    let mut again: Traffic = postcard::from_bytes(&bytes).unwrap();
    step(&mut traffic, &cars, &network, 3.0);
    step(&mut again, &cars, &network, 3.0);
    assert_eq!(traffic, again);
}

/// Cars which keep their speed, brake for the orders and for one another on their lane, and turn around at the ends of the roads. Returns
/// how often one drove over a junction.
fn drive(layout: &Layout, starts: &[(&str, f64)], seconds: f64) -> usize {
    const STEP: f64 = 0.1;
    const SPEED: f64 = 8.0;
    let (mut network, roads) = build(layout);
    let mut cars = Cars::new(&roads);
    let mut rng = rsz_core::Rng::named(5, "cars");
    let kinds = [WayKind::Left, WayKind::Straight, WayKind::Right];
    for (id, (track, distance)) in (0..).zip(starts) {
        let plan: Vec<_> = (0..200).map(|_| kinds[rng.next_u64() as usize % 3]).collect();
        cars.put(&mut network, id, track, *distance, 0.0, &plan);
    }
    let (mut traffic, _) = Traffic::new(&roads, 1);
    let ids: Vec<_> = cars.cars.keys().copied().collect();
    let mut passed = 0;
    let links: HashSet<_> = roads
        .junctions()
        .iter()
        .flat_map(|junction| junction.links.clone())
        .collect();
    for _ in 0..(seconds / STEP) as u32 {
        roads.update(&mut traffic, &network, &cars, STEP, &mut Vec::new());
        for id in &ids {
            let car = &cars.cars[id];
            let track = car.follower.track().unwrap();
            let length = car.follower.length(&network);
            // to the stop, with the front of the car short of it
            let mut room = f64::MAX;
            for order in roads.orders(&traffic, track).filter(|order| order.stop) {
                room = room.min(order.position.distance(car.follower.placement().position) - 3.0);
            }
            // to the next one, on this lane and on the one after it
            let next = network.onward(track, car.follower.path(), u8::from(car.follower.forwards()));
            for (lane, offset) in [(Some(track), 0.0), (next.map(|(link, _)| link.track), length)] {
                let Some(lane) = lane else { continue };
                for other in network.state(lane).vehicles.iter().filter(|other| *other != id) {
                    let follower = &cars.cars[other].follower;
                    // the way to the right over a junction is gone along backwards
                    let gone = |follower: &Follower| match follower.forwards() {
                        true => follower.distance(),
                        false => follower.length(&network) - follower.distance(),
                    };
                    let gap = offset + gone(follower) - gone(&car.follower);
                    if gap > 0.0 {
                        room = room.min(gap - 7.0);
                    }
                }
            }
            let wanted = SPEED.min((2.0 * 3.0 * room.max(0.0)).sqrt());
            let speed = car.speed + (wanted - car.speed).clamp(-8.0 * STEP, 2.0 * STEP);
            let was_on_link = links.contains(&track);
            cars.cars.get_mut(id).unwrap().speed = speed.max(0.0);
            cars.go(&mut network, *id, speed.max(0.0) * STEP);
            passed += usize::from(!was_on_link && links.contains(&cars.cars[id].follower.track().unwrap()));
        }
        for (index, one) in ids.iter().enumerate() {
            for other in &ids[index + 1..] {
                let apart = cars.position(one.0).distance(cars.position(other.0));
                assert!(
                    apart > 1.9,
                    "{one:?} and {other:?} are {apart:.2} m apart: {:?} {:?}",
                    cars.cars[one].follower.position(),
                    cars.cars[other].follower.position()
                );
            }
        }
    }
    passed
}

#[test]
fn cars_go_over_a_junction_without_meeting() {
    let starts = [
        ("north:b1", 10.0),
        ("north:b1", 40.0),
        ("east:b1", 20.0),
        ("east:b1", 45.0),
        ("south:b1", 30.0),
        ("west:b1", 25.0),
        ("west:b1", 60.0),
    ];
    for more in [
        "",
        "priority 1 main priority 3 main priority 2 yield priority 4 stop",
    ] {
        let passed = drive(&crossroads(more), &starts, 600.0);
        assert!(passed > 60, "{passed}");
    }
}

/// A square ring of one-way roads around the zero, gone around against the clock as seen from above, with a road from outside at each
/// corner: a small roundabout.
fn roundabout() -> Layout {
    const HALF: f64 = 25.0;
    const CORNER: f64 = 6.0;
    let mut layout = Layout::default();
    // seen from above with x to the left and z up, the traffic of a ring keeps the middle on its left
    let corners = [[HALF, -HALF], [HALF, HALF], [-HALF, HALF], [-HALF, -HALF]];
    // on the right the middle would be: so they are gone along the other way
    for index in 0..4 {
        let (from, to) = (corners[(index + 1) % 4], corners[index]);
        let way = [(to[0] - from[0]) / (2.0 * HALF), (to[1] - from[1]) / (2.0 * HALF)];
        let start = [from[0] + CORNER * way[0], from[1] + CORNER * way[1]];
        let end = [to[0] - CORNER * way[0], to[1] - CORNER * way[1]];
        let more = "lanes 1 0 velocity 30 roundabout";
        road(&mut layout, &format!("ring{index}"), start, end, more);
    }
    for (index, corner) in corners.iter().enumerate() {
        // the ring comes in by the piece of this number and goes out by the one before it
        let out = corner.map(|part| part.signum() * std::f64::consts::FRAC_1_SQRT_2);
        let before = corners[(index + 1) % 4];
        let after = corners[(index + 3) % 4];
        let toward = |other: [f64; 2]| [0, 1].map(|axis| (other[axis] - corner[axis]) / (2.0 * HALF));
        let arm = |way: [f64; 2], reach: f64, lanes: &str| {
            format!(
                "arm {} 0 {} {} {} {lanes} 3.5",
                corner[0] + reach * way[0],
                corner[1] + reach * way[1],
                way[0],
                way[1]
            )
        };
        let text = format!(
            "{} 0 {} {} {} {} priority 1 main priority 3 yield",
            corner[0],
            corner[1],
            arm(toward(before), CORNER, "1 0"),
            arm(toward(after), CORNER, "0 1"),
            arm(out, CORNER, "1 1"),
        );
        other(&mut layout, "junction", &format!("corner{index}"), &text);
        let from = [corner[0] + CORNER * out[0], corner[1] + CORNER * out[1]];
        let to = [corner[0] + 70.0 * out[0], corner[1] + 70.0 * out[1]];
        road(&mut layout, &format!("out{index}"), from, to, "velocity 50");
    }
    layout
}

#[test]
fn a_roundabout() {
    let layout = roundabout();
    let (_, roads) = build(&layout);
    for junction in roads.junctions() {
        // from the ring on along it or out of it, from outside only into the ring
        let ways: Vec<_> = junction.gates.iter().map(|gate| gate.ways.len()).collect();
        assert_eq!(ways, [2, 1]);
        assert_eq!(
            junction.gates[1].ways[0].conflicts,
            [(0, usize::from(junction.gates[0].ways[0].exit != 1))]
        );
    }
    let starts = [
        ("out0:b1", 10.0),
        ("out1:b1", 20.0),
        ("out2:b1", 5.0),
        ("out3:b1", 30.0),
        ("ring0:f1", 5.0),
        ("ring2:f1", 5.0),
    ];
    let passed = drive(&layout, &starts, 600.0);
    assert!(passed > 100, "{passed}");
}

#[test]
fn a_road_which_gains_and_loses_lanes() {
    let mut layout = Layout::default();
    road(&mut layout, "narrow", [0.0, 0.0], [0.0, 50.0], "lanes 1 1");
    road(
        &mut layout,
        "wider",
        [0.0, 50.0],
        [0.0, 100.0],
        "lanes 1 1 lanesto 3 1",
    );
    road(&mut layout, "wide", [0.0, 100.0], [0.0, 150.0], "lanes 3 1");
    road(
        &mut layout,
        "narrower",
        [0.0, 150.0],
        [0.0, 200.0],
        "lanes 3 1 lanesto 1 1",
    );
    let (mut network, roads) = build(&layout);
    let wider = &roads.roads()[1];
    // the oncoming direction keeps its lane, so it is one path
    assert_eq!((wider.tracks.len(), wider.links.len()), (5, 1));
    let fork = network.track(wider.links[0]).unwrap();
    assert_eq!((fork.roads(), fork.route_weights), (4, [100.0; 3]));
    assert_eq!(fork.name.as_deref(), Some("wider:f1:way"));
    // the three ways, by the numbers the drivers have for them
    for (number, lane) in [(1, "wide:f1"), (5, "wide:f2"), (-4, "wide:f3")] {
        let mut follower = Follower::default();
        let start = network.find("narrow:f1").unwrap();
        with_run(VehicleId(1), Over::from_number(number), |run| {
            follower.put(&mut network, start, true, run, &mut Vec::new());
            for _ in 0..120 {
                follower.advance(&mut network, 1.0, run, &mut Vec::new());
            }
        });
        assert_eq!(follower.track(), network.find(lane), "{number}");
        // and on into the only lane left
        with_run(VehicleId(1), None, |run| {
            while follower.placement().position.z < 199.0 {
                follower.advance(&mut network, 0.5, run, &mut Vec::new());
            }
        });
        assert_eq!(follower.track(), network.find("narrower:f1:out"));
    }
    assert_eq!(roads.roads()[3].links.len(), 3);
}

#[test]
fn the_vehicles_heading_for_a_junction_over_a_fork() {
    let mut layout = Layout::default();
    // two lanes come in from the south, over a piece which gains one
    road(&mut layout, "south", [0.0, -80.0], [0.0, -40.0], "lanes 1 1");
    road(
        &mut layout,
        "gain",
        [0.0, -40.0],
        [0.0, -10.0],
        "lanes 1 1 lanesto 2 1",
    );
    road(&mut layout, "east", [10.0, 0.0], [90.0, 0.0], "");
    road(&mut layout, "west", [-10.0, 0.0], [-90.0, 0.0], "");
    let arms = "0 0 0 arm 0 0 -10 0 -1 2 1 3.5 arm 10 0 0 1 0 1 1 3.5 arm -10 0 0 -1 0 1 1 3.5";
    other(&mut layout, "junction", "end", arms);
    let (mut network, roads) = build(&layout);
    let gates = &roads.junctions()[0].gates;
    assert_eq!(
        gates.iter().map(|gate| (gate.arm, gate.lane)).collect::<Vec<_>>(),
        [(0, 1), (0, 2), (1, 1), (2, 1)]
    );
    // who comes from the south: +x is to its left. The inner lane goes there, the outer one to the right
    let exits: Vec<_> = gates[..2]
        .iter()
        .map(|gate| gate.ways.iter().map(|way| way.exit).collect::<Vec<_>>())
        .collect();
    assert_eq!(exits, [[1], [2]]);
    let names = |gate: usize| {
        let lanes = gates[gate].approach.iter();
        lanes
            .map(|lane| {
                (
                    network
                        .track(lane.track)
                        .unwrap()
                        .name
                        .clone()
                        .unwrap()
                        .to_string(),
                    lane.way.map(Over::number),
                )
            })
            .collect::<Vec<_>>()
    };
    let expected = |out: &str, way: i8| {
        [
            (out, None),
            ("gain:f1:way", Some(way)),
            ("gain:f1", None),
            ("south:f1", None),
        ]
        .map(|(name, way)| (name.to_owned(), way))
    };
    assert_eq!(names(0), expected("gain:f1:out", 1));
    assert_eq!(names(1), expected("gain:f2:out", -2));

    // one on the fork is the first only of the lane it has picked
    struct Picks(Cars, Option<Over>);
    impl Vehicles for Picks {
        fn vehicle(&self, vehicle: VehicleId) -> Option<RoadVehicle> {
            self.0.vehicle(vehicle)
        }
        fn way_over(&self, _: VehicleId, _: TrackId) -> Option<Over> {
            self.1
        }
    }
    let mut cars = Cars::new(&roads);
    cars.put(&mut network, 1, "gain:f1", 7.0, 5.0, &[]);
    assert_eq!(
        cars.cars[&VehicleId(1)].follower.track(),
        network.find("gain:f1:way")
    );
    for (number, firsts) in [(0, [true, true]), (1, [true, false]), (-2, [false, true])] {
        let picks = Picks(cars, Over::from_number(number));
        let (mut traffic, _) = Traffic::new(&roads, 1);
        roads.update(&mut traffic, &network, &picks, 0.01, &mut Vec::new());
        assert_eq!(
            [0, 1].map(|gate| traffic.gate(0, gate).unwrap().first.is_some()),
            firsts,
            "{number}"
        );
        cars = picks.0;
    }
}

/// A road of 300 m along +z in three pieces, with rails over it at 150 m.
fn level_crossing(more: &str) -> Layout {
    let mut layout = Layout::default();
    layout.plain("rail1", at(-600.0, 150.0), at(-300.0, 150.0));
    layout.plain("rail2", at(-300.0, 150.0), at(300.0, 150.0));
    layout.plain("rail3", at(1300.0, 150.0), at(300.0, 150.0));
    layout.plain("rail4", at(1300.0, 150.0), at(1400.0, 150.0));
    road(&mut layout, "a", [0.0, 0.0], [0.0, 100.0], "");
    road(&mut layout, "b", [0.0, 100.0], [0.0, 155.0], "");
    road(&mut layout, "c", [0.0, 155.0], [0.0, 300.0], "");
    other(
        &mut layout,
        "crossing",
        "gate",
        &format!("0.5 0 150 warning 800 clearance 8 {more}"),
    );
    layout
}

#[test]
fn a_train_closes_a_level_crossing() {
    let (mut network, roads) = build(&level_crossing("memcell gate"));
    let RoadPoint::Crossing(crossing) = &roads.points()[0].what else {
        panic!()
    };
    // one stops 8 m before it, the other one on the piece before
    let stops: Vec<_> = crossing
        .stops
        .iter()
        .map(|stop| (stop.position.z.round(), stop.direction.z))
        .collect();
    assert_eq!(stops, [(158.0, -1.0), (142.0, 1.0)]);
    let names: Vec<_> = crossing
        .stops
        .iter()
        .map(|stop| network.track(stop.track).unwrap().name.clone().unwrap())
        .collect();
    assert_eq!(
        names.iter().map(|name| &**name).collect::<Vec<_>>(),
        ["c:b1", "b:f1"]
    );
    // rail4 begins 1300 m along the rails
    assert_eq!(crossing.rails, [1, 0, 2].map(TrackId));
    // back over 250 m of lanes, where they turn round at the ends of the road too
    assert_eq!(crossing.queue.len(), 7);

    let mut trains = Cars::new(&roads);
    let (mut traffic, vehicles) = Traffic::new(&roads, 1);
    assert!(vehicles.is_empty());
    let mut effects = Vec::new();
    let lane = network.find("b:f1").unwrap();
    let stop = |traffic: &Traffic| roads.orders(traffic, lane).next().unwrap().stop;
    roads.update(&mut traffic, &network, &trains, 0.1, &mut effects);
    let told = |closed| RoadEffect::Cell {
        cell: MemCellId(4),
        closed,
    };
    assert!(!stop(&traffic));
    assert_eq!(std::mem::take(&mut effects), [told(false)]);

    // from 1100 m away at 40 m/s: it comes nearer, and closes the crossing from 800 m on
    let start = network.find("rail3").unwrap();
    trains.put_on(&mut network, VehicleId(9), start, 200.0, 40.0, &[]);
    let mut closed_at = None;
    let mut opened_at = None;
    for _ in 0..600 {
        trains.go(&mut network, VehicleId(9), 4.0);
        roads.update(&mut traffic, &network, &trains, 0.1, &mut effects);
        let x = trains.position(9).x;
        if stop(&traffic) {
            closed_at.get_or_insert(x);
            assert!(roads.is_held(&traffic, lane));
        } else if closed_at.is_some() {
            opened_at.get_or_insert(x);
            break;
        }
    }
    assert!((790.0..=800.0).contains(&closed_at.unwrap()), "{closed_at:?}");
    // 38 m past it, and 4 s on at 40 m/s
    assert!((-215.0..=-190.0).contains(&opened_at.unwrap()), "{opened_at:?}");
    assert_eq!(std::mem::take(&mut effects), [told(true), told(false)]);

    // the scenery closes it, and keeps it open with a train on it
    trains.control = 1.0;
    roads.update(&mut traffic, &network, &trains, 0.1, &mut effects);
    assert!(stop(&traffic));
    trains.control = -1.0;
    let middle = network.find("rail2").unwrap();
    trains.put_on(&mut network, VehicleId(8), middle, 300.0, 0.0, &[]);
    roads.update(&mut traffic, &network, &trains, 0.3, &mut effects);
    assert!(!stop(&traffic));
    trains.control = 0.0;
    roads.update(&mut traffic, &network, &trains, 0.3, &mut effects);
    assert!(stop(&traffic));
}

#[test]
fn a_crossing_without_a_cell() {
    let (_, roads) = build(&level_crossing(""));
    let RoadPoint::Crossing(crossing) = &roads.points()[0].what else {
        panic!()
    };
    assert_eq!(
        (crossing.cell_name.as_deref(), crossing.cell),
        (Some("gate:block"), None)
    );
}

#[test]
fn vehicles_appear_and_vanish() {
    let mut layout = Layout::default();
    road(&mut layout, "a", [0.0, 0.0], [0.0, 200.0], "lanes 1 0");
    road(&mut layout, "b", [0.0, 200.0], [0.0, 400.0], "lanes 1 0");
    let car = "node -1 0 none dynamic cars red small none 0 headdriver 50 0 enddynamic";
    other(
        &mut layout,
        "spawn",
        "start",
        &format!("0 0 1 interval 10 variation 0.2 velocity 36 count 3 {car} {car}"),
    );
    other(&mut layout, "despawn", "end", "0 0 390 radius 3");
    other(&mut layout, "crosswalk", "walk", "2 0 100 length 5");
    let (mut network, roads) = build(&layout);
    let RoadPoint::Spawn {
        lane: Some((lane, distance)),
        ..
    } = roads.points()[0].what
    else {
        panic!()
    };
    // not over the very start of the lane
    assert_eq!((Some(lane), distance), (network.find("a:f1"), 5.0));
    assert_eq!(roads.points()[2].position, DVec3::new(0.0, 0.0, 100.0));
    assert_eq!(
        roads.points()[2].what,
        RoadPoint::Crosswalk {
            length: 5.0,
            road: Some((DVec3::Z, 1.75))
        }
    );

    let (mut traffic, wanted) = Traffic::new(&roads, 7);
    assert_eq!(
        wanted.iter().map(|vehicle| &*vehicle.name).collect::<Vec<_>>(),
        ["start:1", "start:2", "start:3"]
    );
    assert_ne!(wanted[0].kind, wanted[1].kind);
    for (id, vehicle) in (0..).zip(&wanted) {
        assert!(traffic.keep(vehicle.point, VehicleId(id), 4.0));
    }
    assert!(
        !traffic.keep(1, VehicleId(9), 4.0) && traffic.keeps(VehicleId(2)) && !traffic.keeps(VehicleId(9))
    );
    let mut cars = Cars::new(&roads);
    let (mut put, mut arrived, mut stuck) = (Vec::new(), 0, 0);
    let mut last = f64::MIN;
    for step in 0..6000 {
        let time = f64::from(step) * 0.1;
        let mut effects = Vec::new();
        // the second one to come breaks down
        let broken = put.get(1).copied();
        for id in cars.cars.keys().copied().collect::<Vec<_>>() {
            let stands = Some(id) == broken && cars.position(id.0).z > 60.0 && stuck == 0;
            let speed = if stands { 0.0 } else { 10.0 };
            cars.cars.get_mut(&id).unwrap().speed = speed;
            cars.go(&mut network, id, speed * 0.1);
        }
        roads.update(&mut traffic, &network, &cars, 0.1, &mut effects);
        for effect in effects {
            match effect {
                RoadEffect::Put {
                    vehicle,
                    track,
                    distance,
                    velocity,
                } => {
                    assert!(!cars.cars.contains_key(&vehicle) && velocity == 36.0);
                    assert!(time - last > 7.9, "{} s after the one before", time - last);
                    last = time;
                    put.push(vehicle);
                    cars.put_on(&mut network, vehicle, track, distance, 10.0, &[]);
                }
                RoadEffect::Remove { vehicle, why } => {
                    let z = cars.position(vehicle.0).z;
                    match why {
                        Removal::Arrived => arrived += usize::from((384.0..=396.0).contains(&z)),
                        Removal::Stuck => stuck += usize::from((60.0..62.0).contains(&z)),
                        Removal::Backwards => panic!(),
                    }
                    let car = cars.cars.remove(&vehicle).unwrap();
                    network.remove_vehicle(car.follower.track().unwrap(), vehicle);
                }
                RoadEffect::Cell { .. } => panic!(),
            }
        }
    }
    assert_eq!(stuck, 1);
    assert_eq!(put.len(), arrived + stuck + cars.cars.len());
    // about one in 10 s, but there are only three and each is under way for 38 s
    assert!((38..=52).contains(&put.len()), "{}", put.len());
}

#[test]
fn a_point_on_no_road_is_told_of_once() {
    let mut layout = Layout::default();
    other(&mut layout, "spawn", "lost", "0 0 0");
    let diagnostics = Diagnostics::default();
    let plan = RoadPlan::read(&layout.entries, &diagnostics);
    let (network, roads) = Network::with_roads(
        &layout.entries,
        &plan,
        &NoNames,
        Settings::default(),
        &diagnostics,
    );
    assert_eq!(diagnostics.len(), 1);
    let (mut traffic, vehicles) = Traffic::new(&roads, 1);
    assert!(vehicles.is_empty());
    for _ in 0..50 {
        roads.update(&mut traffic, &network, &Cars::default(), 1.0, &mut Vec::new());
    }
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn the_lanes_are_saved_with_the_other_tracks() {
    let (mut network, roads) = build(&crossroads(""));
    let mut cars = Cars::new(&roads);
    let empty = network.save();
    assert!(empty.tracks.is_empty());
    cars.put(&mut network, 1, "north:b1", 50.0, 8.0, &[]);
    cars.go(&mut network, VehicleId(1), 55.0);
    let state = network.save();
    let (mut again, _) = build(&crossroads(""));
    again.restore(&state);
    assert_eq!(again.save(), state);
    network.restore(&State::default());
    assert_eq!(network.save(), State::default());
    // a scenery without roads is what it was
    let layout = level_crossing("");
    let plain = Network::new(
        &layout.entries,
        &NoNames,
        Settings::default(),
        &Diagnostics::default(),
    );
    assert_eq!(plain.tracks().len(), 4);
    let (with, _) = build(&layout);
    assert!(
        with.tracks()[..4].iter().all(|track| !track.lane)
            && with.tracks()[4..].iter().all(|track| track.lane)
    );
}

#[test]
fn barriers_go_on_from_piece_to_piece() {
    use barrier::Ending;
    let mut layout = crossroads("");
    let rail = "barrier right:wbeam:1:0:-1:flare:12:flare:12:none";
    road(&mut layout, "x", [500.0, 0.0], [500.0, 20.0], rail);
    // laid the other way: its left is the same side
    road(
        &mut layout,
        "y",
        [500.0, 40.0],
        [500.0, 20.0],
        "barrier left:wbeam:1:15:-1:flare:12:cap:4:none",
    );
    road(&mut layout, "z", [-10.0, 300.0], [0.0, 110.0], rail);
    // onto the junction
    road(&mut layout, "w", [510.0, 0.0], [510.0, 50.0], rail);
    let arms = "510 0 60 arm 510 0 50 0 -1 1 1 3.5 arm 510 0 70 0 1 1 1 3.5 arm 520 0 60 1 0 1 1 3.5";
    other(&mut layout, "junction", "far", arms);
    let (_, roads) = build(&layout);
    let [x] = &roads.barriers(4)[..] else { panic!() };
    // it ends 5 m on, on the next piece, the way that one says
    assert_eq!(
        (x.ends[1].beyond, x.ends[1].style, x.ends[1].length),
        (Some(5.0), Ending::Flare, 12.0)
    );
    assert_eq!((x.ends[0].beyond, x.posted), (Some(0.0), [true, true]));
    let [y] = &roads.barriers(5)[..] else { panic!() };
    // the first by its name puts the post they share
    assert_eq!((y.ends[1].beyond, y.posted), (Some(20.0), [true, false]));
    let [w] = &roads.barriers(7)[..] else { panic!() };
    assert_eq!(
        (w.to, w.ends[1].style, w.ends[0].style),
        (47.0, Ending::Ramp, Ending::Flare)
    );
}

#[test]
fn drivers_pick_their_ways_by_the_weights_of_the_roads() {
    let mut layout = crossroads("");
    // twice as many to the west as to the east, nobody to the south
    for (index, weight) in [(1, 100), (2, 0), (3, 200)] {
        let Item::Other { words, .. } = &mut layout.entries[index].item else {
            panic!()
        };
        words.extend(["weight".to_owned(), weight.to_string()]);
    }
    let (network, roads) = build(&layout);
    let link = roads.junctions()[0].gates[0].link;
    let mut rng = rsz_core::Rng::named(3, "ways");
    let mut counts = [0; 3];
    for _ in 0..3000 {
        let way = network.draw_way(link, &mut || rng.unit()).unwrap();
        counts[way as usize] += 1;
    }
    // to the left, to the right, straight on
    assert!((1900..2100).contains(&counts[0]) && counts[2] == 0, "{counts:?}");
    assert_eq!(network.draw_way(TrackId(0), &mut || 0.5), None);
}
