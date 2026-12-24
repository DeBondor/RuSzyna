// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp (init_time), simulation/simulationtime.cpp (scenario_time::init), utilities/Globals.cpp (the settings a scenery may change)
//! The day, the hour and the weather a scenery begins with: what its `config` blocks and its `time` say, and what the player wants
//! over them. Whoever draws the scenery works it out with the same function.

use rsz_scenery::config::{Config, Day, Runtime, Setting};
use rsz_scenery::{Entry, Header, Item};
use rsz_weather::{Choice, Date, Setup, Stations};

/// A summer's day a scenery without a date begins on.
const USUAL_DAY: (u8, u8) = (6, 21);
const DAY: f64 = 86_400.0;

/// What the player wants over the settings of the scenery.
#[derive(Clone, Copy, Debug, Default)]
pub struct Asked<'a> {
    /// The number all chance follows from.
    pub seed: u64,
    /// Hour and minute.
    pub time: Option<(u8, u8)>,
    /// The day.
    pub date: Option<Date>,
    /// The weather.
    pub weather: Option<&'a Choice>,
    /// Degrees Celsius.
    pub temperature: Option<f32>,
    /// The day and the seconds since midnight on the clock of the player, for a scenery which plays today or now.
    pub now: Option<(Date, f64)>,
}

/// What a scenery begins with.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    /// The day, the time and the weather.
    pub weather: Setup,
    /// The scenery begins so many hours later than its `time` says: its timetables and its launchers go along
    /// (`ScenarioTimeOffset`).
    pub hours_later: f32,
}

/// The settings of the `config` blocks of a scenery which matter here. The last one of a kind counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// `movelight`, `scenario.date`: the day.
    pub day: Option<Day>,
    /// `scenario.time.current`: it begins at the time of the player's clock.
    pub by_clock: bool,
    /// `scenario.time.override`: the hour it begins at.
    pub hour: Option<f32>,
    /// `scenario.time.offset`: it begins so many hours later.
    pub later: f32,
    /// `scenario.weather.temperature`.
    pub temperature: Option<f32>,
    /// `latitude`.
    pub latitude: Option<f32>,
    /// `friction`: what the friction of the rails is multiplied by.
    pub friction: Option<f32>,
    /// `pause`: it waits for the player.
    pub paused: bool,
    /// `hiddenevents`: a track sets off the events named after it.
    pub by_track_name: Option<bool>,
    /// The scripts of screens it does without.
    pub without: Vec<Runtime>,
}

impl Settings {
    /// Reads those of a scenery.
    pub fn read(entries: &[Entry]) -> Self {
        let mut found = Self::default();
        for entry in entries {
            let Item::Config(words) = &entry.item else {
                continue;
            };
            for setting in Config::read(words).settings {
                match setting {
                    Setting::Day(day) => found.day = Some(day),
                    Setting::StartHour(hour) => found.hour = Some(hour),
                    Setting::HoursLater(hours) => found.later = hours,
                    Setting::ClockTime(on) => found.by_clock = on,
                    Setting::Temperature(degrees) => found.temperature = Some(degrees),
                    Setting::Latitude(latitude) => found.latitude = Some(latitude),
                    Setting::Friction(friction) => found.friction = Some(friction),
                    Setting::Paused => found.paused = true,
                    Setting::EventsByTrackName(on) => found.by_track_name = Some(on),
                    Setting::Without(runtime) => {
                        if !found.without.contains(&runtime) {
                            found.without.push(runtime);
                        }
                    }
                    // the linker of the events sees to it, for it counts from its place in the text on
                    Setting::JoinRepeatedEvents(_) => {}
                }
            }
        }
        found
    }

