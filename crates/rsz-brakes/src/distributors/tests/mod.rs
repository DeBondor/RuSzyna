// SPDX-License-Identifier: MPL-2.0
//! The tests of the distributors: against the C++, of how they behave, and of where the air goes.

mod behaviour;
mod conservation;
mod installation;
mod original;
mod reference;
mod rig;
mod valves;

use super::*;

#[test]
fn a_snapshot_is_the_value_itself() {
    for reference in valves::REFERENCES {
        let mut valve = reference.make();
        let input = DistributorInput {
            pipe: 3.9,
            dt: 0.01,
            speed: 90.0,
        };
        // a state in the middle of braking
        for _ in 0..300 {
            valve.step(&input);
        }
        let mut copy = valve.clone();
        let text = serde_json::to_string(&valve).expect("serialises");
        let mut read: AnyDistributor = serde_json::from_str(&text).expect("reads back");
        let before = valve.clone();
        let input = DistributorInput { pipe: 4.3, ..input };
        let flow = valve.step(&input);
        assert_ne!(valve, before, "{}", reference.name);
        assert_eq!(copy.step(&input), flow, "{}", reference.name);
        assert_eq!(copy, valve, "{}", reference.name);
        // a number may lose its last bit in the text
        assert!((read.step(&input) - flow).abs() < 1e-12, "{}", reference.name);
    }
}

#[test]
fn each_kind_makes_its_model() {
    use DistributorKind as Kind;
    let setup = DistributorSetup::default();
    let name = |kind| {
        let text = format!("{:?}", AnyDistributor::new(kind, &setup));
        text.split('(').next().unwrap_or_default().to_owned()
    };
    for (kind, expected) in [
        (Kind::W, "West"),
        (Kind::K, "West"),
        (Kind::KE, "Ke"),
        (Kind::NESt3, "Nest3"),
        (Kind::ESt3, "Nest3"),
        (Kind::ESt3AL2, "Nest3"),
        (Kind::ESt4, "Nest3"),
        (Kind::LSt, "Lst"),
        (Kind::EStED, "Ested"),
        (Kind::EP2, "Ep2"),
        (Kind::EP1, "Ep1"),
        (Kind::CV1, "Cv1"),
        (Kind::CV1_L_TR, "Cv1LTr"),
        // the ones the original names and has no valve for
        (Kind::CV1_R, "Plain"),
        (Kind::SW, "Plain"),
        (Kind::W_Lu_VI, "Plain"),
        (Kind::Kg, "Plain"),
        (Kind::Hikg1, "Plain"),
        (Kind::M483, "Plain"),
        (Kind::NoValve, "Plain"),
        (Kind::Other, "Plain"),
    ] {
        assert_eq!(name(kind), expected, "{kind:?}");
    }
}
