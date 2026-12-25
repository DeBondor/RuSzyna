// SPDX-License-Identifier: MPL-2.0
//! A locomotive made ready and driven: its needles, its lamps, its pantographs and the doors of its coaches as they are seen.

use rsz_app::camera::Bookmark;
use rsz_app::world::Act;
use rsz_app::world::scene::VehicleModel;
use rsz_core::glam::DVec3;
use rsz_input::Command;
use rsz_sim::Action;
use rsz_texture::Image;
use rsz_walk::vehicle::{Opening as Doorway, OpeningKind};

use crate::cab::stand_before;
use crate::eye::{Area, Eye, Opening, changed, turn};
use crate::parts::Shapes;

const ENGINE: &str = "TEK4-007";

/// A part of the cab before something is done: its name, where one looks from, its place in the picture, and the picture.
type Before = (&'static str, Bookmark, Area, Image);

/// Pictures of parts of the cab, each from close by.
fn portray(eye: &mut Eye, shapes: &Shapes, moment: &str, parts: &[&'static str]) -> Vec<Before> {
    let vehicle = eye.vehicle(ENGINE);
    let mut all = Vec::new();
    for part in parts {
        let places = shapes.corners_in_world(&vehicle, VehicleModel::Cab(1), part, eye.eyes());
        let area = places.and_then(|places| stand_before(eye, &places));
        let area = area.unwrap_or_else(|| panic!("{part} isn't in the picture"));
        let here = eye.play().camera.here();
        all.push((*part, here, area, eye.picture(&format!("{moment}-{part}-0"))));
    }
    all
}

/// How many pixels of each part are others now.
fn look_again(eye: &mut Eye, moment: &str, before: &[Before]) -> Vec<(&'static str, usize)> {
    let mut all = Vec::new();
    for (part, here, area, picture) in before {
        eye.play().look_from(*here);
        eye.frames(2);
        let now = eye.picture(&format!("{moment}-{part}-1"));
        let pixels = changed(picture, &now, *area);
        println!("{moment:10} {part:24} {pixels:6} pixels");
        all.push((*part, pixels));
    }
    all
}

/// Does what the game advises until it advises to give power. False when it doesn't come to that.
fn make_ready(eye: &mut Eye) -> bool {
    for _ in 0..120 {
        let scene = eye.scene();
        let advice = scene.driving.as_ref().and_then(|panel| panel.advice.clone());
        match advice.and_then(|advice| advice.command) {
            Some((Command::MasterControllerIncrease, _)) => return true,
            Some((command, held)) => eye.command(command, if held { 1.5 } else { 0.2 }),
            None => eye.pass(1.0),
        }
    }
    false
}

#[test]
fn needles_and_lamps_show_the_start_of_a_locomotive() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(Opening::default()) else {
        return;
    };
    let vehicle = eye.vehicle(ENGINE);
    let shapes = Shapes::of(&mut eye, &vehicle);
    let mut faults = Vec::new();
    let mut check = |moment: &str, seen: Vec<(&str, usize)>| {
        let still = seen.into_iter().filter(|(_, pixels)| *pixels < 25);
        faults.extend(still.map(|(part, pixels)| format!("{moment}: {pixels} pixels of {part}")));
    };

    // the advice of the game leads to a locomotive which is ready
    let parts = [
        "wsk_napiecie",
        "wsk_cylinder",
        "lampka_wylacznik_on",
        "lampka_przetwornica_on",
        "lampka_sprezarka_on",
    ];
    let before = portray(&mut eye, &shapes, "start", &parts);
    assert!(
        make_ready(&mut eye),
        "the advice doesn't get the locomotive ready"
    );
    check("start", look_again(&mut eye, "start", &before));

    let before = portray(&mut eye, &shapes, "compressor", &["wsk_zbiornik"]);
    eye.pass(60.0);
    check("compressor", look_again(&mut eye, "compressor", &before));

    let before = portray(&mut eye, &shapes, "brake", &["wsk_przewod", "wsk_cylinder"]);
    eye.command(Command::TrainBrakeFullService, 0.5);
    eye.pass(12.0);
    check("brake", look_again(&mut eye, "brake", &before));

    let before = portray(&mut eye, &shapes, "battery", &["wsk_bateria"]);
    eye.command(Command::ConverterDisable, 0.5);
    eye.command(Command::BatteryDisable, 1.0);
    eye.pass(3.0);
    check("battery", look_again(&mut eye, "battery", &before));
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn the_clock_of_the_cab_shows_the_hour() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(Opening::default()) else {
        return;
    };
    let vehicle = eye.vehicle(ENGINE);
    let shapes = Shapes::of(&mut eye, &vehicle);
    let hands = ["clockhhand", "clockmhand"];
    let before = portray(&mut eye, &shapes, "clock", &hands);
    let date = eye.scene().weather.date;
    // it was ten
    eye.play().act(Act::Weather(rsz_weather::Command::Clock {
        date,
        seconds: 11.0 * 3600.0 + 1500.0,
    }));
    eye.pass(1.0);
    for (hand, pixels) in look_again(&mut eye, "clock", &before) {
        assert!(pixels > 25, "{hand}: {pixels} pixels");
    }
}

#[test]
fn the_speed_and_the_current_are_seen_on_their_dials() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(Opening::default()) else {
        return;
    };
    let vehicle = eye.vehicle(ENGINE);
    let shapes = Shapes::of(&mut eye, &vehicle);
    let needles = ["wsk_predkosc", "wsk_prad"];
    let stands = portray(&mut eye, &shapes, "stands", &needles);
    assert!(
        make_ready(&mut eye),
        "the advice doesn't get the locomotive ready"
    );
    for _ in 0..3 {
        eye.command(Command::MasterControllerIncrease, 0.2);
    }
    eye.pass(15.0);
    // the train has gone on, and the camera goes along with it
    eye.hold(true);
    eye.frames(1);
    let goes = portray(&mut eye, &shapes, "goes", &needles);
    for ((needle, _, area, before), (.., now)) in stands.iter().zip(&goes) {
        let pixels = changed(before, now, *area);
        println!("{needle}: {pixels} pixels");
        assert!(pixels > 60, "{needle}: {pixels} pixels");
    }
}

