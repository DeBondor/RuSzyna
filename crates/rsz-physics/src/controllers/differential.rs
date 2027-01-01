// SPDX-License-Identifier: MPL-2.0
//! This part against the original itself: trains of the vehicles of its unit tests and of variants of them, put by the dice
//! into any state, with one step or command of this part after another given to them. `differential.cpp` does the same with
//! the original, and both have to leave the same bits in every field, in all the vehicles of a train.
//!
//! To repeat the numbers below, run the test with `RSZ_TRACE_DIR` set, build the C++ file with the original and run it in
//! that folder. A train which differs is written out with its number in `RSZ_TRACE_TRAIN`, and as the argument of the
//! program.

mod fields;

use std::fmt::Write as _;
use std::path::PathBuf;

use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::{Couplings, EngineKind};

use self::fields::{Dice, Text, set_vehicle, write_circuit, write_controllers, write_electrics};
use super::field_shunting::{self, FieldShunting};
use super::originals::Original;
use super::*;
use crate::commands::CommandResult;
use crate::electrics;
use crate::fleet::Turn;
use crate::rig::Rig;
use crate::types::Operation;
use crate::vehicle::Placement;

/// How often each train is put into new states, another number of times with `RSZ_TRACE_CASES`.
const CASES: usize = 40;

fn done(result: CommandResult) -> bool {
    result.expect("a command of this part")
}

fn control(turn: &mut Turn<'_, '_>, dice: &mut Dice, text: &mut Text, what: i32, dt: f64) -> bool {
    let speeds = [1, 1, 1, 2, 3, 0];
    match what {
        0 => done(inc_main_ctrl(turn, dice.pick(&speeds))),
        1 => done(dec_main_ctrl(turn, dice.pick(&speeds))),
        2 => done(inc_scnd_ctrl(turn, dice.pick(&speeds))),
        3 => done(dec_scnd_ctrl(turn, dice.pick(&speeds))),
        4 => done(auto_relay_switch(turn, dice.coin())),
        5 => auto_relay_check(turn),
        6 => motor_connectors_check(turn),
        9 => done(speed_ctrl_switch(turn, dice.coin())),
        13 => done(speed_ctrl_power_inc(turn)),
        14 => done(speed_ctrl_power_dec(turn)),
        // the original returns nothing from these
        _ => {
            match what {
                // of a vehicle without a controller the original makes a demand which isn't a number, 0 by 0
                7 if turn.definition().fiz.control.main_positions == 0 => {}
                7 => check_eimic(turn, dt),
                8 => check_speed_ctrl(turn, dt),
                10 => drop(speed_ctrl_button(turn, dice.below(10) as usize)),
                11 => drop(speed_ctrl_inc(turn)),
                12 => drop(speed_ctrl_dec(turn)),
                _ => ask_controllers(turn, dice, text),
            }
            false
        }
    }
}

fn ask_controllers(turn: &mut Turn<'_, '_>, dice: &mut Dice, text: &mut Text) {
    let (definition, state) = (turn.definition(), turn.state());
    text.flags(&[
        positions::is_no_power(definition, state),
        positions::is_actual_no_power(definition, state),
        positions::is_max_power(definition, state),
    ]);
    text.whole(&[
        positions::no_power(definition),
        positions::power_position(definition, state),
    ]);
    text.flags(&[positions::is_emergency(definition, state)]);
    text.whole(&[positions::for_coupled(definition, state)]);
    text.flags(&[positions::is_second_locked(definition, state)]);
    text.whole(&[positions::virtual_second(definition, state)]);
    text.flags(&[
        positions::is_second_no_power(definition, state),
        positions::is_second_max_power(definition, state),
    ]);
    text.whole(&[match field_shunting::of_diesel_electric(definition, state) {
        FieldShunting::Manual => 0,
        FieldShunting::Automatic => 1,
        FieldShunting::Off => 2,
    }]);
    let delays = positions::delays(definition, state);
    text.numbers(&[delays.initial, delays.up, delays.down]);
    let mut switch = state.controllers.disconnector.clone();
    switch.switch(definition, dice.coin());
    let position = dice.below(definition.fiz.control.main_positions + 1);
    let fitted = disconnector::is_available(definition) || disconnector::has_rows(definition);
    if definition.engine() != EngineKind::DieselElectric || !fitted {
        // the original puts the rows of both lists together only for these
        return;
    }
    let row = switch.row(definition, position);
    text.flags(&[switch.on]);
    text.whole(&[
        switch.powered_axles,
        switch.generator_position(definition, position),
    ]);
    text.numbers(&[row.rpm, row.power, row.max_voltage, row.max_current]);
}

