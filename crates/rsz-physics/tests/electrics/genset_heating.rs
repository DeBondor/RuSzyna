// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_genset.cpp
//! The heating of a train on the generator set of its dual-mode locomotive, with `GensetHeating` of the newer original.

use rsz_core::End;
use rsz_physics::VehicleCommand as C;
use rsz_physics::electrics::genset_auxiliary_power;
use rsz_physics::types::{Scope, TractionMode};
use rsz_vehicle_def::fiz::{Couplings, SourceKind};

use crate::common::{Change, closed, state};
use crate::driven::Driven;
use crate::genset::{
    JOINS, SET, dragon, fitted, genset, limit, notch_up, select, start_on_genset, steps, switch, wake,
};
use crate::train::{HOOK_AND_BRAKE_HOSE, assert_near, changed};

const FEEDS: Change<'static> = ("Power:", "GensetHeating", "Yes");
/// The hook, the brake hose and the high voltage line.
const LINED: Couplings = HOOK_AND_BRAKE_HOSE.with(Couplings::HIGH_VOLTAGE);

fn heat(driven: &mut Driven, car: usize, on: bool) {
    let scope = Scope::Local;
    driven.train.command(car, C::HeatingSwitch { on, scope });
}

fn run(driven: &mut Driven, seconds: u32) {
    steps(driven, seconds * 100, |_| false);
}

/// What it gives at its present revolutions \[kW\].
fn available(driven: &Driven) -> f64 {
    genset(driven).available_power(&fitted(driven))
}

fn auxiliary_power(driven: &mut Driven) -> f64 {
    driven.train.turn(0, |turn| genset_auxiliary_power(turn))
}

