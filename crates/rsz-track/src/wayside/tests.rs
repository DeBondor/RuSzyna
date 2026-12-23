// SPDX-License-Identifier: MPL-2.0
//! Points and signs on small layouts, passed by antennas and asked for by balise groups.

use std::collections::HashMap;

use proptest::prelude::*;
use rsz_core::glam::DVec3;
use rsz_core::{End, EventId, MemCellId, TrackId, VehicleId};
use rsz_protection::etcs::{EtcsLevel, ModeArea, TrackConditionKind};
use rsz_protection::{AtpSystem, CellContent, TelegramContent};
use rsz_scenery::Item;
use rsz_text::Diagnostics;

use super::*;
use crate::tests::{Layout, at, line};
use crate::words::Described;
use crate::{Follower, Names, Network, Run, Settings, Train};

/// The signs by the numbers of their events, the cells by their names.
#[derive(Default)]
struct Board {
    signs: HashMap<u32, Told<'static>>,
    multiples: HashMap<u32, Vec<EventId>>,
    named: HashMap<&'static str, Told<'static>>,
    cells: HashMap<u32, CellContent>,
}

impl Signs for Board {
    fn sign(&self, event: EventId) -> Option<Told<'_>> {
        self.signs.get(&event.0).cloned()
    }

    fn children(&self, event: EventId) -> Vec<EventId> {
        self.multiples.get(&event.0).cloned().unwrap_or_default()
    }

    fn cell_named(&self, name: &str) -> Option<Told<'_>> {
        self.named.get(name).cloned()
    }

    fn cell(&self, cell: MemCellId) -> Option<CellContent> {
        self.cells.get(&cell.0).cloned()
    }
}

