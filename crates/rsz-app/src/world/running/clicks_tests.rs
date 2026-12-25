// SPDX-License-Identifier: MPL-2.0
//! From a click to the picture: every control of a cab is given the commands of the two buttons of the mouse, in the running world, and
//! its submodels have to stand otherwise after that.
//!
//! For all vehicles of an installation: `cargo test -p rsz-app --lib clicks_tests -- --ignored --nocapture`, as in `seen_tests`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use rsz_cab::gauge::Subject;
use rsz_cab::hands::commands_of;
use rsz_input::{Command, steps_of};
use rsz_vehicle_def::cab::{CabPlace, Control};

use super::seen_tests::{Installation, Tally, Trial};
use super::*;
use crate::content::files::{mount, own_world};
use crate::world::scene::PartState;

/// What a click on a control did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Done {
    /// The control moved, or its other submodel was shown.
    itself: bool,
    /// Something else in the cab or on the vehicle did.
    others: bool,
}

/// How all submodels stand, by their names.
fn stand(trial: &Trial) -> BTreeMap<Name, Vec<PartState>> {
    let mut all: BTreeMap<Name, Vec<PartState>> = BTreeMap::new();
    for part in trial.world.kept[&trial.id].shape.parts.iter() {
        // a lamp may light the submodel a button moves
        all.entry(Name::clone(&part.submodel))
            .or_default()
            .push(part.clone());
    }
    all
}

fn give(trial: &mut Trial, command: Command, phase: Phase) {
    set(trial, (command, 0.0), phase);
}

fn set(trial: &mut Trial, (command, value): (Command, f64), phase: Phase) {
    let me = trial.world.me;
    let action = Action::Cab {
        command,
        phase,
        value: [value, 0.0],
    };
    let _ = trial.world.simulation.act(me, &action);
}

/// What the two buttons of the mouse do with a control, twice each; a lever is dragged there and back.
fn gestures(control: Control) -> Vec<(Command, f64)> {
    let commands = commands_of(control).into_iter().flatten();
    let gestures = commands.flat_map(|command| match command {
        Command::MasterControllerSet | Command::SecondControllerSet => [(command, 1.0), (command, 0.0)],
        // under one half it brakes
        Command::JointControllerSet => [(command, 0.7), (command, 0.2)],
        _ if steps_of(command).is_some() => [(command, 0.8), (command, 0.3)],
        _ => [(command, 0.0); 2],
    });
    gestures.collect()
}

/// Clicks on a control, twice with each button.
fn click(trial: &mut Trial, control: Control, own: &BTreeSet<String>) -> Done {
    let mut done = Done::default();
    for gesture in gestures(control) {
        let mut before = stand(trial);
        set(trial, gesture, Phase::Press);
        for (phase, seconds) in [(None, 0.1), (None, 0.4), (Some(Phase::Release), 0.3)] {
            if let Some(phase) = phase {
                set(trial, gesture, phase);
            }
            trial.go(seconds);
            let now = stand(trial);
            for (name, part) in &now {
                if before.get(name) != Some(part) {
                    let is_own = own.contains(&name.to_lowercase());
                    *(if is_own {
                        &mut done.itself
                    } else {
                        &mut done.others
                    }) = true;
                }
            }
            before = now;
        }
        if done.itself {
            // back again, as well as one button can
            let back = gestures(control)[1];
            set(trial, back, Phase::Press);
            trial.go(0.1);
            set(trial, back, Phase::Release);
            trial.go(0.1);
            break;
        }
    }
    done
}

/// Does what the assistant says until the train is ready to go, so many things at the most.
fn get_ready(trial: &mut Trial, most: usize) {
    let me = trial.world.me;
    for command in [
        Command::RadioFuseEnable,
        Command::RadioEnable,
        Command::RadioToggle,
    ] {
        let is_on = |trial: &Trial| {
            let fleet = trial.world.simulation.vehicles().fleet();
            fleet.vehicle(trial.id).is_some_and(|own| own.state.cab.radio)
        };
        if !is_on(trial) {
            give(trial, command, Phase::Press);
            trial.go(0.1);
            give(trial, command, Phase::Release);
        }
    }
    for _ in 0..most {
        let advice = trial.world.simulation.advise(me, rsz_cab::guide::Goal::Moving);
        let Some(advice) = advice else { return };
        let vehicle = trial.id;
        let command = super::panel::advice(&trial.world.simulation, vehicle, advice).command;
        if let Some((command, holds)) = command {
            if command == Command::MasterControllerIncrease {
                return;
            }
            give(trial, command, Phase::Press);
            trial.go(if holds { 1.5 } else { 0.1 });
            give(trial, command, Phase::Release);
        }
        trial.go(0.5);
    }
}

