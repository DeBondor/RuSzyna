// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_blackbox.cpp

mod files;
mod recorder;

use std::io::Cursor;
use std::path::PathBuf;

use proptest::prelude::*;
use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{MemCellId, TrackId, VehicleId};
use rsz_dynamics::derailment::{Notice, Reason};

use super::*;

/// Reads the numbers as the readers of others do, knowing only the document of the format.
struct Plain<'b>(&'b [u8]);

impl Plain<'_> {
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let (head, rest) = self.0.split_first_chunk().expect("enough bytes");
        self.0 = rest;
        *head
    }
    fn u8(&mut self) -> u8 {
        self.bytes::<1>()[0]
    }
    fn i8(&mut self) -> i8 {
        i8::from_le_bytes(self.bytes())
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.bytes())
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.bytes())
    }
    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.bytes())
    }
    fn f64(&mut self) -> f64 {
        f64::from_le_bytes(self.bytes())
    }
    fn f32s<const N: usize>(&mut self) -> [f32; N] {
        std::array::from_fn(|_| self.f32())
    }
    fn f64s<const N: usize>(&mut self) -> [f64; N] {
        std::array::from_fn(|_| self.f64())
    }
    fn text(&mut self) -> String {
        let (mut length, mut shift) = (0, 0);
        loop {
            let part = self.u8();
            length |= usize::from(part & 0x7f) << shift;
            shift += 7;
            if part & 0x80 == 0 {
                break;
            }
        }
        let (text, rest) = self.0.split_at(length);
        self.0 = rest;
        String::from_utf8(text.to_vec()).unwrap()
    }
}

fn no(number: u32) -> VehicleNo {
    VehicleNo::new(number).unwrap()
}

/// The content of a record, after its kind and length were checked.
fn content(record: impl Into<Record>) -> Vec<u8> {
    let record = record.into();
    let mut bytes = Vec::new();
    record.encode(&mut bytes);
    assert_eq!(bytes[0], record.code());
    assert_eq!(
        u32::from_le_bytes(bytes[1..5].try_into().unwrap()) as usize,
        bytes.len() - 5
    );
    bytes.split_off(5)
}

fn read_all(bytes: &[u8]) -> Vec<Item> {
    let mut reader = RecordReader::new(Cursor::new(bytes)).unwrap().unwrap();
    std::iter::from_fn(|| reader.next_item().unwrap()).collect()
}

fn file(records: &[Record]) -> Vec<u8> {
    let mut bytes = Vec::new();
    encode_header(&mut bytes);
    records.iter().for_each(|record| record.encode(&mut bytes));
    bytes
}

fn sample() -> CabSample {
    CabSample {
        position: DVec3::new(-1234.5, 87.25, 40321.125),
        speed_kmh: -42.5,
        acceleration: 0.25,
        odometer_km: 17.75,
        driver: Driver::Human,
        flags: CabFlags::IN_CAB | CabFlags::COMPUTER_VALID,
        main_controller: 7,
        secondary_controller: 2,
        reverser: -1,
        train_brake: 1.5,
        local_brake: 0.5,
        brake_cylinder: 3.75,
        brake_pipe: 4.5,
        motor_current: 640.0,
        computer: ComputerReference {
            target_kmh: 60.0,
            next_limit_kmh: Some(40.0),
            next_limit_distance: Some(812.0),
            acceleration: -0.35,
            braking_distance: 455.0,
            timetable_limit_kmh: Some(100.0),
            track_limit_kmh: None,
        },
        devices: CabDevices::BATTERY | CabDevices::PANTOGRAPH_REAR | CabDevices::SHUNT_MODE,
        main_reservoir: 8.25,
        voltage: 3000.0,
        engine_rpm: 1250.0,
        lights_head: Lights(0x15),
        lights_tail: Lights(0x22),
        cab: -1,
        security: SecurityFlags::VIGILANCE | SecurityFlags::BRAKING,
        lateral_acceleration: -0.75,
        movement: Movement::Shunting,
        light_hint_head: None,
        light_hint_tail: Some(0x22),
        equipped_head: Lights(0x1b5),
        equipped_tail: Lights(0x22),
        engine: Engine::DieselElectric,
        brake_delay: 2,
        radio_channel: 3,
        driver_valve: 4.75,
        feed_pipe: 8.5,
        oil_pressure: 0.5,
        water_temperature: 78.5,
        oil_temperature: 70.25,
        engine_temperature: 81.0,
        speed_control_kmh: 90.0,
        engine_power: 1250.5,
        hand_brake: 5,
        brake_mode: 4,
        horn: 2,
        integrated_controller: -0.5,
        clutch: 0.75,
        converter_fill: 0.25,
        train_brake_cylinder: 3.5,
        wheel_speed_kmh: 71.5,
        ..CabSample::new(12.5, no(3))
    }
}