fn told(command: &'static str, values: [f64; 2], position: DVec3) -> Told<'static> {
    Told {
        command: command.into(),
        values,
        position,
        from_cell: true,
    }
}

/// Names which are numbers: `e7` is the event 7, `c3` the cell 3.
struct Numbered;

impl Names for Numbered {
    fn event(&self, name: &str) -> Option<EventId> {
        name.strip_prefix('e')?.parse().ok().map(EventId)
    }

    fn cell(&self, name: &str) -> Option<MemCellId> {
        name.strip_prefix('c')?.parse().ok().map(MemCellId)
    }
}

fn build(layout: &Layout) -> Network {
    Network::new(
        &layout.entries,
        &Numbered,
        Settings::default(),
        &Diagnostics::default(),
    )
}

fn point(z: f64) -> TrackPoint {
    TrackPoint {
        position: DVec3::new(0.0, 0.18, z),
        ..TrackPoint::default()
    }
}

fn group(z: f64, data: &[(&str, &str)]) -> TrackPoint {
    TrackPoint {
        system: AtpSystem::Etcs,
        data: data
            .iter()
            .map(|(key, value)| ((*key).into(), (*value).into()))
            .collect(),
        ..point(z)
    }
}

fn placed(network: &Network, points: Vec<TrackPoint>) -> TrackPoints {
    let diagnostics = Diagnostics::default();
    let points = (0..)
        .zip(points)
        .map(|(number, point)| Described::new(&format!("p{number}"), point));
    let table = TrackPoints::new(network, points, &Numbered, &diagnostics);
    assert!(diagnostics.is_empty(), "{:?}", diagnostics.list());
    table
}

fn with_run<T>(act: impl FnOnce(&mut Run<'_>) -> T) -> T {
    act(&mut Run {
        vehicle: VehicleId(0),
        train: Train {
            speed_kmh: 50.0,
            ..Train::default()
        },
        primary: true,
        on_rails: true,
        driver: true,
        cab_occupied: true,
        intended: None,
        others: &[],
        wish: &mut |_, _| None,
    })
}

/// Three tracks of 100 m along +z, the second one the other way round.
fn three() -> Layout {
    let mut layout = Layout::default();
    layout.plain("a", at(0.0, 0.0), at(0.0, 100.0));
    layout.plain("b", at(0.0, 200.0), at(0.0, 100.0));
    layout.plain("c", at(0.0, 200.0), at(0.0, 300.0));
    layout
}

#[test]
fn points_are_put_on_their_tracks() {
    let mut layout = three();
    layout.plain("beside", at(0.6, 0.0), at(0.6, 100.0));
    let network = build(&layout);
    let mut near = point(50.0);
    near.position.x = 0.4;
    let mut named = point(60.0);
    named.position.x = 9.0;
    named.track = Some("a".into());
    let table = placed(&network, vec![point(180.0), near, named, point(20.0)]);
    let on: Vec<_> = table
        .points()
        .iter()
        .map(|point| (point.track.0, point.distance.round()))
        .collect();
    // the second track goes the other way
    assert_eq!(on, [(1, 20.0), (3, 50.0), (0, 60.0), (0, 20.0)]);
    assert_eq!(table.points()[0].way, -DVec3::Z);
    let on_first: Vec<_> = table.on(TrackId(0)).map(|(index, _)| index).collect();
    assert_eq!(on_first, [3, 2]);

    let diagnostics = Diagnostics::default();
    let mut lost = point(50.0);
    lost.position.x = -3.0;
    let mut broken = point(50.0);
    broken.position.x = f64::NAN;
    let mut unknown = point(50.0);
    unknown.cell = Some("nothing".into());
    unknown.event = Some("nothing".into());
    let points =
        [("p", lost), ("q", broken), ("r", unknown)].map(|(name, point)| Described::new(name, point));
    assert_eq!(
        TrackPoints::new(&network, points, &Numbered, &diagnostics)
            .points()
            .len(),
        1
    );
    assert_eq!(diagnostics.len(), 4);
}

/// A vehicle with its axles 10 m apart and its antennas 7 m from its middle.
struct Vehicle {
    front: Follower,
    antennas: Antennas,
}

impl Vehicle {
    fn new(network: &mut Network, z: f64) -> Self {
        let mut front = Follower::default();
        with_run(|run| {
            let mut effects = Vec::new();
            assert!(front.put(network, TrackId(0), true, run, &mut effects));
            front.advance(network, z, run, &mut effects);
        });
        Self {
            front,
            antennas: Antennas::default(),
        }
    }

    fn go(&mut self, network: &mut Network, points: &TrackPoints, by: f64, cab: End) -> Vec<Pass> {
        with_run(|run| {
            self.front.advance(network, by, run, &mut Vec::new());
            self.antennas
                .follow(network, points, &self.front, 10.0, 7.0, by, Some(cab), run)
        })
    }

    /// Where the points were passed over by the antenna of a cab, by the place of the front axle.
    fn drive(
        &mut self,
        network: &mut Network,
        points: &TrackPoints,
        step: f64,
        steps: u32,
        cab: End,
    ) -> Vec<(usize, bool, i32)> {
        let mut passed = Vec::new();
        for _ in 0..steps {
            let passes = self.go(network, points, step, cab);
            let z = self.front.placement().position.z.round() as i32;
            passed.extend(passes.iter().map(|pass| (pass.point, pass.along, z)));
        }
        passed
    }
}

#[test]
fn an_antenna_passes_each_point_once_there_and_back() {
    let mut network = build(&three());
    let points = placed(
        &network,
        vec![point(60.5), point(150.5), point(150.5), point(250.5)],
    );
    let mut vehicle = Vehicle::new(&mut network, 20.0);
    // the first move places the antennas: the front one 2 m ahead of the front axle, the rear one 12 m behind it
    assert!(vehicle.go(&mut network, &points, 0.0, End::Front).is_empty());
    let front = vehicle.drive(&mut network, &points, 1.0, 260, End::Front);
    // the second track goes against
    assert_eq!(
        front,
        [(0, true, 59), (1, false, 149), (2, false, 149), (3, true, 249)]
    );
    let back = vehicle.drive(&mut network, &points, -1.0, 260, End::Front);
    let places: Vec<_> = back.iter().map(|(point, along, _)| (*point, *along)).collect();
    assert_eq!(places, [(3, false), (1, true), (2, true), (0, false)]);
    // the rear one, in one long move
    let rear = vehicle.drive(&mut network, &points, 270.0, 1, End::Rear);
    assert_eq!(
        rear.iter().map(|(point, ..)| *point).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    // nobody drives: nothing is read
    let mut none = vehicle.antennas.clone();
    with_run(|run| {
        let passes = none.follow(&network, &points, &vehicle.front, 10.0, 7.0, -200.0, None, run);
        assert!(passes.is_empty());
    });
}

#[test]
fn an_antenna_past_the_end_of_the_tracks_comes_back_in_time() {
    let mut network = build(&three());
    let points = placed(&network, vec![point(290.5)]);
    let mut vehicle = Vehicle::new(&mut network, 260.0);
    vehicle.go(&mut network, &points, 0.0, End::Front);
    // the front axle at 299 m, its antenna at 301 m
    let there = vehicle.drive(&mut network, &points, 1.0, 39, End::Front);
    let back = vehicle.drive(&mut network, &points, -1.0, 39, End::Front);
    assert_eq!((there, back), (vec![(0, true, 289)], vec![(0, false, 288)]));
}

#[test]
fn what_the_cab_looks_at() {
    let mut network = build(&three());
    let points = placed(&network, vec![point(290.5)]);
    let mut vehicle = Vehicle::new(&mut network, 110.0);
    assert_eq!(vehicle.antennas.place(End::Front), None);
    vehicle.go(&mut network, &points, 0.0, End::Front);
    let place = vehicle.antennas.place(End::Front).unwrap();
    // on the track which goes the other way
    assert_eq!((place.track, place.forwards), (TrackId(1), false));
    assert!((place.distance - 88.0).abs() < 1e-6);
    let place = vehicle.antennas.place(End::Rear).unwrap();
    assert_eq!((place.track, place.forwards), (TrackId(0), false));
    assert!((place.distance - 98.0).abs() < 1e-6);
}

#[test]
fn the_events_and_the_models_of_a_point() {
    let network = build(&three());
    let look = PointModel {
        file: "balise.t3d".into(),
        offset: DVec3::new(0.1, 0.0, 0.0),
        ..PointModel::default()
    };
    let shp = TrackPoint {
        facing: Facing::Against,
        event: Some("e1".into()),
        event_along: Some("e2".into()),
        event_against: Some("e3".into()),
        model: Some(look.clone()),
        ..point(50.0)
    };
    let balises = TrackPoint {
        model: Some(look),
        ..group(50.0, &[("tsr", "40:500:300")])
    };
    let table = placed(&network, vec![shp, balises]);
    let [first, second] = table.points() else { panic!() };
    let events = |along| first.events(along, true).map(|event| event.0).collect::<Vec<_>>();
    assert_eq!((events(true), events(false)), (vec![1, 2], vec![1, 3]));
    assert!(first.is_read(false) && !first.is_read(true));
    // facing trains which go along -z: not turned. To the right of them is +x
    let stand = first.models(&network)[0];
    assert!((stand.position - DVec3::new(0.1, 0.18, 50.0)).length() < 1e-3);
    assert_eq!(stand.rotation.y, 0.0);
    // two balises, 3 m apart the way the trains go
    let stands = second.models(&network);
    assert_eq!(stands.len(), 2);
    assert!((stands[1].position - DVec3::new(-0.1, 0.18, 53.0)).length() < 1e-3);
}

/// A line of tracks of 500 m, a switch at 1000 m, and past it a main track (`main`) and a branch (`side`).
struct Line {
    network: Network,
    board: Board,
}

fn station() -> Line {
    let mut layout = Layout::default();
    layout.plain("t1", at(0.0, 0.0), at(0.0, 500.0)).events.driven[2] = vec!["e1".into()];
    let second = layout.plain("t2", at(0.0, 500.0), DVec3::new(0.0, 5.0, 1000.0));
    second.velocity = Some(100.0);
    second.events.driven[2] = vec!["e2".into()];
    let start = DVec3::new(0.0, 5.0, 1000.0);
    let switch = layout.switch("sw", start);
    switch.velocity = Some(-40.0);
    layout
        .plain("main", start + at(0.0, 30.0), start + at(0.0, 1030.0))
        .events
        .driven[2] = vec!["e3".into()];
    layout.plain("side", start + at(3.0, 30.0), start + at(3.0, 530.0));
    let mut board = Board::default();
    // the first signal clear, the second one at stop, 6 m past the end of the track of its event
    board
        .signs
        .insert(1, told("SetVelocity", [-1.0, 80.0], at(3.0, 20.0)));
    board
        .signs
        .insert(2, told("SetVelocity", [40.0, 40.0], at(3.0, 990.0)));
    board
        .signs
        .insert(3, told("SetVelocity", [0.0, 0.0], DVec3::new(3.0, 5.0, 2036.0)));
    let mut network = build(&layout);
    assert_eq!(network.tracks().len(), 5);
    network.throw(TrackId(2), 0, 0.0, -1.0, &mut Vec::new());
    Line { network, board }
}

fn from(track: u32, distance: f64) -> RoutePlace {
    RoutePlace {
        track: TrackId(track),
        path: None,
        distance,
        forwards: true,
    }
}

impl Line {
    fn ask<T>(&self, points: &TrackPoints, act: impl FnOnce(&Trackside<'_>) -> T) -> T {
        act(&Trackside {
            network: &self.network,
            points,
            signs: &self.board,
        })
    }
}

#[test]
fn what_the_route_ahead_has() {
    let mut line = station();
    let none = TrackPoints::default();
    let facts = line.ask(&none, |side| side.facts(from(0, 10.0), &Ask::default()));
    assert!((facts.length - 2020.0).abs() < 0.1, "{}", facts.length);
    let speeds: Vec<_> = facts
        .track_speeds
        .iter()
        .map(|step| (step.start.round(), step.speed))
        .collect();
    // the main path of the switch has no limit
    assert_eq!(speeds, [(0.0, 0.0), (490.0, 100.0), (990.0, 0.0), (1020.0, 0.0)]);
    let gradients: Vec<_> = facts
        .gradients
        .iter()
        .map(|step| (step.start.round(), step.gradient))
        .collect();
    assert_eq!(gradients, [(0.0, 0.0), (490.0, 10.0), (990.0, 0.0)]);
    let events: Vec<_> = facts.events.iter().map(|event| event.at.round()).collect();
    assert_eq!(events, [10.0, 980.0, 2020.0]);
    assert!(facts.diverging_switches.is_empty());

    // onto the branch, at its speed
    line.network.throw(TrackId(2), 1, 0.0, -1.0, &mut Vec::new());
    let facts = line.ask(&none, |side| side.facts(from(0, 10.0), &Ask::default()));
    assert_eq!(facts.diverging_switches.len(), 1);
    assert_eq!(facts.track_speeds[2].speed, 40.0);
    let message = line.ask(&none, |side| side.authority(from(0, 10.0), &Ask::default()));
    let profile: Vec<_> = message
        .speed_profile
        .iter()
        .map(|step| (step.start.round(), step.speed))
        .collect();
    // the signal shows 40 for the switch, which has it itself
    assert_eq!(
        profile,
        [(0.0, 500.0), (490.0, 100.0), (990.0, 40.0), (1020.0, 500.0)]
    );
    // back from behind the switch along the path the route came off
    let back = RoutePlace {
        forwards: false,
        ..from(4, 5.0)
    };
    let stretches = line.network.route_ahead(back, 100.0);
    assert_eq!(stretches[1].path, Some(1));
    assert_eq!(stretches[2].track, TrackId(1));
    assert!((route_length(&stretches) - 100.0).abs() < 1e-9);
}

#[test]
fn signals_read_from_past_their_track_and_from_behind() {
    let mut line = station();
    line.board
        .signs
        .insert(2, told("SetVelocity", [0.0, 0.0], DVec3::new(3.0, 5.0, 1020.0)));
    let none = TrackPoints::default();
    // the cell of the signal stands on the switch, past the end of the track of its event
    let facts = line.ask(&none, |side| side.facts(from(1, 100.0), &Ask::default()));
    assert!((facts.events[0].at - 420.0).abs() < 1.0);
    // a train past that end already still has it ahead, and one past the cell has not
    let ahead = |distance| {
        let place = from(2, distance);
        line.ask(&none, |side| side.group_signal_at_stop(place))
    };
    assert!((ahead(5.0).unwrap() - 15.0).abs() < 1.0);
    assert_eq!(ahead(25.0), None);
    let nearest = line
        .network
        .nearest_on_route(from(1, 500.0), DVec3::new(3.0, 5.0, 1020.0), 150.0);
    assert_eq!((nearest.place.track, nearest.shift), (TrackId(2), 20.0));
}

#[test]
fn routes_over_a_track() {
    let line = station();
    let names = |via| {
        let stretches = line.network.route_via(from(0, 10.0), via, 1500.0)?;
        Some(
            stretches
                .iter()
                .map(|stretch| stretch.track.0)
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(names("SIDE"), Some(vec![0, 1, 2, 4]));
    assert_eq!(names("main"), Some(vec![0, 1, 2, 3]));
    assert_eq!((names("nowhere"), names("")), (None, None));
    let stretches = line.network.route_ahead(from(0, 10.0), 5000.0);
    assert!(line.network.route_goes_over(&stretches, "Main"));
    assert!(!line.network.route_goes_over(&stretches, "side"));
    let along = line
        .network
        .route_distance(&stretches, TrackId(1), DVec3::new(4.0, 1.0, 600.0))
        .unwrap();
    assert!((along - 590.0).abs() < 0.5, "{along}");
    let point = line.network.route_point(&stretches, 90.0).unwrap();
    assert!((point.z - 100.0).abs() < 1e-6);
    assert_eq!(line.network.route_point(&stretches, 9000.0), None);
}

#[test]
fn a_balise_group_tells_what_its_data_and_the_route_say() {
    let line = station();
    let group = TrackPoint {
        kind: "signal".into(),
        cell: Some("c0".into()),
        ..group(
            10.0,
            &[
                ("overlap", "80"),
                ("condition", "sound_horn:100:20"),
                ("condition@route:main", "platform:1100:200:2"),
                ("condition@route:side", "platform:1100:200:1"),
                ("tsr@works", "40:3:10"),
                ("tsr@works", "60:50:100:7"),
                ("level", "1,2"),
                ("rbc", "5"),
                ("shunting", "signal"),
            ],
        )
    };
    let points = placed(&line.network, vec![group]);
    let mut line = line;
    let works = CellContent {
        text: "Works".into(),
        ..CellContent::default()
    };
    line.board.cells.insert(0, works.clone());
    let ask = Ask {
        ahead: 20.0,
        ..Ask::default()
    };
    let pass = Pass {
        point: 0,
        along: true,
    };
    let telegram = line
        .ask(&points, |side| side.telegram(pass, from(0, 10.0), &ask))
        .unwrap();
    assert_eq!((&*telegram.point, telegram.cell), ("p0", Some(works)));
    let TelegramContent::Etcs(message) = telegram.content else {
        panic!()
    };
    let authority = message.authority.unwrap();
    assert!((authority.end_of_authority - 2000.0).abs() < 0.2, "{authority:?}");
    // the tracks end there, which is no danger
    assert_eq!(authority.danger_point, 80.0);
    let conditions: Vec<_> = message
        .conditions
        .iter()
        .map(|condition| (condition.kind, condition.start))
        .collect();
    // from the head, which is 20 m past the group
    assert_eq!(
        conditions,
        [
            (TrackConditionKind::SoundHorn, 80.0),
            (TrackConditionKind::StationPlatform, 1080.0)
        ]
    );
    assert_eq!(message.conditions[1].value, 2);
    // the first restriction is behind the head already
    assert_eq!(message.restrictions.len(), 1);
    assert_eq!(
        (message.restrictions[0].start, message.restrictions[0].id),
        (30.0, 7)
    );
    let order = message.level_transition.unwrap();
    assert_eq!(
        (order.level, order.rbc, order.at),
        (EtcsLevel::Level1, Some(5), 280.0)
    );
    assert!(!message.stop_if_in_shunting && !message.stop_if_in_staff_responsible);
}

#[test]
fn a_group_reads_the_disc_it_belongs_to() {
    let mut line = station();
    let none = TrackPoints::default();
    let disc = |line: &Line, group: &TrackPoint| {
        let message = line.ask(&none, |side| {
            side.balise_message(group, from(0, 10.0), &Ask::default(), "")
        });
        message
            .level_crossings
            .first()
            .map(|crossing| (crossing.start.round(), crossing.protected))
    };
    let first = group(10.0, &[("crossing", "disc")]);
    assert_eq!(disc(&line, &first), None);
    // the reading of an older disc hangs on a multiple event
    line.board.signs.remove(&1);
    line.board.multiples.insert(1, vec![EventId(8), EventId(9)]);
    line.board
        .signs
        .insert(8, told("SetVelocity", [0.0, 0.0], at(3.0, 40.0)));
    line.board
        .signs
        .insert(9, told("SetProximityVelocity", [500.0, 20.0], at(3.0, 40.0)));
    assert_eq!(disc(&line, &first), Some((530.0, false)));
    // its own disc, wherever its event is
    let named = TrackPoint {
        signal: Some("top".into()),
        ..first
    };
    line.board.named.insert(
        "top_sem_mem",
        told("PointVelocity", [-1.0, 480.0], at(-3.0, 60.0)),
    );
    assert_eq!(disc(&line, &named), Some((530.0, true)));
    let placed = TrackPoint {
        data: vec![("crossing".into(), "disc:1900:60".into())],
        ..named
    };
    assert_eq!(disc(&line, &placed), Some((1900.0, true)));
}

#[test]
fn the_radio_block_centre() {
    let mut line = station();
    let marker = |z| TrackPoint {
        kind: balise::MARKER.into(),
        ..group(z, &[])
    };
    let points = placed(&line.network, vec![marker(300.0), marker(600.0)]);
    // a signal at stop which lets the train on
    line.board
        .signs
        .insert(1, told("SetVelocity", [0.0, -1.0], at(3.0, 200.0)));
    let message = line.ask(&points, |side| side.radio_message(from(0, 10.0), 5.0));
    assert!(message.from_radio);
    let area: &ModeArea = &message.mode_areas[0];
    assert_eq!((area.start.round(), area.length.round()), (185.0, 790.0));
    // a vehicle on the main track: up to the last marker before it
    let train = Train::default();
    line.network
        .add_vehicle(TrackId(3), VehicleId(7), &train, &mut Vec::new());
    let message = line.ask(&points, |side| side.radio_message(from(0, 10.0), 5.0));
    assert!((message.authority.unwrap().end_of_authority - 585.0).abs() < 0.1);

    let mut radio = Radio::default();
    assert_eq!(radio.poll(false, 10.0, None), None);
    assert_eq!(radio.poll(true, 10.0, None), Some(Broadcast::Authority));
    assert_eq!(radio.poll(true, 11.9, None), None);
    assert_eq!(radio.poll(true, 12.0, Some("OFF")), None);
    let Some(Broadcast::Message(stop)) = radio.poll(true, 14.0, Some("stop")) else {
        panic!()
    };
    assert!(stop.emergency_stop);
    // the clock was set back
    assert_eq!(radio.poll(true, 3.0, None), Some(Broadcast::Authority));
    assert_eq!(Radio::cell_name(3), "etcs_rbc_3");
}

#[test]
fn a_ring_of_tracks_ends() {
    let mut layout = Layout::default();
    let corners = [at(0.0, 0.0), at(40.0, 0.0), at(40.0, 40.0), at(0.0, 40.0)];
    for (index, corner) in corners.iter().enumerate() {
        layout.track(
            "ring",
            Default::default(),
            vec![line(*corner, corners[(index + 1) % 4])],
        );
    }
    let network = build(&layout);
    let stretches = network.route_ahead(from(0, 0.0), 1000.0);
    assert_eq!(stretches.len(), 25);
    assert_eq!(network.route_via(from(0, 0.0), "nowhere", 1000.0), None);
}

#[test]
fn points_of_a_scenery() {
    let mut layout = three();
    layout.item(Item::Other {
        kind: "trackpoint".into(),
        node: Default::default(),
        place: Default::default(),
        words: "0 0 50 facing along".split(' ').map(str::to_owned).collect(),
    });
    let diagnostics = Diagnostics::default();
    let points = track_points(&layout.entries, &diagnostics);
    assert!(diagnostics.is_empty() && points[0].what.facing == Facing::Along && points[0].name.is_none());
}

proptest! {
    #[test]
    fn garbage_makes_no_panic(words in prop::collection::vec(
        "(track|facing|system|data|model|offset|scale|endmodel|event|eventif|memcell|kind|-?[0-9]{1,3}(\\.[0-9])?|nan|1e999|[a-z]{0,5})", 0..40,
    )) {
        let (point, _) = TrackPoint::read(&words, DVec3::ZERO);
        prop_assert!(point.position.is_finite());
        let _ = point.to_text(DVec3::ZERO);
        let network = build(&three());
        let _ = TrackPoints::new(&network, [Described::new("", point)], &Numbered, &Diagnostics::default());
    }
}
