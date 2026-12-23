// SPDX-License-Identifier: MPL-2.0
//! How many vehicles one core steps in real time, on the vehicles of an installation: 100 steps a second, two in a frame, as
//! the game runs.
//!
//! ```text
//! cargo run -p rsz-physics --example speed --release
//! ```

#[path = "../tests/support/mod.rs"]
mod support;

use std::time::Instant;

use rsz_physics::FrameTime;
use rsz_physics::rig::Rig;
use support::folder;
use support::scenario::Scenario;

/// The trains, in the words of a scenario. Each is repeated until there are enough vehicles to measure.
const TRAINS: &[(&str, &str)] = &[
    (
        "a freight train rolling",
        "vehicle pkp/et22_v3/201e cab=1 speed=60\nvehicles 29 pkp/408w_v2/408w_w1 coupling=3 load=coal:40 speed=60",
    ),
    (
        "the same with physical couplers",
        "setting couplerphysics=yes\nvehicle pkp/et22_v3/201e cab=1 speed=60\n\
         vehicles 29 pkp/408w_v2/408w_w1 coupling=3 load=coal:40 speed=60",
    ),
    (
        "an electric locomotive with coaches",
        "voltage 3300\nvehicle pkp/303e_v1/303e name=led cab=1 speed=80\n\
         vehicles 8 pkp/11xa_v2/111a_okr coupling=3 speed=80\n0 led BatterySwitch on\n0 led CabActivisation\n\
         0 led OperatePantographsValve enable\n0 led OperatePantographValve rear enable\n0 led DirectionForward\n\
         2..4/1 led MainSwitch on\n3..5/1 led ConverterSwitch on\n6..20/1 led IncMainCtrl 1",
    ),
    (
        "an electric multiple unit with induction motors",
        "voltage 3300\nvehicle pkp/impuls_v1/31we-a_kmal name=led cab=1 speed=80\n\
         vehicle pkp/impuls_v1/31we-b_kmal coupling=255 speed=80\nvehicle pkp/impuls_v1/31we-c_kmal coupling=255 speed=80\n\
         vehicle pkp/impuls_v1/31we-d_kmal coupling=255 speed=80",
    ),
    (
        "a diesel locomotive with wagons",
        "vehicle pkp/st44_v1/st44 name=led cab=1 speed=40\nvehicles 20 pkp/401z_v2/401zl_1 coupling=3 load=coal:40 speed=40\n\
         0 led BatterySwitch on\n0 led CabActivisation\n1 led FuelPumpSwitch on\n1 led OilPumpSwitch on\n3 led MainSwitch on",
    ),
    (
        "wagons at rest",
        "vehicles 20 pkp/408w_v2/408w_w1 coupling=3 ready=0",
    ),
];
/// How long the simulation goes before it is measured, and how long it is measured for \[s\].
const TIMES: (f64, f64) = (10.0, 30.0);

/// The time a step of a vehicle takes \[s\], the shortest of some rounds: the others were held up by another program.
fn measure(rig: &mut Rig) -> f64 {
    const ROUNDS: u32 = 10;
    let frame = FrameTime::of_steps(2);
    let vehicles = rig.fleet.ids().len() as f64;
    let frames = (TIMES.1 / f64::from(ROUNDS) / frame.total()).round() as u32;
    let mut best = f64::INFINITY;
    for _ in 0..ROUNDS {
        let mut inside = 0.0;
        for _ in 0..frames {
            rig.look_around();
            let begin = Instant::now();
            let moves = rig.fleet.step(frame);
            inside += begin.elapsed().as_secs_f64();
            rig.carry(&moves);
        }
        best = f64::min(best, inside);
    }
    best / (f64::from(frames * frame.steps) * vehicles)
}

fn main() {
    let Some(installation) = folder("RSZ_MASZYNA_DIR") else {
        eprintln!("RSZ_MASZYNA_DIR isn't set");
        return;
    };
    println!(
        "{:<50}{:>12}{:>24}",
        "on one core", "a step", "vehicles in real time"
    );
    for (name, text) in TRAINS {
        let text = format!("duration {}\n{text}", TIMES.0);
        let look = |_: u64, rig: &mut Rig| {
            rig.fleet.set_parallel(false);
            Ok(())
        };
        let run = Scenario::parse(&text).and_then(|mut scenario| scenario.run(&installation, look));
        match run {
            Ok(mut rig) => {
                let step = measure(&mut rig);
                println!("{name:<50}{:>9.2} us{:>24.0}", step * 1e6, 0.01 / step);
            }
            Err(error) => println!("{name:<50}{error}"),
        }
    }
}