/// Clicks on every control, and once more on those which stood still with the train ready to go.
fn click_all(trial: &mut Trial) -> Vec<(Control, Done)> {
    let all = controls(trial);
    let all = all
        .into_iter()
        .filter(|(control, _)| commands_of(*control) != [None, None]);
    let mut done: Vec<_> = all
        .map(|(control, own)| (control, click(trial, control, &own), own))
        .collect();
    let mut most = 80;
    for (control, first, own) in done.iter_mut().filter(|(_, done, _)| !done.itself) {
        get_ready(trial, most);
        most = 6;
        if *control == Control::ScndCtrl {
            // the field is weakened with the last resistor out only
            for position in 1..64 {
                set(
                    trial,
                    (Command::MasterControllerSet, f64::from(position)),
                    Phase::Press,
                );
                trial.go(FRAME);
            }
        }
        *first = click(trial, *control, own);
    }
    done.into_iter()
        .map(|(control, done, _)| (control, done))
        .collect()
}

/// The controls and needles whose usual submodel is hidden in its model, though nothing ever shows it.
fn hidden(trial: &Trial) -> Vec<String> {
    let kind = trial.kind();
    let shown = trial.world.kept[&trial.id].shape.parts.iter();
    let models = kind
        .models
        .iter()
        .filter_map(|(which, path)| Some((*which, trial.load(path)?)));
    let models: BTreeMap<_, _> = models.collect();
    let Some(desk) = trial.world.simulation.desks().get(trial.id) else {
        return Vec::new();
    };
    let switched = trial.world.kept[&trial.id].shape.parts.iter();
    let switched: BTreeSet<_> = switched
        .filter(|part| part.visible.is_some())
        .map(|part| part.submodel.to_lowercase())
        .collect();
    let own: BTreeSet<_> = desk
        .cab
        .panel()
        .gauges()
        .iter()
        .flat_map(|gauge| gauge.submodels())
        .collect();
    let mut found = Vec::new();
    for part in shown.filter(|part| part.visible.is_none() && own.contains(&*part.submodel)) {
        let Some(loaded) = models.get(&part.model) else {
            continue;
        };
        let mut above = loaded.model.find(&part.submodel);
        while let Some(id) = above {
            // one the game shows with a lamp doesn't count
            let name = loaded.model[id].name.to_lowercase();
            if !loaded.model[id].visible && !switched.contains(&name) {
                found.push(format!("{} below {}", part.submodel, loaded.model[id].name));
                break;
            }
            above = loaded.model[id].parent();
        }
    }
    found
}

/// How far a needle turns from its rest at the end of its dial, in turns.
fn turns_at(gauge: &rsz_cab::gauge::Gauge, value: f32) -> Option<f32> {
    use rsz_cab::Movement;
    let mut gauge = gauge.clone();
    let mut turn = |value: f32| {
        gauge.put(value);
        gauge.poses().find_map(|pose| match pose.movement {
            Movement::Turn(turns) => Some(turns),
            _ => None,
        })
    };
    Some(turn(value)? - turn(0.0)?)
}

/// The controls of the cab which are there, with their submodels.
fn controls(trial: &Trial) -> Vec<(Control, BTreeSet<String>)> {
    let Some(desk) = trial.world.simulation.desks().get(trial.id) else {
        return Vec::new();
    };
    let gauges = desk
        .cab
        .panel()
        .gauges()
        .iter()
        .filter(|gauge| gauge.is_present());
    gauges
        .filter_map(|gauge| match gauge.shows {
            Subject::Control(control) => Some((control, gauge.submodels().map(str::to_lowercase).collect())),
            _ => None,
        })
        .collect()
}

/// Its doors are for the hands of who gets in (`OpenCtrl=Passenger`), and the original leaves the switches of the desk alone then.
const STILL: [Control; 2] = [Control::DoorLeftSwitch, Control::DoorRightSwitch];

#[test]
fn every_control_of_our_own_cab_moves_when_it_is_clicked() {
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    for cab in [1, 2] {
        let mut trial = Trial::begin(&files, "testowo_jazda.scn", "TEK4-007", cab).expect("a world");
        let all = click_all(&mut trial);
        assert!(all.len() > 20, "{} controls", all.len());
        let still = all.into_iter().filter(|(_, done)| !done.itself);
        let still: Vec<_> = still.map(|(control, _)| control).collect();
        assert_eq!(still, STILL, "cab {cab}");
    }
}