fn electric(turn: &mut Turn<'_, '_>, dice: &mut Dice, text: &mut Text, what: i32, dt: f64) -> bool {
    let operations = [
        Operation::None,
        Operation::Enable,
        Operation::Disable,
        Operation::EnableOn,
        Operation::EnableOff,
        Operation::DisableOn,
        Operation::DisableOff,
    ];
    let result = match what {
        13..=19 | 23 => {
            let on = dice.coin();
            let scope = dice.scope();
            match what {
                13 => electrics::battery_switch(turn, on, scope),
                14 => electrics::compartment_lights_switch(turn, on, scope),
                15 => electrics::compartment_lights_switch_off(turn, on, scope),
                16 => electrics::main_switch(turn, on, scope),
                17 => electrics::converter_switch(turn, on, scope),
                18 => electrics::heating_switch(turn, on, scope),
                19 => electrics::genset_switch(turn, on, scope),
                _ => electrics::drop_all_pantographs(turn, on, scope),
            }
        }
        20 => electrics::genset_fuel(turn, dice.mixed(-10.0, 1000.0)),
        21 => {
            let operation = dice.pick(&operations);
            electrics::operate_pantographs_valve(turn, operation, dice.scope())
        }
        22 => {
            let end = if dice.coin() { End::Rear } else { End::Front };
            let operation = dice.pick(&operations);
            electrics::operate_pantograph_valve(turn, end, operation, dice.scope())
        }
        24 => electrics::step_dimmer_position(turn, dice.below(5) - 2),
        _ => {
            match what {
                0 => electrics::update_pantograph_volume(turn, dt),
                1 => electrics::pantograph_air::pantograph_pressure_switch_check(turn),
                2 => electrics::update_battery_voltage(turn, dt),
                3 => electrics::mains_check(turn, dt),
                4 => electrics::low_voltage_power_check(turn, dt),
                5 => electrics::power_couplers_check(turn, Couplings::HIGH_VOLTAGE),
                6 => electrics::power_couplers_check(turn, Couplings::POWER_110V),
                7 => electrics::power_couplers_check(turn, Couplings::POWER_24V),
                8 => electrics::converter_check(turn, dt),
                9 => electrics::heating_check(turn, dt),
                10 => electrics::pantographs_check(turn, dt),
                11 => electrics::genset_check(turn, dt),
                12 => electrics::lights_check(turn, dt),
                _ => ask_electrics(turn, text),
            }
            Ok(false)
        }
    };
    done(result)
}

