// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_weather_characterisation.cpp, tests/unit/test_weather_update_characterisation.cpp
//! The drawn weathers of the original and the hash of what it made of them.

use super::*;
use crate::metar::tests::{groups, start};

const WORDS: &str = "5 0 0.5 1 3 12.5 100 250 1500 8000 -3 -12 abc 1x rain snow none auto automatic cumulus Cb TCu cirrus \
    towering_cumulus bogus FEW sct BKN ovc random typical storm fog frost gale heat blizzard overcast fair nonsense \
    visibility wind seed";
const ENTRIES: &str = "metar visibility haze groundfog fognoise noclouds clear clouds precipitation cloudwind temperature \
    temperaturerange dewpoint humidity location climate elevation seed transition snowcover wind Clouds bogusentry";

/// The text of a weather section, the draws in the order the test of the original makes them.
fn section_text(drawn: &mut Mersenne) -> String {
    let words: Vec<&str> = WORDS.split_ascii_whitespace().collect();
    let entries: Vec<&str> = ENTRIES.split_ascii_whitespace().collect();
    let groups = groups();
    let mut text = String::from("seed 7");
    for _ in 0..1 + drawn.pick(7) {
        let entry = drawn.one(&entries);
        text += &format!(" {entry}");
        match entry {
            "metar" if drawn.pick(3) > 0 => {
                let report: Vec<&str> = (0..1 + drawn.pick(5)).map(|_| drawn.one(&groups)).collect();
                text += &format!(" \"{}\"", report.join(" "));
            }
            "climate" => {
                for _ in 0..drawn.pick(2) {
                    text += &format!(" {}", drawn.one(&words));
                }
                text += " seed 7";
            }
            "seed" => text += &format!(" {}", drawn.one(&["7", "9", "123"])),
            _ => {
                for _ in 0..drawn.pick(5) {
                    text += &format!(" {}", drawn.one(&words));
                }
            }
        }
    }
    text
}

/// The hash in the original is 2709220458973627305. A few of the texts have a climate without a seed, whose day the original
/// draws; this is the hash its code gives (compiled with GCC) with its generator exchanged for ours, begun at 1, and with the hail
/// of a report read as of MaSzyna #1367. Before that it was 4783760298883226619, where the original had 4753276188198761917.
const TEXTS: u64 = 10_316_193_285_419_510_441;

#[test]
fn three_thousand_texts_change_the_weather_as_in_the_original() {
    let groups = groups();
    let mut drawn = Mersenne::new(20_261_220);
    let (mut hash, mut refused) = (START, 0);
    for round in 0..3000 {
        let text = if drawn.pick(5) == 0 {
            let report: Vec<&str> = (0..drawn.pick(6)).map(|_| drawn.one(&groups)).collect();
            report.join(" ")
        } else {
            section_text(&mut drawn)
        };
        let transition = if drawn.pick(3) == 0 { 30.0 } else { 0.0 };
        let start = start(&mut drawn);
        let mut world = bare(round % 2 == 1);
        world.change_to(start, 0.0);
        bare_air(&mut world);
        // the hash of the empty name taken off: the generator begins at 1
        world.state.draws = Rng::named(1 ^ 0xcbf2_9ce4_8422_2325, "");
        let taken = world.read_text(&text, transition).is_ok();
        refused += i32::from(!taken);
        let state = &world.state;
        let after = format!(
            "{}{}now\n{}snow {} air {} overcast {} fog {}\n",
            if taken { "taken " } else { "refused " },
            describe(&state.target),
            describe(&state.current),
            number(state.snow.depth),
            number(state.temperature),
            number(state.overcast),
            number(state.fog_range)
        );
        hash = fnv(&after, hash);
    }
    assert!((101..1000).contains(&refused), "{refused}");
    assert_eq!(hash, TEXTS);
}

fn drawn_layer(drawn: &mut Mersenne) -> CloudLayer {
    let genus = drawn.one(&[
        Genus::Cumulus,
        Genus::ToweringCumulus,
        Genus::Cumulonimbus,
        Genus::Stratus,
        Genus::Altocumulus,
    ]);
    let coverage = drawn.one(&[0.0, 0.1, 0.3, 0.5, 0.7, 1.0]);
    let base = drawn.one(&[300.0, 800.0, 1500.0, 3000.0]);
    let top = base + drawn.one(&[200.0, 800.0, 2000.0]);
    CloudLayer {
        genus,
        coverage,
        base,
        top,
        density: drawn.one(&[0.2, 0.5, 1.0]),
    }
}

