// SPDX-License-Identifier: MPL-2.0
//! Trains of two machines which run into each other: [`crate::contact`] says how it goes.

use super::*;
use crate::contact::{Contact, Ends, Struck, Verdict};

/// The game of the host says within this time how hard it was, s.
const DECIDED_WITHIN: f64 = 0.1;
/// Speeds are known to within this, m/s: the reports are a moment old.
const SPEED_SPARE: f64 = 5.0;
/// Open cases at most.
const MOST_CASES: usize = 64;

/// A contact which is being decided.
#[derive(Clone, Copy, Debug)]
pub(super) struct Case {
    number: u32,
    by: PlayerId,
    contact: Contact,
    since: f64,
    /// The other machine has noticed the same one, and has done so much to its train already.
    other_felt: Option<(PlayerId, f64)>,
}

impl HostSession {
    /// A train simulated here has run into one of another machine. True: it counts, and what `felt` says may be done to the own train;
    /// `HostEvent::Struck` tells the rest. False: it's a contact which is known already, or trains don't collide here.
    pub fn report_contact(&mut self, contact: Contact) -> bool {
        let is_own =
            self.simulator(contact.ends.vehicle) == HOST && self.simulator(contact.ends.other) != HOST;
        is_own && contact.check().is_ok() && self.open_case(HOST, contact)
    }

    pub(super) fn on_contact(&mut self, player: PlayerId, contact: Contact) {
        let is_theirs = self.simulator(contact.ends.vehicle) == player;
        if !self.within(player, |limits| &mut limits.contacts) || !is_theirs {
            // what they have felt has to be undone all the same
            return self.refuse_contact(player, &contact);
        }
        // both notice the same one: the first of them counts, and the other one gets the same verdict
        if let Some(case) = self
            .cases
            .iter_mut()
            .find(|case| case.contact.ends.is_same(contact.ends))
        {
            if case.by != player && case.other_felt.is_none() {
                case.other_felt = Some((player, contact.felt));
            }
            return;
        }
        if !self.open_case(player, contact) {
            // it can't be, or it's settled already, and the verdict on its way to them doesn't know what they have felt
            self.refuse_contact(player, &contact);
        }
    }

    fn round_trip_of(&self, player: PlayerId) -> f64 {
        self.member(player)
            .and_then(|member| self.connections.get(&member.conn?))
            .map_or(0.1, |connection| connection.round_trip)
    }

    fn open_case(&mut self, by: PlayerId, contact: Contact) -> bool {
        let round_trip = self
            .round_trip_of(by)
            .max(self.round_trip_of(self.simulator(contact.ends.other)));
        if !self.may_have_met(by, &contact)
            || self.cases.len() >= MOST_CASES
            || !self.contacts.noticed(&contact, self.now, round_trip)
        {
            return false;
        }
        self.case_number = self.case_number.wrapping_add(1);
        let number = self.case_number;
        // not faster than what is known of them
        let speeds = self.speed_of(contact.ends.vehicle) + self.speed_of(contact.ends.other) + SPEED_SPARE;
        let contact = Contact {
            closing: contact.closing.min(speeds),
            ..contact
        };
        self.cases.push(Case {
            number,
            by,
            contact,
            since: self.now,
            other_felt: None,
        });
        self.events.add(HostEvent::Contact { number, by, contact });
        true
    }

    fn may_have_met(&self, by: PlayerId, contact: &Contact) -> bool {
        let Ends {
            vehicle,
            end,
            other,
            other_end,
        } = contact.ends;
        let is_free = |vehicle: VehicleId, end| {
            self.fleet
                .get(vehicle)
                .is_some_and(|known| known.ends[end].is_none())
        };
        let member = self.member(by);
        self.config.collisions
            && is_free(vehicle, end)
            && is_free(other, other_end)
            && !self.fleet.are_together(vehicle, other)
            && self.simulator(other) != by
            && self.are_near(vehicle, other)
            && (by == HOST || member.is_some_and(|member| !member.train_guard.is_doubted(self.now)))
    }

    /// How hard a contact was (`HostEvent::Contact`): both ends are pushed apart by the same impulse, N s; 0 if there was none. It has to be
    /// said within a tenth of a second, or the masses and the speeds decide. False if it's decided already.
    pub fn decide_contact(&mut self, number: u32, impulse: f64) -> bool {
        let Some(place) = self.cases.iter().position(|case| case.number == number) else {
            return false;
        };
        let case = self.cases.remove(place);
        self.settle_case(case, Verdict::sound_impulse(impulse));
        true
    }

