// SPDX-License-Identifier: MPL-2.0
//! Every switch of a cab at work: in each of its positions it has to be there to be seen, each position has to look other than the one before, and
//! back at the first one the picture has to be what it was.
//!
//! That a picture changes says little: a switch which vanishes changes it too. So each position is drawn a second time without the switch, and what
//! differs is what one sees of it.

use std::collections::BTreeSet;
use std::path::PathBuf;

use rsz_app::content::Wish;
use rsz_app::world::Act;
use rsz_app::world::scene::{Below, PartState, Scene, VehicleModel};
use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_input::{Command, InputEvent, Phase, cab_control};
use rsz_model::Motion as Turn;
use rsz_texture::Image;
use rsz_vehicle_def::cab::{Control, Motion, Shows};

use crate::cab::{is_idle, stand_before};
use crate::eye::{Eye, Opening, changed, turn};
use crate::installation::{Stock, wanted, yard};
use crate::parts::Shapes;

/// The most positions of a switch which are looked at.
const MOST: usize = 16;

/// No controller has more positions.
const MOST_STEPS: usize = 45;

/// A position looks other than the one before it in at least this many pixels.
const SEEN: usize = 12;
/// What goes farther than this is put away, as a tablet is, metres.
const AWAY: f64 = 1.0;

/// A control moves for no longer than this, seconds.
const LONGEST: f64 = 4.0;

/// What was found of the switches of a cab.
#[derive(Default)]
pub struct Report {
    /// Those which worked, with how each position stands.
    pub fine: Vec<String>,
    /// Those which have nothing to be seen: drawn on a screen, behind a lid, or not in the model.
    pub unseen: Vec<String>,
    /// Those which should work and don't, or which vanish.
    pub faults: Vec<String>,
}

/// The name without what tells the state of what it stands for.
fn bare(name: &str) -> &str {
    name.strip_suffix("_on")
        .or(name.strip_suffix("_off"))
        .unwrap_or(name)
}

/// Whether a part of a vehicle is the submodel of a control or its other state.
fn is_own(part: &PartState, submodel: &str) -> bool {
    matches!(part.model, VehicleModel::Cab(_)) && bare(&part.submodel.to_lowercase()) == bare(submodel)
}

/// How the submodels of a control stand.
fn stands(eye: &mut Eye, id: VehicleId, submodel: &str) -> Vec<PartState> {
    let scene = eye.scene();
    let vehicle = scene.vehicle(id).expect("the vehicle");
    vehicle
        .parts
        .iter()
        .filter(|part| is_own(part, submodel))
        .cloned()
        .collect()
}

/// The same once it is where it goes.
fn stands_still(eye: &mut Eye, id: VehicleId, submodel: &str) -> Vec<PartState> {
    let mut last = stands(eye, id, submodel);
    for _ in 0..(LONGEST / 0.2) as usize {
        eye.pass(0.2);
        let now = stands(eye, id, submodel);
        if now == last {
            break;
        }
        last = now;
    }
    last
}

/// Whether the vehicle has a desk with somebody at it.
fn stands_at_desk(eye: &mut Eye, id: VehicleId) -> bool {
    let scene = eye.scene();
    let vehicle = scene.vehicle(id).expect("the vehicle");
    vehicle
        .parts
        .iter()
        .any(|part| matches!(part.model, VehicleModel::Cab(_)))
}

/// The driver sits between the eye and the desk.
fn without_people(eye: &mut Eye) {
    eye.change(Some(Box::new(|scene: &mut Scene| scene.people.clear())));
}

/// How many pixels of the control are seen now, and the picture with it.
fn seen(eye: &mut Eye, id: VehicleId, submodel: &str, name: &str) -> (usize, Image) {
    let picture = eye.picture(name);
    let own = submodel.to_owned();
    eye.change(Some(Box::new(move |scene: &mut Scene| {
        scene.people.clear();
        for vehicle in scene.vehicles.iter_mut().filter(|vehicle| vehicle.id == id) {
            let mut parts = vehicle.parts.to_vec();
            for part in parts.iter_mut().filter(|part| is_own(part, &own)) {
                part.visible = Some(false);
            }
            vehicle.parts = parts.into();
        }
    })));
    eye.frames(2);
    let without = eye.picture("without");
    without_people(eye);
    eye.frames(2);
    (changed(&picture, &without, eye.whole()), picture)
}

/// The middle and the size of the box around a control as it stands.
fn place(eye: &mut Eye, vehicle: &str, submodel: &str) -> Option<(DVec3, f64)> {
    let vehicle = eye.vehicle(vehicle);
    let corners = eye.play().stage.control_box(&vehicle, submodel)?;
    Some((
        corners.iter().sum::<DVec3>() / 8.0,
        corners[0].distance(corners[7]),
    ))
}

