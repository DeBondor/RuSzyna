// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_weatherphysics.cpp, tests/unit/test_weather_off.cpp

use std::cell::RefCell;
use std::rc::Rc;

use proptest::prelude::*;

use super::*;
use crate::sky::Observer;

/// Made by hand of the fields which are read: a freezing rain in the night.
const FREEZING: &str = r#"{"latitude":52.2,"longitude":21.0,"current":{"time":"2026-11-19T22:00","interval":900,
    "temperature_2m":-2.4,"relative_humidity_2m":93,"dew_point_2m":-3.3,"weather_code":66,"cloud_cover":100,
    "cloud_cover_low":100,"cloud_cover_mid":40,"cloud_cover_high":0,"wind_speed_10m":6.2,"wind_direction_10m":274,
    "wind_gusts_10m":13.0,"visibility":2400,"snow_depth":0.05}}"#;

#[test]
fn an_answer_is_read_into_a_report() {
    // the wind from 270 at 6 m/s gusting 13, the view 2.4 km, a light freezing rain, a low overcast with a base the spread
    // of the temperature and the dew point gives, the middle clouds scattered, both temperatures below zero
    let report = read(FREEZING).unwrap();
    assert_eq!(report.metar, "27006G13MPS 2400 -FZRA OVC004 SCT115 M02/M03");
    assert_eq!(report.snow_depth, Some(0.05));
}

#[test]
fn a_clear_night_and_a_storm() {
    let clear = read(
        r#"{"current":{"temperature_2m":4.0,"dew_point_2m":1.0,"weather_code":0,"cloud_cover":0,"cloud_cover_low":0,
        "cloud_cover_mid":0,"cloud_cover_high":0,"wind_speed_10m":0.2,"wind_direction_10m":0,"wind_gusts_10m":1.0,
        "visibility":24000}}"#,
    );
    assert_eq!(
        clear,
        Ok(Report {
            metar: "00000MPS 9999 NSC 04/01".to_owned(),
            snow_depth: None
        })
    );
    let storm = read(
        r#"{"current":{"temperature_2m":24.0,"dew_point_2m":18.0,"weather_code":95,"cloud_cover_low":70,
        "wind_speed_10m":9.0,"wind_direction_10m":225,"wind_gusts_10m":21.0,"visibility":6000}}"#,
    )
    .unwrap();
    assert!(
        storm.metar.contains("TSRA") && storm.metar.contains("CB"),
        "{}",
        storm.metar
    );
}

#[test]
fn an_answer_without_a_weather_says_why() {
    let refused = read(r#"{"error":true,"reason":"Latitude must be in range of -90 to 90°."}"#);
    assert_eq!(
        refused,
        Err(AnswerError::Refused(
            "Latitude must be in range of -90 to 90°.".to_owned()
        ))
    );
    for text in ["", "<html>", "[]", "7", "{\"current\":"] {
        assert_eq!(read(text), Err(AnswerError::NotJson), "{text}");
    }
    assert_eq!(read("{}"), Err(AnswerError::Missing("current")));
    assert_eq!(read(r#"{"current":[]}"#), Err(AnswerError::Missing("current")));
    assert_eq!(
        read(r#"{"current":{"dew_point_2m":1}}"#),
        Err(AnswerError::Missing("temperature_2m"))
    );
    let long = " ".repeat(LONGEST_ANSWER + 1);
    assert_eq!(read(&long), Err(AnswerError::TooLong(long.len())));
    // deeper than any reader should follow
    assert_eq!(read(&"[".repeat(100_000)), Err(AnswerError::NotJson));
}

#[test]
fn absurd_numbers_are_kept_within_what_the_weather_can_be() {
    let report = read(
        r#"{"current":{"temperature_2m":1e300,"dew_point_2m":-1e300,"weather_code":1e300,"cloud_cover":0,
        "wind_speed_10m":1e300,"wind_direction_10m":1e300,"wind_gusts_10m":-1e300,"visibility":1e300,"snow_depth":1e300}}"#,
    )
    .unwrap();
    assert!(report.metar.starts_with("36075MPS 9999 "), "{}", report.metar);
    assert!(report.metar.ends_with(" 60/M90"), "{}", report.metar);
    assert_eq!(report.snow_depth, Some(10.0));
    // a negative wind is none
    let calm = read(
        r#"{"current":{"temperature_2m":4.0,"dew_point_2m":1.0,"weather_code":-7,"wind_speed_10m":-30.0,
        "wind_direction_10m":-90.0,"wind_gusts_10m":2.0,"visibility":24000,"snow_depth":-1.0}}"#,
    )
    .unwrap();
    assert!(calm.metar.starts_with("00000MPS 9999 "), "{}", calm.metar);
    assert_eq!(calm.snow_depth, Some(0.0));
}

