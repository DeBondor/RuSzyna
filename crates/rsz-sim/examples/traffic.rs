// SPDX-License-Identifier: MPL-2.0
//! What a scenery with many trains costs, and whether its trains still keep their timetables: each station, each signal and the way
//! each train went are written into a file, so that two runs can be compared.
//!
//! ```text
//! cargo run --release -p rsz-sim --example traffic -- l053_poranek.scn [seconds=600] [radius=0] [threads=4] [log=out.txt]
//! ```
//!
//! `radius` is how far from everybody trains go without their forces, in metres; without it the rules decide. `RSZ_MASZYNA_DIR` names
//! the installation.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Instant;

use rsz_ai::Told;
use rsz_core::glam::DVec3;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{FRAME, Happening, Rules, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let scenery = arguments.next().expect("the name of a scenery");
    let told: BTreeMap<String, String> = arguments
        .filter_map(|word| {
            word.split_once('=')
                .map(|(key, value)| (key.into(), value.into()))
        })
        .collect();
    let number = |key: &str| told.get(key).and_then(|value| value.parse::<f64>().ok());
    let seconds = number("seconds").unwrap_or(600.0);
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").expect("RSZ_MASZYNA_DIR names the installation");
    let layer = Layer::scan(LayerSource::installation(folder)).expect("the installation can be read");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts");
    let wish = Wish {
        scenery: scenery.clone(),
        ..Wish::default()
    };
    let content = Content::load(files, &wish, &Watch::new()).expect("the scenery can be read");
    let mut rules = Rules::default();
    if let Some(radius) = number("radius") {
        rules.vehicles.kinematic_radius = radius;
    }
    if let Some(threads) = number("threads") {
        rules.threads = Some(threads as usize);
    }
    let mut simulation = Simulation::new(&content, rules);
    let start = content.cameras.values().next().map(|camera| camera.position);
    let start = start.filter(|place| *place != DVec3::ZERO).or_else(|| {
        let vehicle = simulation.vehicles().vehicles().next()?;
        Some(vehicle.state.frame.position)
    });
    simulation.enter_alone("Test", start.unwrap_or_default(), 0.0);
    println!(
        "{scenery}: {} vehicles, {} drivers",
        simulation.vehicles().ids().len(),
        simulation.drivers().iter().count(),
    );
    let name = |simulation: &Simulation, id| {
        let vehicle = simulation.vehicles().vehicle(id);
        vehicle.map_or_else(|| format!("{id:?}"), |vehicle| vehicle.name().to_owned())
    };
    let mut log = String::new();
    let frames = (seconds / FRAME) as u64;
    let (mut total, mut part, mut longest) = (0.0, 0.0, 0.0_f64);
    let mut frame_times = Vec::with_capacity(frames as usize);
    for frame in 1..=frames {
        let begin = Instant::now();
        simulation.step();
        let took = begin.elapsed().as_secs_f64();
        total += took;
        part += took;
        frame_times.push(took);
        if frame > 50 {
            longest = longest.max(took);
        }
        let now = simulation.time();
        for happening in simulation.take_happenings() {
            let line = match happening {
                Happening::Accident(notice) => {
                    let who = name(&simulation, notice.vehicle());
                    format!("{who} accident {}", notice.content().text)
                }
                Happening::Driver(telling) => {
                    let who = name(&simulation, telling.by);
                    match telling.what {
                        Told::PassedAtDanger(sign) => format!("{who} danger {sign:?}"),
                        Told::SignalPassed(passed) => format!("{who} signal {passed:?}"),
                        Told::Station(visit) => format!("{who} station {visit:?}"),
                        _ => continue,
                    }
                }
                _ => continue,
            };
            let _ = writeln!(log, "{now:.1} {line}");
        }
        if frame.is_multiple_of(3000) || frame == frames {
            println!(
                "{now:>7.0} s: {:.3} ms a frame",
                part * 1000.0 / ((frame - 1) % 3000 + 1) as f64
            );
            part = 0.0;
        }
    }
    println!(
        "{scenery}: {:.1} times as fast as the time, {:.3} ms a frame, the longest {:.1} ms",
        seconds / total,
        total * 1000.0 / frames as f64,
        longest * 1000.0,
    );
    // on a computer with other work the mean says how much of that there was: the quicker frames are those nobody disturbed
    frame_times.sort_by(f64::total_cmp);
    let share = |part: usize| {
        frame_times
            .get(frame_times.len() * part / 100)
            .copied()
            .unwrap_or_default()
            * 1000.0
    };
    println!(
        "{scenery}: a tenth of the frames under {:.3} ms, half of them under {:.3} ms",
        share(10),
        share(50)
    );
    for driver in simulation.drivers().iter() {
        if let Some(vehicle) = simulation.vehicles().vehicle(driver.vehicle) {
            let place = vehicle.state.frame.position;
            let _ = writeln!(
                log,
                "end {} travelled {:.1} at {:.1} {:.1}",
                vehicle.name(),
                vehicle.state.travelled,
                place.x,
                place.z,
            );
        }
    }
    if let Some(path) = told.get("log") {
        std::fs::write(path, log).expect("the log can be written");
    }
}
