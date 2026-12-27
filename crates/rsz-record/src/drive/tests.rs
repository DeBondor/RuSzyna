// SPDX-License-Identifier: MPL-2.0

use rsz_core::glam::{DVec3, Vec3};

use super::*;
use crate::blackbox::{
    CabDevices, CabFlags, CabSample, Clock, Coupling, CouplingFlags, DerailCause, DerailPhase, Derailment,
    Driver, Engine, HornRequest, Look, PassingFlags, Record, SecurityFlags, SignalPassed, Station,
    StationKind, Timetable, Vehicle, VehicleNo, VehicleState,
};
use crate::text::{Language, text};

fn no(number: u32) -> VehicleNo {
    VehicleNo::new(number).unwrap()
}

/// A drive of an ordinary train at 72 km/h, ten samples a second, which a test may spoil.
pub(crate) struct Course {
    pub watch: DriveWatch,
    pub sample: CabSample,
    pub time: f64,
}

impl Course {
    pub fn new() -> Self {
        let mut sample = CabSample::new(0.0, no(1));
        sample.driver = Driver::Human;
        sample.flags = CabFlags::IN_CAB | CabFlags::COMPUTER_VALID;
        sample.brake_pipe = 5.0;
        sample.computer.track_limit_kmh = Some(80.0);
        sample.computer.timetable_limit_kmh = Some(100.0);
        sample.speed_kmh = 72.0;
        sample.engine = Engine::Electric;
        sample.engine_power = 360.0;
        let mut course = Self {
            watch: DriveWatch::new(),
            sample,
            time: 0.0,
        };
        for (number, name) in [(1, "loco"), (2, "coach"), (3, "other")] {
            course.tell(Vehicle {
                number: no(number),
                name: name.to_owned(),
                kind: format!("kind-{name}"),
                train: String::new(),
                length: 15.0,
                width: 3.0,
                category: 1,
            });
        }
        course.tell(Clock {
            time: 0.0,
            year: 2026,
            year_day: 1,
            second_of_day: 86_390.0,
        });
        course.couple(1, 1, Some(2), 0.0);
        course
    }

    pub fn tell(&mut self, record: impl Into<Record>) {
        self.watch.take(&record.into());
    }

    pub fn drive(&mut self, seconds: f64) -> &mut Self {
        self.accelerate(0.0, seconds)
    }

    /// Goes on with this acceleration in m/s2.
    pub fn accelerate(&mut self, acceleration: f32, seconds: f64) -> &mut Self {
        for _ in 0..(seconds * 10.0).round() as u32 {
            self.time += 0.1;
            self.sample.time = self.time;
            self.sample.speed_kmh = (self.sample.speed_kmh + acceleration * 0.36).max(0.0);
            let sample = self.sample.clone();
            self.tell(sample);
        }
        self
    }

    fn couple(&mut self, vehicle: u32, side: u8, other: Option<u32>, time: f64) {
        let flags = CouplingFlags(u8::from(other.is_some()));
        self.tell(Coupling {
            time,
            vehicle: no(vehicle),
            side,
            other: other.map(no),
            other_side: 0,
            flags,
            previous_flags: CouplingFlags(0),
            previous_other: None,
            position: DVec3::ZERO,
        });
    }

    fn signal(&mut self, vehicle: u32, flags: PassingFlags) {
        self.tell(SignalPassed {
            time: self.time,
            vehicle: no(vehicle),
            signal: None,
            event: "a_sem".to_owned(),
            position: DVec3::ZERO,
            speed: 0.0,
            next_speed: 0.0,
            train_speed_kmh: 72.0,
            overrun: 1.0,
            flags,
        });
    }

    fn station(&mut self, kind: StationKind, row: u16, arrival: Option<f32>) {
        self.tell(Station {
            time: self.time,
            // the head of the train is the coach
            vehicle: no(2),
            kind,
            row,
            station: "Nowa_Wieś#2".to_owned(),
            position: DVec3::ZERO,
            distance: 12.0,
            stop_at: 10.0,
            train_length: 30.0,
            platform: 100.0,
            arrival,
            departure: arrival.map(|minutes| minutes + 1.0),
        });
    }

