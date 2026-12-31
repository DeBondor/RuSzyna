// SPDX-License-Identifier: MPL-2.0
//! The levers of a steam locomotive, and how they are the controllers of the vehicle too.
//!
//! The rest of the program knows a master controller, a second one and a reverser: the keys, the program which drives, the
//! records, the interlocks. Of a locomotive with the figures of its engine these are the regulator, the way the reverser is
//! screwed out of mid gear, and its side, in the notches `MCPN` and `SCPN` give. Whichever of the two is moved, the other
//! follows: the levers at the next step, the controllers at once.

use rsz_steam::Controls;
use serde::{Deserialize, Serialize};

use crate::definition::VehicleDefinition;
use crate::state::VehicleState;

/// More coal than this nobody shovels \[kg/s\]: the fire of the Pt31 burns 0.72 at the hardest work its document has.
pub const MOST_SHOVELLED: f64 = 1.0;
/// The blow-down valve wide open \[kg/s\] at the working pressure: what both injectors of the Pt31 make up for.
pub const MOST_BLOWN_DOWN: f64 = 8.0;

/// A lever, a valve or a tool of a steam locomotive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SteamLever {
    /// The regulator, 0 shut to 1 open.
    Regulator,
    /// The nut of the reverser, -1 full reverse gear to 1 full forward gear: the cut-off.
    Reverser,
    /// The cylinder cocks: open over 0.5.
    CylinderCocks,
    /// The blower, 0 to 1.
    Blower,
    /// The dampers of the ashpan, 0 shut to 1 open.
    Dampers,
    /// The firehole door, 0 shut to 1 open.
    FireDoor,
    /// The coal shovelled \[kg/s\].
    Firing,
    /// The live steam injector, 0 to 1.
    LiveInjector,
    /// The exhaust steam injector, 0 to 1.
    ExhaustInjector,
    /// The water blown down \[kg/s at the working pressure\].
    Blowdown,
    /// The clinker raked out \[kg/s\].
    Clinkering,
}

impl SteamLever {
    /// All of them.
    pub const ALL: [Self; 11] = [
        Self::Regulator,
        Self::Reverser,
        Self::CylinderCocks,
        Self::Blower,
        Self::Dampers,
        Self::FireDoor,
        Self::Firing,
        Self::LiveInjector,
        Self::ExhaustInjector,
        Self::Blowdown,
        Self::Clinkering,
    ];

    /// The least and the most of it.
    pub fn range(self) -> (f64, f64) {
        match self {
            Self::Reverser => (-1.0, 1.0),
            Self::Firing | Self::Clinkering => (0.0, MOST_SHOVELLED),
            Self::Blowdown => (0.0, MOST_BLOWN_DOWN),
            _ => (0.0, 1.0),
        }
    }

    /// Where it stands.
    pub fn of(self, controls: &Controls) -> f64 {
        match self {
            Self::Regulator => controls.regulator,
            Self::Reverser => controls.reverser,
            Self::CylinderCocks => f64::from(u8::from(controls.cylinder_cocks)),
            Self::Blower => controls.blower,
            Self::Dampers => controls.ashpan_dampers,
            Self::FireDoor => controls.firehole_door,
            Self::Firing => controls.firing,
            Self::LiveInjector => controls.live_steam_injector,
            Self::ExhaustInjector => controls.exhaust_steam_injector,
            Self::Blowdown => controls.blowdown,
            Self::Clinkering => controls.clinkering,
        }
    }

    fn put(self, controls: &mut Controls, value: f64) {
        let (least, most) = self.range();
        let value = value.clamp(least, most);
        let place = match self {
            Self::Regulator => &mut controls.regulator,
            Self::Reverser => &mut controls.reverser,
            Self::CylinderCocks => {
                controls.cylinder_cocks = value > 0.5;
                return;
            }
            Self::Blower => &mut controls.blower,
            Self::Dampers => &mut controls.ashpan_dampers,
            Self::FireDoor => &mut controls.firehole_door,
            Self::Firing => &mut controls.firing,
            Self::LiveInjector => &mut controls.live_steam_injector,
            Self::ExhaustInjector => &mut controls.exhaust_steam_injector,
            Self::Blowdown => &mut controls.blowdown,
            Self::Clinkering => &mut controls.clinkering,
        };
        *place = value;
    }
}

