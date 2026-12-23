// SPDX-License-Identifier: MPL-2.0
//! The weather there is now at the place of a scenery, asked for on a thread of its own. Nothing goes out before the player agreed,
//! and then only the coordinates of the scenery, rounded to about a kilometre.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

use rsz_weather::live::{Live, Request, Source, Status};
use rsz_weather::sky::Observer;
use rsz_weather::{Command, Place};

/// Seconds between two questions: the service has a new report every quarter of an hour.
const EVERY: f64 = 300.0;

type Fetch = fn(&str) -> Result<String, String>;

/// Gets answers from the network.
struct Net {
    fetch: Fetch,
    answer: Option<Receiver<Result<String, String>>>,
}

impl Source for Net {
    fn ask(&mut self, request: Request) {
        let (sender, receiver) = channel();
        let fetch = self.fetch;
        let ask = move || {
            // the game may be over by then
            let _ = sender.send(fetch(&request.url()));
        };
        self.answer = Some(receiver);
        if let Err(error) = std::thread::Builder::new()
            .name("rsz-live-weather".into())
            .spawn(ask)
        {
            tracing::warn!(%error, "no thread for the live weather");
        }
    }

    fn take(&mut self) -> Option<Result<String, String>> {
        let answer = match self.answer.as_ref()?.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("nobody asked".to_owned()),
        };
        self.answer = None;
        Some(answer)
    }
}

/// The live weather of a scenery.
pub struct LiveWeather {
    live: Live<Net>,
    place: Option<Observer>,
    since: Instant,
}

impl LiveWeather {
    /// Off, for a scenery which lies there, if it says where.
    pub fn new(place: Option<Place>) -> Self {
        Self::with(place, |address| {
            rsz_launcher_core::sessions::fetch(address).map_err(|failure| failure.to_string())
        })
    }

    fn with(place: Option<Place>, fetch: Fetch) -> Self {
        Self {
            live: Live::new(Net { fetch, answer: None }, EVERY),
            place: place.map(|place| Observer {
                latitude: place.latitude.into(),
                longitude: place.longitude.into(),
            }),
            since: Instant::now(),
        }
    }

    /// The player agreed, or takes it back.
    pub fn allow(&mut self, allowed: bool) {
        self.live.allow(allowed);
    }

    /// What it is doing.
    pub fn status(&self) -> &Status {
        self.live.status()
    }

    /// Once for every picture. Gives what changes the weather when a report came.
    pub fn poll(&mut self, runs: bool) -> Option<Command> {
        self.live
            .poll(self.since.elapsed().as_secs_f64(), runs, self.place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Place = Place {
        latitude: 52.0,
        longitude: 21.0,
    };

    fn wait(weather: &mut LiveWeather) -> Option<Command> {
        for _ in 0..500 {
            if let Some(command) = weather.poll(true) {
                return Some(command);
            }
            if matches!(weather.status(), Status::Failed(_)) {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }

    #[test]
    fn nothing_is_asked_without_leave() {
        let mut weather = LiveWeather::with(Some(HERE), |_| panic!("asked without leave"));
        for _ in 0..3 {
            assert_eq!(weather.poll(true), None);
        }
        assert_eq!(weather.status(), &Status::Off);
    }

    #[test]
    fn an_answer_changes_the_weather() {
        let mut weather = LiveWeather::with(Some(HERE), |address| {
            assert!(address.contains("latitude=52.00&longitude=21.00"));
            let current = r#"{"temperature_2m":4.0,"relative_humidity_2m":90,"dew_point_2m":2.5,"weather_code":63,
                "cloud_cover":100,"cloud_cover_low":100,"cloud_cover_mid":0,"cloud_cover_high":0,"wind_speed_10m":6.0,
                "wind_direction_10m":270,"wind_gusts_10m":9.0,"visibility":6000,"snow_depth":0.0}"#;
            Ok(format!("{{\"current\":{current}}}"))
        });
        weather.allow(true);
        assert!(matches!(wait(&mut weather), Some(Command::Weather { .. })));
        assert!(matches!(weather.status(), Status::Report(_)));
    }

    #[test]
    fn a_failure_is_told_and_a_place_is_needed() {
        let mut weather = LiveWeather::with(Some(HERE), |_| Err("no network".to_owned()));
        weather.allow(true);
        assert_eq!(wait(&mut weather), None);
        assert_eq!(weather.status(), &Status::Failed("no network".to_owned()));

        let mut nowhere = LiveWeather::with(None, |_| panic!("there is no place to ask for"));
        nowhere.allow(true);
        assert_eq!(nowhere.poll(true), None);
        assert_eq!(nowhere.status(), &Status::NoPlace);
    }
}
