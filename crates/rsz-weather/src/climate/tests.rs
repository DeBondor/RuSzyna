// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_climate.cpp
use proptest::prelude::*;
use rsz_text::Diagnostics;

use super::*;
use crate::clouds::Genus;
use crate::conditions::{Conditions, Place, Precipitation};
use crate::num::testing::approx;
use crate::psychrometry::{Falling, falling_kind, relative_humidity, wet_bulb};

/// What falls at the mean temperature of the day of a weather.
fn falls(weather: &Conditions) -> Falling {
    let temperature = weather.temperature.unwrap();
    let rain = (weather.precipitation != Precipitation::Automatic)
        .then_some(weather.precipitation == Precipitation::Rain);
    let humidity = relative_humidity(temperature, weather.dew_point.unwrap());
    falling_kind(temperature, Some(wet_bulb(temperature, humidity)), rain)
}

fn middle() -> Station {
    normals::stand_in()
}

fn at(latitude: f32, longitude: f32) -> Place {
    Place { latitude, longitude }
}

#[test]
fn the_months_of_the_stand_in_are_those_of_the_middle_of_poland() {
    let station = middle();
    approx(station.months[0].temperature(), -1.45);
    approx(station.months[6].temperature(), 19.25);
    for rose in station.roses {
        approx(rose.iter().sum::<f32>(), 1.0);
    }
}

#[test]
fn every_month_has_its_kinds_of_weather() {
    let station = middle();
    for month in 1..=12 {
        assert!(weight(&station, month, Kind::Typical) > 0.0);
        assert!(weight(&station, month, Kind::Precipitation) > 0.0);
        // every number draws a kind which comes in the month
        for step in 0..=20_u8 {
            let kind = pick(&station, month, 0.05 * f32::from(step));
            assert!(weight(&station, month, kind) > 0.0, "{kind:?} in {month}");
        }
    }
    let weight = |month, kind| weight(&station, month, kind);
    assert!(weight(1, Kind::Blizzard) > 0.0);
    assert!(weight(1, Kind::Frost) > 0.0);
    assert_eq!(weight(1, Kind::Heat), 0.0);
    assert_eq!(weight(1, Kind::Storm), 0.0);
    assert_eq!(weight(7, Kind::Blizzard), 0.0);
    assert_eq!(weight(7, Kind::Frost), 0.0);
    assert!(weight(7, Kind::Storm) > weight(4, Kind::Storm));
    assert!(weight(10, Kind::Fog) > weight(6, Kind::Fog));
}

#[test]
fn a_january_blizzard_is_snow_in_a_gale_over_deep_drifting_snow() {
    let weather = make(&middle(), 1, Kind::Blizzard, 7);
    assert!(weather.temperature_max.unwrap() <= -2.0);
    assert!(weather.wind.described && weather.wind.speed >= 10.0);
    assert!(weather.wind.gust > weather.wind.speed);
    assert!(weather.precipitation_intensity > 0.5);
    assert_eq!(falls(&weather), Falling::Snow);
    assert!(weather.snow.depth.unwrap() > 0.1);
    assert!(weather.snow.drift > 0.5);
    assert!(weather.visibility < 1500.0);
}

#[test]
fn a_july_storm_is_a_hot_day_with_heavy_rain_and_gusts() {
    let weather = make(&middle(), 7, Kind::Storm, 3);
    assert!(weather.temperature_max.unwrap() > 22.0);
    assert!(
        weather
            .clouds
            .iter()
            .any(|layer| layer.genus == Genus::Cumulonimbus)
    );
    assert_eq!(falls(&weather), Falling::Rain);
    assert!(weather.wind.gust > 2.0 * weather.wind.speed);
    assert_eq!(weather.snow.depth, Some(0.0));
}

#[test]
fn what_falls_goes_by_the_temperatures_of_the_month() {
    assert!(falls(&make(&middle(), 1, Kind::Precipitation, 1)).is_snow());
    assert_eq!(falls(&make(&middle(), 5, Kind::Precipitation, 1)), Falling::Rain);
}

#[test]
fn a_frost_is_far_below_the_average_and_a_thaw_above_zero_over_old_snow() {
    let station = middle();
    let frost = make(&station, 1, Kind::Frost, 11);
    assert!(frost.temperature_min.unwrap() < station.months[0].temperature_min - 5.0);
    assert!(frost.snow.depth.unwrap() > 0.0);
    // from the east, give or take
    assert!((40.0..120.0).contains(&frost.wind.direction));
    let thaw = make(&station, 1, Kind::Thaw, 11);
    assert!(thaw.temperature_min.unwrap() >= 1.0);
    assert_eq!(thaw.snow.fresh, 0.0);
    assert_eq!(falls(&thaw), Falling::Rain);
}

