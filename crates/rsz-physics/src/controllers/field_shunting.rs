// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/fieldshunting.h, vehicle/fieldshunting.cpp
//! Who shunts the field of the motors of a diesel-electric locomotive.

use rsz_vehicle_def::fiz::AutoRelay;
use serde::{Deserialize, Serialize};

use crate::definition::VehicleDefinition;
use crate::state::VehicleState;

/// Who sets the field shunting (`fieldshunting::control`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FieldShunting {
    /// The driver, with the second controller.
    Manual,
    /// The shunting relays of the definition.
    Automatic,
    /// Nobody: it is switched off, the field stays full.
    Off,
}

/// Whether the cab has the switch which lets the relays shunt the field, as those of the SU45 and the SP45: an optional
/// automatic relay with `FieldShuntSwitch` (`fieldshunting::has_switch`).
pub fn has_switch(definition: &VehicleDefinition) -> bool {
    let control = &definition.fiz.control;
    control.auto_relay == AutoRelay::Optional && control.field_shunt_switch
}

/// Who shunts the field now (`fieldshunting::diesel_electric`): with the automatic relay on, the relays; with a switch of the
/// field shunting which is off, nobody; the driver of any other, one with an optional relay and no such switch included.
pub fn of_diesel_electric(definition: &VehicleDefinition, state: &VehicleState) -> FieldShunting {
    if state.controllers.auto_relay {
        FieldShunting::Automatic
    } else if has_switch(definition) {
        FieldShunting::Off
    } else {
        FieldShunting::Manual
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::Rig;

    // tests/unit/test_field_shunting.cpp
    #[test]
    fn the_switch_is_there_for_an_optional_relay_with_its_key() {
        use FieldShunting::{Automatic, Manual, Off};
        for (auto_relay, switch, relay_on, has, who) in [
            (AutoRelay::None, false, false, false, Manual),
            (AutoRelay::None, true, false, false, Manual),
            (AutoRelay::Always, false, true, false, Automatic),
            (AutoRelay::Always, true, true, false, Automatic),
            (AutoRelay::Optional, false, false, false, Manual),
            (AutoRelay::Optional, false, true, false, Automatic),
            (AutoRelay::Optional, true, false, true, Off),
            (AutoRelay::Optional, true, true, true, Automatic),
        ] {
            let mut rig = Rig::new();
            let id = rig.add_with("engine", |fiz| {
                fiz.control.auto_relay = auto_relay;
                fiz.control.field_shunt_switch = switch;
            });
            let (definition, state) = rig.vehicle_mut(id).parts();
            state.controllers.auto_relay = relay_on;
            assert_eq!(has_switch(definition), has);
            assert_eq!(
                of_diesel_electric(definition, state),
                who,
                "{auto_relay:?} {switch} {relay_on}"
            );
        }
    }
}
