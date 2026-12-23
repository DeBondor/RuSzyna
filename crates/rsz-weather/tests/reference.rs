// SPDX-License-Identifier: MPL-2.0
//! The weather against the C++ of the original, compiled as it is: a year of it in several climates, every weather of the
//! climate table, the map and the reports of the live weather.
//!
//! `reference/build.sh` makes the program and its results; `RSZ_WEATHER_REFERENCE` is the folder it left them in. A part of
//! a year is kept here in `reference/year.txt` and checked always.

use std::path::PathBuf;

use rsz_weather::{
    Choice, Command, Conditions, Date, Falling, Kind, Setup, Stations, World, climate, live, wind,
};

/// The step the year goes by \[s\].
const STEP: u32 = 60;

fn results(name: &str) -> Option<Vec<u8>> {
    let folder = PathBuf::from(std::env::var_os("RSZ_WEATHER_REFERENCE")?);
    Some(std::fs::read(folder.join(name)).unwrap_or_else(|error| panic!("{name}: {error}")))
}

fn numbers(bytes: &[u8]) -> impl Iterator<Item = f64> {
    bytes.as_chunks().0.iter().map(|&bytes| f64::from_le_bytes(bytes))
}

/// A row of named numbers.
#[derive(Default)]
struct Row {
    names: Vec<String>,
    values: Vec<f64>,
}

impl Row {
    fn add(&mut self, name: &str, value: impl Into<f64>) {
        self.names.push(name.to_owned());
        self.values.push(value.into());
    }

    fn all<T: Into<f64>>(&mut self, name: &str, values: impl IntoIterator<Item = T>) {
        for (index, value) in values.into_iter().enumerate() {
            self.add(&format!("{name}.{index}"), value);
        }
    }
}

fn add_conditions(row: &mut Row, weather: &Conditions) {
    for index in 0..4 {
        let layer = weather.clouds.get(index);
        let values = layer.map_or([0.0; 5], |l| {
            [
                1.0 + f32::from(l.genus as u8),
                l.coverage,
                l.base,
                l.top,
                l.density,
            ]
        });
        row.all(&format!("cloud{index}"), values);
    }
    row.add("visibility", weather.visibility);
    row.add("haze_height", weather.haze_height);
    row.add("groundfog_thickness", weather.groundfog_thickness);
    row.add("groundfog_visibility", weather.groundfog_visibility);
    row.add("fog_noise", weather.fog_noise);
    row.add("precipitation", weather.precipitation as u8);
    row.add("precipitation_intensity", weather.precipitation_intensity);
    row.add("cloud_wind_direction", weather.cloud_wind_direction);
    row.add("cloud_wind_speed", weather.cloud_wind_speed);
    row.all(
        "described_wind",
        [weather.wind.direction, weather.wind.speed, weather.wind.gust],
    );
    let air = [
        weather.temperature,
        weather.temperature_min,
        weather.temperature_max,
        weather.dew_point,
        weather.snow.depth,
    ];
    row.all("described_air", air.map(|value| value.unwrap_or(-999.0)));
    row.all(
        "described_snow",
        [weather.snow.drift, weather.snow.fresh, weather.snow.tracks],
    );
    row.add("seed", weather.seed);
}

fn falling_number(falling: Falling) -> u8 {
    match falling {
        Falling::Nothing => 0,
        Falling::Rain => 1,
        Falling::FreezingRain => 2,
        Falling::WetSnow => 3,
        Falling::Snow => 4,
    }
}

/// Everything the program of the original writes every hour, in its order.
fn row_of(world: &World, felt: rsz_core::glam::Vec2) -> Row {
    let mut row = Row::default();
    let view = world.view();
    row.add("temperature", world.temperature());
    row.add("overcast", world.overcast());
    row.add("fog_range", world.fog_range());
    row.add("visibility", view.conditions.visibility);
    row.add("humidity", world.humidity());
    row.add("wet_bulb", world.wet_bulb());
    row.add("dew_point", world.dew_point());
    row.add("falling", falling_number(world.falling()));
    row.all("wind_felt", felt.to_array());
    row.all("wind", view.wind.to_array());
    row.all("gusts", view.gusts.to_array());
    row.add(
        "gust",
        wind::gust((rsz_core::glam::DVec2::new(33.0, 71.0) - view.gusts).as_vec2()),
    );
    row.all("cloud_offset", view.cloud_offset.to_array());
    let snow = world.snow();
    row.add("snow_depth", snow.depth);
    row.add("snow_density", snow.density);
    row.add("snow_brought", snow.brought);
    row.add("snow_fresh", snow.fresh);
    row.add("snow_wetness", snow.wetness);
    row.add("snow_drift", snow.drift);
    row.all("drift_wind", snow.drift_wind.to_array());
    row.all("snow_moving", [snow.blowing, snow.falling, snow.plaster]);
    row.all("plaster_wind", snow.plaster_wind.to_array());
    row.all("wire_ice", snow.wire_ice);
    let rails = world.railhead();
    row.all("rails", [rails.water, rails.dirt, rails.ice, rails.leaves]);
    row.add("sun_height", view.sun.height);
    row.all("sun_direction", view.sun.direction.to_array());
    row.add("sun_intensity", view.sun.intensity);
    row.add("sidereal", view.sun.sidereal);
    let moon = &view.moon;
    row.add("moon_height", moon.height);
    row.all("moon_direction", moon.direction.to_array());
    row.add("moon_intensity", moon.intensity);
    row.add("moon_brightness", moon.brightness);
    row.add("moon_illumination", moon.illumination);
    row.add("moon_phase_angle", moon.phase_angle);
    row.add("moon_age", moon.age);
    row.add("moon_radius", moon.angular_radius);
    row.all("sky", view.dome.mean.to_array());
    row.all("horizon", view.dome.horizon.to_array());
    row.all("light_direction", view.light.direction.to_array());
    row.all("key", view.light.key.to_array());
    row.all("ambient", view.light.ambient.to_array());
    row.all("fog_colour", view.light.fog.to_array());
    row.add("level", view.light.level);
    let settings = rsz_dynamics::weather::Settings {
        enabled: true,
        ..Default::default()
    };
    row.add("friction", world.friction(&settings));
    add_conditions(&mut row, view.conditions);
    row
}

