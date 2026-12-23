// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/pneumatics.cpp (IncBrakeMult, DecBrakeMult), physics/components/setup.cpp
//! The setting of the brake for the load: empty, half loaded, loaded.

use crate::definition::VehicleDefinition;
use crate::state::VehicleState;

/// Whether the setting is made by hand: a brake which weighs the load has none.
fn by_hand(definition: &VehicleDefinition) -> bool {
    definition.fiz.brakes.max_pressure_mass < 2.0
}

/// The setting one up (`IncBrakeMult`). False when it can't go up.
pub fn inc_brake_mult(definition: &VehicleDefinition, state: &mut VehicleState) -> bool {
    let brakes = &mut state.air.brakes;
    if !(1..3).contains(&brakes.load_setting) || !by_hand(definition) {
        return false;
    }
    let has_medium = definition.fiz.brakes.max_cylinder_pressure.medium > 0.0;
    brakes.load_setting = if has_medium && brakes.load_setting == 1 {
        2
    } else {
        3
    };
    // the ratio of the loaded setting comes with the half loaded one already, as in the original
    let loaded = state.individual.lever_ratios[1];
    if loaded > 0.0 {
        brakes.lever_ratio = loaded;
    }
    true
}

/// The setting one down (`DecBrakeMult`). False when it can't go down.
pub fn dec_brake_mult(definition: &VehicleDefinition, state: &mut VehicleState) -> bool {
    let brakes = &mut state.air.brakes;
    if brakes.load_setting <= 1 || !by_hand(definition) {
        return false;
    }
    let has_medium = definition.fiz.brakes.max_cylinder_pressure.medium > 0.0;
    brakes.load_setting = if has_medium && brakes.load_setting == 3 {
        2
    } else {
        1
    };
    let empty = state.individual.lever_ratios[0];
    if empty > 0.0 {
        brakes.lever_ratio = empty;
    }
    true
}

/// The setting for the load the vehicle is put down with.
pub fn by_load(definition: &VehicleDefinition, state: &mut VehicleState) {
    if state.air.brakes.load_setting <= 0 {
        return;
    }
    let amount = f64::from(state.load.amount);
    let most = f64::from(state.load.capacity);
    inc_brake_mult(definition, state);
    if amount < most * 0.45 {
        inc_brake_mult(definition, state);
        dec_brake_mult(definition, state);
        if amount < most * 0.35 {
            dec_brake_mult(definition, state);
        }
    } else if amount >= most * 0.55 {
        inc_brake_mult(definition, state);
    }
}
