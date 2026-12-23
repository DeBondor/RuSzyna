// SPDX-License-Identifier: MPL-2.0
//! The definitions of a real installation against what the C++ makes of them.
//!
//! The variable `RSZ_CPP_PARAMS_DIR` names a folder of the dumps of `tools/cpp-reference` (`cpp-reference params --out`): a
//! file for each definition with a `Field=value` in a line, as read and before the vehicle is set up. `reference.txt` has the
//! names of the C++ beside those of this crate: `*` is an index, a list of words is an enum in the order of the C++, `@` a
//! list which is given below, `!` a value which has to be worked out.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use rsz_text::{Diagnostics, FileBytes, Files};
use serde_json::Value;

use super::*;

const NAMES: &str = include_str!("reference.txt");

/// Fields of the C++ which differ between vehicles, and which `reference.txt` leaves out on purpose.
const LEFT_OUT: &[&str] = &[
    // the vehicle, not its type
    "Name",
    "TypeName",
    "chkPath",
    // the bytes it is kept in are those of the generator, if there was one before
    "HeatingPowerSource.RPowerCable.SteamPressure",
    // worked out from others, or the state of a running vehicle
    "Couplers.*.physics.*",
    "TurboTest",
    "brakes.config.pipePressureRange",
    "brakes.config.pressureTable.*.BrakeType",
    "brakes.controlReservoirPressure",
    "brakes.delaySetting",
    "brakes.loadSetting",
    "brakes.spring.pneumaticConnection",
    "brakes.spring.shutOff",
    "diesel.governorMinRevolutions",
    "lowVoltage.batteryVoltage",
    "nmax",
];

