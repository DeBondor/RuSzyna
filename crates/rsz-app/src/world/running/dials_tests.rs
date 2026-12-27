// SPDX-License-Identifier: MPL-2.0
//! Does each needle point to where its dial says? The numbers are taken from the text of the definitions once more, and worked out here
//! as `TGauge::GetScaledValue` and `UpdateAnimation` do, apart from all that reads and moves the gauges in the game.
//!
//! For all vehicles of an installation: `cargo test -p rsz-app --lib dials_tests -- --ignored --nocapture`, as in `seen_tests`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rsz_cab::gauge::Subject;
use rsz_cab::{CabParts, Movement, Panel};
use rsz_vfs::Vfs;

use super::seen_tests::{Tally, definitions};
use crate::content::files::{mount, own_world};

/// The dials with a scale for 0.1 MPa, while the values are in bar (`Load(Parser, DynamicObject, 0.1)`).
const PRESSURES: [&str; 13] = [
    "brakes:",
    "brakepress:",
    "brakepressb:",
    "pipepress:",
    "pipepressb:",
    "scndpress:",
    "limpipepress:",
    "cntrlpress:",
    "springbrakepress:",
    "epctrlvalue:",
    "compressor:",
    "compressorb:",
    "pantpress:",
];

/// A control as the file has it.
#[derive(Clone, Debug, Default)]
struct Written {
    motion: String,
    scale: f64,
    offset: f64,
    end: Option<(f64, f64)>,
    table: Vec<(f64, f64)>,
}

impl Written {
    fn shown(&self, value: f64) -> f64 {
        if !self.table.is_empty() {
            let after = self.table.iter().position(|(at, _)| *at > value);
            return match after {
                Some(0) => self.table[0].1,
                None => self.table[self.table.len() - 1].1,
                Some(after) => {
                    let ((from, low), (to, high)) = (self.table[after - 1], self.table[after]);
                    low + (high - low) * (value - from) / (to - from)
                }
            };
        }
        let scale = match self.end {
            Some((end, last)) if end != 0.0 => {
                self.scale + (last - self.scale) * (value / end).clamp(0.0, 1.0)
            }
            _ => self.scale,
        };
        value * scale + self.offset
    }

    fn agrees(&self, value: f64, movement: Movement) -> bool {
        let shown = self.shown(value);
        let near = |own: f32| (f64::from(own) - shown).abs() <= 1e-4 + shown.abs() * 1e-4;
        match movement {
            Movement::Turn(turns) | Movement::Wiper(turns) | Movement::Knob(turns) => near(turns),
            Movement::Slide(metres) => near(metres),
            Movement::Digits(drums) => {
                // the whole number, the ones on the drum 0; single precision may fall just under one
                [shown - 1e-3 * (1.0 + shown.abs() * 1e-3), shown, shown + 1e-3]
                    .iter()
                    .any(|shown| {
                        let digits = format!("{:010}", shown.floor().abs() as u64);
                        let digits = digits.bytes().rev().map(|digit| f32::from(digit - b'0') * -0.1);
                        digits.zip(drums).all(|(digit, drum)| (digit - drum).abs() < 1e-4)
                    })
            }
            Movement::None => true,
        }
    }
}

/// All controls written in a text, by the key and the submodel in small letters.
fn written(text: &str) -> BTreeMap<(String, String), Vec<Written>> {
    let bare: String = text
        .lines()
        .map(|line| line.split("//").next().unwrap_or_default())
        .flat_map(|line| [line, "\n"])
        .collect();
    let mut bare = bare.to_lowercase();
    for sign in ["{", "}", "[", "]"] {
        bare = bare.replace(sign, &format!(" {sign} "));
    }
    let words: Vec<&str> = bare
        .split(|sign: char| sign.is_whitespace() || sign == ',' || sign == ';')
        .collect();
    let words: Vec<&str> = words.into_iter().filter(|word| !word.is_empty()).collect();
    let mut found: BTreeMap<(String, String), Vec<Written>> = BTreeMap::new();
    for (at, motion) in words.iter().enumerate() {
        let is_motion = ["rot", "rotvar", "mov", "movvar", "wip", "dgt"].contains(motion);
        let number = |after: usize| words.get(at + after)?.parse::<f64>().ok();
        let (Some(scale), Some(offset), Some(submodel)) =
            (number(1), number(2), at.checked_sub(1).map(|at| words[at]))
        else {
            continue;
        };
        let before = |back: usize| at.checked_sub(back).map(|at| words[at]).unwrap_or_default();
        let is_block = before(2) == "{";
        let mut key = before(if is_block { 3 } else { 2 });
        if key.parse::<f64>().is_ok() {
            // two numbers stand between the key and what it shows
            key = before(if is_block { 5 } else { 4 });
        }
        if !is_motion || !key.ends_with(':') {
            continue;
        }
        let is_pressure = PRESSURES.contains(&key);
        let unit = if is_pressure { 0.1 } else { 1.0 };
        let ends = motion.ends_with("var");
        let mut table = Vec::new();
        if is_block {
            let block = words[at..].iter().take_while(|word| **word != "}");
            let mut numbers = block.skip_while(|word| **word != "scaletable:").skip(2);
            while let (Some(value), Some(shown)) = (
                numbers.next().and_then(|word| word.parse::<f64>().ok()),
                numbers.next().and_then(|word| word.parse::<f64>().ok()),
            ) {
                table.push((value / unit, shown));
            }
        }
        table.sort_by(|one: &(f64, f64), other| one.0.total_cmp(&other.0));
        found
            .entry((key.to_owned(), submodel.to_owned()))
            .or_default()
            .push(Written {
                motion: (*motion).to_owned(),
                scale: scale * unit,
                offset,
                end: number(4)
                    .zip(number(5))
                    .filter(|_| ends)
                    .map(|(end, last)| (end, last * unit)),
                table,
            });
    }
    found
}