/// A year as the program of the original goes through it: another weather of the climate every six hours, coming within an
/// hour, and every fourth time the old overcast set by hand. `each` gets the row of every hour.
fn year(place: &str, seed: u64, days: u32, mut each: impl FnMut(u32, Row)) {
    let words = format!("{place} climate random elevation 100");
    let setup = Setup {
        seed,
        date: Date {
            year: 2023,
            month: 1,
            day: 1,
        },
        seconds: 0.0,
        section: words.split_whitespace().map(str::to_owned).collect(),
        full: true,
        choice: Choice::Scenery,
        ..Setup::default()
    };
    let (mut world, faults) = World::new(&setup, Stations::builtin());
    assert_eq!(faults, []);
    let per = 6 * 3600 / STEP;
    for n in 1..=days * 86400 / STEP {
        if n % per == 0 {
            let k = n / per;
            let command = if k % 4 == 3 {
                Command::Overcast((f64::from(k) * 0.37 % 2.0) as f32)
            } else {
                Command::Preset {
                    kind: None,
                    seconds: 3600.0,
                }
            };
            world.apply(&command).unwrap();
        }
        let felt = world.wind().vector();
        world.step(STEP.into());
        if n % (3600 / STEP) == 0 {
            each(n / (3600 / STEP), row_of(&world, felt));
        }
    }
}

/// How far a number may be from the one of the original. Most are the same to the bit.
fn allowed(name: &str, hour: u32) -> f64 {
    match name.split('.').next().unwrap_or(name) {
        // the original takes the height of the sun with the temperature of the step before
        "rails" | "friction" => 1e-5,
        // the powers and the arc cosines of the two libraries differ in the last bit
        "sky" | "horizon" | "key" | "ambient" | "fog_colour" | "level" => 1e-4,
        // on the fourth of May the original has its joke instead of the age of the moon
        "moon_age" if (123 * 24..124 * 24).contains(&hour) => 29.53,
        _ => 0.0,
    }
}

/// The difference of two numbers, the shorter way round where they go round.
fn difference(name: &str, ours: f64, theirs: f64) -> f64 {
    let off = (ours - theirs).abs();
    let round = match name.split('.').next() {
        Some("gusts") => 256.0,
        Some("cloud_offset") => 1_048_576.0,
        Some("sidereal") => 360.0,
        Some("moon_age") => 29.53,
        _ => return off,
    };
    off.min((round - off).abs())
}

/// The largest difference of each number, with its hour.
#[derive(Default)]
struct Worst(Vec<(String, f64, u32)>);

impl Worst {
    fn compare(&mut self, hour: u32, ours: &Row, theirs: &[f64]) {
        assert_eq!(ours.values.len(), theirs.len());
        if self.0.is_empty() {
            self.0 = ours.names.iter().map(|name| (name.clone(), 0.0, 0)).collect();
        }
        for ((name, worst, at), (&ours, &theirs)) in self.0.iter_mut().zip(ours.values.iter().zip(theirs)) {
            let off = difference(name, ours, theirs);
            assert!(
                off <= allowed(name, hour),
                "{name} in the hour {hour}: {ours}, expected {theirs}"
            );
            if off > *worst {
                (*worst, *at) = (off, hour);
            }
        }
    }
}

const PLACES: [&str; 6] = [
    "",
    "location 52.2 21",
    "location 49.3 19.95",
    "location 54.4 18.6",
    "location 51.1 17",
    "location 54.1 22.9",
];

#[test]
fn a_month_in_the_mountains() {
    let mut rows = include_str!("reference/year.txt").lines();
    year(PLACES[2], 9, 30, |hour, ours| {
        if !hour.is_multiple_of(30) {
            return;
        }
        let theirs: Vec<f64> = rows
            .next()
            .unwrap()
            .split(' ')
            .map(|word| word.parse().unwrap())
            .collect();
        assert_eq!(ours.values.len(), theirs.len());
        for (name, (&ours, &theirs)) in ours.names.iter().zip(ours.values.iter().zip(&theirs)) {
            // the numbers are written with nine digits
            let allowed = allowed(name, hour) + 1e-8 * theirs.abs();
            let off = difference(name, ours, theirs);
            assert!(
                off <= allowed,
                "{name} in the hour {hour}: {ours}, expected {theirs}"
            );
        }
    });
    assert_eq!(rows.next(), None);
}

