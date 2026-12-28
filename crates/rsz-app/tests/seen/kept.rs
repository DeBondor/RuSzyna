// SPDX-License-Identifier: MPL-2.0
//! What has to be seen again after the card has thrown it out, what feet do to the grass, what stands still in a pause, and the lamps which
//! are no longer sent with every picture.

use rsz_app::content::Wish;
use rsz_app::content::names::SceneryNames;
use rsz_app::world::Act;
use rsz_app::world::scene::VehicleModel;
use rsz_core::glam::DVec3;
use rsz_input::Command;
use rsz_sim::Action;
use rsz_track::Names;
use rsz_weather::Kind;
use serde_json::json;

use crate::cab::stand_before;
use crate::eye::{Eye, Opening, brightness, changed, changed_by, turn};
use crate::parts::Shapes;

/// A lens which goes on or off changes by more than this, of 255. The headlights of a train far behind the eye change its white frame by less.
const LENS: u8 = 40;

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

/// Looks elsewhere for so long, with no room on the card, that everything leaves it which may.
fn throw_out(eye: &mut Eye, from: DVec3, at: DVec3) {
    let settings = eye.game.renderer().settings().clone();
    let gone = |eye: &mut Eye| eye.game.renderer().resources.holdings().evicted;
    let before = gone(eye);
    eye.game.renderer().set_settings(rsz_render::Settings {
        memory_budget: 0,
        ..settings.clone()
    });
    eye.look(from, at);
    eye.frames(130);
    assert!(gone(eye) > before, "nothing was thrown out");
    eye.game.renderer().set_settings(settings);
}

/// So many seconds go by picture by picture, so that the stage sees them go.
fn drawn(eye: &mut Eye, seconds: f64) {
    eye.frames((seconds * 60.0) as u32);
}

/// The median of what bringing the stage to the scene and drawing take, milliseconds.
fn cost(eye: &mut Eye) -> [f64; 2] {
    let mut costs = Vec::new();
    for _ in 0..60 {
        eye.frames(1);
        costs.push(eye.play().costs());
    }
    let median = |part: fn(&(f64, f64)) -> f64| {
        let mut all: Vec<f64> = costs.iter().map(part).collect();
        all.sort_by(f64::total_cmp);
        all[all.len() / 2] * 1000.0
    };
    [median(|cost| cost.0), median(|cost| cost.1)]
}

#[test]
fn a_wire_comes_back_after_it_left_the_card() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(on_foot((12, 0))) else {
        return;
    };
    // the wire over track 1, from below and from beside
    let ends = [DVec3::new(0.0, 5.98, -354.0), DVec3::new(0.1, 5.98, -346.0)];
    let from = DVec3::new(1.5, 4.6, -358.0);
    eye.look(from, ends[1]);
    eye.settle();
    eye.hold(true);
    eye.settle();
    let area = eye.area(&ends).expect("the wire is in the picture");
    let before = eye.picture("wire-before");
    // far enough from all wires that not even the ball around a piece of one is seen
    let away = DVec3::new(-70.0, 3.0, -350.0);
    throw_out(&mut eye, away, away + DVec3::new(-30.0, -2.0, 0.0));
    eye.look(from, ends[1]);
    eye.settle();
    let after = eye.picture("wire-after");
    let other = changed(&before, &after, area);
    println!("the wire: {other} pixels are others after it came back");
    assert!(other < 20, "{other} pixels: the wire is gone");
}