    pub(super) fn update_contacts(&mut self) {
        let now = self.now;
        let due: Vec<Case> = self
            .cases
            .extract_if(.., |case| now - case.since > DECIDED_WITHIN)
            .collect();
        for case in due {
            self.settle_case(case, Verdict::sound_impulse(case.contact.plain_impulse()));
        }
    }

    fn settle_case(&mut self, case: Case, impulse: f64) {
        let Contact {
            ends,
            time,
            closing,
            felt,
            ..
        } = case.contact;
        // coupled meanwhile, or gone: then it's one machine's own affair
        let apart = self.simulator(ends.vehicle) != self.simulator(ends.other);
        let verdict = Verdict {
            number: case.number,
            ends,
            time,
            closing,
            impulse: if apart { impulse } else { 0.0 },
        };
        let round_trip = self
            .round_trip_of(case.by)
            .max(self.round_trip_of(self.simulator(ends.other)));
        self.contacts.settle(ends, self.now, round_trip);
        let felt_by = |player: PlayerId| {
            if player == case.by {
                felt
            } else {
                case.other_felt
                    .filter(|(other, _)| *other == player)
                    .map_or(0.0, |(_, felt)| felt)
            }
        };
        let all: Vec<(ConnId, PlayerId)> = self
            .connections
            .iter()
            .filter(|(_, one)| one.stage.is_behind() || one.stage == Stage::Playing)
            .filter_map(|(conn, one)| Some((*conn, one.player?)))
            .collect();
        for (conn, player) in all {
            self.send(
                conn,
                HostMessage::Struck {
                    verdict,
                    felt: felt_by(player),
                },
            );
        }
        let own = self.struck_here(&verdict, felt_by(HOST));
        self.events.add(HostEvent::Struck { verdict, own });
    }

    fn struck_here(&self, verdict: &Verdict, felt: f64) -> Option<Struck> {
        struck(verdict, felt, |vehicle| {
            self.fleet.get(vehicle).is_some() && self.simulator(vehicle) == HOST
        })
    }

    /// There was no hit: what the machine has done to its train is taken back.
    fn refuse_contact(&mut self, player: PlayerId, contact: &Contact) {
        let verdict = Verdict {
            number: 0,
            ends: contact.ends,
            time: contact.time,
            closing: contact.closing,
            impulse: 0.0,
        };
        self.send_to(
            player,
            HostMessage::Struck {
                verdict,
                felt: contact.felt,
            },
        );
    }

    /// Whether trains can touch, by what is known of their places: those of one vehicle in each, which may be the furthest one.
    pub(super) fn are_near(&self, vehicle: VehicleId, other: VehicleId) -> bool {
        let places = (
            self.board.place_of_vehicle(&self.fleet, vehicle),
            self.board.place_of_vehicle(&self.fleet, other),
        );
        let reach = self.fleet.length(vehicle) + self.fleet.length(other) + super::world::COUPLING_SPARE;
        matches!(places, (Some(own), Some(there)) if own.distance(there) <= reach)
    }

    /// Trains near those of this machine are shown at the present.
    pub(super) fn see_near(&mut self) {
        let session = self.clock.time();
        if !self.replicas.wants_to_see_near(session) {
            return;
        }
        let own: Vec<(DVec3, f64)> = self
            .board
            .trains_of(HOST)
            .map(|motion| (motion.position, self.fleet.length(motion.train)))
            .collect();
        self.replicas.see_near(&own, &self.fleet, session);
    }
}

/// What a verdict leaves to be done to the vehicle which is simulated here. None if it's neither of them, or both.
pub(crate) fn struck(verdict: &Verdict, felt: f64, is_own: impl Fn(VehicleId) -> bool) -> Option<Struck> {
    let ends = verdict.ends;
    let (vehicle, end) = match (is_own(ends.vehicle), is_own(ends.other)) {
        (true, false) => (ends.vehicle, ends.end),
        (false, true) => (ends.other, ends.other_end),
        _ => return None,
    };
    Some(Struck {
        vehicle,
        end,
        left: verdict.impulse - felt,
    })
}