/// The commands which move a control the one way and the other, one position at a time.
fn commands_of(control: Control, label: &str) -> Vec<Command> {
    match control {
        Control::MainCtrl => vec![
            Command::MasterControllerIncrease,
            Command::MasterControllerDecrease,
        ],
        Control::ScndCtrl => vec![
            Command::SecondControllerIncrease,
            Command::SecondControllerDecrease,
        ],
        Control::BrakeCtrl => vec![Command::TrainBrakeIncrease, Command::TrainBrakeDecrease],
        Control::LocalBrake => vec![
            Command::IndependentBrakeIncrease,
            Command::IndependentBrakeDecrease,
        ],
        _ => cab_control(label).into_iter().flatten().flatten().collect(),
    }
}

/// Works every switch of a cab of a vehicle, 1 the front one and 2 the rear one, in which the player sits.
pub fn work_each(eye: &mut Eye, vehicle: &str, number: u8, pictures: &str) -> Report {
    let own = eye.vehicle(vehicle);
    let (id, kind) = (own.id, own.kind.clone());
    let shapes = Shapes::of(eye, &own);
    let mut report = Report::default();
    let cabs = &kind.def.mmd.cabs;
    let Some(cab) = (if number == 2 { &cabs.rear } else { &cabs.front }) else {
        return report;
    };
    let model = VehicleModel::Cab(number);
    without_people(eye);
    let only = std::env::var("RSZ_CONTROL").unwrap_or_default();
    let mut controls: Vec<_> = cab.controls.iter().collect();
    // the controllers go nowhere before the reverser does, and it goes nowhere after them; without the battery and the radio others do nothing
    controls.sort_by_key(|control| match control.shows {
        Shows::Control(Control::DirKey) => 0,
        Shows::Control(Control::BatterySwitch | Control::RadioSwitch) => 2,
        _ => 1,
    });
    let mut known = BTreeSet::new();
    for control in controls {
        let Shows::Control(shows) = control.shows else {
            continue;
        };
        let label = shows.key().trim_end_matches(':').to_owned();
        let submodel = control.gauge.submodel.to_lowercase();
        let name = format!("{label} {submodel}");
        let commands = commands_of(shows, &label);
        // a key of a radio or of a screen often stays where it is by the definition
        let gauge = &control.gauge;
        let has_way = gauge.motion != Motion::None
            && (gauge.scale != 0.0 || gauge.end.is_some() || !gauge.scale_table.is_empty());
        let is_known = !known.insert(name.clone());
        if !label.contains(&only) || commands.is_empty() || !has_way || is_idle(&kind, shows) || is_known {
            continue;
        }
        let own = eye.vehicle(vehicle);
        let eyes = eye.eyes();
        let places = eye.play().stage.control_box(&own, &submodel);
        let places = places.or_else(|| shapes.corners_in_world(&own, model, &submodel, eyes));
        let Some(places) = places else {
            report.unseen.push(format!("{name}: it isn't in the model"));
            continue;
        };
        // the plate of a knob is read from before it
        let seat = shapes.seat_in_world(&own, model, &submodel);
        match seat.filter(|_| gauge.motion == Motion::Knob) {
            Some([middle, axis]) => eye.look(middle + axis * 0.2, middle),
            None => _ = stand_before(eye, &places),
        }
        eye.settle();
        let file = |number: usize| {
            format!("{pictures}{label}-{submodel}-{number:02}").replace(['*', ':', '/', '<', '>'], "_")
        };
        // the shunts wait for the last positions of the controller
        let steps = if shows == Control::ScndCtrl { MOST_STEPS } else { 0 };
        (0..steps).for_each(|_| eye.command(Command::MasterControllerIncrease, 0.1));
        let start = stands_still(eye, id, &submodel);
        let (whole, first) = seen(eye, id, &submodel, &file(0));
        let rest = place(eye, vehicle, &submodel);
        let (mut last, mut before) = (start.clone(), first);
        let mut past = vec![start.clone()];
        let mut line = format!("{name}: {}", told(whole, &start));
        let (mut fault, mut is_still) = (None, false);
        let mut count = 1;
        for command in commands {
            for _ in 0..MOST {
                let mut has_moved = false;
                for phase in [Phase::Press, Phase::Release] {
                    eye.play().act(Act::Input(InputEvent::new(command, phase)));
                    let now = stands_still(eye, id, &submodel);
                    if now == last {
                        continue;
                    }
                    has_moved = true;
                    let (pixels, picture) = seen(eye, id, &submodel, &file(count));
                    line += &format!(" | {}", told(pixels, &now));
                    let far = rest.zip(place(eye, vehicle, &submodel));
                    let (far, size) =
                        far.map_or((0.0, 1.0), |((rest, size), (now, _))| (rest.distance(now), size));
                    let far = if far > AWAY { 0.0 } else { far / size };
                    // a lever may go behind something, but not far; and the picture of some buttons is also on what they are on
                    let differs = changed(&before, &picture, eye.whole()) * 5 > whole;
                    if pixels * 5 < whole && far > 1.0 && differs {
                        fault.get_or_insert(format!(
                            "it vanishes in position {count}, {far:.1} of its size away"
                        ));
                    } else if whole >= SEEN && changed(&before, &picture, eye.whole()) < SEEN {
                        line += " which nobody sees";
                        is_still = true;
                    }
                    (last, before) = (now, picture);
                    count += 1;
                }
                if !has_moved || past.contains(&last) {
                    break;
                }
                past.push(last.clone());
            }
        }
        // a key which goes in by a millimetre and a round knob without a mark are made so by the content, the knobs we turn have a pointer
        if whole < SEEN || (is_still && gauge.motion != Motion::Knob) {
            report.unseen.push(line);
        } else if is_still {
            report.faults.push(format!("{line}: not every position is seen"));
        } else if count < 2 {
            report.faults.push(format!("{line}: it doesn't move"));
        } else if let Some(fault) = fault {
            report.faults.push(format!("{line}: {fault}"));
        } else {
            report.fine.push(line);
        }
        (0..steps).for_each(|_| eye.command(Command::MasterControllerDecrease, 0.1));
        if shows == Control::DirKey {
            (0..2).for_each(|_| eye.command(Command::ReverserIncrease, 0.5));
        }
    }
    eye.change(None);
    report
}