/// One of each kind.
fn every_kind() -> Vec<Record> {
    let place = DVec3::new(10.0, 0.5, 100.0);
    let start = Info {
        scenery: "$td.scn".to_owned(),
        started: "2026-11-08T15:32:58".to_owned(),
        year: 2026,
        year_day: 312,
        second_of_day: 28_800.0,
        start_vehicle: "ET22-1".to_owned(),
        version: "26.1".to_owned(),
        cab_interval: 0.1,
        look_interval: 1.0,
        keyframe_interval: 60.0,
    };
    let row = |station: &str, technical| TimetableRow {
        station: station.to_owned(),
        km: 21.5,
        limit_kmh: Some(100.0),
        arrival: None,
        departure: Some(605.0),
        technical,
    };
    vec![
        start.into(),
        Track {
            number: 0,
            name: "tor1".to_owned(),
            kind: TrackKind::SwitchWay,
            way: 1,
            category: 1,
            points: vec![Vec3::ZERO, Vec3::new(10.0, 0.5, 100.0)],
        }
        .into(),
        Signal {
            number: SignalNo(0),
            name: "sem_a".to_owned(),
            position: place,
        }
        .into(),
        StopPoint {
            number: 2,
            station: "Gdynia Gl.".to_owned(),
            position: place,
            stop_at: -15.0,
            platform: 250.0,
            heading: Some(1.5),
        }
        .into(),
        HornPoint {
            number: 0,
            name: "w6_most".to_owned(),
            position: place,
            duration: 2.0,
            tone: 1.0,
        }
        .into(),
        Vehicle {
            number: no(1),
            name: "et22-1".to_owned(),
            kind: "ET22".to_owned(),
            train: "12345".to_owned(),
            length: 19.24,
            width: 3.0,
            category: 1,
        }
        .into(),
        sample().into(),
        Look {
            time: 13.0,
            keyframe: true,
            vehicles: vec![VehicleState {
                vehicle: no(1),
                position: Vec3::new(1.0, 2.0, 3.0),
                heading: 0.5,
                speed_kmh: 60.0,
                driver: Driver::Computer,
            }],
        }
        .into(),
        SwitchState {
            time: 13.0,
            track: 0,
            way: 1,
        }
        .into(),
        SignalAspect {
            time: 13.0,
            signal: SignalNo(0),
            speed: 0.0,
            next_speed: 40.0,
            command: "SetVelocity".to_owned(),
        }
        .into(),
        Timetable {
            time: 30.0,
            vehicle: no(4),
            train: "61110".to_owned(),
            category: "MOJ".to_owned(),
            from: "Gdynia".to_owned(),
            to: "Hel".to_owned(),
            limit_kmh: Some(120.0),
            rows: vec![row("Gdynia", false), row("Reda", true)],
        }
        .into(),
        Camera {
            time: 12.5,
            mode: CameraMode::External,
            view: 2,
            vehicle: Some(no(7)),
            position: place,
            heading: 1.25,
            pitch: -0.5,
        }
        .into(),
        Command {
            time: 13.5,
            vehicle: None,
            pressed: true,
            first: 1.0,
            second: 0.0,
            name: "mastercontrollerincrease".to_owned(),
        }
        .into(),
        DriverChange {
            time: 14.0,
            vehicle: no(1),
            driver: Driver::Computer,
        }
        .into(),
        SignalPassed {
            time: 14.5,
            vehicle: no(1),
            signal: None,
            event: "sem_a_sem".to_owned(),
            position: place,
            speed: 0.0,
            next_speed: 40.0,
            train_speed_kmh: 35.0,
            overrun: 2.5,
            flags: PassingFlags::AT_STOP,
        }
        .into(),
        PlayerVehicle {
            time: 15.0,
            vehicle: Some(no(1)),
            in_cab: false,
            cab: -1,
        }
        .into(),
        Clock {
            time: 15.0,
            year: 2026,
            year_day: 312,
            second_of_day: 28_815.0,
        }
        .into(),
        Station {
            time: 40.5,
            vehicle: no(4),
            kind: StationKind::Stopped,
            row: 2,
            station: "Reda".to_owned(),
            position: place,
            distance: 3.25,
            stop_at: 15.0,
            train_length: 66.5,
            platform: 250.0,
            arrival: Some(622.0),
            departure: Some(623.0),
        }
        .into(),
        HornRequest {
            time: 41.0,
            vehicle: no(4),
            duration: 2.0,
            tone: 1.0,
            position: place,
        }
        .into(),
        Coupling {
            time: 13.0,
            vehicle: no(3),
            side: 1,
            other: Some(no(4)),
            other_side: 0,
            flags: CouplingFlags(3),
            previous_flags: CouplingFlags::COUPLER,
            previous_other: None,
            position: place,
        }
        .into(),
        derailment().into(),
        VehicleRemoved {
            time: 16.0,
            vehicle: no(1),
        }
        .into(),
        End { time: 16.0 }.into(),
    ]
}

