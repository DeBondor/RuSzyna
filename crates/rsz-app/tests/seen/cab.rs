// SPDX-License-Identifier: MPL-2.0
//! The cab: the mouse takes a lever, and the lever moves in the picture.

use std::collections::BTreeSet;

use rsz_app::content::vehicle::VehicleKind;
use rsz_app::game::Event;
use rsz_app::world::scene::VehicleModel;
use rsz_core::glam::{DVec3, Vec2};
use rsz_input::{Command, Key};
use rsz_vehicle_def::cab::{Control, Shows};
use rsz_vehicle_def::fiz::DoorControl;

use crate::eye::{Area, Eye, Opening, changed, turn};
use crate::parts::Shapes;

/// Stands a little before something in the cab, on the side of the driver's eyes, and looks at it. Its place in the picture.
pub fn stand_before(eye: &mut Eye, places: &[DVec3; 8]) -> Option<Area> {
    let middle = places.iter().sum::<DVec3>() / 8.0;
    let size = places[0].distance(places[7]);
    let eyes = eye.eyes();
    let back = (eyes - middle).normalize_or(DVec3::Y);
    eye.look(middle + back * (0.2 + size * 1.3), middle);
    eye.area(places)
}

/// Looks at a control from the seat of the driver, with the zoom. Its place in the picture.
fn from_the_seat(eye: &mut Eye, shapes: &Shapes, vehicle: &str, submodel: &str) -> Option<Area> {
    let mut places = corners(eye, vehicle, submodel)?;
    if places[0].distance(places[7]) > 0.6 {
        // there is one at each of two desks
        let (vehicle, eyes) = (eye.vehicle(vehicle), eye.eyes());
        let nearest = shapes.corners_in_world(&vehicle, VehicleModel::Cab(1), submodel, eyes);
        places = nearest.unwrap_or(places);
    }
    let middle = places.iter().sum::<DVec3>() / 8.0;
    if !eye.face(middle) {
        return None;
    }
    eye.area(&places)
}

fn corners(eye: &mut Eye, vehicle: &str, submodel: &str) -> Option<[DVec3; 8]> {
    let vehicle = eye.vehicle(vehicle);
    eye.play().stage.control_box(&vehicle, submodel)
}

/// Puts the pointer on a control, wherever it isn't behind something.
fn point_at(eye: &mut Eye, label: &str, [low, high]: Area) -> bool {
    let shares = [0.5, 0.35, 0.65, 0.2, 0.8, 0.08, 0.92];
    for y in shares {
        for x in shares {
            let at = low + (high - low) * Vec2::new(x, y);
            eye.game.event(Event::Pointer(at));
            eye.frames(1);
            if eye.play().control().as_deref() == Some(label) {
                return true;
            }
        }
    }
    false
}

/// Whether a switch of a vehicle does nothing by its definition: those of doors which open for the hands of who gets in.
pub fn is_idle(kind: &VehicleKind, control: Control) -> bool {
    use DoorControl::{Driver, Mixed};
    let is_of_doors = matches!(control, Control::DoorLeftSwitch | Control::DoorRightSwitch);
    is_of_doors && !matches!(kind.def.fiz.doors.open_control, Driver | Mixed)
}

/// The mouse takes every control of the front cab of a vehicle which has a command, and moves it. What isn't seen to move, with the reason.
pub fn take_each(eye: &mut Eye, vehicle: &str) -> (usize, Vec<String>) {
    let own = eye.vehicle(vehicle);
    let shapes = Shapes::of(eye, &own);
    let kind = own.kind;
    let Some(cab) = &kind.def.mmd.cabs.front else {
        return (0, Vec::new());
    };
    let (mut moved, mut faults) = (0, Vec::new());
    let mut known = BTreeSet::new();
    let mut controls: Vec<_> = cab.controls.iter().collect();
    // the reverser is locked once the controllers stand elsewhere than at 0, and without the battery and the radio others do nothing
    controls.sort_by_key(|control| match control.shows {
        Shows::Control(Control::DirKey) => 0,
        Shows::Control(Control::BatterySwitch | Control::RadioSwitch) => 2,
        _ => 1,
    });
    for control in controls {
        let Shows::Control(shows) = control.shows else {
            continue;
        };
        let label = shows.key().trim_end_matches(':').to_owned();
        let label = label.as_str();
        let is_wanted = std::env::var("RSZ_CONTROL").map_or(true, |only| label.contains(&only));
        let Some([left, right]) = rsz_input::cab_control(label) else {
            continue;
        };
        if !is_wanted || is_idle(&kind, shows) || !known.insert(label.to_owned()) {
            continue;
        }
        let submodel = control.gauge.submodel.to_lowercase();
        let Some(area) = from_the_seat(eye, &shapes, vehicle, &submodel) else {
            faults.push(format!("{label}: it isn't in the picture"));
            continue;
        };
        if !point_at(eye, label, area) {
            faults.push(format!("{label}: the mouse doesn't find it"));
            continue;
        }
        let first = eye.picture(&format!("{label}-0"));
        eye.pass(0.5);
        let mut before = eye.picture(&format!("{label}-1"));
        let mut noise = changed(&first, &before, area);
        let mut seen = 0;
        // of a small switch far away only some pixels can change
        let size = area[1] - area[0];
        let least = ((size.x * size.y * 0.03) as usize).clamp(12, 40);
        // on a busy computer something may still have been on its way into the picture: it gets the time to come to rest
        for _ in 0..8 {
            if noise < least {
                break;
            }
            eye.settle();
            eye.pass(0.5);
            let now = eye.picture(&format!("{label}-1"));
            noise = changed(&before, &now, area);
            before = now;
        }
        // a switch which is on already goes off by the other button
        // with one it knows nothing of the mouse turns the view, and all of the picture changes
        let buttons = [(Key::MouseLeft, left), (Key::MouseRight, right)];
        for button in buttons
            .into_iter()
            .filter_map(|(button, command)| command.map(|_| button))
        {
            eye.key(button, true);
            for way in [-60.0, 60.0] {
                eye.game.event(Event::Mouse(0.0, way));
                eye.frames(12);
                let held = eye.picture(&format!("{label}-2"));
                seen = seen.max(changed(&before, &held, area));
            }
            eye.key(button, false);
            eye.pass(0.4);
            if seen >= least + noise * 3 {
                break;
            }
        }
        println!(
            "{label:20} {seen:6} pixels of {:6.0}, {noise} by themselves",
            size.x * size.y
        );
        if shows == Control::DirKey {
            // the controllers are locked in the middle
            (0..2).for_each(|_| eye.command(Command::ReverserIncrease, 0.5));
        }
        if seen < least + noise * 3 {
            faults.push(format!(
                "{label}: only {seen} pixels changed, {noise} by themselves"
            ));
        } else {
            moved += 1;
        }
    }
    (moved, faults)
}

#[test]
fn every_control_moves_in_the_picture_when_the_mouse_takes_it() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(Opening::default()) else {
        return;
    };
    for command in [Command::BatteryEnable, Command::CabActivationEnable] {
        eye.command(command, 1.0);
    }
    eye.zoom(true);
    let (moved, faults) = take_each(&mut eye, "TEK4-007");
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    assert!(moved > 25, "only {moved} controls");
}
