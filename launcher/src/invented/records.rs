// SPDX-License-Identifier: MPL-2.0
//! What the black box and the crashes of the invented world have left behind.

use std::f64::consts::PI;

use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_launcher_core::profile::{Drive, Program};
use rsz_launcher_core::run::{CrashNote, CrashReport, Phase, RunMark, SafeMode};
use rsz_launcher_core::text::Result;
use rsz_record::blackbox::{
    BlackBox, CabSample, Driver, Limits, LocalTime, Map, Player, SeenVehicle, Start, Surroundings, TimeOfDay,
};
use rsz_record::drive::{DriveLog, Happening, LoggedEvent, Outcome, Stop};

use super::game::STATIONS;
use super::{Invented, say};

/// What the black box sees, so many seconds after the beginning.
fn around<'v>(loco: VehicleId, vehicles: &'v [SeenVehicle<'v>], second: f64) -> Surroundings<'v> {
    Surroundings {
        time: TimeOfDay {
            second: 7.0 * 3600.0 + second,
            ..TimeOfDay::default()
        },
        player: Player {
            vehicle: Some(loco),
            in_cab: true,
            cab: 1,
        },
        timetable: None,
        vehicles,
        switches: &[],
        signals: &[],
    }
}

/// How fast the train is at a part of its way: 0 it stands, 1 it has its full speed. It stops three times in between.
fn pace(part: f64) -> f64 {
    (part * 4.0 * PI).sin().abs().powf(0.4)
}

/// The log of an invented drive: the higher the number, the longer ago it was.
pub(super) fn log(number: u64, scenery: &str, train: &str, vehicle: &str, kilometres: f64) -> DriveLog {
    let faults = number % 5;
    let began = 5.0 * 3600.0 + (number * 3170 % 40_000) as f64;
    let duration = kilometres * 58.0 + 300.0;
    let limit = |part: f64| if (0.45..0.6).contains(&part) { 60.0 } else { 100.0 };
    let points: Vec<_> = (0..=240)
        .map(|place| {
            let part = f64::from(place) / 240.0;
            let speed = if faults == 3 { 1.12 } else { 0.94 } * limit(part) * pace(part);
            serde_json::json!({ "km": part * kilometres, "speed_kmh": speed, "limit_kmh": limit(part) })
        })
        .collect();
    let names = STATIONS.iter().cycle().skip(number as usize);
    let count = 3 + number as usize % 3;
    let stops: Vec<_> = names
        .take(count)
        .enumerate()
        .map(|(place, station)| {
            let planned = began + duration * place as f64 / count as f64;
            let late = match place as u64 == faults {
                true if number.is_multiple_of(3) => 420.0,
                true => 210.0,
                false => 20.0,
            };
            Stop {
                train: train.to_owned(),
                station: (*station).to_owned(),
                outcome: Outcome::Stopped,
                planned_arrival: (place > 0).then_some(planned),
                planned_departure: Some(planned + 60.0),
                arrived: Some(planned + late),
                departed: Some(planned + late + 60.0),
                short_of_stop: Some(12.0),
            }
        })
        .collect();
    let mut events = vec![(0.31, Happening::Jolt { jerk: 1.4 })];
    match faults {
        2 => events.push((0.52, Happening::EmergencyBraking { speed_kmh: 74.0 })),
        3 => events.push((
            0.47,
            Happening::Speeding {
                most_kmh: 12.0,
                seconds: 42.0,
            },
        )),
        1 if number == 6 => {
            let signal = "B2".to_owned();
            events.push((0.66, Happening::SignalPassed { signal }));
        }
        _ => events.push((0.8, Happening::HardBraking { deceleration: 1.3 })),
    }
    let has = |sought: fn(&Happening) -> bool| u32::from(events.iter().any(|(_, what)| sought(what)));
    DriveLog {
        scenery: scenery.to_owned(),
        trains: vec![train.to_owned()],
        vehicle: vehicle.to_owned(),
        duration,
        began,
        complete: true,
        kilometres,
        moving_seconds: duration * 0.85,
        top_speed_kmh: if faults == 3 { 112.0 } else { 94.0 },
        energy_kwh: Some(kilometres * 14.2),
        braking_kwh: kilometres * 1.1,
        stops,
        signals_passed: has(|what| matches!(what, Happening::SignalPassed { .. })),
        speeding_seconds: if faults == 3 { 42.0 } else { 0.0 },
        emergency_brakings: has(|what| matches!(what, Happening::EmergencyBraking { .. })),
        jolts: 1,
        hard_brakings: has(|what| matches!(what, Happening::HardBraking { .. })),
        events: events
            .into_iter()
            .map(|(part, what)| LoggedEvent {
                time: part * duration,
                second_of_day: began + part * duration,
                km: part * kilometres,
                what,
            })
            .collect(),
        // its points can only be made by the black box, or read
        trace: serde_json::from_value(serde_json::json!({ "points": points, "step": 0.1 }))
            .unwrap_or_default(),
        ..DriveLog::default()
    }
}

impl Invented {
    /// Records a short drive, and gives the name of the file.
    pub(super) fn record(&self, scenery: &str, day: u8) -> Result<String> {
        let dir = self.real.launcher().folders().recordings()?;
        let loco = VehicleId(1);
        let seen = |metres: f64, speed_kmh: f32| {
            [SeenVehicle {
                id: loco,
                name: "le12-001",
                kind: "le12",
                train: "Os1101",
                length: 16.0,
                width: 3.0,
                category: 1,
                position: DVec3::new(metres, 0.0, 0.0),
                heading: 0.0,
                speed_kmh,
                driver: Driver::Human,
                couplers: [None; 2],
                coupler_positions: [DVec3::ZERO; 2],
                derailed: None,
                off_track: None,
            }]
        };
        let first = seen(0.0, 0.0);
        let start = Start {
            scenery: scenery.to_owned(),
            vehicle: "le12-001".to_owned(),
            version: "0.1.0".to_owned(),
        };
        let time = LocalTime {
            year: 2026,
            month: 12,
            day,
            hour: 17,
            minute: 5,
            second: day,
        };
        let now = around(loco, &first, 0.0);
        let made = BlackBox::create(dir.root(), Limits::default(), &start, time, &Map::default(), &now);
        let mut black_box = made.map_err(|error| say("Nie można nagrywać.", &error.to_string()))?;
        let (steps, mut metres) = (1500, 0.0);
        for step in 0..steps {
            let second = f64::from(step) * 0.2;
            let speed = 90.0 * pace(second / (0.2 * f64::from(steps)));
            metres += speed / 3.6 * 0.2;
            let due = black_box.advance(0.2);
            if due.cab {
                let sample = CabSample {
                    speed_kmh: speed as f32,
                    driver: Driver::Human,
                    ..CabSample::default()
                };
                black_box.recorder().cab(loco, sample);
            }
            if due.look {
                let vehicles = seen(metres, speed as f32);
                black_box.recorder().look(&around(loco, &vehicles, second));
            }
        }
        let name = black_box.path().file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        black_box.finish();
        Ok(name)
    }

    /// Two games which ended badly, some time ago.
    pub(super) fn crashes(&self, card: &str, note: CrashNote) -> Result<()> {
        let logs = self.real.launcher().folders().logs()?;
        let now = crate::format::now();
        let mark = |days: u64, phase| RunMark {
            started: now.saturating_sub(days * 24 * 3600),
            build: "0.1.0".to_owned(),
            phase,
            renderer: card.to_owned(),
            scenery: "wierzbowo_szumin_061.scn".to_owned(),
            safe_mode: SafeMode::Off,
            ..RunMark::default()
        };
        let noted = CrashReport {
            at: now.saturating_sub(9 * 24 * 3600),
            program: Program::Ruszyna,
            mark: mark(9, Phase::Loading),
            seconds: Some(34),
            note: Some(note),
            log: vec!["reading wierzbowo_szumin_061.scn".to_owned()],
            ..CrashReport::default()
        };
        let silent = CrashReport {
            at: now.saturating_sub(3 * 24 * 3600),
            mark: mark(3, Phase::Running),
            seconds: Some(1910),
            code: Some(-1_073_741_819),
            meaning: "The game read memory which isn't its own".to_owned(),
            note: None,
            ..noted.clone()
        };
        for report in [noted, silent] {
            report.keep(&logs, "")?;
        }
        Ok(())
    }
}

/// The entry of a drive with its log.
pub(super) fn watched(log: &DriveLog, drive: Drive) -> Drive {
    let of_log = Drive::of_log(log, drive.began, drive.vehicle.clone());
    Drive {
        program: drive.program,
        mode: drive.mode,
        recording: drive.recording,
        ..of_log
    }
}
