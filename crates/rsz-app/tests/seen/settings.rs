// SPDX-License-Identifier: MPL-2.0
//! The settings of the picture: whoever changes one has to see it, where there is something to see.

use rsz_app::content::Wish;
use rsz_app::world::Act;
use rsz_core::glam::DVec3;
use rsz_input::Command;
use rsz_launcher_core::settings::Quality;
use rsz_weather::{Choice, Kind};
use serde_json::{Value as Json, json};

use crate::eye::{Eye, Opening, changed_by, tone, turn};

/// A setting, two values, and how many pixels are others at least.
type Trial = (&'static str, Json, Json, usize);

fn open(time: (u8, u8), kind: Kind) -> Option<Eye> {
    Eye::open(Opening {
        wish: Wish {
            time: Some(time),
            weather: Some(Choice::Preset(Some(kind))),
            ..Opening::default().wish
        },
        quality: Quality::High,
        ..Opening::default()
    })
}

/// Draws the same with one value, with the other and with the first again. What isn't seen.
fn compare(eye: &mut Eye, place: &str, trials: &[Trial]) -> Vec<String> {
    let mut faults = Vec::new();
    eye.hold(true);
    for (id, one, other, least) in trials {
        let whole = eye.whole();
        let usual = eye.game.settings().get(id).unwrap_or_default();
        let mut pictures = Vec::new();
        for (number, value) in [one, one, other].into_iter().enumerate() {
            eye.game.set_entry(id, value);
            eye.settle();
            eye.frames(30);
            pictures.push(eye.picture(&format!("{place}-{id}-{number}")));
        }
        eye.game.set_entry(id, &usual);
        // nothing moves, so also a soft glow tells
        let noise = changed_by(&pictures[0], &pictures[1], whole, 4);
        let seen = changed_by(&pictures[1], &pictures[2], whole, 4);
        println!("{place:8} {id:28} {one} and {other}: {seen} pixels, {noise} by themselves");
        if seen < least + noise * 2 {
            faults.push(format!("{place}, {id}: {seen} pixels, {noise} by themselves"));
        }
    }
    eye.hold(false);
    faults
}

#[test]
fn the_settings_of_the_picture_are_seen_by_day() {
    let _turn = turn();
    let Some(mut eye) = open((15, 0), Kind::Fair) else {
        return;
    };
    let place = eye.vehicle("TWP2-011").motion.pose.position;
    eye.look(
        place + DVec3::new(-7.0, 2.6, -16.0),
        place + DVec3::new(6.0, 1.0, 30.0),
    );
    let mut faults = compare(
        &mut eye,
        "day",
        &[
            ("graphics.quality", json!("low"), json!("ultra"), 2000),
            ("graphics.field_of_view", json!(35.0), json!(70.0), 20_000),
            ("graphics.anti_aliasing", json!("none"), json!("samples4"), 100),
            ("graphics.render_scale", json!(0.5), json!(1.0), 500),
            ("graphics.shadow_distance", json!(0), json!(600), 500),
            ("graphics.shadows", json!("low"), json!("ultra"), 50),
            ("graphics.clouds", json!(false), json!(true), 200),
            ("graphics.detail_distance", json!(0.3), json!(3.0), 30),
            ("graphics.anisotropy", json!(1), json!(16), 30),
            ("graphics.picture", json!("low"), json!("ultra"), 50),
            ("graphics.air", json!("low"), json!("ultra"), 50),
            ("graphics.track", json!("low"), json!("ultra"), 30),
            ("graphics.grass_everywhere", json!(false), json!(true), 500),
            ("lens.fringes", json!(0.0), json!(1.0), 100),
            ("lens.occlusion", json!(false), json!(true), 50),
            ("lens.clouds_in_depth", json!(false), json!(true), 50),
        ],
    );
    // how lush the grass is, once there is some
    eye.game.set_entry("graphics.grass_everywhere", &json!(true));
    faults.extend(compare(
        &mut eye,
        "grass",
        &[("graphics.nature", json!("low"), json!("ultra"), 500)],
    ));
    eye.game.set_entry("graphics.grass_everywhere", &json!(false));

    // what is wet mirrors the sky: without the setting a simple one, so it takes a low sun to tell. The rain has stopped, or its drops would
    // be what changes
    let mut wet = Vec::new();
    let date = eye.scene().weather.date;
    let clock = rsz_weather::Command::Clock {
        date,
        seconds: 19.5 * 3600.0,
    };
    let preset = |kind| rsz_weather::Command::Preset {
        kind: Some(kind),
        seconds: 0.0,
    };
    for (command, seconds) in [
        (preset(Kind::Precipitation), 300.0),
        (clock, 1.0),
        (preset(Kind::Fair), 5.0),
    ] {
        eye.play().act(Act::Weather(command));
        eye.pass(seconds);
    }
    // low over the platform, towards the sun
    for (number, aside) in [30.0, -30.0].into_iter().enumerate() {
        let from = place + DVec3::new(-6.0, 1.7, -16.0);
        eye.look(from, from + DVec3::new(aside, -2.5, 4.0));
        // the eye gets used to the light
        eye.pass(6.0);
        eye.frames(120);
        let faulty = compare(
            &mut eye,
            &format!("wet-{number}"),
            &[("graphics.reflections", json!(false), json!(true), 1000)],
        );
        wet.push(faulty);
    }
    if wet.iter().all(|side| !side.is_empty()) {
        faults.extend(wet.into_iter().flatten());
    }

    // a warmer white is a small change of all colours and no other picture
    eye.hold(true);
    let tones = ["neutral", "warm"].map(|white| {
        eye.game.set_entry("lens.white", &json!(white));
        eye.frames(10);
        let whole = eye.whole();
        tone(&eye.picture(&format!("day-white-{white}")), whole)
    });
    println!(
        "day      lens.white: blue by red {:.3} and {:.3}",
        tones[0], tones[1]
    );
    if tones[1] > tones[0] * 0.97 {
        faults.push(format!("day, lens.white: {tones:?}"));
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn the_settings_of_the_picture_are_seen_in_the_rain_and_at_night() {
    let _turn = turn();
    let Some(mut eye) = open((22, 30), Kind::Precipitation) else {
        return;
    };
    for command in [
        Command::BatteryEnable,
        Command::CabActivationEnable,
        Command::HeadlightEnableUpper,
        Command::HeadlightEnableLeft,
        Command::HeadlightEnableRight,
        Command::InteriorLightEnable,
    ] {
        eye.command(command, 0.5);
    }
    // the ground gets wet, and then no rain falls between two pictures
    eye.pass(300.0);
    eye.play().act(Act::Weather(rsz_weather::Command::Preset {
        kind: Some(Kind::Fog),
        seconds: 0.0,
    }));
    eye.pass(5.0);
    println!("the ground is wet by {:.2}", eye.scene().weather.wetness);
    let pose = eye.vehicle("TEK4-007").motion.pose;
    eye.look(
        pose.to_parent(DVec3::new(4.0, 2.4, 24.0)),
        pose.to_parent(DVec3::new(0.0, 1.6, 7.0)),
    );
    let mut faults = compare(
        &mut eye,
        "night",
        &[
            ("graphics.beams", json!(false), json!(true), 100),
            ("graphics.bloom", json!(false), json!(true), 20),
            ("graphics.lamp_shadows", json!(0), json!(8), 20),
            ("graphics.lamp_light", json!("low"), json!("ultra"), 50),
            ("graphics.snow_and_water", json!("low"), json!("ultra"), 50),
        ],
    );
    let eyes = eye.eyes();
    let ahead = pose.rotation * DVec3::Z;
    eye.look(eyes, eyes + ahead);
    eye.play().camera.set_view(rsz_app::camera::View::Eyes);
    // the glass gets drops again
    eye.play().act(Act::Weather(rsz_weather::Command::Preset {
        kind: Some(Kind::Precipitation),
        seconds: 0.0,
    }));
    eye.pass(20.0);
    faults.extend(compare(
        &mut eye,
        "cab",
        &[
            ("graphics.windscreen", json!("low"), json!("ultra"), 50),
            ("lens.cab_light", json!(false), json!(true), 20),
        ],
    ));
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
