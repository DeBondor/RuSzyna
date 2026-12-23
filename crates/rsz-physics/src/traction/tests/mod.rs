// SPDX-License-Identifier: MPL-2.0
//! Whole vehicles under power, driven as the tests of the original drive them.

pub(super) mod bench;
mod sm31;
mod sm41;
mod sp32;
mod st43;
mod st44;
mod train;
mod trains;

use std::sync::Arc;

use super::circuits::CircuitState;
use super::circuits::grouped::GroupedState;
use super::circuits::testing::approx;
use crate::definition::VehicleDefinition;
use crate::state::VehicleState;
use train::Train;

/// The groups of motors of the circuits which have them.
fn groups(state: &VehicleState) -> &GroupedState {
    match &state.traction.circuit {
        Some(CircuitState::Compound(circuit)) => &circuit.shared,
        Some(CircuitState::Alternator(circuit)) => &circuit.shared,
        Some(CircuitState::Exciter(circuit)) => &circuit.shared,
        other => panic!("{other:?}"),
    }
}

/// Two trains, the second one put into the state of the first: they have to go on alike to the bit, for the state is all that
/// changes.
fn goes_on_alike(first: &mut Train, definition: &Arc<VehicleDefinition>, speed: f64) {
    let mut second = Train::alone(definition);
    let (id, other) = (first.ids[0], second.ids[0]);
    let saved = first.rig.fleet.vehicle(id).expect("the first").clone();
    let restored = second.rig.vehicle_mut(other);
    restored.state = saved.state.clone();
    let before = first.engine().traction.clone();
    assert_eq!(before.circuit, second.engine().traction.circuit);
    for _ in 0..10 {
        first.hold(speed, 0.01);
        second.hold(speed, 0.01);
        approx(second.force(), first.force(), 1e-6);
        approx(second.rpm(), first.rpm(), 1e-6);
    }
    assert_ne!(before, first.engine().traction, "it went on");
}
