// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_controllers_characterisation.cpp
//! Vehicles of every kind the controllers tell apart, taken through all the states their branches look at. What each call
//! leaves is written down the way the original writes it, and has to give the hash its text has there: about 1.8 MB for a
//! move, to the last digit.

use rsz_core::VehicleId;
use rsz_vehicle_def::fiz::EimController;

use super::originals::Original;
use super::{auto_relay, check_speed_ctrl, dec_main_ctrl, dec_scnd_ctrl, inc_scnd_ctrl};
use crate::commands::CommandResult;
use crate::fleet::Turn;
use crate::rig::Rig;

fn fnv(text: &str) -> u64 {
    text.bytes().fold(1_469_598_103_934_665_603, |hash, letter| {
        (hash ^ u64::from(letter)).wrapping_mul(1_099_511_628_211)
    })
}

/// The ET22 and the ET42 by their type, a unit with both controllers coupled, one driven by its wheels, series motors,
/// induction motors with every kind of their controller, diesel-electric and diesel engines, and a wagon.
fn controller_vehicles() -> Option<Vec<Original>> {
    let mut list = [
        "et22_v3/201e-rn",
        "et42_v2/112e-a",
        "ed72_v1/6bs-sa",
        "dr2_v1/dr2",
        "4e_v1/4e",
        "e186_v2/eu47",
        "vectron_v1/wariant_7w",
        "elf_v1/21we-a",
        "st44_v2/m62-1151",
        "sm40_v1/sm40",
        "sm03_v1/sm03",
        "21xm_v1/214ma",
    ]
    .into_iter()
    .map(Original::fiz)
    .collect::<Option<Vec<_>>>()?;
    list.push(Original::fiz("4e_v1/4e")?.set("Cntrl", "CoupledCtrl", "Yes"));
    list.push(Original::fiz("4e_v1/4e")?.set("Cntrl", "IniCDelay", "2.0"));
    list.push(
        Original::fiz("elf_v1/21we-a")?
            .set("Cntrl", "EIMCtrlType", "0")
            .set("SpeedControl", "SpeedCtrlATOF", "1"),
    );
    list.push(Original::load("wagon")?);
    Some(list)
}

#[derive(Clone, Copy)]
struct Controls {
    main: i32,
    shunt: i32,
    /// The cab, the timer, the electrodynamic brake, the line breaker and the wait at the first position, a bit each.
    index: i32,
}

fn set_controls(turn: &mut Turn<'_, '_>, given: Controls) {
    let bit = |bit: i32| given.index & bit != 0;
    let state = turn.state_mut();
    state.cab.active = given.index & 1;
    state.controllers.main = i32::from(bit(16));
    state.traction.main.contactors.since_switch = 0.0;
    auto_relay::line_contactors_step(turn, false);
    let state = turn.state_mut();
    state.controllers.main = given.main;
    state.controllers.second = given.shunt;
    state.traction.main.contactors.since_switch = if bit(2) { 1000.0 } else { 1e-6 };
    state.air.brakes.electrodynamic.on = bit(4);
    state.traction.main.line_breaker.closed = bit(8);
    state.controllers.speed_control.speed = 0.0;
    state.controllers.speed_control.active = false;
    state.controllers.integrated.demand = 0.25;
    state.body.speed = 37.0;
}

fn after_controls(turn: &Turn<'_, '_>, moved: bool) -> String {
    let state = turn.state();
    let controllers = &state.controllers;
    let time = state.traction.main.contactors.since_switch;
    // the short form of the original, which here only meets these
    let time = if time == 1e-6 { "1e-06".to_owned() } else { time.to_string() };
    format!(
        "{moved} {} {} {time} {} {:.3} {} {:.3}\n",
        controllers.main,
        controllers.second,
        state.air.brakes.electrodynamic.on,
        controllers.speed_control.speed,
        controllers.speed_control.active,
        controllers.integrated.demand,
    )
}

/// The first few positions of a controller and the last ones.
fn positions(count: i32) -> impl Iterator<Item = i32> + Clone {
    (0..=count).filter(move |position| *position < 4 || *position >= count - 2)
}

fn with_vehicle(original: &Original, work: impl FnOnce(&mut Turn<'_, '_>)) {
    let (mut rig, id): (Rig, VehicleId) = original.placed(1);
    rig.fleet.with_turn(id, work).expect("the vehicle");
}

