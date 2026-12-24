// SPDX-License-Identifier: MPL-2.0
//! Real vehicles brought from cold to moving by somebody who only does what the assistant says.

mod support;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use rayon::prelude::*;
use rsz_physics::VehicleDefinition;
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vehicle_def::fiz::{Category, Couplings};
use rsz_vehicle_def::{VehicleSource, read_vehicle};
use support::{Disk, Models, Trip, definitions, from_cold_to_moving, installation, kit, vehicle};

/// The unit: the driving trailer, the motor car and the other trailer.
const UNIT: [&str; 3] = [
    "pkp/en57_v1/6baiii_led",
    "pkp/en57_v1/6bsiii",
    "pkp/en57_v1/6bbiii_led",
];

fn trip(folder: PathBuf, train: &[&str]) -> Trip {
    let disk = Disk(folder);
    let cars: Vec<_> = train
        .iter()
        .map(|path| vehicle(&disk, path).expect("the vehicle can be read"))
        .collect();
    let cabs = kit(&disk, &cars[0], &mut Models::new());
    let definitions: Vec<_> = cars
        .into_iter()
        .map(|car| VehicleDefinition::new(car.type_name, car.fiz).expect("a vehicle comes of it"))
        .collect();
    Trip::new(&definitions, Arc::clone(&cabs), Couplings(255), 3300.0)
}

fn drive(train: &[&str]) {
    if let Some(folder) = installation() {
        drive_from(folder, train);
    }
}

fn drive_from(folder: PathBuf, train: &[&str]) {
    let mut trip = trip(folder, train);
    match from_cold_to_moving(&mut trip) {
        Ok((ready, moving)) => {
            println!(
                "{}: ready after {ready:.0} s, moving after {moving:.0} s\n{}",
                train[0],
                trip.story()
            );
        }
        Err(story) => panic!("{}: {story}", train[0]),
    }
}

/// The files of a folder, with a generator set added to every vehicle: no vehicle of an installation has one.
struct WithGenset(Disk);

impl Files for WithGenset {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        const KEYS: &str = " GensetPower=520 GensetVoltage=3000 GensetIdleRPM=700 GensetMaxRPM=1800 GensetStartTime=8 \
                            GensetSpinUpTime=3 GensetPmaxRatio=0.85 GensetFuelCapacity=400";
        let file = self.0.open(path)?;
        if !path.to_ascii_lowercase().contains(".fiz") {
            return Ok(file);
        }
        let mut changed = Vec::new();
        for line in file.as_slice().split_inclusive(|byte| *byte == b'\n') {
            let end = line
                .iter()
                .rposition(|byte| !b"\r\n".contains(byte))
                .map_or(0, |last| last + 1);
            changed.extend(&line[..end]);
            if line.starts_with(b"Power:") {
                changed.extend(KEYS.as_bytes());
            }
            changed.extend(&line[end..]);
        }
        Ok(FileBytes::new(changed))
    }
}

