// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (SetEquipmentFaults, EngineDescription)
//! The faults of the equipment, and what the damage is called.

use rsz_vehicle_def::fiz::Start;
use serde::{Deserialize, Serialize};

use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::{Damage, Faults, Scope};
use crate::{electrics, traction};

/// Sets the faults of the equipment (`SetEquipmentFaults`).
///
/// The original holds the camshaft by moving its delays out of reach, and the compressor by its pressures. Here the delays
/// of [`crate::controllers::positions`] and the compressor go by [`crate::body::state::BodyState::faults`] and
/// [`crate::air::state::Compressor::faulty`].
pub fn set_equipment_faults(turn: &mut Turn<'_, '_>, faults: Faults) {
    if faults.has(Faults::DIFFERENTIAL_RELAY) {
        // what comes of these is told by them; the faults are set all the same
        let _ = electrics::main_switch(turn, false, Scope::Consist);
        traction::fuse_off(turn);
    }
    let own = turn.own();
    if faults.has(Faults::CONTROL) {
        own.state.traction.main.contactors.closed = false;
    }
    if faults.has(Faults::CONVERTER) && own.definition.fiz.control.starts.converter != Start::Disabled {
        own.state.electrics.converter.overloaded = true;
    }
    own.state.air.supply.compressor.faulty = faults.has(Faults::COMPRESSOR);
    own.state.body.faults = faults;
}

/// What is told of a damaged vehicle, the worst of it (`EngineDescription`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Condition {
    /// Nothing is wrong.
    Good,
    /// Everything is.
    Wrecked,
    /// The tyres are worn thin.
    ThinWheel,
    /// The load shifted.
    LoadShifted,
    /// Flats on the wheels.
    WheelWear,
    /// A bearing is damaged.
    BearingDamaged,
    /// A coupler is broken.
    CouplerBroken,
    /// The fans of the motors are damaged.
    VentilatorDamaged,
    /// The load is damaged.
    LoadDamaged,
    /// The engine is damaged.
    EngineDamaged,
    /// The load is destroyed.
    LoadDestroyed,
    /// An axle is broken.
    AxleBroken,
    /// The vehicle is off the rails.
    Derailed,
}

impl Condition {
    /// The key of its text.
    pub fn key(self) -> &'static str {
        match self {
            Self::Good => "physics.condition.good",
            Self::Wrecked => "physics.condition.wrecked",
            Self::ThinWheel => "physics.condition.thin_wheel",
            Self::LoadShifted => "physics.condition.load_shifted",
            Self::WheelWear => "physics.condition.wheel_wear",
            Self::BearingDamaged => "physics.condition.bearing",
            Self::CouplerBroken => "physics.condition.coupler",
            Self::VentilatorDamaged => "physics.condition.ventilator",
            Self::LoadDamaged => "physics.condition.load_damaged",
            Self::EngineDamaged => "physics.condition.engine",
            Self::LoadDestroyed => "physics.condition.load_destroyed",
            Self::AxleBroken => "physics.condition.axle",
            Self::Derailed => "physics.condition.derailed",
        }
    }
}

/// How the vehicle is.
pub fn condition(definition: &VehicleDefinition, state: &VehicleState) -> Condition {
    let damage = state.body.damage;
    if damage == Damage(255) {
        return Condition::Wrecked;
    }
    // a wagon has a load where an engine has its motors
    let engine = definition.power() > 0.1;
    let either = |of_engine, of_wagon| if engine { of_engine } else { of_wagon };
    // the last one which holds counts
    let told = [
        (damage.has(Damage::DERAILED), Condition::Derailed),
        (damage.has(Damage::AXLE), Condition::AxleBroken),
        (
            damage.has(Damage::ENGINE),
            either(Condition::EngineDamaged, Condition::LoadDestroyed),
        ),
        (
            damage.has(Damage::FANS),
            either(Condition::VentilatorDamaged, Condition::LoadDamaged),
        ),
        (damage.has(Damage::COUPLING), Condition::CouplerBroken),
        (damage.has(Damage::BEARING), Condition::BearingDamaged),
        (
            state.body.wheels.flat > 5.0 || damage.has(Damage::WHEEL_WEAR),
            Condition::WheelWear,
        ),
        (
            damage.has(Damage::THIN_WHEEL),
            either(Condition::ThinWheel, Condition::LoadShifted),
        ),
    ];
    told.into_iter()
        .find(|(holds, _)| *holds)
        .map_or(Condition::Good, |(_, condition)| condition)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::Rig;

    #[test]
    fn the_worst_damage_is_told() {
        let mut rig = Rig::new();
        let wagon = rig.wagon("wagon");
        let vehicle = rig.fleet.vehicle_mut(wagon).unwrap();
        let mut told = |damage| {
            vehicle.state.body.damage = damage;
            condition(vehicle.definition(), &vehicle.state)
        };
        assert_eq!(told(Damage::NONE), Condition::Good);
        assert_eq!(told(Damage::THIN_WHEEL), Condition::LoadShifted);
        assert_eq!(
            told(Damage::THIN_WHEEL.with(Damage::ENGINE)),
            Condition::LoadDestroyed
        );
        assert_eq!(told(Damage::DERAILED.with(Damage::ENGINE)), Condition::Derailed);
        assert_eq!(told(Damage(255)), Condition::Wrecked);
    }
}