/// The locomotive with the heating of a power \[kW\] on its genset.
fn heated(power: &'static str) -> Option<Driven> {
    let mut driven = dragon(&[FEEDS, ("Param.", "HeatingP", power)], 0.0)?;
    start_on_genset(&mut driven);
    Some(driven)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_heating_takes_its_power_before_the_traction() {
    let heating = 100.0;
    let Some(mut driven) = heated("100") else { return };
    run(&mut driven, 10);
    assert_eq!(genset(&driven).auxiliary_load, 0.0);
    let idling = genset(&driven).output;
    heat(&mut driven, 0, true);
    run(&mut driven, 20);
    assert!(state(&driven).electrics.heating.on);
    assert_near(genset(&driven).auxiliary_load, heating, 0.001);
    assert_near(genset(&driven).output, idling + heating, 0.01);
    // with the 60 kW of the drive itself it takes 160 kW of the 202 kW it gives at idle: it doesn't have to speed up
    assert_near(
        genset(&driven).revolutions,
        fitted(&driven).idle_revolutions,
        0.001,
    );
    notch_up(&mut driven);
    let mut peak = 0.0_f64;
    let taken = steps(&mut driven, 60000, |driven| {
        let all = state(driven);
        peak = peak.max(all.traction.force * all.body.velocity / 1000.0);
        assert!(genset(driven).output <= available(driven));
        all.body.speed >= 50.0
    });
    assert!(taken < 60000);
    let left = (520.0 - heating) * 0.85;
    assert!(peak <= left * 1.02 && peak >= left * 0.95, "{peak} kW");
    // switched off, the traction has it all again
    heat(&mut driven, 0, false);
    run(&mut driven, 5);
    assert_eq!(genset(&driven).auxiliary_load, 0.0);
    let all = available(&driven) * 0.85;
    assert_near(limit(&mut driven), all, 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn it_speeds_up_for_more_than_it_gives_idling() {
    let Some(mut driven) = heated("350") else { return };
    heat(&mut driven, 0, true);
    run(&mut driven, 30);
    assert_near(available(&driven), 350.0, 0.01);
    assert_near(genset(&driven).output, 350.0, 0.01);
    assert!(closed(&driven));
}

/// The locomotive with more keys and two heated coaches behind it on the high voltage line, its genset asked to run. Two of
/// them: the line leaves the current of its last car out, on the wire as well.
fn with_coaches(keys: &[(&'static str, &'static str, &'static str)]) -> Option<Driven> {
    let keys = [&SET[..], &[JOINS], keys].concat();
    let mut driven = Driven::alone(changed("pkp/e6act_v2/e6acta", &keys)?);
    let coach = changed("pkp/bdhpumn_v3/bdhpumn", &[("Param.", "HeatingP", "50")])?;
    for _ in 0..2 {
        driven.train.add(coach.clone(), 0, LINED, 0.0);
    }
    driven.train.rig.voltage = 0.0;
    wake(&mut driven);
    assert!(select(&mut driven, TractionMode::Genset));
    switch(&mut driven, true);
    Some(driven)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_coaches_on_the_high_voltage_line_load_it() {
    let heating = 50.0;
    let Some(mut driven) = with_coaches(&[FEEDS]) else {
        return;
    };
    heat(&mut driven, 1, true);
    heat(&mut driven, 2, true);
    driven.train.run(15.0);
    assert!(genset(&driven).active);
    for car in 1..3 {
        assert!(driven.train.state(car).electrics.heating.on, "{car}");
    }
    let load = genset(&driven).auxiliary_load;
    assert!(
        load >= heating * 0.99 && load <= 2.0 * heating * 1.01,
        "{load} kW"
    );
    assert_near(genset(&driven).output, load, 0.01);
    // with the line at a higher voltage, fed by another vehicle, neither
    assert!(auxiliary_power(&mut driven) > 0.0);
    let voltage = genset(&driven).voltage + 100.0;
    let line = &mut driven.train.vehicle_mut(1).state.couplers[End::Front].power.high;
    (line.live, line.voltage) = (true, voltage);
    assert_eq!(auxiliary_power(&mut driven), 0.0);
    // back on the wire's position it feeds nothing
    assert!(select(&mut driven, TractionMode::Catenary));
    driven.train.run(1.0);
    assert_eq!(genset(&driven).auxiliary_load, 0.0);
    assert_eq!(genset(&driven).output, 0.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_heating_with_a_source_of_its_own_takes_nothing_of_it() {
    let keys = [&SET[..], &[FEEDS, ("Param.", "HeatingP", "100")]].concat();
    let Some(definition) = changed("pkp/e6act_v2/e6acta", &keys) else {
        return;
    };
    // the sources the heating has of itself
    let by = |kind: SourceKind, wire: f64| {
        let mut fiz = definition.fiz.clone();
        fiz.power.heating.kind = kind;
        let definition = rsz_physics::VehicleDefinition::new("dragon", fiz).unwrap();
        let mut driven = Driven::alone(definition);
        driven.train.rig.voltage = 0.0;
        start_on_genset(&mut driven);
        let electrics = &mut driven.train.vehicle_mut(0).state.electrics;
        electrics.pantograph_circuit.supply_voltage = wire;
        // 100 kW of the line
        let current = 100.0 * 1000.0 / electrics.genset.voltage;
        driven.train.vehicle_mut(0).state.traction.line_current = current;
        auxiliary_power(&mut driven)
    };
    assert_near(by(definition.fiz.power.heating.kind, 0.0), 100.0, 0.001);
    assert_eq!(by(SourceKind::Generator, 0.0), 0.0);
    // straight from the pantographs it takes from the wire; without the wire what is counted are the coaches
    assert_near(by(SourceKind::CurrentCollector, 0.0), 100.0, 0.001);
    assert_eq!(by(SourceKind::CurrentCollector, 3000.0), 0.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_the_key_a_train_is_heated_for_free_as_before() {
    let Some(mut driven) = with_coaches(&[("Param.", "HeatingP", "200")]) else {
        return;
    };
    heat(&mut driven, 1, true);
    heat(&mut driven, 0, true);
    driven.train.run(20.0);
    assert!(genset(&driven).active);
    assert!(driven.train.state(1).electrics.heating.on);
    assert!(state(&driven).traction.line_current > 0.0);
    assert_eq!(genset(&driven).auxiliary_load, 0.0);
    assert_eq!(genset(&driven).output, 0.0);
    assert_near(
        genset(&driven).revolutions,
        fitted(&driven).idle_revolutions,
        0.001,
    );
    let whole = available(&driven) * fitted(&driven).traction_share;
    assert_eq!(limit(&mut driven), whole);
}