    fn look(&mut self, speeds: [(u32, f32); 2]) {
        let vehicles = speeds.map(|(vehicle, speed_kmh)| VehicleState {
            vehicle: no(vehicle),
            position: Vec3::ZERO,
            heading: 0.0,
            speed_kmh,
            driver: Driver::None,
        });
        self.tell(Look {
            time: self.time,
            keyframe: false,
            vehicles: vehicles.to_vec(),
        });
    }

    pub fn log(&self) -> DriveLog {
        self.watch.log()
    }
}

/// The points and what took them.
fn score(log: &DriveLog) -> (f64, Vec<Rule>) {
    let score = Score::of(log).expect("a score");
    (
        (score.points * 100.0).round() / 100.0,
        score.lost.iter().map(|lost| lost.rule).collect(),
    )
}

#[test]
fn a_good_drive() {
    let mut course = Course::new();
    course.sample.speed_kmh = 0.0;
    course.accelerate(0.5, 40.0).drive(100.0);
    course.sample.engine_power = 0.0;
    course.accelerate(-0.8, 22.0).accelerate(-0.4, 6.0).drive(10.0);
    let log = course.log();
    assert_eq!(score(&log), (100.0, vec![]), "{:?}", log.events);
    // 400 m, 2000 m and 250 m
    assert!((log.kilometres - 2.65).abs() < 0.02, "{}", log.kilometres);
    assert!(
        (log.energy_kwh.unwrap() - 14.0).abs() < 0.1,
        "{:?}",
        log.energy_kwh
    );
    assert!((log.moving_seconds - 168.0).abs() < 1.5, "{}", log.moving_seconds);
    assert_eq!(
        (log.vehicle.as_str(), log.vehicle_kind.as_str()),
        ("loco", "kind-loco")
    );
    assert!(!log.complete);
    assert!(
        log.trace.points().last().unwrap().speed_kmh < 0.01,
        "the picture goes down to the stop"
    );
}

#[test]
fn a_drive_which_went_nowhere_has_no_score() {
    let mut course = Course::new();
    course.sample.speed_kmh = 0.0;
    assert_eq!(Score::of(&course.drive(100.0).log()), None);
}

#[test]
fn what_the_computer_drives_costs_nothing() {
    let mut course = Course::new();
    course.drive(100.0);
    course.sample.driver = Driver::Computer;
    course.sample.speed_kmh = 150.0;
    course.drive(100.0).signal(1, PassingFlags::AT_STOP);
    course.sample.brake_pipe = 0.0;
    course.accelerate(-3.0, 5.0);
    let log = course.log();
    assert_eq!(score(&log), (100.0, vec![]));
    assert!((log.kilometres - 2.0).abs() < 0.01 && log.computer_kilometres > 4.0);
    assert_eq!(log.top_speed_kmh, 72.0);
}

