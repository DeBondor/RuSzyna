// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_compartment_lights.cpp, tests/unit/test_dimmer.cpp, tests/unit/test_lights_preset_cablight.cpp
//! The lights, the train line, the heating and the energy meter, each worked by hand on vehicles made up for it.

use rsz_core::{ByEnd, End, VehicleId};
use rsz_vehicle_def::fiz::Couplings;

use super::tests::{EVERYTHING, STEP, WIRE, carriage, electric, supplied, wait};
use super::*;
use crate::controllers::originals::{Bench, Original, assert_near};
use crate::rig::Rig;
use crate::types::{CouplingSet, Scope};

// The lights

#[test]
fn the_compartment_lights_need_the_low_voltage_and_the_switch() {
    let mut bench = Bench::new(&carriage().set("Cntrl", "CompartmentLightsStart", "Manual"), 1);
    let look = |bench: &mut Bench, volts_24: f64, volts_110: bool| {
        set_supply(&mut bench.state().electrics.low_voltage, volts_24, volts_110);
        wait(bench, STEP, lights_check);
        let lights = &bench.state().electrics.lights;
        (lights.compartments.active, lights.compartment_intensity)
    };
    assert_eq!(look(&mut bench, 0.0, true), (false, 0.0));
    assert_eq!(
        bench.turn(|turn| compartment_lights_switch(turn, true, Scope::Local)),
        Ok(true)
    );
    assert_eq!(look(&mut bench, 0.0, false), (false, 0.0));
    assert_eq!(look(&mut bench, 0.0, true), (true, 1.0));
    // on the battery alone they stay on, dimmed
    assert_eq!(look(&mut bench, 24.0, false), (true, 0.5));
    assert_eq!(look(&mut bench, 0.0, false), (false, 0.0));

    // push buttons: the lights stay on once the button is released, and off once the other one is
    assert_eq!(look(&mut bench, 0.0, true), (true, 1.0));
    assert_eq!(
        bench.turn(|turn| compartment_lights_switch(turn, false, Scope::Local)),
        Ok(true)
    );
    assert_eq!(look(&mut bench, 0.0, true), (true, 1.0));
    assert_eq!(
        bench.turn(|turn| compartment_lights_switch_off(turn, true, Scope::Local)),
        Ok(true)
    );
    assert_eq!(look(&mut bench, 0.0, true), (false, 0.0));
    assert_eq!(
        bench.turn(|turn| compartment_lights_switch_off(turn, false, Scope::Local)),
        Ok(true)
    );
    assert_eq!(look(&mut bench, 0.0, true), (false, 0.0));

    // lights which start by themselves come on with the power alone, and have no switches
    let mut bench = Bench::new(&carriage().set("Cntrl", "CompartmentLightsStart", "Automatic"), 1);
    assert_eq!(look(&mut bench, 0.0, false), (false, 0.0));
    assert_eq!(look(&mut bench, 0.0, true), (true, 1.0));
    assert_eq!(
        bench.turn(|turn| compartment_lights_switch(turn, true, Scope::Local)),
        Ok(false)
    );
    assert_eq!(
        bench.turn(|turn| compartment_lights_switch_off(turn, true, Scope::Local)),
        Ok(false)
    );
}

const PLAIN: &str = "no no no";
const DIMMED: &str = "no yes no";
const OFF: &str = "no no yes";

fn dimmer(rows: &[&str], default: i32, cycles: bool) -> Original {
    let rows: Vec<String> = rows.iter().map(|row| (*row).to_owned()).collect();
    carriage()
        .set("Switches", "ModernDimmer", "Yes")
        .rows("DimmerList", &rows)
        .set("DimmerList", "DefaultPos", &default.to_string())
        .set("DimmerList", "Cycle", if cycles { "yes" } else { "no" })
}

#[test]
fn a_position_past_the_dimmer_is_a_plain_one() {
    let mut bench = Bench::new(&dimmer(&[OFF, DIMMED], 0, false), 1);
    let mut look = |position| {
        bench.state().electrics.lights.dimmer = position;
        let state = bench.state().clone();
        let lamp = lights::dimmer_position(bench.definition(), &state);
        (lamp.off, lamp.dimmed, lamp.high_beam)
    };
    for position in [-1, 2, 100] {
        assert_eq!(look(position), (false, false, false));
    }
    assert_eq!(look(0), (true, false, false));
    assert_eq!(look(1), (false, true, false));
}