/// The notch a lever counts as: any opening at all is the first one.
fn notch(share: f64, notches: i32) -> i32 {
    if share <= 0.0 {
        0
    } else {
        ((share * f64::from(notches)).round() as i32).clamp(1, notches.max(1))
    }
}

/// How far a lever is at a notch.
fn share(notch: i32, notches: i32) -> f64 {
    (f64::from(notch) / f64::from(notches.max(1))).clamp(0.0, 1.0)
}

/// The way the crew of the active cab looks: 1 to the front of the vehicle, which is that of the engine too.
fn way_of_cab(active: i32) -> i32 {
    if active == 0 { 1 } else { active }
}

/// 1 for forward gear, -1 for reverse gear, 0 for mid gear.
fn side(reverser: f64) -> i32 {
    i32::from(reverser > 0.0) - i32::from(reverser < 0.0)
}

/// The levers go where somebody has moved the controllers since. Nothing for a vehicle without the figures of a steam engine.
pub fn follow_controllers(definition: &VehicleDefinition, state: &mut VehicleState) {
    if definition.steam.is_none() {
        return;
    }
    let control = &definition.fiz.control;
    let (mains, seconds) = (control.main_positions, control.second_positions);
    let controllers = &state.controllers;
    let controls = &mut state.diesel.steam_controls;
    if controllers.main != notch(controls.regulator, mains) {
        controls.regulator = share(controllers.main, mains);
    }
    let way = way_of_cab(state.cab.active);
    let (direction, second) = (controllers.direction * way, controllers.second);
    if controls.reverser != 0.0 && second == 0 {
        // wound back to the middle
        controls.reverser = 0.0;
    } else if direction != side(controls.reverser) {
        // the reverser of the vehicle knows three places: they are full gear either way and mid gear
        controls.reverser = f64::from(direction);
    } else if second != notch(controls.reverser.abs(), seconds) {
        controls.reverser = f64::from(direction) * share(second, seconds);
    }
    show_on_controllers(definition, state);
}

/// The controllers go where the levers are.
fn show_on_controllers(definition: &VehicleDefinition, state: &mut VehicleState) {
    let control = &definition.fiz.control;
    let controls = &state.diesel.steam_controls;
    let direction = side(controls.reverser) * way_of_cab(state.cab.active);
    let controllers = &mut state.controllers;
    controllers.main = notch(controls.regulator, control.main_positions);
    controllers.second = notch(controls.reverser.abs(), control.second_positions);
    controllers.direction = direction;
    controllers.direction_absolute = direction * state.cab.active;
}

/// Moves one lever. Whether it was elsewhere; never on a vehicle without the figures of a steam engine.
pub fn move_lever(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    lever: SteamLever,
    value: f64,
) -> bool {
    if definition.steam.is_none() {
        return false;
    }
    // what the controllers were told before counts first
    follow_controllers(definition, state);
    let before = lever.of(&state.diesel.steam_controls);
    lever.put(&mut state.diesel.steam_controls, value);
    show_on_controllers(definition, state);
    lever.of(&state.diesel.steam_controls) != before
}

/// Moves all of them. Whether any was elsewhere.
pub fn set_levers(definition: &VehicleDefinition, state: &mut VehicleState, controls: &Controls) -> bool {
    let controls = controls.within_limits();
    let changed = state.diesel.steam_controls != controls;
    state.diesel.steam_controls = controls;
    if definition.steam.is_some() {
        show_on_controllers(definition, state);
    }
    changed
}