#[test]
fn a_screen_of_the_cab_comes_back_after_it_left_the_card() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(Opening::default()) else {
        return;
    };
    for command in [Command::BatteryEnable, Command::CabActivationEnable] {
        eye.command(command, 1.0);
    }
    eye.pass(3.0);
    let vehicle = eye.vehicle("TEK4-007");
    let shapes = Shapes::of(&mut eye, &vehicle);
    let eyes = eye.eyes();
    let places = shapes
        .corners_in_world(&vehicle, VehicleModel::Cab(1), "ekran", eyes)
        .expect("the screen");
    let area = stand_before(&mut eye, &places).expect("it is in the picture");
    // the script draws on threads of its own
    for _ in 0..100 {
        eye.frames(2);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    eye.hold(true);
    eye.settle();
    let before = eye.picture("screen-before");
    let place = eye.play().shot().position;
    let away = place + (place - places[0]);
    throw_out(&mut eye, place, away);
    stand_before(&mut eye, &places);
    eye.settle();
    let after = eye.picture("screen-after");
    let other = changed(&before, &after, area);
    println!("the screen: {other} pixels are others after it came back");
    assert!(brightness(&before, area) > 4.0, "the screen shows something");
    assert!(other < 40, "{other} pixels: the screen is gone");
}

#[test]
fn grass_bends_under_feet() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(on_foot((12, 0))) else {
        return;
    };
    // the lowest level has no blades at all
    eye.game.set_entry("graphics.nature", &json!("high"));
    eye.game.set_entry("graphics.grass_everywhere", &json!(true));
    eye.play().leaves_me_out = true;
    // a meadow beside the line, from above
    let near = DVec3::new(-45.0, 0.5, -350.0);
    eye.play().go_to(near + DVec3::new(6.0, 1.0, 6.0), 0.0);
    eye.look(near + DVec3::new(0.0, 2.2, 0.9), near);
    eye.pass(2.0);
    eye.settle();
    let ground = eye
        .play()
        .stage
        .floor_height(near + DVec3::Y)
        .expect("the ground");
    let near = DVec3::new(near.x, ground, near.z);
    // nothing of the wind changes a pause
    eye.hold(true);
    eye.look(near + DVec3::new(0.0, 1.8, 0.8), near);
    eye.settle();
    let upright = eye.picture("grass-upright");
    let still = eye.picture("grass-still");
    let around = [
        near - DVec3::new(0.35, 0.0, 0.35),
        near + DVec3::new(0.35, 0.3, 0.35),
    ];
    let area = eye.area(&around).expect("the place is in the picture");
    eye.play().go_to(near, 0.0);
    eye.look(near + DVec3::new(0.0, 1.8, 0.8), near);
    eye.frames(20);
    let trodden = eye.picture("grass-trodden");
    let [wind, feet] = [&still, &trodden].map(|picture| changed(&upright, picture, area));
    println!("the grass: {wind} pixels by itself, {feet} under the feet of the player");
    assert!(
        feet > 60 && feet > 8 * wind,
        "{feet} pixels under feet, {wind} without"
    );
}

#[test]
fn rain_stands_still_in_the_pause() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(on_foot((12, 0))) else {
        return;
    };
    // the lowest level has only a few drops
    eye.game.set_entry("graphics.air", &json!("ultra"));
    eye.play().act(Act::Weather(rsz_weather::Command::Preset {
        kind: Some(Kind::Storm),
        seconds: 0.0,
    }));
    // in the open, over the line
    let place = DVec3::new(1.5, 4.6, -358.0);
    eye.look(place, place + DVec3::new(-3.0, -0.5, 40.0));
    eye.pass(20.0);
    eye.settle();
    let area = eye.whole();
    let falling = [0, 1].map(|number| {
        eye.frames(20);
        eye.picture(&format!("rain-falls-{number}"))
    });
    eye.hold(true);
    eye.settle();
    let paused = [0, 1].map(|number| {
        eye.frames(60);
        eye.picture(&format!("rain-paused-{number}"))
    });
    // the drops are thin and pale
    let [falls, stands] = [&falling, &paused].map(|[a, b]| changed_by(a, b, area, 2));
    println!("the rain: {falls} pixels change while it falls, {stands} in a pause");
    assert!(falls > 250, "it rains: {falls}");
    assert!(
        stands * 20 < falls,
        "{stands} pixels change in the pause, {falls} without it"
    );
}

