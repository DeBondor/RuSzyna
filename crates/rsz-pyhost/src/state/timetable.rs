// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/mtable.cpp
//! The timetable as the scripts get it, those of the cabs and those of the signs.

use rsz_scenery::timetable::Clock;

use super::Journey;
use crate::values::Values;

/// Adds the names of the timetable (`trainnumber`, `train_stationto`, `train_station1_name`…).
pub fn set_timetable(values: &mut Values, journey: &Journey) {
    let table = &journey.timetable;
    for (name, text) in [
        ("trainnumber", &table.train),
        ("traincategory", &table.category),
        ("trainname", &table.label),
        ("train_enginetype", &table.engine),
        ("train_stationfrom", &table.from.ascii),
        ("train_stationto", &table.to.ascii),
    ] {
        values.set(name, text.as_str());
    }
    values.set("train_brakingmassratio", table.brake_percent);
    values.set("train_engineload", table.load);
    let count = |number: usize| i32::try_from(number).unwrap_or(i32::MAX);
    values.set("train_stationindex", count(journey.stop));
    values.set("train_stationcount", count(table.stops.len()));
    values.set("train_stationstart", count(journey.first_shown));
    for (index, stop) in table.stops.iter().enumerate() {
        let label = format!("train_station{}_", index + 1);
        // the original has -1 for a time there is none of
        let time = |clock: Option<Clock>| clock.map_or((-1, -1.0), |clock| (clock.hour, clock.minute));
        let (arrival, departure) = (time(stop.arrival), time(stop.departure));
        values.set(format!("{label}name"), stop.station.ascii.as_str());
        values.set(
            format!("{label}fclt"),
            rsz_scenery::timetable::station_ascii(&stop.ware),
        );
        values.set(format!("{label}lctn"), stop.km);
        values.set(format!("{label}vmax"), stop.speed.unwrap_or(-1.0));
        values.set(format!("{label}ah"), arrival.0);
        values.set(format!("{label}am"), arrival.1);
        values.set(format!("{label}dh"), departure.0);
        values.set(format!("{label}dm"), departure.1);
        values.set(format!("{label}tracks"), stop.tracks);
    }
}