#[test]
fn speeding() {
    let mut course = Course::new();
    course.sample.speed_kmh = 85.0;
    course.drive(50.0);
    assert_eq!(score(&course.log()), (100.0, vec![]), "5 km/h are free");
    course.sample.speed_kmh = 90.0;
    course.drive(20.0);
    // a moment below the limit is no new event
    course.sample.speed_kmh = 84.0;
    course.drive(2.0);
    course.sample.speed_kmh = 95.0;
    course.drive(10.0);
    let log = course.log();
    // the speeds of the test jump, which is no comfort
    let speeding = |event: &&LoggedEvent| matches!(event.what, Happening::Speeding { .. });
    let events: Vec<_> = log.events.iter().filter(speeding).collect();
    let [event] = events[..] else {
        panic!("{:?}", log.events)
    };
    let Happening::Speeding { most_kmh, seconds } = event.what else {
        panic!()
    };
    assert!(
        (seconds - 30.0).abs() < 0.2 && most_kmh == 15.0,
        "{seconds} {most_kmh}"
    );
    let lost = Score::of(&log).unwrap().lost;
    assert!(
        lost[0].rule == Rule::Speeding && (lost[0].points - 3.0).abs() < 0.05,
        "{lost:?}"
    );
    assert_eq!(
        event.what.text(Language::English),
        "Too fast by up to 15 km/h for 30 s"
    );
    // the timetable of a slow train
    course.sample.computer.timetable_limit_kmh = Some(40.0);
    course.sample.speed_kmh = 60.0;
    let lost = Score::of(&course.drive(1000.0).log()).unwrap().lost;
    let most = Lost {
        rule: Rule::Speeding,
        points: 40.0,
    };
    assert_eq!(lost[0], most, "never more than 40 points");
    // no limit is known
    let mut course = Course::new();
    course.sample.computer.track_limit_kmh = Some(0.0);
    course.sample.computer.timetable_limit_kmh = None;
    assert_eq!(score(&course.drive(100.0).log()).0, 100.0);
}

#[test]
fn signals() {
    let mut course = Course::new();
    course.drive(100.0);
    course.signal(1, PassingFlags(0));
    course.signal(1, PassingFlags::AT_STOP | PassingFlags::AUTOMATIC_BLOCK);
    course.signal(3, PassingFlags::AT_STOP);
    assert_eq!(
        course.log().signals_passed,
        0,
        "free, of the block, and of another train"
    );
    // the coach at the head of the player's train
    course.signal(2, PassingFlags::AT_STOP);
    let log = course.log();
    assert_eq!(score(&log), (60.0, vec![Rule::Signals]));
    assert_eq!(
        log.events[0].what,
        Happening::SignalPassed {
            signal: "a_sem".to_owned()
        }
    );
    assert!((log.events[0].km - 2.0).abs() < 0.01);
    // 100 s after 23:59:50
    assert!(
        (log.events[0].second_of_day - 90.0).abs() < 0.2,
        "{}",
        log.events[0].second_of_day
    );
}

#[test]
fn emergency_brakings_and_whose_they_are() {
    let brake = |prepare: fn(&mut CabSample)| {
        let mut course = Course::new();
        course.drive(100.0);
        prepare(&mut course.sample);
        course.drive(0.5);
        course.sample.brake_pipe = 0.0;
        course.accelerate(-1.5, 14.0).drive(5.0).log()
    };
    let log = brake(|_| {});
    assert_eq!(
        score(&log),
        (95.0, vec![Rule::EmergencyBraking]),
        "{:?}",
        log.events
    );
    assert_eq!(
        brake(|sample| sample.flags = CabFlags::RADIO_STOP).emergency_brakings,
        0
    );
    let log = brake(|sample| sample.security = SecurityFlags::BRAKING | SecurityFlags::VIGILANCE);
    assert_eq!(
        score(&log),
        (95.0, vec![Rule::Vigilance]),
        "one braking, not two: {:?}",
        log.events
    );
    // a full service braking, and a locomotive hauled with an empty pipe
    let mut course = Course::new();
    course.sample.brake_pipe = 3.4;
    assert_eq!(course.drive(100.0).log().emergency_brakings, 0);
    let mut course = Course::new();
    course.sample.brake_pipe = 0.0;
    assert_eq!(course.drive(100.0).log().emergency_brakings, 0);
}

#[test]
fn the_train_protection() {
    let mut course = Course::new();
    for _ in 0..3 {
        course.drive(60.0);
        course.sample.security = SecurityFlags::VIGILANCE | SecurityFlags::VIGILANCE_BEEPING;
        course.drive(1.0);
        course.sample.security = SecurityFlags(0);
    }
    // a protection without power brakes without a lamp
    course.sample.security = SecurityFlags::BRAKING;
    let log = course.drive(1.0).log();
    assert_eq!((log.protection_reminders, log.protection_brakings), (3, 0));
    assert_eq!(score(&log).0, 100.0, "reminders are free");
}

