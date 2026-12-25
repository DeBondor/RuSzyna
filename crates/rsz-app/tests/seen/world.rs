// SPDX-License-Identifier: MPL-2.0
//! The scenery and the weather: signals, barriers, points, rain and night, as they are seen.

use rsz_app::camera::View;
use rsz_app::content::Wish;
use rsz_app::content::names::SceneryNames;
use rsz_app::world::Act;
use rsz_core::glam::DVec3;
use rsz_input::{Command, Key};
use rsz_sim::Action;
use rsz_texture::Image;
use rsz_track::Names;
use rsz_weather::Kind;

use crate::eye::{Eye, Opening, brightness, changed, turn};

/// Sets off an event of the scenery, from wherever one is.
fn event(eye: &mut Eye, names: &SceneryNames, name: &str) {
    let event = names.event(name).unwrap_or_else(|| panic!("no event {name}"));
    let action = Box::new(Action::Event(event));
    eye.play().act(Act::Do { action, afar: true });
}

fn on_foot(time: (u8, u8)) -> Opening {
    Opening {
        wish: Wish {
            time: Some(time),
            ..Opening::default().wish
        },
        vehicle: None,
        ..Opening::default()
    }
}

#[test]
fn signals_barriers_and_points_are_seen_to_change() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(on_foot((9, 0))) else {
        return;
    };
    let names = SceneryNames::new(&eye.play().stage.content().entries);

    // a main signal: every aspect is another picture
    let head = DVec3::new(-2.5, 4.4, 220.0);
    let mut least_of_sides = Vec::new();
    let aspects = ["s1", "s2", "s5", "s10", "s13", "ms2"];
    for side in [-1.0, 1.0] {
        eye.look(head + DVec3::new(0.4, 0.0, 7.0 * side), head);
        eye.settle();
        let mut pictures: Vec<Image> = Vec::new();
        for aspect in aspects {
            event(&mut eye, &names, &format!("te_a_c1_{aspect}"));
            eye.pass(1.5);
            pictures.push(eye.picture(&format!("signal-{aspect}-{side}")));
        }
        let area = eye.area(&[head - DVec3::new(0.5, 1.8, 0.0), head + DVec3::new(0.5, 1.8, 0.0)]);
        let area = area.expect("the signal is in the picture");
        let differs = |a: &Image, b: &Image| changed(a, b, area);
        let least = pictures
            .windows(2)
            .map(|two| differs(&two[0], &two[1]))
            .min()
            .expect("some aspects");
        println!("the signal from {side}: {least} pixels between two aspects at least");
        least_of_sides.push(least);
    }
    // from one side one sees its back
    let seen = least_of_sides.into_iter().max();
    assert!(
        seen > Some(40),
        "the signal shows the same whatever is set: {seen:?}"
    );

    // the barrier comes down and goes up again, and its lamps blink meanwhile
    let barrier = DVec3::new(-243.684, 5.4, 1095.465);
    eye.look(barrier + DVec3::new(-5.0, 3.0, -9.0), barrier);
    eye.settle();
    let up = eye.picture("barrier-up");
    event(&mut eye, &names, "te_prz_swiatla1_1");
    let mut lamps: Vec<Image> = Vec::new();
    for number in 0..6 {
        eye.pass(0.35);
        lamps.push(eye.picture(&format!("barrier-lamp-{number}")));
    }
    let blinks = lamps
        .windows(2)
        .map(|two| changed(&two[0], &two[1], eye.whole()))
        .max();
    event(&mut eye, &names, "te_prz_ramie1_dol");
    eye.pass(20.0);
    let down = eye.picture("barrier-down");
    // where the arm stands when it is up. Elsewhere the grass and the trees sway
    let pole = [-0.4, 0.4].map(|aside| [0.0, 4.5].map(|above| barrier + DVec3::new(aside, above, aside)));
    let pole = eye
        .area(pole.as_flattened())
        .expect("the barrier is in the picture");
    let arm = changed(&up, &down, pole);
    event(&mut eye, &names, "te_prz_ramie1_gora");
    event(&mut eye, &names, "te_prz_swiatla1_0");
    eye.pass(14.0);
    let again = eye.picture("barrier-again");
    let left = changed(&up, &again, pole);
    println!("the barrier: its lamps {blinks:?}, its arm {arm} pixels, {left} when it is up again");
    assert!(blinks > Some(4), "the lamps of the crossing don't blink");
    assert!(arm > 150 && left < arm / 3, "{arm} down, {left} up again");

    // the blades of points go over and come back. The shadows go on with the sun meanwhile, so there are none
    eye.game
        .set_entry("graphics.shadow_distance", &serde_json::json!(0));
    let points = DVec3::new(0.0, 0.2, -290.0);
    event(&mut eye, &names, "te_a_zwr1_p");
    eye.pass(6.0);
    eye.look(points + DVec3::new(0.6, 2.6, -1.8), points);
    eye.settle();
    let mut pictures = vec![eye.picture("points-0")];
    for (number, way) in ["te_a_zwr1_m", "te_a_zwr1_p"].into_iter().enumerate() {
        event(&mut eye, &names, way);
        eye.pass(6.0);
        pictures.push(eye.picture(&format!("points-{}", number + 1)));
    }
    let moved = changed(&pictures[0], &pictures[1], eye.whole());
    let left = changed(&pictures[0], &pictures[2], eye.whole());
    println!("the points: {moved} pixels, {left} when they are back");
    assert!(moved > 800 && left < moved / 3, "{moved} over, {left} back");
}