#[test]
fn a_hand_moves_a_lever_by_a_notch_and_not_to_its_end() {
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let mut trial = Trial::begin(&files, "testowo_jazda.scn", "TEK4-007", 1).expect("a world");
    let handle = |trial: &Trial| {
        let fleet = trial.world.simulation.vehicles().fleet();
        let own = fleet.vehicle(trial.id).expect("the locomotive");
        own.state.air.brakes.levers.handle_smooth
    };
    set(&mut trial, (Command::TrainBrakeSet, 0.5), Phase::Press);
    trial.go(0.1);
    let before = handle(&trial);
    let lever = Thing::Control(trial.id, "hamulec_zespolony".into());
    trial.world.act(Act::Use(lever));
    trial.go(FRAME);
    let moved = handle(&trial) - before;
    assert!(moved > 0.0 && moved < 1.5, "from {before} by {moved}");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_control_of_any_cab_moves_when_it_is_clicked() {
    let Some(all) = Installation::find() else { return };
    let [still, dead, idle, flat, unseen, far, inside] = std::array::from_fn(|_| Tally::default());
    let (cabs, clicked) = (AtomicUsize::new(0), AtomicUsize::new(0));
    for cab in [1, 2] {
        all.each(cab, |label, trial| {
            let Ok(mut trial) = trial else { return };
            if trial.sits.is_err() {
                return;
            }
            let place = trial
                .world
                .simulation
                .desks()
                .get(trial.id)
                .map(|desk| desk.cab.place());
            if place != Some(if cab == 1 { CabPlace::Front } else { CabPlace::Rear }) {
                return;
            }
            cabs.fetch_add(1, Ordering::Relaxed);
            let label = format!("{label} cab {cab}");
            for name in hidden(&trial) {
                unseen.add(name, &label);
            }
            let mut fixed = BTreeSet::new();
            let desk = trial.world.simulation.desks().get(trial.id).expect("the desk");
            let parts = desk.cab.kit().parts(desk.cab.place());
            let submodels = desk
                .cab
                .panel()
                .gauges()
                .iter()
                .flat_map(|gauge| gauge.submodels());
            for name in submodels.filter(|name| parts.whence(name) == Some(rsz_cab::Whence::Interior)) {
                inside.add(name.to_lowercase(), &label);
            }
            let top_speed = trial.kind().def.fiz.body.max_speed as f32;
            for gauge in desk
                .cab
                .panel()
                .gauges()
                .iter()
                .filter(|gauge| gauge.is_present())
            {
                let Subject::Control(control) = gauge.shows else {
                    continue;
                };
                if commands_of(control) == [None, None] {
                    idle.add(format!("{control:?}"), &label);
                }
                if !moves_at_all(&mut gauge.clone()) {
                    flat.add(format!("{control:?}"), &label);
                    fixed.insert(control);
                }
                let value = match control {
                    Control::Tachometer | Control::TachometerSteady => top_speed,
                    Control::BrakePipePressure | Control::MainReservoirPressure => 5.0,
                    Control::BrakeCylinderPressure => 4.0,
                    Control::HighVoltage => 3000.0,
                    _ => continue,
                };
                if let Some(turns) =
                    turns_at(gauge, value).filter(|turns| !(0.12..1.05).contains(&turns.abs()))
                {
                    far.add(format!("{control:?} at {value}: {turns:.2} turns"), &label);
                }
            }
            for (control, done) in click_all(&mut trial) {
                clicked.fetch_add(1, Ordering::Relaxed);
                if fixed.contains(&control) {
                    continue;
                }
                match (done.itself, done.others) {
                    (true, _) => {}
                    (false, true) => still.add(format!("{control:?}"), &label),
                    (false, false) => dead.add(format!("{control:?}"), &label),
                }
            }
        });
    }
    println!(
        "{} cabs, {} controls clicked",
        cabs.into_inner(),
        clicked.into_inner()
    );
    idle.print("controls without a command");
    flat.print("controls and needles which stand the same for every value");
    unseen.print("controls and needles which are hidden for good");
    inside.print("controls in the simple interior only");
    far.print("needles which turn too little or too far");
    still.print("something else changed, the control stood still");
    dead.print("nothing changed at all");
}

/// Whether a needle stands otherwise for some value.
fn moves_at_all(gauge: &mut rsz_cab::gauge::Gauge) -> bool {
    let mut stand = |value: f32| {
        gauge.put(value);
        gauge.poses().map(|pose| pose.movement).collect::<Vec<_>>()
    };
    let rest = stand(0.0);
    [0.5, 1.0, 4.0, 50.0, 700.0, 3300.0]
        .into_iter()
        .any(|value| stand(value) != rest)
}
