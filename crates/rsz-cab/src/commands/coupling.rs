// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/couplingcommands.cpp
//! The couplings, by somebody at the end of a vehicle or by a button in the cab.

use rsz_input::{Command as C, Phase};

use crate::cab::{CabInput, CabRequest};
use crate::work::Work;

pub(super) fn handle(work: &mut Work, input: &CabInput) {
    match input.command {
        C::OccupiedCarCouplingDisconnect | C::OccupiedCarCouplingDisconnectBack => {
            if input.phase == Phase::Repeat {
                return;
            }
            let is_ahead = input.command == C::OccupiedCarCouplingDisconnect;
            let pressed = input.is_press();
            if is_ahead {
                work.cab.helpers.coupling_disconnect = pressed;
            } else {
                work.cab.helpers.coupling_disconnect_back = pressed;
            }
            // the engine room looks nowhere
            if pressed && !work.is_engine_room() {
                let end = if is_ahead { work.end() } else { work.end().other() };
                let vehicle = work.cab.vehicle;
                work.request(CabRequest::Uncouple(vehicle, end));
            }
        }
        command => {
            let Some((vehicle, end)) = input.end_outside().filter(|_| input.is_press()) else {
                return;
            };
            let request = match command {
                C::NearestCarCouplingIncrease => CabRequest::Couple(vehicle, end),
                C::NearestCarCouplingDisconnect => CabRequest::Uncouple(vehicle, end),
                C::NearestCarCouplerAdapterAttach => CabRequest::AttachAdapter(vehicle, end),
                C::NearestCarCouplerAdapterRemove => CabRequest::RemoveAdapter(vehicle, end),
                _ => return,
            };
            work.request(request);
        }
    }
}