/// The pixels of a position and how the submodels stand in it.
fn told(pixels: usize, parts: &[PartState]) -> String {
    let motion = |part: &PartState| match (part.motion, &part.below) {
        (_, Below::Knob(turns)) => format!("{:.0}\u{b0}", turns * 360.0),
        (Turn::Rotate { degrees, .. }, _) => format!("{degrees:.0}\u{b0}"),
        (Turn::Translate(way), _) => format!("{:.0} mm", way.length() * 1000.0),
        _ => part.visible.map_or(String::new(), |seen| {
            (if seen { "shown" } else { "hidden" }).to_owned()
        }),
    };
    let parts: Vec<String> = parts.iter().map(motion).collect();
    format!("{pixels} px {}", parts.join(" "))
}

/// Those of our own locomotive.
#[test]
fn no_switch_vanishes_when_it_is_worked() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(Opening::default()) else {
        return;
    };
    for command in [
        Command::BatteryEnable,
        Command::CabActivationEnable,
        Command::RadioEnable,
    ] {
        eye.command(command, 1.0);
    }
    let report = work_each(&mut eye, "TEK4-007", 1, "own-");
    report.fine.iter().for_each(|line| println!("fine {line}"));
    report.unseen.iter().for_each(|line| println!("unseen {line}"));
    assert!(report.faults.is_empty(), "{}", report.faults.join("\n"));
    assert!(
        report.fine.len() > 25,
        "only {} are seen to work",
        report.fine.len()
    );
}

/// The switches of the cabs of an installation, see [`wanted`].
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_switches_of_a_cab_are_seen_in_every_position() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let _turn = turn();
    let stock = wanted("pkp/303e_v1/303e-ep-zez-1xxx-np");
    let (stock, rears): (Vec<Stock>, Vec<bool>) = stock.into_iter().unzip();
    let overlay = tempfile::tempdir().expect("a folder");
    yard(overlay.path(), &stock);
    let opening = Opening {
        wish: Wish {
            scenery: "rsz_seen.scn".into(),
            seed: 1,
            ..Wish::default()
        },
        installation: Some(game),
        overlay: Some(overlay.path().to_owned()),
        vehicle: Some("seen0".into()),
        size: (640, 360),
        ..Opening::default()
    };
    let Some(mut eye) = Eye::open(opening) else { return };
    let mut faults = Vec::new();
    for (number, ((_, definition), is_rear)) in stock.iter().zip(rears).enumerate() {
        let definition = definition.split(['@', '+']).next().unwrap_or_default();
        let number_of_cab = if is_rear { 2 } else { 1 };
        let name = format!("seen{number}");
        let id = eye.vehicle(&name).id;
        eye.play().sit(id, number_of_cab);
        eye.pass(1.0);
        eye.settle();
        if !stands_at_desk(&mut eye, id) {
            // without a brake valve for the driver it isn't driven, as in the original
            println!("{definition}: nobody drives it");
            continue;
        }
        for command in [
            Command::BatteryEnable,
            Command::CabActivationEnable,
            Command::RadioEnable,
        ] {
            eye.command(command, 1.0);
        }
        let report = work_each(&mut eye, &name, number_of_cab, &format!("{definition}-"));
        for (what, lines) in [
            ("fine", &report.fine),
            ("unseen", &report.unseen),
            ("fault", &report.faults),
        ] {
            println!("{definition}: {} {what}", lines.len());
            lines.iter().for_each(|line| println!("  {what} {line}"));
        }
        faults.extend(
            report
                .faults
                .into_iter()
                .map(|fault| format!("{definition}: {fault}")),
        );
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
