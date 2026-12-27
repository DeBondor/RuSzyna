// SPDX-License-Identifier: MPL-2.0
//! The figures of a whole train, and what is wrong with it.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{Car, Coupling, Joint, joint};
use crate::library::Library;
use crate::text::{Level, Notice, Value, say};

/// A train longer than this, m, doesn't fit any station.
const LONGEST: f64 = 750.0;
/// The word by which a scenery sets the pantographs of a vehicle in place of a load.
const PANTOGRAPHS: &str = "pantstate";

/// The figures of one vehicle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CarReport {
    /// Whether there is a definition for it.
    pub known: bool,
    /// Without its load, kg.
    pub mass: f64,
    /// Of the load, kg.
    pub load: f64,
    /// Over the buffers, m.
    pub length: f64,
    /// The loads it takes.
    pub loads: Vec<String>,
    /// The most of a load, in its units.
    pub max_load: f32,
    /// The settings of the brake there are, as bits: G 1, P 2, R 4, Mg 8.
    pub brake_settings: u8,
    /// What is wrong with it.
    pub notices: Vec<Notice>,
}

/// The figures of a train.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrainReport {
    /// All vehicles without their loads, kg.
    pub mass: f64,
    /// All loads, kg.
    pub load: f64,
    /// What the engines have to pull, kg: the vehicles without an engine, with their loads.
    pub pulled: f64,
    /// m.
    pub length: f64,
    /// From its front to its last axle, m: so much rail it needs. 0 when a vehicle isn't known.
    #[serde(default)]
    pub on_rails: f64,
    /// The speed of the slowest vehicle, km/h, if any is known.
    pub max_speed: Option<f64>,
    /// Of all engines, kW.
    pub power: f64,
    /// Each vehicle.
    pub cars: Vec<CarReport>,
    /// The joints, each behind the vehicle of the same place; one less than the vehicles.
    pub joints: Vec<Joint>,
    /// What is wrong with the train as a whole.
    pub notices: Vec<Notice>,
}

impl TrainReport {
    /// The worst there is about the train, its vehicles and its joints.
    pub fn worst(&self) -> Option<Level> {
        let cars = self.cars.iter().flat_map(|car| &car.notices);
        let joints = self.joints.iter().flat_map(|joint| &joint.notices);
        self.notices
            .iter()
            .chain(cars)
            .chain(joints)
            .map(|notice| notice.level)
            .max()
    }

    /// Says it when the rail of the place the train begins at is too short for it, as [`rsz_check::room`] tells. The train is put
    /// there all the same, and its rear derails as soon as the drive begins.
    pub fn stand_on(&mut self, room: Option<f64>) {
        self.notices.retain(|notice| notice.message.key != NO_ROOM);
        let Some(room) = room.filter(|room| *room < self.on_rails) else {
            return;
        };
        self.notices.push(Notice {
            level: Level::Warning,
            message: say!(
                "train.no_room",
                room = Value::Decimal(room, 0),
                length = Value::Decimal(self.length, 0)
            ),
        });
    }
}

/// The key of the notice that a train is too long for the place it begins at.
pub const NO_ROOM: &str = "train.no_room";

/// Works out the figures of a train and looks for what is wrong with it.
pub fn check(cars: &[Car], library: &Library) -> TrainReport {
    let mut report = TrainReport::default();
    for car in cars {
        let one = check_car(car, library);
        report.mass += one.mass;
        report.load += one.load;
        report.length += one.length + car.gap.max(0.0);
        if let Some(facts) = library.facts(&car.folder, &car.model) {
            report.power += facts.power;
            if !facts.powered {
                report.pulled += one.mass + one.load;
            }
            if facts.max_speed > 0.0 {
                report.max_speed = Some(
                    report
                        .max_speed
                        .map_or(facts.max_speed, |speed| speed.min(facts.max_speed)),
                );
            }
        }
        report.cars.push(one);
    }
    report.joints = (0..cars.len())
        .map_while(|place| joint(cars, place, library))
        .collect();

    if report.cars.iter().all(|car| car.known)
        && let Some(last) = cars.last().and_then(|car| library.facts(&car.folder, &car.model))
    {
        // as the game puts them: the middle of a vehicle in the middle of its length, and its wheels around it
        report.on_rails = report.length - 0.5 * (last.length - last.wheelbase.min(last.length));
    }

    let mut tell = |level, message| report.notices.push(Notice { level, message });
    if cars.is_empty() {
        tell(Level::Fault, say!("train.empty"));
        return report;
    }
    let mut names = HashSet::new();
    for car in cars {
        if !names.insert(car.name.to_lowercase()) {
            tell(Level::Fault, say!("train.same_name", name = &car.name));
        }
    }
    if !cars.iter().any(|car| car.crew.drives()) {
        tell(Level::Warning, say!("train.no_driver"));
    }
    let facts = || {
        cars.iter()
            .filter_map(|car| library.facts(&car.folder, &car.model))
    };
    if facts().count() == cars.len() && !facts().any(|facts| facts.powered) {
        tell(Level::Warning, say!("train.no_engine"));
    }
    if report.length > LONGEST {
        tell(
            Level::Warning,
            say!("train.too_long", length = Value::Decimal(report.length, 0)),
        );
    }
    if cars
        .last()
        .is_some_and(|car| car.coupling & !Coupling::PERMANENT != 0)
    {
        tell(Level::Note, say!("train.last_coupled"));
    }
    report
}

fn check_car(car: &Car, library: &Library) -> CarReport {
    let mut report = CarReport::default();
    let mut tell = |level, message| report.notices.push(Notice { level, message });
    let Some(facts) = library.facts(&car.folder, &car.model) else {
        tell(
            Level::Fault,
            say!(
                "train.unknown_vehicle",
                vehicle = format!("{}/{}", car.folder, car.model)
            ),
        );
        return report;
    };
    if !facts.rail {
        tell(Level::Fault, say!("train.not_rail", name = &car.name));
    }
    let settings = car.settings();
    if let Some(load) = &car.load
        && !load.kind.eq_ignore_ascii_case(PANTOGRAPHS)
    {
        let kind = load.kind.to_lowercase();
        report.load = f64::from(load.count.max(0)) * f64::from(library.load_weight(&kind));
        let most = settings.max_load.map_or(facts.max_load, |most| most as f32);
        if !facts.loads.contains(&kind) {
            let message = if facts.loads.is_empty() {
                say!("train.no_load", name = &car.name)
            } else {
                say!(
                    "train.other_load",
                    name = &car.name,
                    load = &load.kind,
                    loads = facts.loads.join(", ")
                )
            };
            tell(Level::Warning, message);
        } else if load.count as f32 > most {
            let most = Value::Decimal(f64::from(most), 0);
            tell(
                Level::Warning,
                say!(
                    "train.overloaded",
                    name = &car.name,
                    count = load.count,
                    most = most
                ),
            );
        }
    }
    if let Some(brake) = settings.brake
        && facts.brake_settings != 0
        && brake.bits() & !facts.brake_settings != 0
    {
        tell(
            Level::Warning,
            say!(
                "train.no_brake_setting",
                name = &car.name,
                setting = format!("{brake:?}")
            ),
        );
    }
    if car.crew.drives() && !facts.powered {
        // the driving trailer of a unit has no engine and yet a cab, so this is no fault
        tell(Level::Note, say!("train.driver_without_engine", name = &car.name));
    }
    CarReport {
        known: true,
        mass: facts.mass,
        length: facts.length,
        loads: facts.loads.clone(),
        max_load: facts.max_load,
        brake_settings: facts.brake_settings,
        ..report
    }
}