#[test]
fn lamps_which_do_not_change_are_not_sent_and_look_the_same() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(on_foot((12, 0))) else {
        return;
    };
    let names = SceneryNames::new(&eye.play().stage.content().entries);
    let head = DVec3::new(-2.5, 4.4, 220.0);
    let event = |eye: &mut Eye, name: &str| {
        let event = names.event(name).unwrap_or_else(|| panic!("no event {name}"));
        let action = Box::new(Action::Event(event));
        eye.play().act(Act::Do { action, afar: true });
    };
    let sent = |eye: &mut Eye| {
        // the numbers of the models of the scenery
        let instances = eye.play().stage.instances();
        instances.iter().filter(|instance| instance.id >> 40 == 1).count()
    };
    // the lamps of the platform and the signal behind it
    eye.look(DVec3::new(-3.0, 3.0, 40.0), DVec3::new(-6.6, 3.0, 88.0));
    event(&mut eye, "te_a_c1_s1");
    drawn(&mut eye, 7.0);
    let by_day = sent(&mut eye);
    // it gets dark, and all of them go on at once
    let date = eye.scene().weather.date;
    eye.play().act(Act::Weather(rsz_weather::Command::Clock {
        date,
        seconds: 23.0 * 3600.0,
    }));
    eye.pass(2.0);
    let (busy, first) = (sent(&mut eye), eye.picture("lamps-sent"));
    let costs = cost(&mut eye);
    drawn(&mut eye, 7.0);
    let (calm, second) = (sent(&mut eye), eye.picture("lamps-calm"));
    println!(
        "stage and drawing, median: {costs:?} ms while sent, {:?} ms when calm",
        cost(&mut eye)
    );
    // a lamp with the platform it lights. Elsewhere the trees sway and the sky gets darker
    let lamp = [DVec3::new(-7.4, 0.9, 50.0), DVec3::new(-5.8, 5.2, 50.0)];
    let lamp = eye.area(&lamp).expect("the lamp is in the picture");
    let other = changed(&first, &second, lamp);
    println!(
        "{by_day} models are sent by day, {busy} as they go on, {calm} after that; {other} pixels are others"
    );
    assert!(
        busy > 10 && calm * 4 < busy && by_day * 4 < busy,
        "{by_day}, {busy}, {calm} models sent"
    );
    assert!(brightness(&second, lamp) > 5.0, "it is lit");
    assert!(other < 40, "{other} pixels of the lamp are others");
    // the signal changes, seen at once, after it was calm for a while
    eye.look(head + DVec3::new(0.4, 0.0, -7.0), head);
    eye.settle();
    drawn(&mut eye, 7.0);
    let area = [head - DVec3::new(0.5, 1.8, 0.0), head + DVec3::new(0.5, 1.8, 0.0)];
    let area = eye.area(&area).expect("the signal is in the picture");
    let stop = eye.picture("lamps-stop");
    let mut pictures = vec![stop];
    for (number, aspect) in ["s2", "s5", "s1"].into_iter().enumerate() {
        event(&mut eye, &format!("te_a_c1_{aspect}"));
        eye.pass(1.5);
        pictures.push(eye.picture(&format!("lamps-{number}-{aspect}")));
        drawn(&mut eye, 7.0);
        let later = eye.picture(&format!("lamps-{number}-{aspect}-calm"));
        let left = changed_by(pictures.last().expect("one"), &later, area, LENS);
        assert!(left < 12, "{aspect}: {left} pixels are others once it is calm");
    }
    let least = pictures
        .windows(2)
        .map(|two| changed_by(&two[0], &two[1], area, LENS))
        .min();
    println!("the signal: {least:?} pixels between two aspects at least");
    assert!(least > Some(20), "{least:?}");
    let left = changed_by(&pictures[0], &pictures[3], area, LENS);
    assert!(left < 12, "{left} pixels: it doesn't show stop again");
}