fn derailment() -> Derailment {
    Derailment {
        time: 21.5,
        vehicle: no(6),
        phase: DerailPhase::AtRest,
        cause: DerailCause::Overturned,
        position: DVec3::new(100.0, 2.5, -40.0),
        heading: 0.75,
        speed_kmh: 46.0,
        offset: -12.25,
        roll: -1.5,
        travelled: 87.5,
        lying: true,
        reason_code: 6,
        track: "tdo_n222".to_owned(),
    }
}

#[test]
fn the_header_and_every_kind_go_there_and_back() {
    let records = every_kind();
    let codes: Vec<_> = records.iter().map(Record::code).collect();
    let expected = [
        0x01, 0x10, 0x11, 0x14, 0x15, 0x12, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x30, 0x31, 0x32, 0x33, 0x34,
        0x35, 0x36, 0x37, 0x38, 0x13, 0x3f,
    ];
    assert_eq!(codes, expected);
    let bytes = file(&records);
    assert_eq!(&bytes[..12], b"EU07BBX\0\x01\0\0\0");
    let read = read_all(&bytes);
    let written: Vec<_> = records.into_iter().map(Item::Record).collect();
    assert_eq!(read, written);
}

#[test]
fn a_sample_has_the_documented_size_and_order() {
    let bytes = content(sample());
    assert_eq!(bytes.len(), 194);
    let mut cab = Plain(&bytes);
    assert_eq!((cab.f64(), cab.u32()), (12.5, 3));
    assert_eq!(cab.f64s(), [-1234.5, 87.25, 40321.125]);
    assert_eq!(cab.f32s(), [-42.5, 0.25, 17.75]);
    assert_eq!(
        (cab.u8(), cab.u8(), cab.i8(), cab.i8(), cab.i8()),
        (1, 3, 7, 2, -1)
    );
    assert_eq!(cab.f32s(), [1.5, 0.5, 3.75, 4.5, 640.0]);
    assert_eq!(cab.f32s(), [60.0, 40.0, 812.0, -0.35, 455.0, 100.0, -1.0]);
    assert_eq!(cab.u32(), 0x8009);
    assert_eq!(cab.f32s(), [8.25, 3000.0, 1250.0]);
    assert_eq!(
        (cab.u16(), cab.u16(), cab.i8(), cab.u8(), cab.f32()),
        (0x15, 0x22, -1, 0x11, -0.75)
    );
    assert_eq!(
        (cab.u8(), cab.u16(), cab.u16(), cab.u16(), cab.u16()),
        (2, 0xffff, 0x22, 0x1b5, 0x22)
    );
    assert_eq!((cab.u8(), cab.u8(), cab.u8()), (4, 2, 3));
    assert_eq!(cab.f32s(), [4.75, 8.5, 0.5, 78.5, 70.25, 81.0, 90.0, 1250.5]);
    assert_eq!((cab.i8(), cab.u8(), cab.u8()), (5, 4, 2));
    assert_eq!(cab.f32s(), [-0.5, 0.75, 0.25, 3.5, 71.5]);
    assert!(cab.0.is_empty());
}