fn drawn_weather(drawn: &mut Mersenne) -> Conditions {
    use Precipitation::{Automatic, None, Rain, Snow};
    let mut weather = Conditions {
        visibility: drawn.one(&[300.0, 2000.0, 8000.0, 20000.0]),
        haze_height: drawn.one(&[300.0, 800.0, 1500.0]),
        groundfog_thickness: drawn.one(&[0.0, 0.0, 40.0, 120.0]),
        groundfog_visibility: drawn.one(&[80.0, 300.0, 900.0]),
        fog_noise: drawn.one(&[0.0, 0.3, 0.9]),
        precipitation: drawn.one(&[Automatic, None, Rain, Snow]),
        precipitation_intensity: drawn.one(&[0.0, 0.3, 0.7, 1.0]),
        cloud_wind_direction: drawn.one(&[0.0, 90.0, 170.0, 350.0]),
        cloud_wind_speed: drawn.one(&[2.0, 8.0, 20.0]),
        ..Conditions::default()
    };
    weather.wind.described = drawn.pick(2) == 0;
    weather.wind.direction = drawn.one(&[10.0, 180.0, 350.0]);
    weather.wind.speed = drawn.one(&[0.0, 4.0, 12.0]);
    weather.wind.gust = drawn.one(&[0.0, 6.0, 18.0]);
    if drawn.pick(2) == 0 {
        weather.dew_point = Some(drawn.one(&[-8.0, 1.0, 9.0]));
    }
    if drawn.pick(2) == 0 {
        weather.temperature = Some(drawn.one(&[-4.0, 6.0, 17.0]));
    }
    if drawn.pick(2) == 0 {
        let lowest = drawn.one(&[-9.0, 0.0, 8.0]);
        weather.temperature_min = Some(lowest);
        weather.temperature_max = Some(lowest + drawn.one(&[2.0, 7.0, 12.0]));
    }
    for _ in 0..drawn.pick(4) {
        weather.clouds.push(drawn_layer(drawn));
    }
    weather
}

#[test]
fn fifteen_hundred_changes_go_as_in_the_original() {
    let mut drawn = Mersenne::new(20_261_220);
    let (mut hash, mut finished, mut refollowed) = (START, 0, 0);
    for _ in 0..1500 {
        let start = drawn_weather(&mut drawn);
        let mut target = drawn_weather(&mut drawn);
        if drawn.pick(3) == 0 {
            // the same layers of clouds on both sides, only their sizes change
            target.clouds.clone_from(&start.clouds);
            for layer in &mut target.clouds {
                layer.coverage = (layer.coverage + 0.3).min(1.0);
                layer.base += 400.0;
            }
        }
        let mut world = bare(false);
        world.change_to(start, 0.0);
        world.look(0.0);
        world.lie(0.0);
        world.change_to(target, drawn.one(&[0.0, 30.0, 90.0, 600.0]));
        for _ in 0..6 {
            match drawn.pick(6) {
                0 => world.set_overcast(world.state.overcast + 0.4),
                1 => world.set_fog_range(world.state.fog_range * 0.5 + 200.0),
                _ => refollowed -= 1,
            }
            refollowed += 1;
            let dt = drawn.one(&[0.0, 5.0, 20.0, 45.0, 200.0, 1000.0]);
            world.look(dt);
            world.lie(dt);
            let state = &world.state;
            let text = format!(
                "{}target\n{}ground {} time {} offset {} {}\nsnow {} air {} overcast {} fog {}\n",
                describe_sky(&state.current),
                describe_sky(&state.target),
                number(state.ground),
                number(state.time as f32),
                number(state.cloud_offset.x as f32),
                number(state.cloud_offset.y as f32),
                number(state.snow.depth),
                number(state.temperature),
                number(state.overcast),
                number(state.fog_range)
            );
            hash = fnv(&text, hash);
        }
        finished += i32::from(world.state.current == world.state.target);
    }
    assert!(finished > 200 && refollowed > 2000, "{finished} {refollowed}");
    assert_eq!(hash, 11_811_226_457_670_299_814);
}