#[test]
fn comfort() {
    // a stop from 1.8 m/s2 without easing the brakes
    let mut course = Course::new();
    course
        .drive(100.0)
        .accelerate(-0.9, 5.0)
        .accelerate(-1.8, 8.7)
        .drive(5.0);
    let log = course.log();
    assert_eq!(
        (log.jolts, log.hard_brakings, log.emergency_brakings),
        (1, 1, 0),
        "{:?}",
        log.events
    );
    assert_eq!(score(&log), (98.0, vec![Rule::Comfort]));
    // a service braking, eased before the stop
    let mut course = Course::new();
    course
        .drive(100.0)
        .accelerate(-1.1, 17.0)
        .accelerate(-0.5, 3.0)
        .drive(5.0);
    assert_eq!(
        (course.log().jolts, course.log().hard_brakings),
        (0, 0),
        "{:?}",
        course.log().events
    );
    // running backwards is no different
    let mut course = Course::new();
    course.sample.speed_kmh = -40.0;
    for tenth in 0..60 {
        course.time += 0.1;
        course.sample.time = course.time;
        if tenth >= 30 {
            course.sample.speed_kmh += 1.6 * 0.36;
        }
        let sample = course.sample.clone();
        course.tell(sample);
    }
    assert_eq!(course.log().hard_brakings, 1);
    // never more than ten points
    let mut course = Course::new();
    for _ in 0..30 {
        course.accelerate(3.0, 1.0).accelerate(-3.0, 1.0).drive(5.0);
    }
    assert!(course.log().jolts >= 30);
    assert_eq!(score(&course.log()), (90.0, vec![Rule::Comfort]));
}

#[test]
fn couplings() {
    let couple = |speed: f32, driver| {
        let mut course = Course::new();
        course.sample.driver = Driver::Human;
        course.sample.speed_kmh = speed;
        course.drive(100.0);
        course.look([(1, speed), (3, 0.0)]);
        course.sample.driver = driver;
        course.drive(1.0);
        // the look which sees the coupling has the speeds after it
        course.look([(1, speed / 2.0), (3, speed / 2.0)]);
        let time = course.time;
        course.couple(1, 0, Some(3), time);
        course.log()
    };
    let log = couple(8.0, Driver::Human);
    assert_eq!(score(&log), (95.0, vec![Rule::Couplings]));
    assert_eq!(log.events[0].what, Happening::HardCoupling { speed_kmh: 8.0 });
    assert_eq!(couple(4.0, Driver::Human).hard_couplings, 0);
    assert_eq!(couple(8.0, Driver::Computer).hard_couplings, 0);
}

#[test]
fn a_derailment_takes_all() {
    let off = |vehicle: u32, phase| Derailment {
        time: 100.0,
        vehicle: no(vehicle),
        phase,
        cause: DerailCause::FlangeClimbed,
        position: DVec3::ZERO,
        heading: 0.0,
        speed_kmh: -46.0,
        offset: 0.0,
        roll: 0.0,
        travelled: 0.0,
        lying: false,
        reason_code: 0,
        track: String::new(),
    };
    let mut course = Course::new();
    course.drive(100.0);
    course.tell(off(3, DerailPhase::Derailed));
    assert_eq!(score(&course.log()).0, 100.0, "another train");
    course.tell(off(2, DerailPhase::Derailed));
    course.tell(off(2, DerailPhase::LeftTrack));
    course.tell(off(1, DerailPhase::Derailed));
    let log = course.log();
    assert_eq!(score(&log), (0.0, vec![Rule::Derailed]));
    assert_eq!(log.events.len(), 1);
}

fn timetable(vehicle: u32, train: &str) -> Timetable {
    Timetable {
        time: 0.0,
        vehicle: no(vehicle),
        train: train.to_owned(),
        category: String::new(),
        from: String::new(),
        to: String::new(),
        limit_kmh: None,
        rows: vec![],
    }
}

