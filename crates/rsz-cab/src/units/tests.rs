// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_engine_start.cpp

use super::*;
use crate::bench::{Bench, locomotive};
use crate::kit::CabKit;
use crate::parts::CabParts;

fn engine(bench: &Bench, at: usize, cab: i32, number: usize) -> Option<VehicleId> {
    let units = Units::of(&bench.rig.fleet, bench.vehicles[at]).unwrap();
    units.engine(&bench.rig.fleet, cab, number)
}

#[test]
fn vehicles_in_multiple_are_counted_from_the_cab_those_behind_it_first() {
    let bench = Bench::train(3, Couplings(127), |_, _| {});
    let [first, second, third] = [0, 1, 2].map(|at| Some(bench.vehicles[at]));
    let from = |at, cab| [1, 2, 3].map(|number| engine(&bench, at, cab, number));
    assert_eq!(from(0, 1), [first, second, third]);
    assert_eq!((engine(&bench, 0, 1, 4), engine(&bench, 0, 1, 0)), (None, None));
    // from its rear cab the others are ahead, in the same order
    assert_eq!(from(0, -1), [first, second, third]);
    assert_eq!(from(1, 1), [second, third, first]);
    assert_eq!(from(1, -1), [second, first, third]);
}

#[test]
fn only_those_with_an_engine_under_the_cable_count() {
    let bench = Bench::train(2, Couplings::COUPLER.with(Couplings::BRAKE_HOSE), |_, _| {});
    assert_eq!(engine(&bench, 0, 1, 2), None);
    // a trailer in between is passed over, and drives with the engine of the next one
    let def = locomotive();
    let kit = CabKit::new(&def.mmd, |_, _| CabParts::everything());
    let mut fiz = def.fiz;
    for coupler in &mut fiz.couplers.0 {
        coupler.allowed = Couplings(255);
    }
    let motor = rsz_physics::VehicleDefinition::new("motor", fiz.clone()).unwrap();
    fiz.power.engine = Default::default();
    fiz.engine.kind = Default::default();
    fiz.body.power = 0.0;
    let trailer = rsz_physics::VehicleDefinition::new("trailer", fiz).unwrap();
    assert!(trailer.power() < 0.01);
    let bench = Bench::of(&[motor.clone(), trailer, motor], kit, Couplings(127));
    let [first, _, third] = [0, 1, 2].map(|at| Some(bench.vehicles[at]));
    assert_eq!(engine(&bench, 0, 1, 2), third);
    let units = Units::of(&bench.rig.fleet, bench.vehicles[1]).unwrap();
    assert_eq!(Some(units.controlled), first);
    let numbers = [1, 2, 3].map(|number| engine(&bench, 1, 1, number));
    assert_eq!(numbers, [first, third, None]);
}

#[test]
fn a_train_is_the_same_from_every_vehicle_of_it() {
    let bench = Bench::train(3, Couplings(127), |_, _| {});
    for at in 0..3 {
        let train = train(
            &bench.rig.fleet,
            bench.vehicles[at],
            End::Front,
            Couplings::COUPLER,
        );
        let ids: Vec<_> = train.iter().map(|member| member.vehicle).collect();
        assert_eq!(ids, bench.vehicles);
        assert!(train.iter().all(|member| member.same_way));
    }
}