#[test]
#[ignore = "needs the results of the C++ (tests/reference/build.sh)"]
fn a_year_in_six_climates() {
    let hours = 365 * 24;
    let compare = |(index, place): (usize, &str)| {
        let bytes = results(&format!("year{index}.bin"))?;
        let theirs: Vec<f64> = numbers(&bytes).collect();
        let width = theirs.len() / hours;
        let mut worst = Worst::default();
        year(place, 7 + index as u64, 365, |hour, ours| {
            let from = (hour as usize - 1) * width;
            worst.compare(hour, &ours, &theirs[from..from + width]);
        });
        Some(worst)
    };
    let all: Vec<Option<Worst>> = std::thread::scope(|scope| {
        let runs: Vec<_> = PLACES
            .into_iter()
            .enumerate()
            .map(|one| scope.spawn(move || compare(one)))
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    let Some(all) = all.into_iter().collect::<Option<Vec<Worst>>>() else {
        return;
    };
    let mut same = 0;
    for (index, (name, ..)) in all[0].0.iter().enumerate() {
        if all.iter().all(|worst| worst.0[index].1 == 0.0) {
            same += 1;
            continue;
        }
        let of = |worst: &Worst| format!("{:.1e} in {:4}", worst.0[index].1, worst.0[index].2);
        println!("{name:16} {}", all.iter().map(of).collect::<Vec<_>>().join("  "));
    }
    println!(
        "{same} of {} numbers are the same to the bit in {} hours",
        all[0].0.len(),
        hours * all.len()
    );
}

#[test]
#[ignore = "needs the results of the C++ (tests/reference/build.sh)"]
fn every_weather_of_the_climate_table() {
    let Some(bytes) = results("climate.bin") else {
        return;
    };
    let mut theirs = numbers(&bytes);
    let stations = Stations::builtin();
    let mut made = 0;
    let mut check = |what: &str, ours: &[f64]| {
        for (index, ours) in ours.iter().enumerate() {
            assert_eq!(Some(*ours), theirs.next(), "{what}, number {index}");
        }
    };
    for station in std::iter::once(stations.stand_in()).chain(stations.list()) {
        for month in 1..=12 {
            for kind in Kind::ALL {
                let what = format!("{} {month} {}", station.name, kind.name());
                check(&what, &[climate::weight(station, month, kind).into()]);
                for seed in [1, 77, 123_456] {
                    let mut row = Row::default();
                    add_conditions(&mut row, &climate::make(station, month, kind, seed));
                    check(&what, &row.values);
                    made += 1;
                }
            }
            for twentieth in 0..=20_u8 {
                let kind = climate::pick(station, month, f32::from(twentieth) / 20.0);
                let index = Kind::ALL.iter().position(|&one| one == kind).unwrap();
                check("the kind drawn", &[index as f64]);
            }
        }
    }
    assert_eq!(theirs.next(), None);
    println!(
        "{made} weathers of {} stations are the same to the bit",
        stations.list().len() + 1
    );
}

#[test]
#[ignore = "needs the results of the C++ (tests/reference/build.sh)"]
fn places_on_the_map() {
    let Some(bytes) = results("map.bin") else { return };
    let theirs: Vec<f64> = numbers(&bytes).collect();
    let mut worst = 0.0_f64;
    for &[east, north, latitude, longitude] in theirs.as_chunks().0 {
        let place = rsz_weather::georeference::to_degrees(east, north);
        worst = worst
            .max((place.latitude - latitude).abs())
            .max((place.longitude - longitude).abs());
    }
    println!("{} places, at most {worst:.1e} degrees apart", theirs.len() / 4);
    assert!(worst < 1e-12);
}

#[test]
#[ignore = "needs the results of the C++ (tests/reference/build.sh)"]
fn answers_of_the_live_weather() {
    let (Some(answers), Some(reports)) = (results("answers.txt"), results("reports.txt")) else {
        return;
    };
    let (answers, reports) = (
        String::from_utf8(answers).unwrap(),
        String::from_utf8(reports).unwrap(),
    );
    let (mut read, mut refused) = (0, 0);
    for (answer, report) in answers.lines().zip(reports.lines()) {
        let ours = match live::read(answer) {
            Ok(report) => {
                read += 1;
                let depth = report
                    .snow_depth
                    .map_or_else(|| "-".to_owned(), |depth| format!("{depth:.4}"));
                format!("{}|{depth}", report.metar)
            }
            Err(_) => {
                refused += 1;
                "refused".to_owned()
            }
        };
        assert_eq!(ours, report, "{answer}");
    }
    assert_eq!(read + refused, 20_000);
    println!("{read} answers read the same, {refused} refused as there");
}
