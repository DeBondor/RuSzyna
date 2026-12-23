// SPDX-License-Identifier: MPL-2.0

use super::*;

pub(super) const LOCO: VehicleId = VehicleId(10);
const WAGON: VehicleId = VehicleId(5);

pub(super) fn started() -> LocalTime {
    LocalTime {
        year: 2026,
        month: 12,
        day: 23,
        hour: 4,
        minute: 5,
        second: 6,
    }
}

pub(super) fn seen(id: VehicleId, name: &str) -> SeenVehicle<'_> {
    SeenVehicle {
        id,
        name,
        kind: "made",
        train: "",
        length: 15.0,
        width: 3.0,
        category: 1,
        position: DVec3::new(f64::from(id.0), 0.0, 0.0),
        heading: 0.0,
        speed_kmh: 0.0,
        driver: Driver::None,
        couplers: [None; 2],
        coupler_positions: [DVec3::ZERO; 2],
        derailed: None,
        off_track: None,
    }
}

pub(super) fn around<'a>(
    vehicles: &'a [SeenVehicle<'a>],
    switches: &'a [(TrackId, u8)],
    signals: &'a [SeenAspect<'a>],
) -> Surroundings<'a> {
    Surroundings {
        time: TimeOfDay {
            year: 2026,
            year_day: 357,
            second: 36_000.0,
        },
        player: Player {
            vehicle: Some(LOCO),
            in_cab: true,
            cab: 1,
        },
        timetable: None,
        vehicles,
        switches,
        signals,
    }
}

fn map() -> Map {
    Map {
        tracks: vec![
            MapTrack {
                track: TrackId(7),
                name: "t".to_owned(),
                ways: Ways::Plain(vec![Vec3::ZERO, Vec3::Z]),
            },
            MapTrack {
                track: TrackId(9),
                name: "z".to_owned(),
                ways: Ways::Switch([vec![Vec3::Z], vec![Vec3::X]]),
            },
        ],
        signals: vec![MapSignal {
            cell: MemCellId(3),
            name: "a".to_owned(),
            position: DVec3::ZERO,
        }],
        ..Map::default()
    }
}

pub(super) fn start() -> Start {
    Start {
        scenery: "C:\\Users\\Somebody\\td.scn".to_owned(),
        vehicle: "loco".to_owned(),
        version: "0.1".to_owned(),
    }
}

/// The records which came since the last time, without the clock.
fn taken(recorder: &mut Recorder, header: bool) -> Vec<Record> {
    let mut bytes = if header { Vec::new() } else { file(&[]) };
    bytes.append(recorder.take_bytes());
    let items = read_all(&bytes).into_iter().map(|item| match item {
        Item::Record(record) => record,
        other => panic!("{other:?}"),
    });
    items
        .filter(|record| !matches!(record, Record::Clock(_)))
        .collect()
}

#[test]
fn a_recording_begins_with_all_there_is_and_goes_on_with_what_changes() {
    let hook = |other, other_side| {
        Some(Coupled {
            other,
            other_side,
            flags: CouplingFlags::COUPLER,
        })
    };
    let mut vehicles = [seen(LOCO, "loco"), seen(WAGON, "wagon")];
    vehicles[0].couplers[1] = hook(WAGON, 0);
    vehicles[1].couplers[0] = hook(LOCO, 1);
    let mut aspect = SeenAspect {
        cell: MemCellId(3),
        speed: 0.0,
        next_speed: 0.0,
        command: "SetVelocity",
    };
    let now = around(&vehicles, &[(TrackId(9), 0)], std::slice::from_ref(&aspect));
    let mut recorder = Recorder::new(&start(), started(), &map(), &now);
    let records = taken(&mut recorder, true);
    let codes: Vec<_> = records.iter().map(Record::code).collect();
    assert_eq!(
        codes,
        [
            0x01, 0x10, 0x10, 0x10, 0x11, 0x12, 0x12, 0x33, 0x21, 0x37, 0x22, 0x23
        ]
    );
    let Record::Info(info) = &records[0] else { panic!() };
    assert_eq!(
        (info.scenery.as_str(), info.started.as_str()),
        ("td.scn", "2026-12-23T04:05:06"),
        "no folder of a person"
    );
    let Record::Coupling(coupling) = &records[9] else {
        panic!()
    };
    // told once, by the one with the lower number
    assert_eq!(
        (
            coupling.vehicle,
            coupling.side,
            coupling.other,
            coupling.previous_other
        ),
        (no(1), 1, Some(no(2)), None)
    );

    // nothing changed: nothing is written
    recorder.look(&now);
    assert_eq!(taken(&mut recorder, false), []);

    aspect.speed = 40.0;
    vehicles[0].couplers[1] = None;
    vehicles[1].couplers[0] = None;
    vehicles[1].position.z += 0.2;
    vehicles[0].position.z += 0.05;
    let now = around(&vehicles, &[(TrackId(9), 1)], std::slice::from_ref(&aspect));
    recorder.advance(1.0);
    recorder.look(&now);
    let records = taken(&mut recorder, false);
    let [
        Record::Look(look),
        Record::Coupling(coupling),
        Record::SwitchState(switch),
        Record::SignalAspect(aspect),
    ] = &records[..]
    else {
        panic!("{records:?}");
    };
    assert_eq!(
        (look.keyframe, look.vehicles.len(), look.vehicles[0].vehicle),
        (false, 1, no(2))
    );
    assert_eq!(
        (coupling.vehicle, coupling.other, coupling.previous_other),
        (no(1), None, Some(no(2)))
    );
    assert_eq!(coupling.previous_flags, CouplingFlags::COUPLER);
    assert_eq!(
        (switch.track, switch.way, aspect.signal, aspect.speed),
        (1, 1, SignalNo(0), 40.0)
    );
}