struct Disk(PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

/// The name of the C++, that of this crate, and how the value is told.
struct Name {
    theirs: Vec<String>,
    ours: String,
    how: &'static str,
}

fn names() -> Vec<Name> {
    let name = |theirs: &str, ours: &str, how| Name {
        theirs: theirs.split('.').map(str::to_owned).collect(),
        ours: ours.to_owned(),
        how,
    };
    let lines: Vec<Vec<&str>> = NAMES.lines().map(|line| line.split(' ').collect()).collect();
    let mut names = Vec::new();
    for line in &lines {
        let how = line.get(2).copied().unwrap_or_default();
        if line[0] == "@source" {
        } else if how == "@source" {
            for part in lines.iter().filter(|line| line[0] == "@source") {
                let how = part.get(3).copied().unwrap_or_default();
                names.push(name(
                    &format!("{}{}", line[0], part[1]),
                    &format!("{}{}", line[1], part[2]),
                    how,
                ));
            }
        } else {
            names.push(name(line[0], line[1], how));
        }
    }
    names
}

/// The index which stands for `*`, if the name fits.
fn fits(pattern: &[String], name: &[&str]) -> Option<Option<i32>> {
    let mut index = None;
    if pattern.len() != name.len()
        && pattern
            .last()
            .is_none_or(|last| last != "*" || pattern.len() > name.len())
    {
        return None;
    }
    for (part, text) in pattern.iter().zip(name) {
        if part == "*" {
            index = index.or(text.parse().ok());
        } else if part != text {
            return None;
        }
    }
    Some(index)
}

/// The number of the C++ for a word.
fn number(word: &str, how: &str) -> Option<usize> {
    let order = match how {
        "@start" => "Disabled,Manual,Automatic,Mixed,Converter,Battery,Direction",
        "@doors" => "Passenger,Driver,Automatic,Conductor,Mixed",
        "@dynamic" => "None,Passive,Switch,-,Reversal,-,-,-,Automatic",
        "@engine" => {
            "None,Dumb,WheelsDriven,ElectricSeriesMotor,ElectricInductionMotor,DieselEngine,SteamEngine,DieselElectric,Main"
        }
        "@handle" => {
            "NoHandle,West,FV4a,M394,M254,FVE408,FVel6,D2,Knorr,FD1,BS2,Test,St113,MHZ_P,MHZ_T,MHZ_EN57,MHZ_K5P,MHZ_K8P,MHZ_6P"
        }
        order => order,
    };
    order.split(',').position(|known| known == word)
}

fn worked_out(def: &FizDef, what: &str) -> f64 {
    let brakes = &def.brakes;
    let rail = if brakes.magnetic_rail_brake { 128.0 } else { 0.0 };
    match what {
        "category" => def.body.category.flag().into(),
        "method" => f64::from(brakes.friction_pair.id()) + rail,
        "delays" => brakes.available_delays.flags().into(),
        "modes" => brakes.available_modes.flags().into(),
        "anti_slip" => match brakes.anti_slip {
            AntiSlipBrake::None => 0.0,
            AntiSlipBrake::Manual => 1.0,
            AntiSlipBrake::Automatic => 2.0,
            AntiSlipBrake::Present => 128.0,
        },
        "step" => {
            if def.doors.step_shifts {
                1.0
            } else {
                2.0
            }
        }
        "converter" => f64::from(u8::from(def.diesel.torque_converter.is_some())),
        "retarder" => f64::from(u8::from(
            def.diesel
                .torque_converter
                .as_ref()
                .is_some_and(|converter| converter.retarder.is_some()),
        )),
        _ => panic!("{what}?"),
    }
}

/// Whether the value of the C++ is ours. One of 32 bits is written there with as many digits as that needs.
fn same(theirs: &str, ours: f64) -> bool {
    let Ok(theirs) = theirs.parse::<f64>() else {
        return false;
    };
    #[allow(clippy::float_cmp, clippy::cast_possible_truncation)]
    let same = theirs == ours || (f64::from(ours as f32) == ours && theirs as f32 == ours as f32);
    same
}

/// `None` where our type of source or part doesn't have the figure at all.
fn compare(
    def: &FizDef,
    json: &Value,
    name: &Name,
    index: Option<i32>,
    theirs: &str,
) -> Option<Result<(), String>> {
    let told =
        |ours: &dyn std::fmt::Display, same: bool| Some(if same { Ok(()) } else { Err(ours.to_string()) });
    if name.ours == "!second_in_main" {
        return told(
            &def.control.second_in_main,
            (theirs != "0") == def.control.second_in_main,
        );
    }
    if name.ours == "!pipe_high" {
        let (theirs, ours) = (theirs.parse::<f64>().unwrap(), def.brakes.pipe_high_pressure);
        // one which isn't given differs a little from vehicle to vehicle there
        let near = if def.brakes.pipe_pressure_given { 0.0 } else { 0.01 };
        return told(&ours, (theirs - ours).abs() <= near);
    }
    if let Some(what) = name.ours.strip_prefix('!') {
        let ours = worked_out(def, what);
        return told(&ours, same(theirs, ours));
    }
    let mut value = json;
    for part in name.ours.split('.') {
        let next = match (part, value) {
            ("*" | "*-1", Value::Array(list)) => {
                let index = index? - i32::from(part == "*-1");
                match usize::try_from(index) {
                    Ok(index) => list.get(index),
                    Err(_) => return None, // the zeroth position of the compressor is a constant
                }
            }
            ("*", Value::Object(map)) => map.get(&index?.to_string()),
            (part, value) => match value.get(part) {
                None if value.is_object() || value.is_null() || value.is_string() => return None,
                found => found,
            },
        };
        match next {
            Some(next) => value = next,
            // rows the file doesn't have are zeroes in the C++
            None if name.ours.ends_with("cab_light") => return told(&"no such row", theirs == "-1"),
            None => return told(&"no such row", theirs.is_empty() || same(theirs, 0.0)),
        }
    }
    match value {
        Value::Number(ours) => told(ours, same(theirs, ours.as_f64()?)),
        Value::Bool(ours) => told(ours, same(theirs, f64::from(u8::from(*ours)))),
        // the light of the cab a preset leaves alone
        Value::Null => told(&"null", theirs == "-1"),
        Value::String(ours) if name.how.is_empty() => told(ours, ours == theirs),
        Value::String(ours) => told(
            ours,
            number(ours, name.how).is_some_and(|ours| theirs == ours.to_string()),
        ),
        _ => panic!("{} is no value", name.ours),
    }
}

/// What the comparison of a file found: fields compared, those with no name here, and those which differ.
#[derive(Default)]
struct Found {
    compared: usize,
    unknown: BTreeMap<String, BTreeSet<String>>,
    differ: BTreeMap<String, Vec<String>>,
}

/// `only`: the dumps are of vehicles which are set up, and just these fields of them are looked at.
fn file(root: &Path, dumps: &Path, path: &Path, names: &[Name], only: &[&str]) -> Found {
    let mut found = Found::default();
    let inner = path
        .strip_prefix(dumps)
        .unwrap()
        .to_str()
        .unwrap()
        .replace('\\', "/");
    let (folder, file) = inner.trim_end_matches(".txt").rsplit_once('/').unwrap();
    let disk = Disk(root.to_owned());
    let diagnostics = Diagnostics::default();
    let reader = Reader::open(
        &disk,
        &format!("dynamic/{folder}/"),
        &format!("{file}.fiz"),
        &diagnostics,
    )
    .unwrap();
    let parser = Parser::default();
    let def = if only.is_empty() {
        parser.read(reader).0.def
    } else {
        parser.run(reader)
    };
    let json = serde_json::to_value(&def).unwrap();
    let mut curves: BTreeMap<&str, Vec<(f64, f64)>> = BTreeMap::new();
    for line in fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let Some((key, theirs)) = line.split_once('=') else {
            continue;
        };
        if !only.is_empty() && !only.contains(&key) {
            continue;
        }
        for (table, _) in tables(&def) {
            if let Some(argument) = key.strip_prefix(table).and_then(|key| key.strip_prefix('.')) {
                curves
                    .entry(table)
                    .or_default()
                    .push((argument.parse().unwrap(), theirs.parse().unwrap()));
            }
        }
        if tables(&def).iter().any(|(table, _)| key.starts_with(table)) {
            continue;
        }
        let parts: Vec<&str> = key.split('.').collect();
        let general = parts
            .iter()
            .map(|part| if part.parse::<i32>().is_ok() { "*" } else { part })
            .collect::<Vec<_>>()
            .join(".");
        let Some((name, index)) = names
            .iter()
            .find_map(|name| Some((name, fits(&name.theirs, &parts)?)))
        else {
            let values = found.unknown.entry(general).or_default();
            if values.len() < 3 {
                values.insert(theirs.to_owned());
            }
            continue;
        };
        match compare(&def, &json, name, index, theirs) {
            None => continue,
            Some(Ok(())) => {}
            Some(Err(ours)) => {
                found
                    .differ
                    .entry(general)
                    .or_default()
                    .push(format!("{inner} {key}: C++ {theirs}, here {ours}"));
            }
        }
        found.compared += 1;
    }
    if !only.is_empty() {
        return found;
    }
    for (table, curve) in tables(&def) {
        let mut theirs = curves.remove(table).unwrap_or_default();
        theirs.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.compared += theirs.len();
        // the dump has the arguments without their fractions
        let ours: Vec<_> = curve
            .points()
            .iter()
            .map(|(argument, value)| (argument.trunc(), *value))
            .collect();
        if theirs != ours {
            found
                .differ
                .entry(table.to_owned())
                .or_default()
                .push(format!("{inner}: C++ {theirs:?}, here {curve:?}"));
        }
    }
    found
}