/// A dual-mode locomotive from its files to its cab: without a wire it is woken, put on its generator set and driven off, all by the
/// commands of the cab.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_dual_mode_locomotive_goes_without_a_wire() {
    use rsz_input::Command as C;
    use rsz_vehicle_def::cab::Lamp;

    let Some(folder) = installation() else { return };
    let files = WithGenset(Disk(folder.clone()));
    let source = VehicleSource {
        folder: "dynamic/pkp/e6act_v2/",
        type_name: "e6acta",
        name: "e6acta",
        skin: "none",
    };
    let car = read_vehicle(&files, source, None, &Diagnostics::default()).expect("it can be read");
    assert!(car.fiz.power.genset.is_some(), "the keys are in the file");
    let cabs = kit(&Disk(folder), &car, &mut Models::new());
    let definition = VehicleDefinition::new(car.type_name, car.fiz).expect("a vehicle comes of it");
    let mut trip = Trip::new(&[definition], cabs, Couplings(255), 0.0);
    let click = |trip: &mut Trip, command: C, seconds: f64| {
        trip.press(command);
        trip.wait(seconds);
        trip.release(command);
        trip.wait(0.5);
    };
    let genset = |trip: &Trip| trip.rig.state(trip.vehicles[0]).electrics.genset.clone();

    click(&mut trip, C::BatteryEnable, 0.5);
    click(&mut trip, C::CabActivationEnable, 0.5);
    click(&mut trip, C::GensetEnable, 0.5);
    trip.wait(20.0);
    // on the catenary position it runs and feeds nothing
    assert!(genset(&trip).active);
    click(&mut trip, C::TractionModeGenset, 0.5);
    assert!(rsz_physics::electrics::sources::genset_selected(
        trip.rig.state(trip.vehicles[0])
    ));
    assert_eq!(trip.cab.panel().is_lit(Lamp::Genset), genset(&trip).active);
    assert!(
        trip.cab.panel().is_lit(Lamp::TractionGenset) && !trip.cab.panel().is_lit(Lamp::TractionCatenary)
    );
    // the newcomer is led from here, and doesn't ask for a pantograph
    let moved = from_cold_to_moving(&mut trip);
    assert!(moved.is_ok(), "{}", moved.err().unwrap_or_default());
    let set = genset(&trip);
    assert!(set.fuel_level < 400.0 && set.output > 0.0, "{set:?}");
    // stopped it cuts the traction off
    click(&mut trip, C::GensetDisable, 0.5);
    trip.wait(15.0);
    assert!(!genset(&trip).active && !trip.cab.panel().is_lit(Lamp::Genset));
    let state = trip.rig.state(trip.vehicles[0]);
    assert!(!state.traction.main.line_breaker.closed);
}

/// The locomotive of our own content, whose cab has the submodels its models have.
#[test]
fn our_own_locomotive_goes_from_cold_to_moving() {
    let content = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/testowo");
    drive_from(PathBuf::from(content), &["testowo/tek4"]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn eu07_goes_from_cold_to_moving() {
    drive(&["pkp/303e_v1/303e"]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn en57_goes_from_cold_to_moving() {
    drive(&UNIT);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn sm42_goes_from_cold_to_moving() {
    drive(&["pkp/sm42_v1/6da"]);
}

/// Not a promise, but a measure: one vehicle with motors of every folder of the installation, alone under the wire. What the
/// assistant can't bring to moving is told with its last advice.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn how_many_kinds_the_assistant_gets_moving() {
    let Some(folder) = installation() else { return };
    let disk = Disk(folder.clone());
    let mut kinds: Vec<_> = definitions(&folder.join("dynamic")).into_values().collect();
    kinds.retain(|paths| !paths.is_empty());
    let outcomes: Vec<_> = kinds
        .par_iter()
        .filter_map(|paths| {
            let (path, car) = paths.iter().find_map(|path| {
                let car = vehicle(&disk, path).ok()?;
                let is_train = car.fiz.body.category == Category::Train;
                (is_train && car.fiz.body.power > 1.0 && car.mmd.cabs.front.is_some()).then_some((path, car))
            })?;
            let cabs = kit(&disk, &car, &mut Models::new());
            let engine = car.fiz.engine.kind;
            let definition = VehicleDefinition::new(car.type_name, car.fiz).ok()?;
            let mut trip = Trip::new(&[definition], cabs, Couplings(255), 3300.0);
            let is_moving = from_cold_to_moving(&mut trip).is_ok();
            let last = trip.log.last().map(|(time, line)| format!("{time:.0} s: {line}"));
            let brakes = trip.brakes();
            Some((
                path.clone(),
                engine,
                is_moving,
                last.unwrap_or_default() + "\n" + &brakes,
            ))
        })
        .collect();
    let moving = outcomes.iter().filter(|(_, _, is_moving, _)| *is_moving).count();
    println!("SUMMARY {moving} of {} kinds get moving", outcomes.len());
    for (path, engine, _, last) in outcomes.iter().filter(|(_, _, is_moving, _)| !is_moving) {
        println!("SUMMARY   {path} ({engine:?}) {last}");
    }
    assert!(moving > 0);
}