#[test]
fn the_weather_and_the_hour_are_seen() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(on_foot((12, 0))) else {
        return;
    };
    let place = DVec3::new(-8.0, 2.4, 60.0);
    eye.look(place, place + DVec3::new(6.0, -0.6, 40.0));
    eye.settle();
    let area = eye.whole();
    let all = eye.game.stats().counts.seen;
    assert!(all > 10, "{all} things");
    let mut last = eye.picture("weather-first");
    let pixels = (last.width * last.height) as usize;
    for kind in [Kind::Fair, Kind::Overcast, Kind::Fog, Kind::Storm, Kind::Blizzard] {
        eye.play().act(Act::Weather(rsz_weather::Command::Preset {
            kind: Some(kind),
            seconds: 0.0,
        }));
        eye.pass(30.0);
        eye.settle();
        let now = eye.picture(&format!("weather-{kind:?}"));
        let other = changed(&last, &now, area);
        println!("{kind:?}: {} % of the picture is another", other * 100 / pixels);
        if kind != Kind::Fair {
            assert!(other * 5 > pixels, "{kind:?}: {other} of {pixels}");
        }
        last = now;
    }
    let date = eye.scene().weather.date;
    eye.play().act(Act::Weather(rsz_weather::Command::Clock {
        date,
        seconds: 3600.0,
    }));
    eye.pass(1.0);
    eye.settle();
    let night = brightness(&eye.picture("weather-night"), area);
    let day = brightness(&last, area);
    assert!(night < day * 0.4, "{night} at night, {day} by day");
}

#[test]
fn lamps_are_seen_at_night() {
    let _turn = turn();
    let opening = on_foot((23, 30));
    let Some(mut eye) = Eye::open(Opening {
        vehicle: Some("TEK4-007".into()),
        ..opening
    }) else {
        return;
    };
    for command in [Command::BatteryEnable, Command::CabActivationEnable] {
        eye.command(command, 1.0);
    }
    let pose = eye.vehicle("TEK4-007").motion.pose;
    let place = |x: f64, y: f64, z: f64| pose.to_parent(DVec3::new(x, y, z));
    let mut faults = Vec::new();
    // the lamp, its switches on and off, where one stands, and what one looks at
    let views = [
        (
            "headlight-left",
            Command::HeadlightEnableLeft,
            Command::HeadlightDisableLeft,
            place(3.0, 1.8, 15.0),
            place(0.0, 1.8, 8.0),
        ),
        (
            "headlight-right",
            Command::HeadlightEnableRight,
            Command::HeadlightDisableRight,
            place(3.0, 1.8, 15.0),
            place(0.0, 1.8, 8.0),
        ),
        (
            "headlight-upper",
            Command::HeadlightEnableUpper,
            Command::HeadlightDisableUpper,
            place(3.0, 1.8, 15.0),
            place(0.0, 2.4, 8.0),
        ),
        (
            "track-before",
            Command::HeadlightEnableUpper,
            Command::HeadlightDisableUpper,
            place(0.6, 3.4, 8.6),
            place(0.0, 0.0, 30.0),
        ),
        (
            "cab",
            Command::InteriorLightEnable,
            Command::InteriorLightDisable,
            place(0.4, 3.0, 5.4),
            place(-0.6, 2.2, 6.9),
        ),
        (
            "desk",
            Command::InstrumentLightEnable,
            Command::InstrumentLightDisable,
            place(-0.6, 3.0, 5.6),
            place(-0.6, 2.2, 6.9),
        ),
    ];
    for (name, on, off, from, at) in views {
        eye.look(from, at);
        eye.settle();
        eye.command(off, 0.3);
        eye.pass(1.5);
        let area = eye.whole();
        let dark = eye.picture(&format!("night-{name}-off"));
        eye.command(on, 0.3);
        eye.pass(1.5);
        let lit = eye.picture(&format!("night-{name}-on"));
        eye.command(off, 0.3);
        eye.pass(1.5);
        let again = eye.picture(&format!("night-{name}-off2"));
        let [seen, left] = [changed(&dark, &lit, area), changed(&dark, &again, area)];
        let brighter = brightness(&lit, area) - brightness(&dark, area);
        println!("{name}: {seen} pixels, {brighter:.2} brighter, {left} left when it is off again");
        if seen < 40 || brighter <= 0.0 || left * 2 > seen {
            faults.push(format!(
                "{name}: {seen} pixels, {brighter:.2} brighter, {left} left"
            ));
        }
    }

    // the torch of the player, who looks before their feet
    eye.play().camera.set_view(View::Eyes);
    eye.settle();
    let area = eye.whole();
    let dark = eye.picture("night-torch-off");
    // at the controls it has another key than on foot
    let keys = [Key::LeftCtrl, Key::LeftShift, Key::F];
    for (pressed, key) in [true, false]
        .into_iter()
        .flat_map(|pressed| keys.map(|key| (pressed, key)))
    {
        eye.key(key, pressed);
    }
    eye.pass(0.5);
    let lit = eye.picture("night-torch-on");
    let brighter = brightness(&lit, area) - brightness(&dark, area);
    println!("the torch: {brighter:.2} brighter");
    if brighter < 2.0 {
        faults.push(format!("the torch: {brighter:.2} brighter"));
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