#[test]
fn only_a_train_that_was_driven_is_named() {
    let mut course = Course::new();
    course.sample.speed_kmh = 0.0;
    course.tell(timetable(3, "11111"));
    course.drive(5.0);
    course.tell(timetable(2, "38100"));
    course.drive(5.0);
    assert!(course.log().trains.is_empty(), "it stood");
    course.sample.speed_kmh = 72.0;
    course.drive(5.0);
    assert_eq!(course.log().trains, ["38100"]);
    course.tell(timetable(3, "22222"));
    course.drive(5.0);
    assert_eq!(course.log().trains, ["38100"], "another train was looked into");
    course.tell(timetable(1, "83101"));
    course.sample.driver = Driver::Computer;
    course.drive(5.0);
    assert_eq!(course.log().trains, ["38100"], "the computer drove");
    course.sample.driver = Driver::Human;
    course.drive(5.0);
    assert_eq!(course.log().trains, ["38100", "83101"], "a new number on the way");
}

#[test]
fn punctuality() {
    let mut course = Course::new();
    course.tell(timetable(1, "38100"));
    // the first station has no arrival; it is 23:59:50 when the recording begins
    course.sample.speed_kmh = 0.0;
    course.drive(10.0).station(StationKind::Stopped, 1, None);
    course.station(StationKind::Ready, 1, None);
    course.sample.speed_kmh = 72.0;
    course.drive(89.0);
    // 00:01:29, planned for 23:59
    course.sample.speed_kmh = 0.0;
    course.station(StationKind::Stopped, 2, Some(1439.0));
    course.station(StationKind::Stopped, 2, Some(1439.0));
    course.drive(31.0);
    course.sample.speed_kmh = 72.0;
    course.drive(300.0);
    // 00:07:00, planned for 00:01: six minutes late
    course.station(StationKind::Stopped, 3, Some(1.0));
    course.station(StationKind::Passed, 4, None);
    course.station(StationKind::Missed, 5, Some(9.0));
    course.station(StationKind::Stopped, 6, Some(8.0));
    course.station(StationKind::Missed, 6, Some(8.0));
    let log = course.log();
    let outcomes: Vec<_> = log
        .stops
        .iter()
        .map(|stop| (stop.outcome, stop.on_time(), stop.counts()))
        .collect();
    assert_eq!(
        outcomes,
        [
            (Outcome::Stopped, true, false),
            (Outcome::Stopped, true, true),
            (Outcome::Stopped, false, true),
            (Outcome::Missed, false, true),
            (Outcome::LeftEarly, false, true),
        ]
    );
    assert_eq!(log.punctuality(), (4, 1));
    let second = &log.stops[1];
    assert_eq!(
        (
            second.train.as_str(),
            second.station.as_str(),
            second.short_of_stop
        ),
        ("38100", "Nowa Wieś", Some(2.0))
    );
    assert!(
        (second.late().unwrap() - 149.0).abs() < 0.5,
        "across midnight: {:?}",
        second.late()
    );
    assert!(
        (second.late_departure().unwrap() - 120.0).abs() < 1.0,
        "{:?}",
        second.late_departure()
    );
    let lost = Score::of(&log).unwrap().lost;
    assert!(
        lost.contains(&Lost {
            rule: Rule::Punctuality,
            points: 15.0
        }),
        "{lost:?}"
    );

    let entry = DriveEntry::new(&log, 7, None);
    let late: Vec<_> = entry.stops.iter().map(|stop| stop.late).collect();
    assert_eq!((late.len(), late[2], late[3]), (4, 86_400, 86_400));
    assert!(
        late[0] <= 359 && late[1] > 359,
        "the launcher counts the same stops as on time: {late:?}"
    );
}

