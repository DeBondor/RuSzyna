// SPDX-License-Identifier: MPL-2.0
//! The cab of every vehicle of an installation: it is built and shown, and what can't be worked in it is counted.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rayon::prelude::*;
use rsz_cab::hands::commands_of;
use rsz_cab::{CabInput, is_handled};
use rsz_input::{Command, Phase};
use rsz_physics::VehicleDefinition;
use rsz_vehicle_def::cab::{CabPlace, Control};
use rsz_vehicle_def::fiz::Couplings;
use support::{Disk, Models, Trip, installation, kit, vehicle};

/// What was found of one folder of vehicles.
#[derive(Default)]
struct Found {
    vehicles: usize,
    cabs: usize,
    gauges: usize,
    absent: usize,
    lamps: usize,
    screens: usize,
    /// Controls to be worked which are in a cab, and have no command for a click.
    silent: BTreeMap<String, usize>,
    /// The commands some control of a cab gives.
    reached: BTreeSet<Command>,
    faults: Vec<String>,
}

impl Found {
    fn join(mut self, other: Self) -> Self {
        self.vehicles += other.vehicles;
        self.cabs += other.cabs;
        self.gauges += other.gauges;
        self.absent += other.absent;
        self.lamps += other.lamps;
        self.screens += other.screens;
        for (name, count) in other.silent {
            *self.silent.entry(name).or_default() += count;
        }
        self.reached.extend(other.reached);
        self.faults.extend(other.faults);
        self
    }
}

fn definitions(root: &Path) -> BTreeMap<String, Vec<String>> {
    let mut folders: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("mmd")) {
            continue;
        }
        let has_physics = path.with_extension("fiz").is_file();
        let below = path.strip_prefix(root).ok().map(|below| below.with_extension(""));
        if let Some(below) = below.as_deref().and_then(Path::to_str).filter(|_| has_physics) {
            let below = below.replace('\\', "/");
            let folder = below.rsplit_once('/').map_or("", |(folder, _)| folder).to_owned();
            folders.entry(folder).or_default().push(below);
        }
    }
    folders
}

/// A needle, a counter or a wiper: nothing to be worked.
fn is_worked(control: Control) -> bool {
    let key = control.key();
    let name = key.trim_end_matches(':');
    ["_sw", "_bt", "ctrl", "key", "brake", "button"].iter().any(|ending| name.ends_with(ending))
}

fn look_at(disk: &Disk, path: &str, models: &mut Models, found: &mut Found) -> Result<(), String> {
    let def = vehicle(disk, path).map_err(|error| error.to_string())?;
    let places: Vec<_> = CabPlace::ALL.into_iter().filter(|place| def.mmd.cabs.get(*place).is_some()).collect();
    if places.is_empty() {
        return Ok(());
    }
    let kit = kit(disk, &def, models);
    let definition = VehicleDefinition::new(def.type_name, def.fiz).map_err(|error| error.to_string())?;
    let mut trip = Trip::new(&[definition], kit, Couplings(255), 0.0);
    found.vehicles += 1;
    for place in places {
        if !trip.cab.show(&mut trip.rig.fleet, place) {
            return Err(format!("{place:?} can't be shown"));
        }
        found.cabs += 1;
        let panel = trip.cab.panel();
        found.gauges += panel.gauges().iter().filter(|gauge| gauge.is_present()).count();
        found.absent += panel.gauges().iter().filter(|gauge| gauge.is_defined() && !gauge.is_present()).count();
        found.lamps += panel.lamps().len();
        found.screens += trip.cab.definition().map_or(0, |cab| cab.screens.len());
        for control in trip.cab.controls().collect::<BTreeSet<_>>() {
            let commands = commands_of(control);
            found.reached.extend(commands.into_iter().flatten());
            if commands == [None; 2] && is_worked(control) {
                *found.silent.entry(control.key()).or_default() += 1;
            }
        }
        // the battery on, a moment of life, and every pose is a number
        trip.cab.receive(&CabInput::new(Command::BatteryToggle, Phase::Press), &mut trip.rig.fleet);
        for _ in 0..5 {
            trip.frame();
        }
        for pose in trip.cab.poses() {
            if !format!("{:?}", pose.movement).split(|c: char| !c.is_alphanumeric()).all(|word| word != "NaN" && word != "inf") {
                return Err(format!("{} moves to {:?}", pose.submodel, pose.movement));
            }
        }
    }
    let faults = trip.cab.take_faults();
    if faults.is_empty() { Ok(()) } else { Err(format!("{faults:?}")) }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_cab_of_every_vehicle_is_built() {
    let Some(folder) = installation() else { return };
    let folders: Vec<_> = definitions(&folder.join("dynamic")).into_values().collect();
    let disk = Disk(folder);
    let found = folders
        .par_iter()
        .map(|paths| {
            let (mut found, mut models) = (Found::default(), Models::new());
            for path in paths {
                if let Err(fault) = look_at(&disk, path, &mut models, &mut found) {
                    found.faults.push(format!("{path}: {fault}"));
                }
            }
            found
        })
        .reduce(Found::default, Found::join);
    println!(
        "SUMMARY {} vehicles, {} cabs, {} controls and needles ({} without a submodel), {} lamps, {} screens",
        found.vehicles, found.cabs, found.gauges, found.absent, found.lamps, found.screens
    );
    println!("SUMMARY controls without a command: {:?}", found.silent);
    let unreached: Vec<_> = Command::ALL
        .iter()
        .filter(|command| is_handled(**command) && !found.reached.contains(command))
        .map(|command| command.name())
        .collect();
    println!("SUMMARY {} commands no control of any cab gives: {}", unreached.len(), unreached.join(" "));
    println!("SUMMARY {} faults", found.faults.len());
    for fault in found.faults.iter().take(40) {
        println!("SUMMARY   {fault}");
    }
    assert!(found.cabs > 0);
    assert!(found.faults.is_empty(), "{} vehicles have faults", found.faults.len());
}