#[test]
fn a_request_tells_nothing_but_a_rounded_place() {
    let request = Request::new(52.229_675_6, 21.012_228_7).unwrap();
    assert_eq!(request.place(), (52.23, 21.01));
    assert_eq!(
        request.url(),
        "https://api.open-meteo.com/v1/forecast?latitude=52.23&longitude=21.01&current=temperature_2m,\
         relative_humidity_2m,dew_point_2m,weather_code,cloud_cover,cloud_cover_low,cloud_cover_mid,cloud_cover_high,\
         wind_speed_10m,wind_direction_10m,wind_gusts_10m,visibility,snow_depth&wind_speed_unit=ms"
    );
    let near_zero = Request::new(-0.001, -0.001).unwrap();
    assert!(
        near_zero.url().contains("latitude=0.00&longitude=0.00&"),
        "{}",
        near_zero.url()
    );
    for (latitude, longitude) in [(90.1, 0.0), (0.0, -180.1), (f64::NAN, 0.0), (0.0, f64::INFINITY)] {
        assert_eq!(Request::new(latitude, longitude), None);
    }
    assert_eq!(
        Request::at(Place {
            latitude: 50.0,
            longitude: 20.0
        }),
        Request::new(50.0, 20.0)
    );
}

#[test]
fn questions_are_a_minute_to_five_apart() {
    let mut schedule = Schedule::default();
    // the first at once
    assert!(schedule.due(0.0));
    schedule.asked(10.0, 300.0);
    assert!(!schedule.due(10.0) && !schedule.due(309.9) && schedule.due(310.0));
    schedule.asked(1000.0, 5.0);
    assert!(!schedule.due(1059.9) && schedule.due(1060.0));
    schedule.asked(2000.0, 5000.0);
    assert!(!schedule.due(2299.9) && schedule.due(2300.0));
    // a failed one: again in a minute, not sooner
    schedule.asked(3000.0, 300.0);
    schedule.failed(3002.0);
    assert!(!schedule.due(3061.9) && schedule.due(3062.0));
    // and not later than the next one was due anyway
    schedule.asked(4000.0, 60.0);
    schedule.failed(4030.0);
    assert!(schedule.due(4060.0));
    // no interval at all is the shortest one
    schedule.asked(5000.0, f64::NAN);
    assert!(!schedule.due(5059.9) && schedule.due(5060.0));
}

/// The questions, and the answer waiting.
type Exchange = (Vec<Request>, Option<Result<String, String>>);

/// A network which only remembers.
#[derive(Clone, Debug, Default)]
struct Wire(Rc<RefCell<Exchange>>);

impl Wire {
    fn asked(&self) -> usize {
        self.0.borrow().0.len()
    }

    fn answer(&self, answer: Result<&str, &str>) {
        self.0.borrow_mut().1 = Some(answer.map(str::to_owned).map_err(str::to_owned));
    }
}

impl Source for Wire {
    fn ask(&mut self, request: Request) {
        self.0.borrow_mut().0.push(request);
    }

    fn take(&mut self) -> Option<Result<String, String>> {
        self.0.borrow_mut().1.take()
    }
}

const HERE: Option<Observer> = Some(Observer {
    latitude: 52.229_675_6,
    longitude: 21.012_228_7,
});

