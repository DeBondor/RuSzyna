// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (AddPulseForce, ChangeOffsetH)
//! A push of the hands which drive a rail bicycle, and a road vehicle which moves aside in its lane.

use rsz_vehicle_def::fiz::{EngineKind, PowerKind, SourceDetails, SourceKind};

use crate::definition::VehicleDefinition;
use crate::state::VehicleState;

/// How often a hand pushes before it is tired.
const TIRED_AFTER: i32 = 1000;

/// The hands of the crew push the crank so many times harder, or brake with it under 0 (`AddPulseForce`). Only a vehicle driven
/// by muscles takes it. Returns whether they push. [`crate::controllers`] calls it for the master controller of one.
pub fn add_pulse_force(definition: &VehicleDefinition, state: &mut VehicleState, strength: i32) -> bool {
    let source = &definition.fiz.power.engine;
    if definition.engine() != EngineKind::WheelsDriven
        || source.kind != SourceKind::Internal
        || !matches!(source.details, SourceDetails::Internal(PowerKind::Bio))
    {
        return false;
    }
    state.controllers.direction = state.cab.active;
    state.controllers.direction_absolute = state.controllers.direction * state.cab.active;
    let most = definition.fiz.engine.max_force;
    let body = &state.body;
    let push = if body.speed > 0.0 {
        (1000.0 * definition.power() / (body.velocity.abs() + 0.1)).min(most)
    } else {
        most
    };
    let pulse = &mut state.traction.pulse;
    pulse.force = if pulse.count > TIRED_AFTER {
        0.0
    } else {
        push * f64::from(strength)
    };
    pulse.count = pulse.count.saturating_add(strength.saturating_abs());
    pulse.force > 0.0
}

/// A road vehicle on a road moves aside by some metres (`ChangeOffsetH`). False at the edge of the road, where it has moved all
/// the same, as in the original, and for a vehicle on rails, which stays.
pub fn change_offset(definition: &VehicleDefinition, state: &mut VehicleState, change: f64) -> bool {
    const ROAD: i32 = 2;
    const TO_EDGE: f64 = 0.05; // [m]
    if definition.category_flag() & ROAD == 0 || i32::from(state.body.track.category) & ROAD == 0 {
        return false;
    }
    state.body.offset_across += change;
    let room = 0.5 * (state.body.track.width - definition.fiz.body.width) - TO_EDGE;
    state.body.offset_across.abs() <= room
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::fiz::Category;

    use super::*;
    use crate::rig::Rig;

    #[test]
    fn hands_push_until_they_are_tired() {
        let mut rig = Rig::new();
        let id = rig.add_with("bicycle", |fiz| {
            fiz.body.power = 0.2;
            fiz.engine.kind = EngineKind::WheelsDriven;
            fiz.engine.max_force = 150.0;
            fiz.power.engine.kind = SourceKind::Internal;
            fiz.power.engine.details = SourceDetails::Internal(PowerKind::Bio);
        });
        let (definition, state) = rig.vehicle_mut(id).parts();
        state.cab.active = -1;
        assert!(add_pulse_force(definition, state, 1));
        assert_eq!(
            (state.controllers.direction, state.controllers.direction_absolute),
            (-1, 1)
        );
        assert_eq!(state.traction.pulse.force, 150.0);
        state.body.velocity = 3.9;
        state.body.speed = 14.04;
        assert!(add_pulse_force(definition, state, 2));
        assert_eq!(state.traction.pulse.force, 100.0);
        assert!(!add_pulse_force(definition, state, -1));
        state.traction.pulse.count = TIRED_AFTER + 1;
        assert!(!add_pulse_force(definition, state, 1));
    }

    #[test]
    fn a_wagon_has_no_hands() {
        let mut rig = Rig::new();
        let id = rig.wagon("wagon");
        let (definition, state) = rig.vehicle_mut(id).parts();
        assert!(!add_pulse_force(definition, state, 1));
        assert_eq!(state.traction.pulse.count, 0);
    }

    // tests/unit/test_cab.cpp: a road vehicle can be moved aside within the road
    #[test]
    fn a_road_vehicle_moves_aside_within_the_road() {
        let mut rig = Rig::new();
        let bus = rig.add_with("bus", |fiz| fiz.body.category = Category::Road);
        let (definition, state) = rig.vehicle_mut(bus).parts();
        state.body.track.category = 2;
        state.body.track.width = 6.0;
        assert!(change_offset(definition, state, 0.5));
        assert_eq!(state.body.offset_across, 0.5);
        assert!(!change_offset(definition, state, 100.0));
        let wagon = rig.wagon("wagon");
        let (definition, state) = rig.vehicle_mut(wagon).parts();
        assert!(!change_offset(definition, state, 0.5));
    }
}