#[test]
fn the_dimmer_keeps_to_its_list() {
    let bench = Bench::new(&dimmer(&[PLAIN, DIMMED, OFF], 0, false), 1);
    let clamped = |position| lights::clamp_dimmer_position(bench.definition(), position);
    assert_eq!([-3, 1, 3, 100].map(clamped), [0, 1, 2, 2]);
    // a default past the end is the last position, where a dimmer without a switch of its own starts
    let far = dimmer(&[PLAIN, DIMMED], 7, false);
    let mut bench = Bench::new(&far, 1);
    assert_eq!(bench.definition().fiz.lights.default_dimmer, 1);
    assert_eq!(bench.state().electrics.lights.dimmer, 0);
    let mut bench = Bench::new(&far.set("Switches", "ModernDimmer", "No"), 1);
    assert_eq!(bench.state().electrics.lights.dimmer, 1);
}

#[test]
fn the_dimmer_steps_through_its_list() {
    let step = |bench: &mut Bench, step| {
        let moved = bench.turn(|turn| step_dimmer_position(turn, step)).unwrap();
        (moved, bench.state().electrics.lights.dimmer)
    };
    let rows = [PLAIN, DIMMED, OFF];
    let mut bench = Bench::new(&dimmer(&rows, 0, false), 1);
    let steps = [-1, 1, 1, 1].map(|way| step(&mut bench, way));
    assert_eq!(steps, [(false, 0), (true, 1), (true, 2), (false, 2)]);
    // past the end it steps from the last one, or comes back to it
    bench.state().electrics.lights.dimmer = 9;
    assert_eq!(step(&mut bench, -1), (true, 1));
    bench.state().electrics.lights.dimmer = 9;
    assert_eq!(step(&mut bench, 1), (true, 2));
    // round to the other end
    let mut bench = Bench::new(&dimmer(&rows, 0, true), 1);
    assert_eq!([-1, 1].map(|way| step(&mut bench, way)), [(true, 2), (true, 0)]);
    // without positions it doesn't move
    let mut bench = Bench::new(&dimmer(&[], 3, true), 1);
    assert_eq!([1, -1].map(|way| step(&mut bench, way)), [(false, 0), (false, 0)]);
    assert_eq!(lights::clamp_dimmer_position(bench.definition(), 1), 0);
}

#[test]
fn a_preset_of_the_lights_may_set_the_light_of_the_cab() {
    // off, shunting, shunting with the cab lit, with the cab lit dimmed, shunting leaving the cab light, and a note
    let rows = ["0 0 0", "17 17", "17 17 1", "17 17 3", "17 0 -1", "38 38 / A"].map(str::to_owned);
    let bench = Bench::new(
        &carriage()
            .rows("LightsList", &rows)
            .set("LightsList", "Default", "1"),
        0,
    );
    let light = |position| {
        lights::preset_cab_light(bench.definition(), position).map(|light| (light.on, light.dimmed))
    };
    assert_eq!(bench.definition().fiz.lights.presets[2].front, 17);
    let wanted = [
        (1, Some((false, false))),
        (2, None),
        (3, Some((true, false))),
        (4, Some((true, true))),
        (5, None),
        (6, None),
        // outside of the table, and the position of the scenery
        (0, None),
        (7, None),
        (18, None),
        (19, None),
    ];
    for (position, wanted) in wanted {
        assert_eq!(light(position), wanted, "position {position}");
    }
}

// The train line and the heating

/// A locomotive with two carriages behind it, all joined by every cable.
fn train(carriages: &Original) -> (Rig, [VehicleId; 3]) {
    let mut rig = Rig::new();
    let first = electric().add_to(&mut rig, "engine", 1);
    let ids = [
        first,
        carriages.add_to(&mut rig, "second", 0),
        carriages.add_to(&mut rig, "third", 0),
    ];
    assert_eq!(rig.join_all(EVERYTHING), 2);
    (rig, ids)
}