#[test]
fn pantographs_doors_and_a_leaving_train_are_seen() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(Opening::default()) else {
        return;
    };
    let mut faults = Vec::new();
    let mut check = |what: &str, seen: usize, least: usize| {
        println!("{what}: {seen} pixels");
        if seen < least {
            faults.push(format!("{what}: only {seen} pixels"));
        }
    };
    let pose = eye.vehicle(ENGINE).motion.pose;
    let whole = eye.whole();

    for command in [Command::BatteryEnable, Command::CabActivationEnable] {
        eye.command(command, 1.0);
    }
    for (name, up, down, z) in [
        (
            "the front pantograph",
            Command::PantographRaiseFront,
            Command::PantographLowerFront,
            3.5,
        ),
        (
            "the rear pantograph",
            Command::PantographRaiseRear,
            Command::PantographLowerRear,
            -3.5,
        ),
    ] {
        eye.command(down, 1.5);
        eye.pass(8.0);
        eye.look(
            pose.to_parent(DVec3::new(7.0, 6.5, z)),
            pose.to_parent(DVec3::new(0.0, 4.6, z)),
        );
        eye.settle();
        let first = eye.picture(&format!("{name}-down"));
        eye.command(up, 1.5);
        eye.pass(10.0);
        let raised = eye.picture(&format!("{name}-up"));
        check(name, changed(&first, &raised, whole), 150);
        eye.command(down, 1.5);
        eye.pass(10.0);
        let again = eye.picture(&format!("{name}-down-again"));
        check(
            &format!("{name}, down again"),
            changed(&raised, &again, whole),
            150,
        );
    }

    // every door of the first coach, by hand
    let coach = eye.vehicle("TWP2-011");
    let content = std::sync::Arc::clone(eye.play().stage.content());
    let form = rsz_app::stage::trains::form(&content, &coach.kind, None);
    let by_hand = |opening: &Doorway| matches!(opening.kind, OpeningKind::Side(_) | OpeningKind::Manual);
    let mut doors = 0;
    for (number, opening) in form.openings.iter().enumerate() {
        if !by_hand(opening) {
            continue;
        }
        doors += 1;
        let out = DVec3::new(opening.outward.x, 0.0, opening.outward.y);
        let middle = opening.center + DVec3::Y * 1.0;
        let from = middle + out * 2.6 + DVec3::Y * 0.3;
        eye.look(
            coach.motion.pose.to_parent(from),
            coach.motion.pose.to_parent(middle),
        );
        eye.settle();
        let mut last = eye.picture(&format!("door-{number}"));
        for open in [true, false] {
            let action = Box::new(Action::Door {
                vehicle: coach.id,
                opening: number as u16,
                open,
            });
            eye.play().act(Act::Do { action, afar: true });
            eye.pass(4.0);
            let now = eye.picture(&format!("door-{number}-{open}"));
            let word = if open { "opens" } else { "closes" };
            check(
                &format!("the door {} {word}", opening.name),
                changed(&last, &now, whole),
                150,
            );
            last = now;
        }
    }

    assert_eq!(doors, 4);

    // the train leaves, and the wheels and the coaches go by
    let place = eye.vehicle("TWP2-012").motion.pose.position;
    eye.look(place + DVec3::new(-9.0, 2.0, 0.0), place + DVec3::Y * 1.5);
    eye.settle();
    let stands = eye.picture("train-stands");
    eye.command(Command::AiDriverEnable, 0.2);
    let names = rsz_app::content::names::SceneryNames::new(&content.entries);
    let clear = rsz_track::Names::event(&names, "te_a_wyjazd1").expect("the signal clears");
    let action = Box::new(Action::Event(clear));
    eye.play().act(Act::Do { action, afar: true });
    eye.pass(420.0);
    eye.settle();
    let gone = eye.picture("train-gone");
    check("the train leaves", changed(&stands, &gone, whole), 10_000);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