#[test]
fn a_sample_of_an_older_version_ends_sooner() {
    let bytes = content(sample());
    for (length, edition) in [
        (121, CabEdition::Lights),
        (127, CabEdition::Protection),
        (132, CabEdition::Movement),
        (136, CabEdition::Lamps),
        (190, CabEdition::Engine),
        (194, CabEdition::Wheels),
        // of a later version
        (200, CabEdition::Wheels),
    ] {
        let mut bytes = bytes.clone();
        bytes.resize(length, 0);
        let Item::Record(Record::Cab(cab)) = &read_all(&raw(0x20, &bytes))[0] else {
            panic!("{length} bytes");
        };
        assert_eq!(cab.edition, edition);
        assert_eq!(cab.lights_tail, Lights(0x22));
        assert_eq!(
            cab.engine_power,
            if edition >= CabEdition::Engine {
                1250.5
            } else {
                0.0
            }
        );
        // and is written as it was
        assert_eq!(content(cab.clone()), bytes[..length.min(194)]);
    }
    assert_eq!(
        read_all(&raw(0x20, &bytes[..120])),
        [Item::Malformed { code: 0x20 }]
    );
}

fn raw(code: u8, content: &[u8]) -> Vec<u8> {
    let mut bytes = file(&[]);
    bytes.push(code);
    bytes.extend((content.len() as u32).to_le_bytes());
    bytes.extend(content);
    bytes
}