fn controller_trace(change: fn(&mut Turn<'_, '_>, i32) -> CommandResult) -> Option<String> {
    let mut trace = String::new();
    for original in controller_vehicles()? {
        with_vehicle(&original, |turn| {
            let control = &turn.definition().fiz.control;
            let (mains, shunts) = (control.main_positions, control.second_positions);
            trace += &format!("{} {mains} {shunts}\n", original.name);
            for main in positions(mains) {
                for shunt in positions(shunts) {
                    for index in 0..96 {
                        set_controls(turn, Controls { main, shunt, index });
                        let moved = change(turn, index / 32).expect("a move of the controller");
                        trace += &after_controls(turn, moved);
                    }
                }
            }
        });
    }
    Some(trace)
}

#[track_caller]
fn assert_trace(trace: Option<String>, length: usize, hash: u64) {
    let Some(trace) = trace else { return };
    if let Some(folder) = std::env::var_os("RSZ_TRACE_DIR") {
        let file = std::path::PathBuf::from(folder).join(format!("{hash:016x}.txt"));
        std::fs::write(file, &trace).expect("the trace written");
    }
    println!("{} letters, {:016x}", trace.len(), fnv(&trace));
    assert_eq!((trace.len(), fnv(&trace)), (length, hash));
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_master_controller_moves_down_as_it_did() {
    let trace = controller_trace(|turn, speed| dec_main_ctrl(turn, speed));
    assert_trace(trace, 1_787_028, 0xba22_9837_a3f9_e1ba);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_shunt_controller_moves_up_as_it_did() {
    let trace = controller_trace(|turn, speed| inc_scnd_ctrl(turn, speed));
    assert_trace(trace, 1_781_004, 0x7a64_6721_278b_e482);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_shunt_controller_moves_down_as_it_did() {
    let trace = controller_trace(|turn, speed| dec_scnd_ctrl(turn, speed));
    assert_trace(trace, 1_778_368, 0x815f_cf41_a38d_c97e);
}

/// The speed control at each position of the master controller: on and off, waiting and not, with the brake intervention and
/// without, standing and running, the power demanded down and up, turned off by the brake and not.
fn speed_states(original: &Original, trace: &mut String) {
    // the test of the original changes this key of the definition between the states of one vehicle; here two vehicles hand
    // their state over
    let mut kinds = ["0", "2"].map(|turned_off| {
        original
            .clone()
            .set("SpeedControl", "SpeedCtrlATOF", turned_off)
            .placed(1)
    });
    let control = &original.definition().fiz.control;
    let kind = match control.eim_controller {
        EimController::Direct => 0,
        EimController::Pace => 1,
        EimController::Elf => 2,
        EimController::List => 3,
    };
    *trace += &format!("{} {} {kind}\n", original.name, control.main_positions);
    for main in positions(control.main_positions) {
        for index in 0..144 {
            let used = index / 72;
            let (before, id) = &kinds[1 - used];
            let state = before.state(*id).clone();
            let (rig, id) = &mut kinds[used];
            // the first 72 states of a position follow the last 72 of the one before
            if index % 72 == 0 && (main, index) != (0, 0) {
                rig.vehicle_mut(*id).state = state;
            }
            rig.fleet
                .with_turn(*id, |turn| *trace += &speed_control_step(turn, main, index))
                .expect("the vehicle");
        }
    }
}

fn speed_control_step(turn: &mut Turn<'_, '_>, main: i32, index: usize) -> String {
    let state = turn.state_mut();
    state.cab.active = 1;
    state.controllers.main = main;
    let unit = &mut state.controllers.speed_control;
    unit.active = index & 1 != 0;
    unit.standby = index & 2 != 0;
    unit.brake_intervention = index & 4 != 0;
    unit.speed = 60.0;
    state.body.speed = [0.0, 40.0, 75.0][index / 8 % 3];
    state.controllers.integrated.demand = [-0.5, 0.0, 0.5][index / 24 % 3];
    check_speed_ctrl(turn, 0.1);
    let controllers = &turn.state().controllers;
    let unit = &controllers.speed_control;
    format!(
        "{} {} {} {} {:.4} {:.4} {:.4} {:.4}\n",
        unit.active,
        unit.standby,
        unit.parking,
        unit.intervention_braking,
        unit.desired_power,
        unit.limit,
        controllers.integrated.demand,
        unit.speed,
    )
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_speed_control_is_checked_as_it_was() {
    let mut trace = String::new();
    for path in [
        "e186_v2/eu47",
        "vectron_v1/wariant_7w",
        "elf_v1/21we-a",
        "21xm_v1/214ma",
        "e6act_v2/e6acta",
        "br285_v1/br285",
    ] {
        let Some(original) = Original::fiz(path) else { return };
        speed_states(&original, &mut trace);
    }
    assert_trace(Some(trace), 293_170, 0xddc3_ea1b_34e4_1b58);
}