#[test]
fn the_horn() {
    let mut course = Course::new();
    let ask = |course: &mut Course| {
        let request = HornRequest {
            time: course.time,
            vehicle: no(1),
            duration: 2.0,
            tone: 1.0,
            position: DVec3::ZERO,
        };
        course.tell(request);
    };
    course.drive(50.0);
    ask(&mut course);
    course.drive(5.0);
    course.sample.devices = CabDevices::HORN;
    course.drive(1.0);
    course.sample.devices = CabDevices(0);
    course.drive(1.0);
    // it sounded a moment ago
    ask(&mut course);
    course.drive(20.0);
    ask(&mut course);
    course.drive(9.0);
    assert_eq!(course.log().horns_missed, 0);
    course.drive(2.0);
    let log = course.log();
    assert_eq!((log.horns_asked, log.horns_missed), (3, 1));
    assert_eq!(score(&log).0, 100.0, "told, but free");
}

#[test]
fn a_gap_is_no_driving() {
    let mut course = Course::new();
    course.drive(50.0);
    course.time += 100.0;
    course.sample.speed_kmh = 10.0;
    let log = course.drive(10.0).log();
    assert!((log.kilometres - 1.0275).abs() < 0.003, "{}", log.kilometres);
    assert_eq!(log.events, []);
}

#[test]
fn a_long_drive_keeps_a_short_picture_and_a_list_with_an_end() {
    let mut course = Course::new();
    for _ in 0..600 {
        course.accelerate(4.0, 1.0).accelerate(-4.0, 1.0).drive(4.0);
    }
    let log = course.log();
    let points = log.trace.points();
    assert!((400..=1000).contains(&points.len()), "{}", points.len());
    assert!(points.is_sorted_by(|one, other| one.km < other.km));
    assert!((points.last().unwrap().km - log.kilometres).abs() < 0.5);
    assert_eq!(log.events.len(), 500);
    assert!(log.events_left_out > 0);
}

#[test]
fn the_entry_is_what_the_launcher_stores() {
    let mut course = Course::new();
    course.drive(100.0).signal(1, PassingFlags::AT_STOP);
    let vehicle = EntryVehicle {
        folder: "made/fox".to_owned(),
        model: "fox".to_owned(),
        skin: Some("f1".to_owned()),
        series: "EP07".to_owned(),
    };
    let mut entry = DriveEntry::new(&course.log(), 1_797_948_300, Some(vehicle));
    entry.kilometres = Some(2.0);
    entry.stops = vec![EntryStop {
        station: "A".to_owned(),
        late: 60,
    }];
    // the names are those of `profile::Drive`, `Stop`, `Vehicle` and `Mistakes` of rsz-launcher-core
    let expected = r#"{"began":1797948300,"seconds":100,"scenery":"","train":"","vehicle":{"folder":"made/fox","model":"fox",
        "skin":"f1","series":"EP07"},"kilometres":2.0,"stops":[{"station":"A","late":60}],"mistakes":{"signals_passed":1,
        "speeding":0.0,"emergency_brakings":0,"hard_couplings":0,"crashed":false}}"#;
    let expected: serde_json::Value = serde_json::from_str(expected).unwrap();
    assert_eq!(serde_json::to_value(entry).unwrap(), expected);
}

#[test]
fn the_rules_in_words_have_the_numbers_of_the_score() {
    // the most a rule takes, and what one mistake costs, have to be said
    for (key, numbers) in [
        ("rule.signals", &["40"][..]),
        ("rule.speeding", &["10", "5", "1", "40"]),
        ("rule.emergency", &["5"]),
        ("rule.vigilance", &["5"]),
        ("rule.couplings", &["5"]),
        ("rule.punctuality", &["6", "20"]),
        ("rule.comfort", &["1", "10"]),
    ] {
        assert!(RULES.contains(&key));
        for language in [Language::Polish, Language::English] {
            let words = text(language, key, &[]);
            let words: Vec<_> = words.split(|sign: char| !sign.is_ascii_digit()).collect();
            assert!(
                numbers.iter().all(|number| words.contains(number)),
                "{key}: {words:?}"
            );
        }
    }
}