fn ask_electrics(turn: &mut Turn<'_, '_>, text: &mut Text) {
    use electrics::{lights, main_switch, sources};
    let (definition, state) = (turn.definition(), turn.state());
    text.numbers(&[
        electrics::trainset_voltage(turn, Couplings::HIGH_VOLTAGE),
        electrics::trainset_voltage(turn, Couplings::HEATING),
        electrics::trainset_voltage(turn, Couplings::POWER_110V),
        electrics::trainset_voltage(turn, Couplings::POWER_24V),
        electrics::trainset_voltage(turn, Couplings::POWER_110V.with(Couplings::POWER_24V)),
        electrics::trainset_high_voltage(turn),
        sources::traction_source_voltage(state),
        electrics::traction_supply_voltage(turn),
        electrics::traction_supply_min_voltage(turn),
        electrics::genset_traction_power_limit(turn),
        electrics::engine_source_voltage(turn),
    ]);
    text.flags(&[electrics::main_circuit_powered(turn)]);
    text.numbers(&[
        electrics::catenary_current(turn),
        sources::induction_braking_factor(state),
    ]);
    text.flags(&[main_switch::emergency_brake_holds_main_off(definition, state)]);
    let genset = &state.electrics.genset;
    let absent = rsz_vehicle_def::fiz::Genset::default();
    let fitted = definition.fiz.power.genset.as_ref().unwrap_or(&absent);
    text.numbers(&[genset.available_power(fitted)]);
    text.flags(&[genset.has_fuel(fitted), genset.fuel_reserve(fitted)]);
    text.numbers(&[
        genset.load(fitted),
        genset.sound_rpm(),
        genset.sound_share(fitted),
        genset.rise(fitted),
        genset.smoke_fill(fitted),
        genset.smoke_load(fitted),
    ]);
    let position = lights::dimmer_position(definition, state);
    text.flags(&[position.off, position.dimmed, position.high_beam]);
    for preset in -1..6 {
        let light = lights::preset_cab_light(definition, preset);
        text.flags(&[
            light.is_some(),
            light.is_some_and(|light| light.on),
            light.is_some_and(|light| light.dimmed),
        ]);
    }
}

/// The vehicles of the unit tests of the original.
fn vehicles() -> Option<Vec<Original>> {
    let folder = crate::sources::sources()?.join("tests/unit/data");
    let mut names = Vec::new();
    let mut folders = vec![folder.join("fiz")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("the definitions of the original") {
            let path = entry.expect("a file").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "json") {
                names.push(path.with_extension("").to_string_lossy().replace('\\', "/"));
            }
        }
    }
    names.sort_unstable();
    let mut list: Vec<_> = names
        .iter()
        .filter_map(|name| Original::fiz(name.split_once("/data/fiz/")?.1))
        .collect();
    for name in [
        "cab_vehicle",
        "diesel_electric",
        "diesel_shunter",
        "sm31_book",
        "wagon",
    ] {
        list.push(Original::load(name)?);
    }
    Some(list)
}

/// What the variants change: the section, the key, and the values it is given.
const CHANGES: &[(&str, &str, &[&str])] = &[
    ("Cntrl", "MainInitTime", &["0", "0.1", "0.5"]),
    ("Cntrl", "MainStart", &["Manual", "Automatic"]),
    ("Cntrl", "PantRequiresMain", &["Yes", "No"]),
    ("Cntrl", "EmergencyBrakeMainOff", &["0", "3.5"]),
    ("Cntrl", "BatteryStart", &["Manual", "Automatic", "Disabled"]),
    (
        "Cntrl",
        "ConverterStart",
        &["Manual", "Automatic", "Disabled", "Direction"],
    ),
    ("Cntrl", "ConverterStartDelay", &["0", "0.2"]),
    ("Cntrl", "ConverterOverloadWhenMainIsOff", &["Yes", "No"]),
    ("Cntrl", "ConverterOverloadRelayStart", &["Manual", "Converter"]),
    ("Cntrl", "PantCompressorStart", &["Manual", "Automatic", "Mixed"]),
    ("Cntrl", "PantAutoValve", &["Yes", "No"]),
    ("Cntrl", "PantEPValveStart", &["Manual", "Automatic", "Mixed"]),
    ("Cntrl", "PantEPValveSpring", &["Yes", "No"]),
    ("Cntrl", "PantValveStart", &["Manual", "Automatic", "Mixed"]),
    ("Cntrl", "PantValveSpring", &["Yes", "No"]),
    ("Cntrl", "PantValveSolenoid", &["Yes", "No"]),
    ("Cntrl", "GensetStart", &["Manual", "Automatic"]),
    ("Cntrl", "CompartmentLightsStart", &["Manual", "Automatic"]),
    ("Cntrl", "GroundRelayStart", &["Manual", "Automatic"]),
    (
        "Cntrl",
        "LineContactorsInterlock",
        &["None", "Converter", "MotorBlowers"],
    ),
    ("Cntrl", "AutoRelay", &["Yes", "No", "Optional"]),
    ("Cntrl", "CoupledCtrl", &["Yes", "No"]),
    ("Cntrl", "Camshaft", &["Yes", "No"]),
    ("Cntrl", "ScndCtrlResistiveLock", &["Yes", "No"]),
    ("Cntrl", "FSCircuit", &["0", "1"]),
    ("Cntrl", "BackwardsBranchesAllowed", &["1", "2"]),
    ("Cntrl", "FieldShuntSwitch", &["Yes", "No"]),
    ("Cntrl", "EIMCtrlType", &["0", "1", "2", "3"]),
    ("Cntrl", "EIMCtrlAddZeros", &["Yes", "No"]),
    ("Cntrl", "EIMCtrlEmergency", &["Yes", "No"]),
    ("Cntrl", "EIMCtrlMainEmergency", &["Yes", "No"]),
    ("SpeedControl", "SpeedCtrl", &["Yes", "No"]),
    ("SpeedControl", "SpeedCtrlATOF", &["0", "1", "2", "3"]),
    ("UCList", "CtrlValStep", &["0", "0.1", "0.25"]),
    ("UCList", "IntegratedBrake", &["Yes", "No"]),
    ("UCList", "IntegratedLocBrake", &["Yes", "No"]),
    ("Engine", "PressureSwitchBrakeCylinder", &["Yes", "No"]),
    ("Engine", "PressureSwitchOff", &["3.0", "3.6"]),
    ("Engine", "PressureSwitchOn", &["3.6", "4.5"]),
    ("Engine", "PressureSwitchExcitation", &["Yes", "No"]),
];

