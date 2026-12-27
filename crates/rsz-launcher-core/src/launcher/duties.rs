// SPDX-License-Identifier: MPL-2.0
//! Duties: what there is to drive as a player thinks of it. A train with a number, from somewhere to somewhere, at a time, instead of
//! a file of a scenery.

use rsz_scenery::timetable::{Timetable, station_caption};
use rsz_text::Diagnostics;
use serde::{Deserialize, Serialize};

use super::{Launcher, Response};
use crate::library::{Library, LocalText, Scenery, Traction, Train, VehicleKind, vehicle_id};
use crate::text::Result;
use crate::train::{self, Car, TrainPlace};

/// What a duty is about, by its vehicles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DutyKind {
    /// It carries people.
    Passenger,
    /// It carries goods.
    Freight,
    /// Locomotives alone: shunting, or a train which is still to be fetched.
    #[default]
    Light,
}

/// A train a player can take over.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Duty {
    /// The file of its scenery.
    pub scenery: String,
    /// The title of the scenery.
    pub title: LocalText,
    /// The group of the scenery.
    pub line: LocalText,
    /// The add-on the scenery comes from.
    pub addon: Option<String>,
    /// Where the train is written.
    pub train: TrainPlace,
    /// Its number, as `44213`.
    pub number: Option<String>,
    /// `Os`, `TLK` and so on.
    pub category: String,
    /// The name of the train, as `Halny`.
    pub name: String,
    /// The first and the last station of the timetable.
    pub route: Option<(String, String)>,
    /// When it leaves, or when the scenery begins.
    pub departs: Option<(u8, u8)>,
    /// How far it is, kilometres.
    pub distance: Option<f32>,
    /// The name of its timetable.
    pub timetable: Option<String>,
    /// What the author wrote about the train.
    pub about: LocalText,
    /// What it is about.
    pub kind: DutyKind,
    /// The game is meant to drive it by itself.
    pub automatic: bool,
    /// The place in `cars` of the vehicle the player begins in.
    pub led: usize,
    /// The series of that vehicle, as `EP07`.
    pub series: String,
    /// It needs a wire.
    pub wires: bool,
    /// Its vehicles, from the first to the last.
    pub cars: Vec<Car>,
    /// Over the buffers, metres.
    pub length: f64,
    /// With its loads, kilograms.
    pub mass: f64,
}

/// What the vehicles say about a train.
fn kind_of(cars: &[Car], library: &Library) -> DutyKind {
    use VehicleKind as K;
    let (mut people, mut goods) = (false, false);
    for car in cars {
        let id = vehicle_id(&car.folder, &car.model);
        match library.vehicles().get(&id).map(|vehicle| vehicle.kind) {
            Some(K::ElectricMultipleUnit | K::Railcar | K::Tram) => people = true,
            Some(
                K::ElectricLocomotive | K::DieselLocomotive | K::SteamLocomotive | K::Utility | K::Draisine,
            ) => {}
            _ => match library.facts(&car.folder, &car.model) {
                Some(facts) if facts.powered => {}
                Some(facts) if facts.loads.iter().any(|load| load.contains("passenger")) => people = true,
                Some(facts) if facts.loads.is_empty() => people = true,
                Some(_) => goods = true,
                None => {}
            },
        }
    }
    match (people, goods) {
        (true, _) => DutyKind::Passenger,
        (_, true) => DutyKind::Freight,
        _ => DutyKind::Light,
    }
}