    /// The day, the hour and the weather. Another hour than that of the scenery moves its timetables with it.
    pub fn start(&self, asked: &Asked<'_>, header: &Header, entries: &[Entry]) -> Start {
        let mut setup = Setup {
            seed: asked.seed,
            place: header.georeference.and_then(Setup::place_of),
            ..Setup::default()
        };
        if let Some(latitude) = self.latitude {
            // the height of the sun goes by it
            setup.observer.latitude = latitude.into();
        }
        let usual = Date {
            month: USUAL_DAY.0,
            day: USUAL_DAY.1,
            ..setup.date
        };
        let of_scenery = self.day.and_then(|day| match day {
            Day::OfYear(day) => Some(Date::of_year_day(setup.date.year, day)),
            Day::Today => asked.now.map(|(date, _)| date),
        });
        setup.date = asked.date.or(of_scenery).unwrap_or(usual);
        setup.take_scenery(entries.iter().map(|entry| &entry.item));

        // whole minutes, as the original counts it
        let minutes = (setup.seconds / 60.0).floor();
        let by_clock = asked.now.filter(|_| self.by_clock);
        let wanted = match (asked.time, by_clock, self.hour) {
            (Some((hour, minute)), ..) => Some(f64::from(hour % 24) * 60.0 + f64::from(minute % 60)),
            (None, Some((_, seconds)), _) => Some((seconds / 60.0).floor()),
            (None, None, Some(hour)) => Some((f64::from(hour) * 60.0).floor()),
            (None, None, None) => None,
        };
        let later = wanted.map_or((f64::from(self.later) * 60.0).trunc(), |wanted| wanted - minutes);
        if later != 0.0 {
            setup.seconds = ((minutes + later) * 60.0).rem_euclid(DAY);
        }

        if let Some(choice) = asked.weather {
            setup.choice = choice.clone();
        }
        // the temperature of a scenery without any is the usual one of its month
        let month = usize::from(setup.date.month.clamp(1, 12)) - 1;
        let usual = Stations::builtin().at(setup.place).months[month].temperature();
        setup.temperature = asked.temperature.or(self.temperature).unwrap_or(usual);
        // heights of clouds and fog count from the ground at the place the scenery begins at
        let camera = entries.iter().find_map(|entry| match &entry.item {
            Item::Camera(camera) => Some(camera.position.y as f32 - 3.0),
            _ => None,
        });
        setup.ground = camera.unwrap_or(0.0);
        Start {
            weather: setup,
            hours_later: (later / 60.0) as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_scenery::Scenery;
    use rsz_text::{Diagnostics, MemoryFiles};

    use super::*;

    /// The entries of a text.
    fn entries(text: &str) -> Vec<Entry> {
        let mut files = MemoryFiles::default();
        files.insert("scenery/test.scn", text);
        Scenery::read(
            &files,
            "test.scn",
            &rsz_scenery::Options::default(),
            &Diagnostics::default(),
        )
        .expect("it can be read")
        .entries
    }

    fn start(text: &str, asked: &Asked<'_>) -> Start {
        let entries = entries(text);
        Settings::read(&entries).start(asked, &Header::default(), &entries)
    }

    const TEN: &str = "time 10:20 4:00 20:00 endtime ";

    #[test]
    fn the_day_and_the_temperature_of_a_scenery_count() {
        let text = format!("config movelight 15 scenario.weather.temperature -7 endconfig {TEN}");
        let weather = start(&text, &Asked::default()).weather;
        assert_eq!((weather.date.month, weather.date.day), (1, 15));
        assert_eq!(weather.temperature, -7.0);
        assert_eq!(weather.seconds, 37_200.0);
        let asked = Asked {
            date: Some(Date {
                year: 2026,
                month: 5,
                day: 3,
            }),
            temperature: Some(21.0),
            ..Asked::default()
        };
        let weather = start(&text, &asked).weather;
        assert_eq!(
            (weather.date.month, weather.temperature),
            (5, 21.0),
            "the player comes first"
        );
        assert_eq!(start(TEN, &Asked::default()).weather.date.month, USUAL_DAY.0);
    }

    #[test]
    fn a_scenery_may_play_today_and_now() {
        let now = Asked {
            now: Some((
                Date {
                    year: 2026,
                    month: 12,
                    day: 24,
                },
                72_345.0,
            )),
            ..Asked::default()
        };
        let text =
            format!("config movelight 0 scenario.time.current yes scenario.time.override 5 endconfig {TEN}");
        let begun = start(&text, &now);
        assert_eq!((begun.weather.date.month, begun.weather.date.day), (12, 24));
        assert_eq!(begun.weather.seconds, 72_300.0);
        assert!((begun.hours_later - 9.75).abs() < 1e-3, "{}", begun.hours_later);
        // where nobody knows the clock the hour of the scenery counts
        assert_eq!(start(&text, &Asked::default()).weather.seconds, 18_000.0);
    }

    #[test]
    fn another_hour_moves_the_timetables_along() {
        for (config, asked, hour, later) in [
            ("scenario.time.override 12", None, 12.0, 100.0),
            (
                "scenario.time.override 6:30 scenario.time.offset 3",
                None,
                6.5,
                -230.0,
            ),
            ("scenario.time.offset -2", None, 8.0 + 20.0 / 60.0, -120.0),
            ("scenario.time.offset 15", None, 1.0 + 20.0 / 60.0, 900.0),
            (
                "scenario.time.override 12",
                Some((10, 20)),
                10.0 + 20.0 / 60.0,
                0.0,
            ),
            ("friction 1", Some((23, 0)), 23.0, 760.0),
        ] {
            let asked = Asked {
                time: asked,
                ..Asked::default()
            };
            let begun = start(&format!("config {config} endconfig {TEN}"), &asked);
            assert!((begun.weather.seconds / 3600.0 - hour).abs() < 1e-6, "{config}");
            assert!(
                (f64::from(begun.hours_later) * 60.0 - later).abs() < 1e-3,
                "{config}"
            );
        }
    }

    #[test]
    fn a_scenery_can_do_without_scripts_of_screens() {
        let text =
            "config python.enabled no python.enabled no wasm.enabled no friction 0.4 pause yes endconfig ";
        let settings = Settings::read(&entries(text));
        assert_eq!(settings.without, [Runtime::Python, Runtime::Wasm]);
        assert_eq!((settings.friction, settings.paused), (Some(0.4), true));
    }
}