const GENSET: [(&str, &str); 9] = [
    ("GensetPower", "500"),
    ("GensetVoltage", "1800"),
    ("GensetIdleRPM", "700"),
    ("GensetMaxRPM", "1500"),
    ("GensetStartTime", "4"),
    ("GensetSpinUpTime", "2"),
    ("GensetPmaxRatio", "0.85"),
    ("GensetNomFuelConsRate", "210"),
    ("GensetFuelCapacity", "800"),
];

/// Each vehicle as it is, and three times with a part of the keys above changed.
fn definitions() -> Option<Vec<Original>> {
    let plain = vehicles()?;
    let mut dice = Dice {
        state: 42,
        health: 1.0,
    };
    let mut all = plain.clone();
    for _ in 0..3 {
        for original in &plain {
            let mut variant = original.clone();
            for (section, key, values) in CHANGES {
                if dice.below(3) > 0 {
                    // a section the vehicle hasn't would be one more reason to be another vehicle
                    continue;
                }
                let value = dice.pick(values);
                // without the list of its positions this controller makes the original read past the end of its table
                let listed = variant.has("UCList");
                if listed || (*section != "UCList" && (*key, value) != ("EIMCtrlType", "3")) {
                    variant = variant.set(section, key, value);
                }
            }
            if dice.coin() {
                let mut with_genset = variant.clone();
                for (key, value) in GENSET {
                    with_genset = with_genset.set("Power", key, value);
                }
                // the original takes it, and its start with it, away from any vehicle but one with induction motors
                if with_genset.definition().fiz.power.genset.is_some() {
                    variant = with_genset;
                }
            }
            all.push(variant);
        }
    }
    Some(all)
}

struct Train {
    rig: Rig,
    ids: [VehicleId; 3],
    /// The end of the last vehicle which faces the others.
    faces: End,
}

impl Train {
    fn new(all: &[Original], number: usize) -> Self {
        let mut rig = Rig::new();
        let turned = number % 2 == 1;
        let mut place = |original: &Original, name: &str, turned: bool| {
            let placement = Placement {
                cab: 1,
                ..Placement::default()
            };
            rig.add(name, original.definition(), &placement, 0.0, turned)
        };
        let ids = [
            place(&all[number], "a", false),
            place(&all[number], "b", false),
            place(&all[(number * 7 + 3) % all.len()], "c", turned),
        ];
        assert_eq!(rig.join_all(Couplings(3)), 2, "train {number}");
        let faces = if turned { End::Rear } else { End::Front };
        Self { rig, ids, faces }
    }

