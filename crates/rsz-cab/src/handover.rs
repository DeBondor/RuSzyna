// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/handover.h, vehicle/handover.cpp, tests/unit/test_handover.cpp
//! What changes about a vehicle when the driver of the program hands it over to a person. The program works some devices directly,
//! past the controls of the cab, and only it ever lets go of them.

use rsz_core::End;
use rsz_physics::types::{Horns, LampSet, Scope};
use rsz_physics::{Fleet, VehicleCommand as V, VehicleDefinition, VehicleState};
use rsz_vehicle::lights::lamps_of;

use crate::cab::{Cab, CabRequest, Crew};
use crate::units::cab_end;
use crate::work::Work;

impl Cab {
    /// A person takes the train over from the program: what the program held down is let go, and the switches of the lights come to
    /// where they give the lamps it has lit. `inventory` are the lamps the vehicle has at the end ahead.
    pub fn take_over(&mut self, fleet: &mut Fleet, inventory: LampSet) {
        self.crew = Crew::Person;
        let Some(mut work) = Work::begin(self, fleet) else {
            return;
        };
        work.release_devices();
        work.set_light_switches(inventory);
        let vehicle = work.cab.vehicle;
        work.request(CabRequest::DirectionChanged(vehicle));
        let place = work.cab.place;
        self.reload(fleet, place);
    }

    /// The program takes the train over. What the person held is let go.
    pub fn give_away(&mut self, fleet: &mut Fleet) {
        self.let_go(fleet);
        self.crew = Crew::Computer;
    }
}

impl Work<'_> {
    /// The horn, the sand, the signal of departure and the releaser work only as long as a person holds them
    /// (`release_ai_controls`).
    fn release_devices(&mut self) {
        self.tell_occupied(V::SetWarningSignal { horns: Horns::NONE });
        let sand = &self.controlled().body.sand;
        if sand.dosing && !(sand.manual || sand.automatic) {
            self.tell_controlled(V::Sandbox {
                on: false,
                scope: Scope::Consist,
            });
        }
        if self.occupied().cab.departure_signal {
            self.tell_occupied(V::SignalDeparture {
                on: false,
                scope: Scope::Consist,
            });
        }
        if self.occupied().air.brakes.distributor.base().releaser() {
            self.tell_occupied(V::BrakeReleaser { on: false });
        }
    }

    fn set_light_switches(&mut self, inventory: LampSet) {
        let end = cab_end(self.occupied().cab.occupied);
        let lit = self.occupied().electrics.lights.lit[end];
        let (kind, state) = (self.occupied_kind(), self.occupied());
        let position = selector_position(kind, state, End::Front, lit, inventory);
        if position != state.electrics.lights.position {
            self.tell_occupied(V::SetLightsPos { position });
        }
        let (kind, state) = (self.occupied_kind(), self.occupied());
        let headlights = LampSet::HEADLIGHT_LEFT
            .with(LampSet::HEADLIGHT_RIGHT)
            .with(LampSet::HEADLIGHT_UPPER);
        let position = dimmer_position(kind, state, lit.any(headlights));
        if position != state.electrics.lights.dimmer {
            self.tell_occupied(V::SetDimmerPosition { position });
        }
    }
}

/// The position of the selector of the lights for a person: the one it has if it gives the lamps lit ahead, else the first one which
/// does, else the one it has. `column` is the end of the table of the selector, `inventory` the lamps the vehicle has ahead.
pub fn selector_position(
    definition: &VehicleDefinition,
    state: &VehicleState,
    column: End,
    lit: LampSet,
    inventory: LampSet,
) -> i32 {
    let now = state.electrics.lights.position;
    let lights = &definition.fiz.lights;
    let count = usize::try_from(lights.preset_positions)
        .unwrap_or(0)
        .min(lights.presets.len());
    let gives = |position: usize| {
        let preset = position.checked_sub(1).and_then(|row| lights.presets.get(row));
        preset.is_some_and(|preset| {
            let lamps = lamps_of(if column == End::Front {
                preset.front
            } else {
                preset.rear
            });
            LampSet(lamps.0 & inventory.0) == lit
        })
    };
    let is_right = usize::try_from(now).is_ok_and(|now| now <= count && gives(now));
    if is_right {
        return now;
    }
    (1..=count)
        .find(|position| gives(*position))
        .and_then(|position| i32::try_from(position).ok())
        .unwrap_or(now)
}

/// The position of the dimmer for a person: the one it has, unless that puts out the headlights the program has lit. Then the default
/// one, else the first plain one, else any which isn't off.
pub fn dimmer_position(definition: &VehicleDefinition, state: &VehicleState, has_headlights: bool) -> i32 {
    let positions = &definition.fiz.lights.dimmer;
    let now = state.electrics.lights.dimmer;
    let is_off = |position: i32| {
        let position = usize::try_from(position)
            .ok()
            .and_then(|position| positions.get(position));
        position.is_none_or(|position| position.off)
    };
    if !definition.fiz.control.switches.modern_dimmer || !has_headlights || !is_off(now) {
        return now;
    }
    let default = definition.fiz.lights.default_dimmer;
    if !is_off(default) {
        return default;
    }
    let plain = positions
        .iter()
        .position(|position| !(position.off || position.dimmed || position.high_beam));
    let lit = plain.or_else(|| positions.iter().position(|position| !position.off));
    lit.and_then(|position| i32::try_from(position).ok())
        .unwrap_or(now)
}

#[cfg(test)]
mod tests;
