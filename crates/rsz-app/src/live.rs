// SPDX-License-Identifier: MPL-2.0
//! The weather there is now at the place of a scenery, asked for on a thread of its own. Nothing goes out before the player agreed,
//! and then only the coordinates of the train in the scenery (or of who looks on), rounded to about a kilometre.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

use rsz_core::glam::DVec3;
use rsz_weather::georeference::Origin;
use rsz_weather::live::{Live, Request, Source, Status};
use rsz_weather::sky::Observer;
use rsz_weather::{Command, Place};

/// Seconds between two questions: the service has a new report every quarter of an hour.
const EVERY: f64 = 300.0;

/// Gets the answer to an address. It is called on a thread of its own.
pub type Service = Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

/// The service on the internet.
pub fn service() -> Service {
    Arc::new(|address| rsz_launcher_core::sessions::fetch(address).map_err(|failure| failure.to_string()))
}

/// Gets answers from the network.
struct Net {
    service: Service,
    answer: Option<Receiver<Result<String, String>>>,
}

impl Source for Net {
    fn ask(&mut self, request: Request) {
        let (sender, receiver) = channel();
        let service = Arc::clone(&self.service);
        let ask = move || {
            // the game may be over by then
            let _ = sender.send(service(&request.url()));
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
    /// The point 0, 0 of the scenery on the map.
    origin: Option<Origin>,
    since: Instant,
}

impl LiveWeather {
    /// Off, for a scenery which lies there, if it says where, with the answers of this service.
    pub fn new(place: Option<Place>, service: Service) -> Self {
        Self {
            live: Live::new(
                Net {
                    service,
                    answer: None,
                },
                EVERY,
            ),
            place: place.map(|place| Observer {
                latitude: place.latitude.into(),
                longitude: place.longitude.into(),
            }),
            origin: None,
            since: Instant::now(),
        }
    }

    /// Off, for a scenery with this point 0, 0 on the map: the weather is that of the place told last by [`Self::follow`].
    pub fn on(origin: Origin, service: Service) -> Self {
        Self {
            origin: Some(origin),
            ..Self::new(Some(origin.place(DVec3::ZERO).into()), service)
        }
    }

    /// Whether it may ask.
    pub fn is_on(&self) -> bool {
        *self.status() != Status::Off
    }

    /// Where the weather is asked for from now on: the vehicle driven, or the camera, in the world of the scenery \[m\].
    pub fn follow(&mut self, position: DVec3) {
        if let Some(origin) = self.origin.filter(|_| position.is_finite()) {
            self.place = Some(origin.place(position));
        }
    }

    /// Seconds between two questions, 60 to 300 (`weather.live.interval`).
    pub fn set_interval(&mut self, seconds: f64) {
        self.live.set_interval(seconds);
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
        let mut weather = LiveWeather::new(Some(HERE), Arc::new(|_| panic!("asked without leave")));
        for _ in 0..3 {
            assert_eq!(weather.poll(true), None);
        }
        assert_eq!(weather.status(), &Status::Off);
    }

    #[test]
    fn an_answer_changes_the_weather() {
        let mut weather = LiveWeather::new(
            Some(HERE),
            Arc::new(|address: &str| {
                assert!(address.contains("latitude=52.00&longitude=21.00"));
                let current = r#"{"temperature_2m":4.0,"relative_humidity_2m":90,"dew_point_2m":2.5,"weather_code":63,
                "cloud_cover":100,"cloud_cover_low":100,"cloud_cover_mid":0,"cloud_cover_high":0,"wind_speed_10m":6.0,
                "wind_direction_10m":270,"wind_gusts_10m":9.0,"visibility":6000,"snow_depth":0.0}"#;
                Ok(format!("{{\"current\":{current}}}"))
            }),
        );
        weather.allow(true);
        assert!(matches!(wait(&mut weather), Some(Command::Weather { .. })));
        assert!(matches!(weather.status(), Status::Report(_)));
    }

    #[test]
    fn the_weather_is_that_of_the_train() {
        let mut weather = LiveWeather::new(None, Arc::new(|address: &str| Err(address.to_owned())));
        weather.origin = Some(Origin {
            east: 500_000.0,
            north: 500_000.0,
        });
        let mut asked = |position| {
            weather.follow(position);
            weather.allow(false);
            weather.live = Live::new(
                Net {
                    service: Arc::new(|address: &str| Err(address.to_owned())),
                    answer: None,
                },
                EVERY,
            );
            weather.allow(true);
            assert_eq!(wait(&mut weather), None);
            let Status::Failed(address) = weather.status() else {
                panic!("nobody asked");
            };
            let place = address.split("latitude=").nth(1).unwrap();
            let (north, rest) = place.split_once("&longitude=").unwrap();
            let east = rest.split('&').next().unwrap();
            [north, east].map(|degrees| degrees.parse::<f64>().unwrap())
        };
        let start = asked(DVec3::ZERO);
        // the x of a scenery runs to the west: 50 km to the east and 40 km to the north
        let there = asked(DVec3::new(-50_000.0, 0.0, 40_000.0));
        assert!((there[0] - start[0] - 0.36).abs() < 0.02, "{start:?} {there:?}");
        assert!((there[1] - start[1] - 0.73).abs() < 0.03, "{start:?} {there:?}");
        // a place nobody has leaves it where it was
        assert_eq!(asked(DVec3::splat(f64::NAN)), there);
    }

    #[test]
    fn a_failure_is_told_and_a_place_is_needed() {
        let mut weather = LiveWeather::new(Some(HERE), Arc::new(|_| Err("no network".to_owned())));
        weather.allow(true);
        assert_eq!(wait(&mut weather), None);
        assert_eq!(weather.status(), &Status::Failed("no network".to_owned()));

        let mut nowhere = LiveWeather::new(None, Arc::new(|_| panic!("there is no place to ask for")));
        nowhere.allow(true);
        assert_eq!(nowhere.poll(true), None);
        assert_eq!(nowhere.status(), &Status::NoPlace);
    }
}
