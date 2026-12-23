// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/movement.cpp (moveAtpAntennas, placeAtpAntennas, readAtpPoint, readAtpPoints, etcsRouteRequest, updateEtcsRadio), world/TrackPoint.cpp (RunEvents)
//! The antennas of the train protection under the vehicles: the points beside the line they run over, and the radio of the ETCS.

use rsz_core::{End, VehicleId};
use rsz_physics::{VehicleCommand, VehicleState};
use rsz_protection::Telegram;
use rsz_track::wayside::{Ask, Broadcast, Radio, Trackside};
use rsz_track::{Effect, Run};

use super::movement::train_of;
use super::{Surroundings, VehicleWorld};

/// The cab somebody is in: its antenna reads.
fn occupied_cab(state: &VehicleState) -> Option<End> {
    match state.cab.occupied {
        0 => None,
        cab if cab > 0 => Some(End::Front),
        _ => Some(End::Rear),
    }
}

impl VehicleWorld {
    /// Takes the antennas of a vehicle along by as much as its axles have gone since the last time, gives its protection what the
    /// points say which they passed over, and sets off the events of those. Then the radio block centre of an ETCS has its turn.
    pub(super) fn read_points(&mut self, id: VehicleId, around: &Surroundings<'_>) {
        let now = self.time;
        let (Some(Some(vehicle)), Some(body)) = (self.vehicles.get_mut(id.index()), self.fleet.vehicle(id))
        else {
            return;
        };
        let moved = std::mem::take(&mut vehicle.state.unread);
        let atp = &body.state.security.protection.atp;
        let points = around
            .points
            .filter(|points| !points.is_empty() && atp.is_equipped());
        let Some(points) = points else {
            // nothing to read, or nothing to read it with
            vehicle.state.antennas.lift();
            return;
        };
        let network = &*around.network;
        let cab = occupied_cab(&body.state);
        let location = atp.config().antenna_location;
        let reach = 0.5 * vehicle.stock.definition.length() - location;
        let mut run = Run {
            vehicle: id,
            train: train_of(&body.state, vehicle),
            primary: false,
            on_rails: vehicle.is_rail(),
            driver: false,
            cab_occupied: cab.is_some(),
            intended: None,
            others: &[],
            wish: &mut |_, _| None,
        };
        let state = &mut vehicle.state;
        let passes = state.antennas.follow(
            network,
            points,
            &state.axles[0],
            state.axle_distance,
            reach,
            moved,
            cab,
            &mut run,
        );
        // the cab looks from here at the route ahead
        let place = cab.and_then(|cab| state.antennas.place(cab));
        let trackside = Trackside {
            network,
            points,
            signs: around.signs,
        };
        let ask = Ask {
            ahead: location,
            ..Ask::default()
        };
        for pass in passes {
            let Some(point) = points.points().get(pass.point) else {
                continue;
            };
            let telegram = place
                .filter(|_| point.is_read(pass.along))
                .and_then(|place| trackside.telegram(pass, place, &ask));
            let read = telegram.is_some_and(|telegram| self.hears(id, telegram));
            // the events of the point run for the train whatever its facing, unless they're only for a train which read it
            let events = point.events(pass.along, read).map(|event| Effect::Event {
                event,
                vehicle: Some(id),
                behind: None,
            });
            self.report.effects.extend(events);
        }
        self.listen_to_centre(id, &trackside, location, now);
    }

    /// Whether the protection of a vehicle acts on what a point says. That of a replica is only asked: it is told where the vehicle is
    /// moved.
    fn hears(&mut self, id: VehicleId, telegram: Telegram) -> bool {
        if self.vehicle(id).is_some_and(|vehicle| !vehicle.is_replica()) {
            return self.order(id, VehicleCommand::AtpRead(Box::new(telegram)));
        }
        self.fleet
            .vehicle(id)
            .is_some_and(|body| body.state.security.protection.clone().read(&telegram))
    }

    /// The message of the radio block centre to a train in a session with it, each 2 s (`updateEtcsRadio`).
    fn listen_to_centre(&mut self, id: VehicleId, trackside: &Trackside<'_>, location: f64, now: f64) {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return;
        };
        if vehicle.is_replica() {
            return;
        }
        let etcs = body.state.security.protection.atp.etcs();
        let centre = etcs
            .filter(|etcs| etcs.radio_session())
            .map(|etcs| etcs.radio_block_centre());
        let place = occupied_cab(&body.state).and_then(|cab| vehicle.state.antennas.place(cab));
        let before = vehicle.state.radio;
        let mut radio = before;
        // its cell is looked for only when it is time for a message
        let broadcast = radio.poll(centre.is_some(), now, None).and_then(|_| {
            let cell = trackside.signs.cell_named(&Radio::cell_name(centre?));
            radio = before;
            radio.poll(true, now, cell.as_ref().map(|told| &*told.command))
        });
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.radio = radio;
        }
        let (Some(broadcast), Some(place)) = (broadcast, place) else {
            return;
        };
        let message = match broadcast {
            Broadcast::Message(message) => message,
            Broadcast::Authority => Box::new(trackside.radio_message(place, location)),
        };
        self.order(id, VehicleCommand::AtpRadio(message));
    }
}
