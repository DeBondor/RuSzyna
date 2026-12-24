// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationtest.cpp
//! What a run in the test mode writes into its log.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::sim::Simulation;

/// What each train got to at the end (`logTrains`).
pub(super) fn log_trains(simulation: &Simulation, log: &mut String) {
    let world = simulation.vehicles();
    for id in world.ids() {
        let Some(driver) = simulation.driver(id) else {
            continue;
        };
        if !driver.flags.primary {
            continue;
        }
        let Some(vehicle) = world.vehicle(id) else {
            continue;
        };
        let Some(body) = world.fleet().vehicle(id) else {
            continue;
        };
        let run = &driver.service.run;
        let _ = writeln!(
            log,
            "test: train {} ({}), station {} of {}, {:.3} km run, {:.1} km/h",
            run.name(),
            vehicle.name(),
            run.index,
            run.count(),
            body.state.body.distance,
            body.state.body.velocity * 3.6
        );
    }
}

/// Where each train is at a time of the test (`logTrainSamples`), for comparing the course of two runs.
pub(super) fn log_train_samples(simulation: &Simulation, time: f64, log: &mut String) {
    let world = simulation.vehicles();
    for id in world.ids() {
        let Some(driver) = simulation.driver(id) else {
            continue;
        };
        if !driver.flags.primary {
            continue;
        }
        let Some(vehicle) = world.vehicle(id) else {
            continue;
        };
        let Some(body) = world.fleet().vehicle(id) else {
            continue;
        };
        let _ = writeln!(
            log,
            "test: sample at {:.0} s, {}, station {}, {:.3} km run, {:.1} km/h",
            time,
            vehicle.name(),
            driver.service.run.index,
            body.state.body.distance,
            body.state.body.velocity * 3.6
        );
    }
}

/// Writes `log.txt` and `errors.txt` into the folder for what a run leaves.
pub(super) fn write_outputs(out_dir: Option<&Path>, log: &str, errors: &[String]) {
    let Some(dir) = out_dir else { return };
    let _ = fs::create_dir_all(dir);
    let _ = fs::write(dir.join("log.txt"), log);
    let err_text = if errors.is_empty() {
        String::new()
    } else {
        errors.join("\n") + "\n"
    };
    let _ = fs::write(dir.join("errors.txt"), err_text);
}