/// A name of a station for the player.
fn station(written: &str) -> Option<String> {
    let name = station_caption(written);
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

/// The hour and the minute of a time which is one.
fn time(clock: rsz_scenery::timetable::Clock) -> Option<(u8, u8)> {
    let hour = u8::try_from(clock.hour).ok().filter(|hour| *hour < 24)?;
    let minute = clock.minute.floor();
    (0.0..60.0).contains(&minute).then_some((hour, minute as u8))
}

/// How far it is, kilometres. The kilometres of a timetable are those of the lines, which begin anew where a train goes over to another
/// line, so only those between neighbours count, and only where a train could have gone them in the time it has.
fn distance(stops: &[rsz_scenery::timetable::Stop]) -> Option<f32> {
    let minutes = |clock: rsz_scenery::timetable::Clock| clock.hour as f32 * 60.0 + clock.minute;
    let (mut all, mut lost) = (0.0_f32, 0_usize);
    for pair in stops.windows(2) {
        let [from, to] = pair else { continue };
        let way = (to.km - from.km).abs();
        let time = from.departure.or(from.arrival).zip(to.arrival.or(to.departure));
        let most = time.map_or(25.0, |(from, to)| {
            let time = (minutes(to) - minutes(from)).rem_euclid(24.0 * 60.0);
            // times are written in whole minutes
            (time + 1.0) / 60.0 * 200.0
        });
        if way <= most {
            all += way;
        } else {
            lost += 1;
        }
    }
    (all > 0.0 && lost * 3 <= stops.len()).then_some(all)
}

/// Takes what a board of departures shows from a timetable.
fn read(duty: &mut Duty, timetable: &Timetable, file: &str) {
    let first = timetable.stops.first();
    let last = timetable.stops.last();
    let named = |stop: Option<&rsz_scenery::timetable::Stop>, other: &str| {
        stop.and_then(|stop| station(&stop.station.written))
            .or_else(|| station(other))
    };
    if let (Some(from), Some(to)) = (
        named(first, &timetable.from.written),
        named(last, &timetable.to.written),
    ) {
        duty.route = Some((from, to));
    }
    if let Some(leaves) = first.and_then(|stop| time(stop.departure.or(stop.arrival)?)) {
        duty.departs = Some(leaves);
    }
    duty.distance = distance(&timetable.stops);
    let number = timetable.train.trim();
    // without a number a timetable gives its file, which says nothing to a player
    let stem = file.rsplit(['/', '\\']).next().unwrap_or(file);
    if number.chars().any(|letter| letter.is_ascii_digit()) && !number.eq_ignore_ascii_case(stem) {
        duty.number = Some(number.to_owned());
    }
    duty.category = timetable.category.trim().to_owned();
    duty.name = station(&timetable.label).unwrap_or_default();
}

impl Duty {
    fn new(scenery: &Scenery, of: &Train, library: &Library) -> Self {
        let report = train::check(&of.cars, library);
        let begins_in = |car: &&Car| {
            of.start_in
                .as_ref()
                .is_some_and(|name| car.name.eq_ignore_ascii_case(name))
        };
        let place =
            |car: Option<&Car>| car.and_then(|car| of.cars.iter().position(|other| std::ptr::eq(other, car)));
        let led = place(of.cars.iter().find(begins_in))
            .or_else(|| place(of.cars.iter().find(|car| car.crew.drives())))
            .unwrap_or_default();
        Self {
            scenery: scenery.file.clone(),
            title: scenery.title.clone(),
            line: scenery.category.clone(),
            addon: scenery.addon.clone(),
            train: TrainPlace {
                file: of.file.clone(),
                lines: of.lines,
            },
            departs: scenery.begins,
            timetable: of.timetable.clone(),
            about: if of.description.is_empty() {
                of.task.clone()
            } else {
                of.description.clone()
            },
            kind: kind_of(&of.cars, library),
            automatic: of.automatic,
            led,
            series: of
                .cars
                .get(led)
                .map(|car| library.series(&car.folder, &car.model, car.skin.as_deref()))
                .unwrap_or_default(),
            wires: of
                .cars
                .get(led)
                .and_then(|car| library.facts(&car.folder, &car.model))
                .is_some_and(|facts| facts.traction == Traction::Electric),
            cars: of.cars.clone(),
            length: report.length,
            mass: report.mass + report.load,
            ..Self::default()
        }
    }
}

impl Launcher {
    /// Every train a player can take over, in the order of the sceneries.
    pub(super) fn duties(&self) -> Result<Response> {
        let content = self.content(false)?;
        let mut held = super::lock(&content.duties);
        if let Some(duties) = &*held {
            return Ok(Response::Duties(duties.clone()));
        }
        let library = &content.library;
        let mut duties = Vec::new();
        for scenery in &library.sceneries {
            for of in scenery.drivable() {
                let mut duty = Duty::new(scenery, of, library);
                if let Some(name) = &of.timetable {
                    // what could be read of a damaged one is still of use, and a missing one leaves the duty without a route
                    let timetable = match Timetable::load(&content.vfs, name, &Diagnostics::default()) {
                        Ok(timetable) => timetable,
                        Err(unread) => unread.read,
                    };
                    read(&mut duty, &timetable, name);
                }
                duties.push(duty);
            }
        }
        *held = Some(duties.clone());
        Ok(Response::Duties(duties))
    }
}

#[cfg(test)]
mod tests {
    use rsz_scenery::timetable::{Clock, StationName, Stop};

    use super::*;

    fn stop(name: &str, km: f32, departure: Option<(i32, f32)>) -> Stop {
        Stop {
            station: StationName {
                written: name.to_owned(),
                ..StationName::default()
            },
            km,
            departure: departure.map(|(hour, minute)| Clock { hour, minute }),
            ..Stop::default()
        }
    }

    #[test]
    fn a_timetable_gives_a_route() {
        let table = Timetable {
            train: "44213".to_owned(),
            category: "Os".to_owned(),
            stops: vec![
                stop("Paszki_Wielkie", 12.5, Some((14, 35.5))),
                stop("Brzezinka", 20.0, None),
                stop("Lipowiec  Główny", 31.0, None),
            ],
            ..Timetable::default()
        };
        let mut duty = Duty {
            departs: Some((9, 0)),
            ..Duty::default()
        };
        read(&mut duty, &table, "folder/os44213");
        assert_eq!(
            duty.route,
            Some(("Paszki Wielkie".to_owned(), "Lipowiec Główny".to_owned()))
        );
        assert_eq!(duty.departs, Some((14, 35)));
        assert_eq!(duty.distance, Some(18.5));
        assert_eq!(duty.number.as_deref(), Some("44213"));
    }

    #[test]
    fn the_kilometres_of_another_line_are_no_way() {
        let stops = [
            stop("A", 300.0, Some((10, 0.0))),
            stop("B", 304.0, Some((10, 4.0))),
            // here another line begins
            stop("C", 1.5, Some((10, 7.0))),
            stop("D", 9.5, Some((10, 13.0))),
        ];
        assert_eq!(distance(&stops), Some(12.0));
        assert_eq!(distance(&stops[..1]), None);
        assert_eq!(distance(&[]), None);
        assert_eq!(distance(&[stop("A", f32::NAN, None), stop("B", 2.0, None)]), None);
    }

    #[test]
    fn a_table_without_a_number_or_a_time_leaves_what_was_known() {
        let table = Timetable {
            train: "Rozklad2".to_owned(),
            stops: vec![stop("A", 1.0, Some((99, 0.0)))],
            ..Timetable::default()
        };
        let mut duty = Duty {
            departs: Some((9, 0)),
            ..Duty::default()
        };
        read(&mut duty, &table, "x\\rozklad2");
        assert_eq!(
            (duty.departs, duty.number.clone(), duty.distance),
            (Some((9, 0)), None, None)
        );
        read(&mut duty, &Timetable::default(), "none");
        assert_eq!(duty.route, Some(("A".to_owned(), "A".to_owned())));
    }

    #[test]
    fn times_which_are_none_are_left_out() {
        let at = |hour, minute| time(Clock { hour, minute });
        assert_eq!(at(23, 59.9), Some((23, 59)));
        assert_eq!(at(24, 0.0), None);
        assert_eq!(at(-1, 0.0), None);
        assert_eq!(at(3, f32::NAN), None);
        assert_eq!(at(3, 60.0), None);
    }
}