fn tables(def: &FizDef) -> [(&'static str, &Curve); 4] {
    [
        ("diesel.momentTable", &def.diesel.moment_curve),
        ("diesel.speedMaxRevolutionsTable", &def.diesel.speed_revolutions),
        ("torqueConverter.table", &def.diesel.converter_curve),
        ("inductionMotor.maxPowerTable", &def.induction.max_power),
    ]
}

/// Compares all the dumps of the folder the variable names.
fn compare_all(variable: &str, only: &[&str]) {
    let folder = |variable| {
        std::env::var_os(variable)
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
    };
    let (Some(root), Some(dumps)) = (folder("RSZ_MASZYNA_DIR"), folder(variable)) else {
        return;
    };
    let files: Vec<PathBuf> = walkdir::WalkDir::new(&dumps)
        .into_iter()
        .filter_map(Result::ok)
        .map(walkdir::DirEntry::into_path)
        .filter(|path| path.extension().is_some_and(|ending| ending == "txt"))
        .collect();
    let names = names();
    let all = files
        .par_iter()
        .map(|path| file(&root, &dumps, path, &names, only))
        .reduce(Found::default, |mut all, one| {
            all.compared += one.compared;
            for (name, values) in one.unknown {
                all.unknown.entry(name).or_default().extend(values);
            }
            for (name, places) in one.differ {
                all.differ.entry(name).or_default().extend(places);
            }
            all
        });
    println!("{} definitions, {} fields compared", files.len(), all.compared);
    let left_out: Vec<Vec<String>> = LEFT_OUT
        .iter()
        .map(|name| name.split('.').map(str::to_owned).collect())
        .collect();
    let mut bad = 0;
    for (name, values) in all.unknown.iter().filter(|(_, values)| values.len() > 1) {
        let parts: Vec<&str> = name.split('.').collect();
        if !left_out.iter().any(|known| fits(known, &parts).is_some()) {
            println!(
                "not compared: {name} {:?}",
                values.iter().take(4).collect::<Vec<_>>()
            );
            bad += 1;
        }
    }
    for (name, places) in &all.differ {
        println!(
            "{name} differs {} times, as in\n  {}",
            places.len(),
            places.iter().take(3).cloned().collect::<Vec<_>>().join("\n  ")
        );
        bad += 1;
    }
    assert_eq!(bad, 0, "see above");
}

#[test]
#[ignore = "needs a MaSzyna installation and the dumps of tools/cpp-reference"]
fn every_definition_reads_as_in_the_original() {
    compare_all("RSZ_CPP_PARAMS_DIR", &[]);
}

/// `RSZ_CPP_SETUP_DIR` names a folder of dumps made with `--set-up`: what follows from the definition alone is the same.
#[test]
#[ignore = "needs a MaSzyna installation and the dumps of tools/cpp-reference --set-up"]
fn every_definition_is_completed_as_in_the_original() {
    let only = [
        "brakes.config.valveVolume",
        "brakes.config.pipeSection",
        "HeatingPowerSource.SourceType",
        "air.compressor.config.supply",
        "UniCtrlNoPowerPos",
        "SecuritySystem.MagnetLocation",
        "lowVoltage.config.batteryStart",
        "scndCtrlPosNo",
        "modernDimmerDefaultPosition",
        "LightsDefPos",
    ];
    compare_all("RSZ_CPP_SETUP_DIR", &only);
}
