// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (SandboxManual, SandboxAuto, Sandbox, SandboxAutoAllow)
//! The sand under the wheels.
//!
//! The amount of it never falls: the original has a rate for that (`SandSpeed`) and doesn't use it.

use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::fleet::Turn;
use crate::types::Scope;

/// Whose switch it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    Driver,
    Vehicle,
}

fn dose(turn: &mut Turn<'_, '_>, who: Who, on: bool, scope: Scope) -> bool {
    let sand = &mut turn.state_mut().body.sand;
    let has_sand = sand.amount > 0.0;
    let switch = match who {
        Who::Driver => &mut sand.manual,
        Who::Vehicle => &mut sand.automatic,
    };
    // off at any time, on only with sand to strew
    let changes = *switch != on && (!on || has_sand);
    if changes {
        *switch = on;
    }
    let strewn = sand.manual || sand.automatic;
    sandbox(turn, strewn, scope);
    changes
}

/// The driver strews the sand (`SandboxManual`). Returns whether the switch moved.
pub fn sandbox_manual(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> bool {
    dose(turn, Who::Driver, on, scope)
}

/// The vehicle strews the sand against a slip, if it may (`SandboxAuto`). Returns whether that changed. One which doesn't sand by
/// itself (`AutoSand=No`) doesn't stop it either: the sand is the driver's, by the button or of the AI.
pub fn sandbox_auto(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> bool {
    if !turn.definition().fiz.body.sands_by_slip {
        // a game saved before the vehicle got the key may bring it back on, and the button couldn't take that sand off
        turn.state_mut().body.sand.automatic = false;
        return false;
    }
    let allowed = turn.state().body.sand.automatic_allowed;
    dose(turn, Who::Vehicle, on && allowed, scope)
}

/// The valve of the sand (`Sandbox`): opens only with sand in the box and the reverser set. Returns whether it moved.
pub fn sandbox(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> bool {
    let state = turn.state_mut();
    let sand = &mut state.body.sand;
    let changes = sand.dosing != on && (!on || (sand.amount > 0.0 && state.controllers.direction != 0));
    if changes {
        sand.dosing = on;
    }
    notify(turn, scope, WireCommand::Sandbox, f64::from(u8::from(on)));
    changes
}

/// Lets the vehicle strew the sand by itself, or not (`SandboxAutoAllow`). Returns whether that changed.
pub fn sandbox_auto_allow(turn: &mut Turn<'_, '_>, on: bool) -> bool {
    let sand = &mut turn.state_mut().body.sand;
    let changes = sand.automatic_allowed != on;
    sand.automatic_allowed = on;
    changes
}
