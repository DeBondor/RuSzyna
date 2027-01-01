// SPDX-License-Identifier: MPL-2.0
//! Whether a scenery goes the same way with its logic by regions and without: the same drive is made twice, and its whole state is compared
//! once in a while. With the regions the drive is also saved and read again half way, and has to end the same.
//!
//! ```text
//! cargo run -p rsz-sim --example regions -- l053_poranek.scn [seconds=120] [after=10] [every=10]
//! ```
//!
//! `after` is how long a region stays which nobody needs, in seconds. `RSZ_MASZYNA_DIR` names the installation.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::process::ExitCode;
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::regions::Settings;
use rsz_sim::{FRAME, Rules, Saved, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};

struct Drive {
    /// The state at each look, as a number.
    states: Vec<u64>,
    /// The state at the end.
    last: Vec<u8>,
}

fn state(simulation: &Simulation) -> Vec<u8> {
    let saved = simulation.save().expect("a drive can be saved");
    saved.to_bytes().expect("a state can be written")
}

fn number(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Goes along, and looks at the state every so many frames. In the middle the drive is read again from what was saved, if that is wanted.
fn drive(content: &Arc<Content>, frames: u64, every: u64, read_again: bool) -> Drive {
    let mut simulation = Simulation::new(content, Rules::default());
    let start = simulation.vehicles().vehicles().next();
    let start = start.map_or(DVec3::ZERO, |vehicle| vehicle.state.frame.position);
    simulation.enter_alone("Test", start + DVec3::new(4.0, 1.7, 0.0), 0.0);
    println!(
        "  {} tracks, {} vehicles, {} drivers, {:?}",
        simulation.network().tracks().len(),
        simulation.vehicles().ids().len(),
        simulation.drivers().iter().count(),
        simulation.regions(),
    );
    let mut states = Vec::new();
    for frame in 1..=frames {
        simulation.step();
        simulation.take_happenings();
        if frame.is_multiple_of(every) {
            let bytes = state(&simulation);
            states.push(number(&bytes));
            if read_again && frame / every == frames / every / 2 {
                let saved = Saved::from_bytes(&bytes).expect("it was just written");
                simulation = Simulation::restore(content, &saved).expect("it is of this scenery");
            }
        }
    }
    println!("  at the end {:?}", simulation.regions());
    Drive {
        states,
        last: state(&simulation),
    }
}

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let scenery = arguments.next().expect("the name of a scenery");
    let told: BTreeMap<String, f64> = arguments
        .filter_map(|word| {
            let (key, value) = word.split_once('=')?;
            Some((key.to_owned(), value.parse().ok()?))
        })
        .collect();
    let number = |key: &str, usual: f64| told.get(key).copied().unwrap_or(usual);
    let frames = (number("seconds", 120.0) / FRAME) as u64;
    let every = ((number("every", 10.0) / FRAME) as u64).max(1);
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").expect("RSZ_MASZYNA_DIR names the installation");
    let layer = Layer::scan(LayerSource::installation(folder)).expect("the installation can be read");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts");
    let by_regions = Settings {
        on: true,
        after: number("after", 10.0),
        ..Settings::default()
    };
    let mut drives = Vec::new();
    for regions in [Settings::default(), by_regions] {
        let wish = Wish {
            scenery: scenery.clone(),
            regions,
            ..Wish::default()
        };
        let content = Content::load(files.clone(), &wish, &Watch::new()).expect("the scenery can be read");
        for read_again in [false, true] {
            println!("{scenery}, by regions: {}, read again: {read_again}", regions.on);
            drives.push(drive(&content, frames, every, read_again));
        }
    }
    let differs = |one: &Drive, other: &Drive| {
        let first = one.states.iter().zip(&other.states).position(|(a, b)| a != b);
        first.or((one.last != other.last).then_some(one.states.len()))
    };
    let mut is_same = true;
    for (name, one, other) in [("the drive", 0, 2), ("the drive read again", 1, 3)] {
        match differs(&drives[one], &drives[other]) {
            None => println!(
                "{name} is the same with the regions and without, {} states",
                drives[one].states.len()
            ),
            Some(look) => {
                println!("{name} DIFFERS from the state {look} on");
                is_same = false;
            }
        }
    }
    if is_same {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