    fn join(&mut self, front: Couplings, rear: Couplings) {
        let [a, b, c] = self.ids;
        self.rig.vehicle_mut(a).state.couplers[End::Rear].couplings = front;
        self.rig.vehicle_mut(b).state.couplers[End::Front].couplings = front;
        self.rig.vehicle_mut(b).state.couplers[End::Rear].couplings = rear;
        self.rig.vehicle_mut(c).state.couplers[self.faces].couplings = rear;
    }
}

fn trace(all: &[Original], number: usize) -> String {
    let mut train = Train::new(all, number);
    let mut dice = Dice {
        state: number as u64,
        health: 1.0,
    };
    let mut text = Text::default();
    let cases = std::env::var("RSZ_TRACE_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok())
        .unwrap_or(CASES);
    for index in 0..cases {
        for id in train.ids {
            set_vehicle(&mut train.rig, id, &mut dice);
        }
        let flags = |dice: &mut Dice| {
            Couplings(if dice.coin() {
                0x7ff
            } else {
                1 | dice.below(2048) as u32
            })
        };
        let front = flags(&mut dice);
        let rear = flags(&mut dice);
        train.join(front, rear);
        for call in 0..6 {
            let who = dice.below(3);
            let id = train.ids[who as usize];
            let dt = dice.pick(&[0.01, 0.02, 0.05, 0.2]);
            let what = dice.below(42);
            let _ = write!(text.0, "#{index}.{call} {what} {who} ");
            let result = train.rig.fleet.with_turn(id, |turn| {
                if what < 16 {
                    control(turn, &mut dice, &mut text, what, dt)
                } else {
                    electric(turn, &mut dice, &mut text, what - 16, dt)
                }
            });
            text.flags(&[result.expect("the vehicle")]);
            for id in train.ids {
                text.0.push('\n');
                let state = &mut train.rig.vehicle_mut(id).state;
                write_controllers(state, &mut text);
                write_circuit(state, &mut text);
                write_electrics(state, &mut text);
            }
            text.0.push('\n');
        }
    }
    text.0
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(1_469_598_103_934_665_603, |hash, letter| {
        (hash ^ u64::from(letter)).wrapping_mul(1_099_511_628_211)
    })
}

#[test]
#[ignore = "needs the C++ sources"]
fn every_step_and_command_leaves_what_the_original_leaves() {
    let Some(all) = definitions() else { return };
    let folder = std::env::var_os("RSZ_TRACE_DIR").map(PathBuf::from);
    if let Some(folder) = &folder {
        let write = |name: String, text: &str| std::fs::write(folder.join(name), text).expect("a file");
        for (number, original) in all.iter().enumerate() {
            write(format!("{number:03}.txt"), &original.text());
        }
        write("count.txt".to_owned(), &all.len().to_string());
        if let Some(only) = std::env::var("RSZ_TRACE_TRAIN")
            .ok()
            .and_then(|number| number.parse().ok())
        {
            write(format!("{only:03}.rust.out"), &trace(&all, only));
            return;
        }
    }
    let threads = 4;
    let mut lines: Vec<(usize, String)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|worker| {
                let all = &all;
                scope.spawn(move || {
                    (worker..all.len())
                        .step_by(threads)
                        .map(|number| {
                            let text = trace(all, number);
                            (
                                number,
                                format!("{number:03} {} {:016x}\n", text.len(), fnv(&text)),
                            )
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a train"))
            .collect()
    });
    lines.sort_unstable();
    let lines: String = lines.into_iter().map(|(_, line)| line).collect();
    if let Some(folder) = &folder {
        std::fs::write(folder.join("trains.rust.out"), &lines).expect("a file");
    }
    // what the original makes of them since a53a875. Before, until the limits of the inverters came at once in the full position
    // of the controller (MaSzyna-EU07/maszyna#1540), an engine being started could be stopped (#1343) and the heating went off
    // with the lock of the pantographs, it was 571b_5dde_7588_82da
    assert_eq!(fnv(&lines), 0xb642_d92e_56cd_230d, "{:016x}", fnv(&lines));
}