/// The cables of a train until nothing changes in them, each vehicle drawing its own current \[A\].
fn pass(rig: &mut Rig, ids: &[VehicleId], drawn: &[f64], kind: Couplings) {
    for _ in 0..2 * ids.len() {
        for (id, amperes) in ids.iter().zip(drawn) {
            let state = &mut rig.vehicle_mut(*id).state;
            state.traction.line_current = *amperes;
            state.electrics.circuits.v110.current = *amperes;
            rig.fleet.with_turn(*id, |turn| power_couplers_check(turn, kind));
        }
    }
}

#[test]
fn the_high_voltage_goes_along_the_train_and_the_current_comes_back() {
    let (mut rig, ids) = train(&carriage());
    rig.vehicle_mut(ids[0])
        .state
        .electrics
        .pantograph_circuit
        .supply_voltage = WIRE;
    pass(&mut rig, &ids, &[10.0, 100.0, 50.0], Couplings::HIGH_VOLTAGE);
    let seen = |rig: &mut Rig| {
        ids.map(|id| {
            rig.fleet
                .with_turn(id, |turn| trainset_high_voltage(turn))
                .unwrap()
        })
    };
    assert_eq!(seen(&mut rig), [0.0, WIRE, WIRE]);
    // but for that of the last one, which has the voltage at its free end
    assert_near(rig.state(ids[0]).traction.line_current, 110.0, 1e-9);
    assert_near(
        rig.state(ids[1]).couplers[End::Rear].power.high.current,
        100.0,
        1e-9,
    );
    // the pantographs down, all of it is gone
    rig.vehicle_mut(ids[0])
        .state
        .electrics
        .pantograph_circuit
        .supply_voltage = 0.0;
    pass(&mut rig, &ids, &[0.0; 3], Couplings::HIGH_VOLTAGE);
    assert_eq!(seen(&mut rig), [0.0; 3]);
}

#[test]
fn the_low_voltages_pass_with_the_coupling_which_carries_them() {
    let volts = |rig: &mut Rig, id, kind| {
        rig.fleet
            .with_turn(id, |turn| trainset_voltage(turn, kind))
            .unwrap()
    };
    for (kind, set) in [
        (
            Couplings::POWER_110V,
            (|state: &mut ElectricState| state.converter.running = true) as fn(&mut ElectricState),
        ),
        (Couplings::POWER_24V, |state| state.low_voltage.battery_on = true),
    ] {
        let (mut rig, ids) = train(&carriage());
        set(&mut rig.vehicle_mut(ids[0]).state.electrics);
        pass(&mut rig, &ids, &[0.0; 3], kind);
        assert_eq!(volts(&mut rig, ids[1], kind), 110.0);
        assert_eq!(volts(&mut rig, ids[2], kind), 110.0);
        assert_eq!(volts(&mut rig, ids[2], Couplings::HIGH_VOLTAGE), 0.0);
        // it needs the permanent coupling
        let mut rig = Rig::new();
        let ids = [
            electric().add_to(&mut rig, "engine", 1),
            carriage().add_to(&mut rig, "second", 0),
        ];
        assert!(rig.join_last(Couplings::COUPLER.with(Couplings::CONTROL)));
        set(&mut rig.vehicle_mut(ids[0]).state.electrics);
        pass(&mut rig, &ids, &[0.0; 2], kind);
        assert_eq!(volts(&mut rig, ids[1], kind), 0.0);
    }
}

