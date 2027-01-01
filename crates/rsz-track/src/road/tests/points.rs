// SPDX-License-Identifier: MPL-2.0
//! Level crossings and the points where vehicles appear and vanish.

use super::*;

/// A road of 300 m along +z in three pieces, with rails over it at 150 m.
pub(super) fn level_crossing(more: &str) -> Layout {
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
                    // its middle where the point is, as `place_on_track` with half its length more puts it
                    assert_eq!(distance, 5.0);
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
                RoadEffect::Cell { .. } | RoadEffect::HoldBus { .. } | RoadEffect::BusDoors { .. } => {
                    panic!()
                }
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