#[test]
fn what_is_due_and_when() {
    let now = around(&[], &[], &[]);
    let mut recorder = Recorder::new(&start(), started(), &Map::default(), &now);
    let (mut cab, mut camera, mut looks, mut keyframes) = (0, 0, 0, 0);
    for _ in 0..7000 {
        let due = recorder.advance(0.01);
        cab += u32::from(due.cab);
        camera += u32::from(due.camera);
        if due.look {
            looks += 1;
            recorder.take_bytes().clear();
            recorder.look(&now);
            keyframes += taken(&mut recorder, false)
                .iter()
                .filter(|record| matches!(record, Record::Look(_)))
                .count();
        }
    }
    // the times add up with the error of the steps: one more or less
    assert!((699..=702).contains(&cab), "{cab}");
    assert!((139..=141).contains(&camera), "{camera}");
    assert!((69..=70).contains(&looks), "{looks}");
    assert_eq!(keyframes, 1);
    assert_eq!(
        recorder.advance(0.0),
        Due::default(),
        "nothing while it is paused"
    );
    // a long frame isn't made up for
    let mut cab = |delta| recorder.advance(delta).cab;
    assert!(cab(30.0) && cab(0.01));
    assert!(!cab(0.05), "and then ten in a second again");
}

#[test]
fn the_camera_is_written_when_it_matters() {
    let now = around(&[], &[], &[]);
    let mut recorder = Recorder::new(&start(), started(), &Map::default(), &now);
    let mut view = View {
        mode: CameraMode::Free,
        view: 0,
        vehicle: None,
        position: DVec3::ZERO,
        heading: 3.13,
        pitch: 0.0,
    };
    recorder.take_bytes().clear();
    let mut written = |view| {
        recorder.camera(view);
        taken(&mut recorder, false).len()
    };
    assert_eq!(written(view), 1);
    view.position.x = 0.4;
    // around the back is near
    view.heading = -3.13;
    assert_eq!(written(view), 0);
    view.position.x = 0.6;
    assert_eq!(written(view), 1);
    view.mode = CameraMode::Cab;
    assert_eq!(written(view), 1);
    view.position.x = 100.0;
    assert_eq!(written(view), 0);
}

#[test]
fn a_timetable_comes_before_the_station_and_again_for_another_train() {
    let timetable = |train: &str| {
        let Record::Timetable(timetable) = every_kind().remove(10) else {
            panic!()
        };
        Timetable {
            train: train.to_owned(),
            ..timetable
        }
    };
    let (one, two) = (timetable("1"), timetable("2"));
    let vehicles = [seen(LOCO, "loco"), seen(WAGON, "wagon")];
    let mut now = around(&vehicles, &[], &[]);
    now.timetable = Some(&one);
    let mut recorder = Recorder::new(&start(), started(), &Map::default(), &now);
    recorder.take_bytes().clear();
    recorder.look(&now);
    assert_eq!(taken(&mut recorder, false), []);
    let visit = Visit {
        kind: StationKind::Stopped,
        row: 1,
        station: "Reda",
        position: DVec3::ZERO,
        distance: 0.0,
        stop_at: 0.0,
        train_length: 0.0,
        platform: 0.0,
        arrival: None,
        departure: None,
    };
    recorder.station(LOCO, &visit, Some((LOCO, &two)));
    let codes: Vec<_> = taken(&mut recorder, false).iter().map(Record::code).collect();
    assert_eq!(codes, [0x24, 0x35]);
    // cleared at the end of the way: the train stays what it was
    now.timetable = None;
    recorder.look(&now);
    now.timetable = Some(&two);
    recorder.look(&now);
    assert_eq!(taken(&mut recorder, false), []);
    // in a vehicle which isn't coupled the same timetable is another train's
    now.player.vehicle = Some(WAGON);
    recorder.look(&now);
    let codes: Vec<_> = taken(&mut recorder, false).iter().map(Record::code).collect();
    assert_eq!(codes, [0x33, 0x24]);
}

