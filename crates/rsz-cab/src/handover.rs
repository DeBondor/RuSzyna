// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/handover.h, vehicle/handover.cpp, tests/unit/test_handover.cpp
//! What changes about a vehicle when the driver of the program hands it over to a person. The program works some devices directly,
//! past the controls of the cab, and only it ever lets go of them.

use rsz_physics::types::{Horns, Scope};
use rsz_physics::{Fleet, VehicleCommand as V};
use rsz_vehicle_def::cab::Control;

use crate::cab::{Cab, CabRequest, Crew};
use crate::work::Work;

impl Cab {
    /// A person takes the train over from the program: what the program held down is let go, and the controls come to where the vehicle
    /// has them. The driver of the program has turned the selector of the lights and the dimmer already to what gives the lamps lit
    /// (`sync_lights_selector`, `sync_lights_dimmer`): only it knows the head of the train. `dimmer` is where it left the dimmer, for
    /// setting a cab up puts it to its default.
    pub fn take_over(&mut self, fleet: &mut Fleet, dimmer: i32) {
        self.crew = Crew::Person;
        let Some(mut work) = Work::begin(self, fleet) else {
            return;
        };
        work.release_devices();
        let vehicle = work.cab.vehicle;
        work.request(CabRequest::DirectionChanged(vehicle));
        let place = work.cab.place;
        self.reload(fleet, place);
        if let Some(mut work) = Work::begin(self, fleet) {
            work.tell_occupied(V::SetDimmerPosition { position: dimmer });
            work.put(Control::ModernDimmerSwitch, dimmer as f32);
        }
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
}

#[cfg(test)]
mod tests;
