// SPDX-License-Identifier: MPL-2.0
//! What each entry of a section does. The thousands of drawn sections of the original are read in the tests of the world.

use proptest::prelude::*;
use rsz_core::Rng;

use super::*;
use crate::num::testing::approx;

fn with<T>(run: impl FnOnce(&mut Surroundings) -> T) -> T {
    let (stations, mut draws) = (Stations::builtin(), Rng::named(1, "test"));
    run(&mut Surroundings {
        temperature: 15.0,
        month: 1,
        place: None,
        stations: &stations,
        full: true,
        draws: &mut draws,
    })
}

fn read_words(text: &str) -> (Conditions, Extras) {
    let section: Vec<&str> = text.split_ascii_whitespace().collect();
    let mut weather = Conditions::default();
    let extras = with(|surroundings| read(&section, surroundings, &mut weather));
    (weather, extras)
}

#[test]
fn the_entries_say_what_they_say() {
    let (weather, extras) = read_words(
        "visibility 4000 haze 500 groundfog 20 150 fognoise 0.8 clouds Sc BKN 600 1100 0.7 clouds cirrus 2 \
         cloudwind 200 12 precipitation snow 0.4 temperaturerange 3 -5 dewpoint -6 seed 9 \
         snowcover 0.3 0.8 0.9 1 elevation 212.5 transition 90 location 50.06 19.94",
    );
    assert_eq!(
        extras,
        Extras {
            elevation: Some(212.5),
            transition: Some(90.0),
            faults: vec![]
        }
    );
    assert_eq!(
        (weather.visibility, weather.haze_height, weather.fog_noise),
        (4000.0, 500.0, 0.8)
    );
    assert_eq!(
        (weather.groundfog_thickness, weather.groundfog_visibility),
        (20.0, 150.0)
    );
    let [low, high] = &weather.clouds[..] else {
        panic!("{:?}", weather.clouds)
    };
    assert_eq!(
        (low.genus, low.coverage, low.base, low.top, low.density),
        (Genus::Stratocumulus, 0.75, 600.0, 1100.0, 0.7)
    );
    assert_eq!((high.genus, high.coverage), (Genus::Cirrus, 0.25));
    assert_eq!(
        (weather.precipitation, weather.precipitation_intensity),
        (Precipitation::Snow, 0.4)
    );
    assert_eq!(
        (weather.temperature_min, weather.temperature_max),
        (Some(-5.0), Some(3.0))
    );
    assert_eq!(
        (weather.temperature, weather.dew_point, weather.seed),
        (Some(-1.0), Some(-6.0), 9)
    );
    assert_eq!((weather.snow.depth, weather.snow.drift), (Some(0.3), 0.8));
    assert_eq!((weather.snow.fresh, weather.snow.tracks), (0.9, 1.0));
    assert_eq!(
        weather.place,
        Some(Place {
            latitude: 50.06,
            longitude: 19.94
        })
    );
}

#[test]
fn a_wind_and_a_humidity_are_worked_out() {
    let (weather, _) = read_words("wind 250 8 14 temperature 10 humidity 100");
    assert!(weather.wind.described);
    assert_eq!(
        (weather.cloud_wind_direction, weather.cloud_wind_speed),
        (250.0, 12.0)
    );
    approx(weather.dew_point.unwrap(), 10.0);
}

#[test]
fn a_word_nobody_knows_is_told_and_passed_over() {
    let (weather, extras) = read_words("visibility 4000 sunny clouds fluffy haze 300");
    assert_eq!((weather.visibility, weather.haze_height), (4000.0, 300.0));
    let told: Vec<String> = extras.faults.iter().map(ToString::to_string).collect();
    assert_eq!(
        told,
        [
            "word 3: expected an entry of the weather, found \"sunny\"",
            "word 5: expected a genus of clouds, found \"fluffy\"",
        ]
    );
}

#[test]
fn a_climate_replaces_all_but_the_place() {
    let (weather, extras) = read_words("location 49.3 19.95 visibility 100 seed 5 climate blizzard");
    assert!(extras.faults.is_empty());
    assert_eq!(weather.place.unwrap().latitude, 49.3);
    assert_eq!((weather.visibility, weather.seed), (600.0, 5));
    // the seed makes the same day again
    assert_eq!(
        read_words("location 49.3 19.95 seed 5 climate blizzard").0,
        weather
    );
    assert_eq!(
        read_words("climate sunshine").1.faults[0].expected,
        "a kind of weather or random"
    );
}

#[test]
fn a_text_is_a_section_or_a_report_or_nothing() {
    let taken = |text: &str| {
        let mut weather = Conditions::default();
        let extras = with(|surroundings| read_text(text, surroundings, &mut weather));
        extras.map(|_| weather)
    };
    let section = taken("Visibility 3000 metar \"27010KT 8000 OVC010\" snowcover 0.1").unwrap();
    assert_eq!((section.visibility, section.snow.depth), (8000.0, Some(0.1)));
    assert_eq!(taken("27010KT,8000,OVC010").unwrap().clouds, section.clouds);
    assert_eq!(taken("nice weather today"), None);
    assert_eq!(taken(" "), None);
}

proptest! {
    #[test]
    fn garbage_leaves_a_sound_weather(
        words in prop::collection::vec(
            prop_oneof![
                prop::sample::select(&KEYWORDS[..]).prop_map(str::to_owned),
                any::<f32>().prop_map(|n| n.to_string()),
                "\\PC{0,12}",
            ],
            0..40,
        ),
    ) {
        let mut weather = Conditions::default();
        with(|surroundings| read(&words, surroundings, &mut weather));
        prop_assert!(weather.is_sound());
        with(|surroundings| read_text(&words.join(" "), surroundings, &mut weather));
        prop_assert!(weather.is_sound());
    }
}

#[test]
fn a_kind_of_weather_may_have_the_name_of_an_entry() {
    let falls = |words: &str| {
        let (weather, extras) = read_words(words);
        assert!(extras.faults.is_empty(), "{words}: {:?}", extras.faults);
        weather.precipitation_intensity
    };
    assert!(falls("seed 5 climate precipitation") > 0.1);
    assert!(falls("seed 5 climate precipitation visibility 4000") > 0.1);
    // here the entry follows an average day
    assert_eq!(falls("seed 5 climate precipitation rain 0.7"), 0.7);
    assert_eq!(falls("seed 5 climate precipitation 0.3"), 0.3);
}