#[test]
fn the_carriages_are_heated_by_the_locomotive() {
    let heated = carriage().keys("Param", "HeatingP=30");
    let (mut rig, ids) = train(&heated);
    let electrics = &mut rig.vehicle_mut(ids[0]).state.electrics;
    electrics.pantograph_circuit.supply_voltage = WIRE;
    rig.vehicle_mut(ids[0]).state.traction.main.line_breaker.closed = true;
    rig.vehicle_mut(ids[0]).state.cab.active = 1;
    // the high voltage cable apart, the heating cable is fed only with the heating on
    for id in ids {
        for coupler in &mut rig.vehicle_mut(id).state.couplers.0 {
            coupler.couplings = coupler.couplings.without(Couplings::HIGH_VOLTAGE);
        }
    }
    let switched = rig
        .fleet
        .with_turn(ids[0], |turn| heating_switch(turn, true, Scope::Consist));
    assert_eq!(switched, Some(Ok(true)));
    assert!(rig.state(ids[2]).electrics.heating.allowed);
    for _ in 0..6 {
        for id in ids {
            rig.vehicle_mut(id).state.traction.line_current = 0.0;
            rig.fleet.with_turn(id, |turn| {
                heating_check(turn, STEP);
                power_couplers_check(turn, Couplings::HIGH_VOLTAGE);
            });
        }
    }
    assert!(ids.iter().all(|id| rig.state(*id).electrics.heating.on));
    // 30 kW of 3000 V each, that of the last one lost on the way
    assert_near(rig.state(ids[2]).traction.line_current, 10.0, 1e-9);
    assert_near(rig.state(ids[0]).traction.line_current, 10.0, 1e-9);
    // off at once
    let switched = rig
        .fleet
        .with_turn(ids[0], |turn| heating_switch(turn, false, Scope::Consist));
    assert_eq!(switched, Some(Ok(true)));
    rig.fleet.with_turn(ids[2], |turn| heating_check(turn, STEP));
    assert!(!rig.state(ids[2]).electrics.heating.on);
}

#[test]
fn the_generator_of_the_heating_gives_its_voltage_by_the_revolutions() {
    let keys = "Heating=Generator HGeneratorEngine=Main HGeneratorMinVoltage=2000 HGeneratorMaxVoltage=3000 \
                HGeneratorMinRPM=600 HGeneratorMaxRPM=1200";
    let mut bench = Bench::new(&carriage().keys("Param", "HeatingP=300").keys("Clima", keys), 1);
    let mut volts = |revolutions: f64, on: bool| {
        bench.state().electrics.heating.allowed = on;
        bench.state().traction.revolutions = revolutions;
        bench.state().traction.line_current = 0.0;
        wait(&mut bench, STEP, heating_check);
        let state = bench.state();
        (
            state.electrics.heating.generator_voltage,
            state.electrics.heating.on,
            state.traction.line_current,
        )
    };
    assert_eq!(volts(10.0, false), (0.0, false, 0.0));
    assert_eq!(volts(0.0, true), (0.0, false, 0.0));
    assert_eq!(volts(5.0, true).0, 1000.0);
    assert_eq!(volts(10.0, true), (2000.0, true, 150.0));
    assert_eq!(volts(15.0, true), (2500.0, true, 120.0));
    assert_eq!(volts(30.0, true), (3000.0, true, 100.0));
    // turned backwards it heats nothing
    assert_eq!(volts(-20.0, true), (-3000.0, false, 0.0));
}

// The energy meter

#[test]
fn the_energy_is_counted_by_its_way() {
    let mut bench = supplied(&electric());
    let state = bench.state();
    state.traction.total_current = -150.0;
    state.traction.line_current = 30.0;
    state.electrics.pantograph_circuit.voltage = ByEnd::new(WIRE, 2900.0);
    let both = ByEnd::new(true, true);
    // two pantographs share the current; an hour of it
    assert_eq!(bench.turn(|turn| count_energy(turn, both, 2, 3600.0)), 90.0);
    let energy = bench.state().electrics.energy.clone();
    assert_near(
        energy.drawn,
        3000.0 * 90.0 / 1000.0 + 2900.0 * 90.0 / 1000.0,
        1e-9,
    );
    assert_eq!(energy.returned, 0.0);
    // given back by an induction drive, through the one which is there
    let mut bench = supplied(&electric().set("Engine", "EngineType", "ElectricInductionMotor"));
    let state = bench.state();
    state.traction.total_current = -150.0;
    state.electrics.pantograph_circuit.voltage = ByEnd::new(WIRE, WIRE);
    let motor = state.traction.induction.as_mut().expect("an induction motor");
    motor.state.line_current = -1.0;
    assert_eq!(
        bench.turn(|turn| count_energy(turn, ByEnd::new(false, true), 0, 3600.0)),
        -150.0
    );
    let energy = bench.state().electrics.energy.clone();
    assert_eq!((energy.drawn, energy.returned), (0.0, -450.0));
    // the resistors of the brake give nothing back
    let state = bench.state();
    state.air.brakes.electrodynamic.on = true;
    state.traction.resistors_on = true;
    assert_eq!(bench.turn(|turn| catenary_current(turn)), 0.0);
}