#[test]
fn nothing_is_asked_until_the_player_agrees() {
    let wire = Wire::default();
    let mut live = Live::new(wire.clone(), 300.0);
    assert_eq!(live.status(), &Status::Off);
    for second in 0..10_000 {
        assert_eq!(live.poll(second.into(), true, HERE), None);
    }
    assert_eq!(wire.asked(), 0);

    live.allow(true);
    // nor in a pause, nor off the map
    assert_eq!(live.poll(10_000.0, false, HERE), None);
    assert_eq!((wire.asked(), live.status()), (0, &Status::Waiting));
    assert_eq!(live.poll(10_001.0, true, None), None);
    assert_eq!((wire.asked(), live.status()), (0, &Status::NoPlace));
    assert_eq!(live.poll(10_002.0, true, HERE), None);
    assert_eq!(wire.asked(), 1);

    // an answer which comes after the player took it back is thrown away
    live.allow(false);
    wire.answer(Ok(FREEZING));
    assert_eq!(live.poll(10_003.0, true, HERE), None);
    assert_eq!(live.status(), &Status::Off);
    assert_eq!(live.poll(20_000.0, true, HERE), None);
    assert_eq!(wire.asked(), 1);
}

#[test]
fn the_first_report_comes_at_once_and_the_next_ones_slowly() {
    let wire = Wire::default();
    let mut live = Live::new(wire.clone(), 300.0);
    live.allow(true);
    live.poll(0.0, true, HERE);
    // one question at a time, however long it takes
    live.poll(1000.0, true, HERE);
    assert_eq!(wire.asked(), 1);
    assert_eq!(wire.0.borrow().0[0].place(), (52.23, 21.01));

    wire.answer(Err("no network"));
    assert_eq!(live.poll(1001.0, true, HERE), None);
    assert_eq!(live.status(), &Status::Failed("no network".to_owned()));
    // it was due again already
    assert_eq!(wire.asked(), 2);
    wire.answer(Ok(FREEZING));
    let Some(Command::Weather {
        conditions,
        seconds,
        keep_place,
    }) = live.poll(1002.0, true, HERE)
    else {
        panic!("no command: {:?}", live.status());
    };
    assert_eq!(
        (seconds, keep_place, conditions.snow.depth),
        (0.0, true, Some(0.05))
    );
    assert_eq!(conditions.temperature, Some(-2.0));
    assert_eq!(
        live.status(),
        &Status::Report("27006G13MPS 2400 -FZRA OVC004 SCT115 M02/M03".to_owned())
    );

    assert_eq!(live.poll(1300.0, true, HERE), None);
    assert_eq!(wire.asked(), 2);
    live.poll(1301.0, true, HERE);
    assert_eq!(wire.asked(), 3);
    wire.answer(Ok(FREEZING));
    let Some(Command::Weather {
        conditions, seconds, ..
    }) = live.poll(1302.0, true, HERE)
    else {
        panic!("no command: {:?}", live.status());
    };
    assert_eq!((seconds, conditions.snow.depth), (120.0, None));

    // a broken answer is asked again in a minute
    live.poll(1601.0, true, HERE);
    wire.answer(Ok("<html>"));
    assert_eq!(live.poll(1602.0, true, HERE), None);
    assert!(matches!(live.status(), Status::Failed(_)));
    live.poll(1661.0, true, HERE);
    assert_eq!(wire.asked(), 4);
    live.poll(1662.0, true, HERE);
    assert_eq!(wire.asked(), 5);
}

proptest! {
    #[test]
    fn any_text_is_no_trouble(text in ".*") {
        let _ = read(&text);
    }

    #[test]
    fn any_numbers_make_a_report_which_is_read(
        numbers in proptest::collection::vec(proptest::option::weighted(0.9, any::<f64>()), 12),
        air in any::<f64>(),
    ) {
        let names = ["dew_point_2m", "relative_humidity_2m", "weather_code", "cloud_cover", "cloud_cover_low",
            "cloud_cover_mid", "cloud_cover_high", "wind_speed_10m", "wind_direction_10m", "wind_gusts_10m", "visibility",
            "snow_depth"];
        let mut current = serde_json::Map::new();
        current.insert("temperature_2m".to_owned(), if air.is_finite() { air } else { 1.0 }.into());
        for (name, number) in names.into_iter().zip(numbers) {
            current.insert(name.to_owned(), number.into());
        }
        let report = read(&serde_json::json!({ "current": current }).to_string()).unwrap();
        let Some(Command::Weather { conditions, .. }) = command(&report, true) else {
            return Err(TestCaseError::fail(report.metar));
        };
        prop_assert!(conditions.is_sound(), "{} {conditions:?}", report.metar);
    }
}