#[test]
fn a_derailment_is_told_once_in_each_phase() {
    let notice = Notice {
        vehicle: "loco".to_owned(),
        reason: Reason::Buckle,
        track: "t".to_owned(),
        velocity: 46.0,
    };
    let mut vehicle = seen(LOCO, "loco");
    let mut recorder = Recorder::new(
        &start(),
        started(),
        &Map::default(),
        &around(&[vehicle], &[], &[]),
    );
    recorder.take_bytes().clear();
    recorder.derailed(LOCO, &notice, true, DVec3::ZERO, 0.0, -30.0);
    vehicle.derailed = Some((&notice, true));
    vehicle.off_track = Some(OffTrack {
        at_rest: true,
        cause: DerailCause::Overturned,
        offset: 3.0,
        roll: 1.5,
        travelled: 20.0,
        lying: true,
    });
    recorder.look(&around(&[vehicle], &[], &[]));
    recorder.look(&around(&[vehicle], &[], &[]));
    let records = taken(&mut recorder, false);
    let phases: Vec<_> = records
        .iter()
        .filter_map(|record| {
            if let Record::Derailment(it) = record {
                Some((it.phase, it.cause, it.reason_code))
            } else {
                None
            }
        })
        .collect();
    let told = |phase| (phase, DerailCause::Overturned, 6);
    assert_eq!(
        phases,
        [DerailPhase::Derailed, DerailPhase::LeftTrack, DerailPhase::AtRest].map(told)
    );
    let Record::Derailment(first) = &records[0] else {
        panic!()
    };
    assert_eq!((first.speed_kmh, first.track.as_str()), (-46.0, "t"));
    // back on the rails and off again
    recorder.look(&around(&[seen(LOCO, "loco")], &[], &[]));
    recorder.derailed(LOCO, &notice, false, DVec3::ZERO, 0.0, 30.0);
    assert!(
        taken(&mut recorder, false)
            .iter()
            .any(|record| matches!(record, Record::Derailment(_)))
    );
}

#[test]
fn a_vehicle_taken_away_gives_its_number_to_nobody() {
    let mut recorder = Recorder::new(
        &start(),
        started(),
        &Map::default(),
        &around(&[seen(LOCO, "loco")], &[], &[]),
    );
    recorder.take_bytes().clear();
    recorder.vehicle_removed(LOCO);
    recorder.command(None, "timejump", true, [1.0, 0.0]);
    recorder.driver_changed(LOCO, Driver::Human);
    recorder.look(&around(&[seen(LOCO, "another")], &[], &[]));
    let records = taken(&mut recorder, false);
    let codes: Vec<_> = records.iter().map(Record::code).collect();
    // seen by an event first, described at the next look
    assert_eq!(codes, [0x13, 0x30, 0x12, 0x31, 0x12, 0x21]);
    let Record::Vehicle(vehicle) = &records[4] else {
        panic!()
    };
    assert_eq!((vehicle.number, vehicle.name.as_str()), (no(2), "another"));
}

#[test]
fn the_heading_of_a_stop_point() {
    let at = |x: f64| DVec3::new(x, 0.0, 0.0);
    let places = [
        (at(0.0), 3.1),
        (at(0.3), -3.1),
        (at(9.0), 0.0),
        (at(20.0), 0.0),
        (at(20.0), 3.0),
    ];
    assert_eq!(stop_heading(&places, at(0.0)), Some(3.1));
    assert_eq!(stop_heading(&places, at(9.0)), Some(0.0));
    assert_eq!(stop_heading(&places, at(20.0)), None, "tracks of both ways");
    assert_eq!(stop_heading(&places, at(50.0)), None);
}