/// The text of a definition with those of the files it includes from its folder.
fn text_of(files: &Vfs, folder: &str, name: &str, depth: usize) -> String {
    let Some(bytes) = files
        .find(&format!("{folder}{name}"))
        .and_then(|file| file.read().ok())
    else {
        return String::new();
    };
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if depth > 0 {
        let words: Vec<String> = text
            .split_whitespace()
            .map(|word| word.replace('\\', "/"))
            .collect();
        for pair in words
            .windows(2)
            .filter(|pair| pair[0].eq_ignore_ascii_case("include"))
        {
            text.push('\n');
            text.push_str(&text_of(files, folder, &pair[1], depth - 1));
        }
    }
    text
}

/// What the dials of a vehicle are compared with: how many gauges were, and what is wrong with which.
fn compare(files: &Vfs, folder: &str, name: &str) -> (usize, Vec<String>) {
    let folder = format!("dynamic/{folder}/");
    let source = rsz_vehicle_def::VehicleSource {
        folder: &folder,
        type_name: name,
        name,
        skin: "none",
    };
    let Ok(def) = rsz_vehicle_def::read_vehicle(files, source, None, &Default::default()) else {
        return (0, Vec::new());
    };
    let written = written(&text_of(files, &folder, &format!("{name}.mmd"), 3));
    let (mut compared, mut faults) = (0, Vec::new());
    let cabs = &def.mmd.cabs;
    for cab in [&cabs.front, &cabs.middle, &cabs.rear].into_iter().flatten() {
        let panel = Panel::new(Some(cab), &CabParts::everything());
        for (at, gauge) in panel.gauges().iter().enumerate() {
            let Some(own) = panel.definition_of(at).and_then(|at| cab.controls.get(at)) else {
                continue;
            };
            let key = match gauge.shows {
                Subject::Control(control) => control.key().to_string(),
                Subject::Drive { .. } => "eimscreen:".to_owned(),
                Subject::UnitPressure { .. } => "brakes:".to_owned(),
                _ => continue,
            };
            let submodel = own.gauge.submodel.to_lowercase();
            // one put together of the words given to an include isn't found
            let Some(written) = written.get(&(key.clone(), submodel.clone())) else {
                continue;
            };
            compared += 1;
            let right = |written: &Written| {
                [0.0, 0.5, 1.0, 3.7, 5.0, 8.0, 63.0, 111.0, 2900.0]
                    .into_iter()
                    .all(|value| {
                        let mut gauge = gauge.clone();
                        gauge.put(value);
                        let pose = gauge.poses().next().map(|pose| pose.movement);
                        pose.is_none_or(|movement| written.agrees(f64::from(value), movement))
                    })
            };
            if !written.iter().any(right) {
                let motion = &written[0].motion;
                faults.push(format!(
                    "{key} {motion}, a table: {}",
                    !written[0].table.is_empty()
                ));
            }
        }
    }
    (compared, faults)
}

#[test]
fn the_needles_of_our_own_cab_point_where_its_dials_say() {
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let (compared, faults) = compare(&files, "testowo", "tek4");
    assert!(compared > 50, "{compared}");
    assert_eq!(faults, Vec::<String>::new());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_needles_of_any_cab_point_where_their_dials_say() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let files = mount(&game, None, None, false).expect("the installation");
    let all = definitions(&game);
    let (next, compared) = (
        std::sync::atomic::AtomicUsize::new(0),
        std::sync::atomic::AtomicUsize::new(0),
    );
    let wrong = Tally::default();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                while let Some((folder, name)) =
                    all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let (count, faults) = compare(&files, folder, name);
                    compared.fetch_add(count, std::sync::atomic::Ordering::Relaxed);
                    for fault in faults {
                        wrong.add(fault, &format!("{folder}/{name}"));
                    }
                }
            });
        }
    });
    println!("{} gauges compared", compared.into_inner());
    assert_eq!(
        wrong.print("needles which point elsewhere than their dials say"),
        0
    );
}