#[test]
fn the_places_of_the_fields_of_the_other_records() {
    let find = |code: u8| {
        let record = every_kind()
            .into_iter()
            .find(|record| record.code() == code)
            .unwrap();
        content(record)
    };
    let place = [10.0, 0.5, 100.0];
    let bytes = find(0x01);
    let mut info = Plain(&bytes);
    assert_eq!(
        (info.text(), info.text()),
        ("$td.scn".to_owned(), "2026-11-08T15:32:58".to_owned())
    );
    assert_eq!((info.u16(), info.u16(), info.f64()), (2026, 312, 28_800.0));
    assert_eq!(
        (info.text(), info.text(), info.f32s()),
        ("ET22-1".to_owned(), "26.1".to_owned(), [0.1, 1.0, 60.0])
    );
    assert!(info.0.is_empty());

    let bytes = find(0x10);
    let mut track = Plain(&bytes);
    assert_eq!(
        (track.u32(), track.text(), track.u8(), track.u8(), track.u8()),
        (0, "tor1".to_owned(), 1, 1, 1)
    );
    assert_eq!(
        (track.u32(), track.f32s()),
        (2, [0.0, 0.0, 0.0, 10.0, 0.5, 100.0])
    );
    assert!(track.0.is_empty());

    let bytes = find(0x14);
    let mut point = Plain(&bytes);
    assert_eq!(
        (point.u32(), point.text(), point.f64s()),
        (2, "Gdynia Gl.".to_owned(), place)
    );
    assert_eq!(point.f32s(), [-15.0, 250.0, 1.5]);
    assert!(point.0.is_empty());

    let bytes = find(0x24);
    let mut timetable = Plain(&bytes);
    assert_eq!((timetable.f64(), timetable.u32()), (30.0, 4));
    assert_eq!(
        [(); 4].map(|()| timetable.text()),
        ["61110", "MOJ", "Gdynia", "Hel"]
    );
    assert_eq!(
        (timetable.f32(), timetable.u32(), timetable.text()),
        (120.0, 2, "Gdynia".to_owned())
    );
    assert_eq!(
        (timetable.f32s(), timetable.u8()),
        ([21.5, 100.0, -1.0, 605.0], 0)
    );
    assert_eq!(
        (timetable.text(), timetable.f32s::<4>()[2], timetable.u8()),
        ("Reda".to_owned(), -1.0, 1)
    );
    assert!(timetable.0.is_empty());

    let bytes = find(0x32);
    let mut passed = Plain(&bytes);
    assert_eq!((passed.f64(), passed.u32(), passed.u32()), (14.5, 1, 0xffff_ffff));
    assert_eq!(
        (passed.text(), passed.f64s(), passed.f32s()),
        ("sem_a_sem".to_owned(), place, [0.0, 40.0, 35.0, 2.5])
    );
    assert_eq!((passed.u8(), passed.0.len()), (2, 0));

    let bytes = find(0x35);
    let mut station = Plain(&bytes);
    assert_eq!(
        (station.f64(), station.u32(), station.u8(), station.u16()),
        (40.5, 4, 1, 2)
    );
    assert_eq!((station.text(), station.f64s()), ("Reda".to_owned(), place));
    assert_eq!(station.f32s(), [3.25, 15.0, 66.5, 250.0, 622.0, 623.0]);
    assert!(station.0.is_empty());

    let bytes = find(0x37);
    let mut coupling = Plain(&bytes);
    assert_eq!(
        (coupling.f64(), coupling.u32(), coupling.u8(), coupling.u32()),
        (13.0, 3, 1, 4)
    );
    assert_eq!(
        (coupling.u8(), coupling.u8(), coupling.u8(), coupling.u32()),
        (0, 3, 1, 0)
    );
    assert_eq!((coupling.f64s(), coupling.0.len()), (place, 0));

    let bytes = find(0x38);
    let mut derailment = Plain(&bytes);
    assert_eq!(
        (
            derailment.f64(),
            derailment.u32(),
            derailment.u8(),
            derailment.u8()
        ),
        (21.5, 6, 1, 2)
    );
    assert_eq!(
        (derailment.f64s(), derailment.f32s()),
        ([100.0, 2.5, -40.0], [0.75, 46.0, -12.25, -1.5, 87.5])
    );
    assert_eq!(
        (derailment.u8(), derailment.u8(), derailment.text()),
        (1, 6, "tdo_n222".to_owned())
    );
    assert!(derailment.0.is_empty());

    let bytes = find(0x21);
    assert_eq!(bytes.len(), 8 + 1 + 4 + 25);
    let mut look = Plain(&bytes);
    assert_eq!((look.f64(), look.u8(), look.u32(), look.u32()), (13.0, 1, 1, 1));
    assert_eq!((look.f32s(), look.u8()), ([1.0, 2.0, 3.0, 0.5, 60.0], 2));

    let bytes = find(0x25);
    let mut camera = Plain(&bytes);
    assert_eq!(
        (camera.f64(), camera.u8(), camera.u8(), camera.u32()),
        (12.5, 1, 2, 7)
    );
    assert_eq!(
        (camera.f64s(), camera.f32s(), camera.0.len()),
        (place, [1.25, -0.5], 0)
    );
}