#[test]
fn the_same_seed_makes_the_same_day() {
    let station = middle();
    let day = |seed| make(&station, 10, Kind::Typical, seed);
    assert_eq!(day(42), day(42));
    assert_ne!(day(42).temperature_min, day(43).temperature_min);
    // the wind of the typical days comes mostly from the west and the south-west, as the rose has it
    let westerly = (1..=400)
        .filter(|seed| (200.0..295.0).contains(&day(*seed).wind.direction))
        .count();
    assert!((121..280).contains(&westerly), "{westerly}");
}

#[test]
fn a_table_is_read_and_the_nearest_station_found() {
    let faults = Diagnostics::default();
    let table = Stations::parse(
        "# stations\n\
         station Suwalki 54.13 22.95 184\n\
         month 1 -6.5 -1.2 88 3.9 34 10 24 18 4 0 6.4\n\
         rose winter 0.05 0.05 0.1 0.15 0.15 0.2 0.2 0.1\n\
         station Wroclaw 51.10 16.88 120\n\
         month 1 -2.6 3.0 84 3.6 30 8 9 6 4 0 6.2\n\
         month 13 0 0 0 0 0 0 0 0 0 0 0\n",
        "stations.txt",
        &faults,
    )
    .unwrap();
    assert_eq!(table.list().len(), 2);
    let suwalki = table.nearest(at(53.8, 22.5), Stations::REACH);
    assert_eq!(suwalki.name, "Suwalki");
    approx(suwalki.months[0].temperature_min, -6.5);
    approx(suwalki.months[0].snow_days, 24.0);
    approx(suwalki.roses[0][5], 0.2);
    // the months a station leaves out are those of the one which stands in
    assert_eq!(suwalki.months[6], middle().months[6]);
    assert_eq!(table.nearest(at(51.2, 17.0), Stations::REACH).name, "Wroclaw");
    // far from every station
    assert_eq!(table.nearest(at(49.3, 22.5), 100.0).name, middle().name);
    // the row at fault is told with its place
    let faults = faults.take();
    assert_eq!(faults.len(), 1);
    assert_eq!(faults[0].at.line, 7);

    assert_eq!(
        Stations::parse("# nothing\n", "stations.txt", &Diagnostics::default()),
        None
    );
}

#[test]
fn the_stations_built_in_cover_poland() {
    let table = Stations::builtin();
    assert!(table.list().len() >= 50);
    let near = |latitude, longitude| table.nearest(at(latitude, longitude), Stations::REACH);
    assert_eq!(near(52.23, 21.01).name, "Warszawa-Okecie");
    assert_eq!(near(54.35, 18.65).name, "Gdansk-Port_Polnocny");
    assert_eq!(near(51.76, 19.46).name, "Lodz-Lublinek");
    // Karpacz lies under Sniezka, Kuznice under Kasprowy Wierch: the stations of the valleys
    assert_eq!(near(50.78, 15.74).name, "Jelenia_Gora");
    assert_eq!(near(49.27, 19.98).name, "Zakopane");
    // colder in the north-east than in the south-west in January
    assert!(near(54.1, 22.9).months[0].temperature() < near(51.1, 17.0).months[0].temperature() - 2.0);
    for month in table.list().iter().flat_map(|station| station.months) {
        assert!(month.temperature_min < month.temperature_max);
        assert!(month.humidity > 50.0 && month.humidity <= 100.0);
    }
}

#[test]
fn a_kind_goes_by_its_name() {
    for kind in Kind::ALL {
        assert_eq!(Kind::from_name(&kind.name().to_uppercase()), Some(kind));
    }
    assert_eq!(Kind::from_name("random"), None);
}

proptest! {
    #[test]
    fn garbage_makes_no_table_but_faults(text in "(station|month|rose|#|x|winter|-?[0-9]{1,9}|1e39|nan|\n| ){0,60}") {
        if let Some(table) = Stations::parse(&text, "x", &Diagnostics::default()) {
            for station in table.list() {
                for month in 1..=12 {
                    let mut weather = make(station, month, pick(station, month, 0.4), 3);
                    weather.normalize();
                }
            }
        }
    }
}