#[test]
fn what_came_later_may_be_missing() {
    let mut old = content(derailment());
    old.truncate(8 + 4 + 2 + 24 + 20 + 1);
    let Item::Record(Record::Derailment(read)) = &read_all(&raw(0x38, &old))[0] else {
        panic!();
    };
    assert_eq!((read.reason(), read.lying, read.track.as_str()), (None, true, ""));
    assert_eq!(derailment().reason(), Some(Reason::Buckle));
    let mut stop = every_kind()[3].clone();
    let mut old = content(stop.clone());
    old.truncate(old.len() - 4);
    if let Record::StopPoint(point) = &mut stop {
        point.heading = None;
    }
    assert_eq!(read_all(&raw(0x14, &old)), [Item::Record(stop)]);
}

#[test]
fn texts_have_their_length_in_groups_of_seven_bits() {
    let signal = |name: &str| {
        content(Signal {
            number: SignalNo(0),
            name: name.to_owned(),
            position: DVec3::ZERO,
        })
    };
    let long = "x".repeat(200);
    assert_eq!(signal(&long)[4..6], [0xc8, 0x01]);
    assert_eq!(Plain(&signal(&long)[4..]).text(), long);
    assert_eq!(signal("żółw")[4], 7);
    assert_eq!(signal("").len(), 4 + 1 + 24);
}

#[test]
fn a_file_still_being_written_is_read_on_from_where_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.blackbox");
    let bytes = file(&every_kind());
    let mut recording = Recording::default();
    let mut count = 0;
    for end in [0, 5, 12, 14, 100, 101, bytes.len() - 1, bytes.len()] {
        std::fs::write(&path, &bytes[..end]).unwrap();
        count += recording.read_more(&path).unwrap();
        assert_eq!(recording.complete, end == bytes.len());
    }
    assert_eq!(count, every_kind().len());
    assert_eq!(recording, Recording::read(&path).unwrap());
    assert_eq!(
        (recording.duration, recording.stations.len(), recording.malformed),
        (41.0, 1, 0)
    );
    assert_eq!(recording.vehicle_named("ET22-1"), Some(no(1)));
    assert!(
        recording.vehicles_at(20.0).is_empty(),
        "it was taken away at 16 s"
    );
    assert_eq!(recording.vehicles_at(14.0).len(), 1);
    assert_eq!(recording.second_of_day_at(20.0), 28_820.0);
    assert_eq!(recording.switch_at(0, 14.0), Some(1));
    assert_eq!(recording.aspect_at(SignalNo(0), 12.0), None);
}

#[test]
fn files_which_are_no_black_box() {
    let open = |bytes: &[u8]| RecordReader::new(Cursor::new(bytes.to_vec())).map(|reader| reader.is_some());
    assert!(matches!(open(b"RIFF"), Err(Fault::NotABlackBox)));
    assert!(matches!(open(b"EU07BBX\0\x02\0\0\0"), Err(Fault::Version(2))));
    assert!(!open(b"EU07B").unwrap());
    let mut wrong = file(&[]);
    wrong.extend([0x20, 0xff, 0xff, 0xff, 0xff]);
    let mut reader = RecordReader::new(Cursor::new(wrong)).unwrap().unwrap();
    assert!(matches!(reader.next_item(), Err(Fault::Damaged { at: 12, .. })));
    assert_eq!(read_all(&raw(0x77, &[1, 2, 3])), [Item::Unknown { code: 0x77 }]);
    // a count of vehicles there is no room for
    let mut look = 1.0_f64.to_le_bytes().to_vec();
    look.extend([1, 0xff, 0xff, 0xff, 0xff, 0, 0]);
    assert_eq!(read_all(&raw(0x21, &look)), [Item::Malformed { code: 0x21 }]);
    let end = f64::NAN.to_le_bytes();
    assert_eq!(read_all(&raw(0x3f, &end)), [Item::Malformed { code: 0x3f }]);
}
