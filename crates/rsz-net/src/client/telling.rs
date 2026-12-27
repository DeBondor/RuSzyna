// SPDX-License-Identifier: MPL-2.0
//! The client's side of the weather, of the channels, of the state of the world and of trains which run into each other.

use super::*;
use crate::channel::{Note, Piece, rule};
use crate::contact::Contact;
use crate::host::struck;
use crate::state::{StateOffer, StatePart};

impl ClientSession {
    // --- the state of the world --------------------------------------------------------------------------------------

    pub(super) fn on_offer(&mut self, offer: StateOffer) -> Option<()> {
        if self.stage != ClientStage::Receiving {
            return None;
        }
        if let Some(wanted) = self.state.offered(offer).ok()? {
            self.send(ClientMessage::StateWanted(wanted));
            self.world_is_here()?;
        }
        Some(())
    }

    pub(super) fn on_part(&mut self, part: StatePart) -> Option<()> {
        if self.stage != ClientStage::Receiving {
            return None;
        }
        self.state.came(part).ok()?;
        self.world_is_here()
    }

    fn world_is_here(&mut self) -> Option<()> {
        if let Some(state) = self.state.finished().ok()? {
            self.stage = ClientStage::Playing;
            self.board.forget_pieces();
            self.settle();
            self.events.add(ClientEvent::World(state));
            // the host takes nothing about the game from somebody who is on their way back
            if let Some(radio) = self.radio {
                self.send(ClientMessage::Radio(radio));
            }
        }
        Some(())
    }

    // --- the weather -------------------------------------------------------------------------------------------------

    /// The weather here isn't that of the host any more (`WeatherKeeper::is_in_step()`): its state is told anew.
    pub fn ask_weather(&mut self) -> bool {
        self.send_playing(ClientMessage::AskWeather)
    }

    // --- the channels ------------------------------------------------------------------------------------------------

    /// Whether both sides speak a channel in the same version.
    pub fn speaks(&self, channel: ChannelId) -> bool {
        let own = rule(&self.config.channels, channel).map(|rule| (rule.id, rule.version));
        let host = self.welcome.as_ref().map(|welcome| &welcome.channels);
        own.zip(host).is_some_and(|(own, host)| host.contains(&own))
    }

    /// Sends bytes to the game of the host, surely and in the order of everything else. False if they are too many or there is no such
    /// channel; whether this player may is up to the host.
    pub fn tell(&mut self, channel: ChannelId, data: Vec<u8>) -> bool {
        match Note::new(data) {
            Some(data) if self.speaks(channel) => self.send_playing(ClientMessage::Note { channel, data }),
            _ => false,
        }
    }

    pub(super) fn on_note(&mut self, channel: ChannelId, data: Note) {
        if self.speaks(channel) {
            let data = data.into_vec();
            self.events.add(ClientEvent::Note { channel, data });
        }
    }

    pub(super) fn on_piece(&mut self, piece: Piece) {
        let (channel, key) = (piece.channel, piece.key);
        if !self.speaks(channel) {
            return;
        }
        let data = piece.data.as_ref().map(|data| data.to_vec());
        if self.board.piece_came(piece, self.now) {
            self.events.add(ClientEvent::Shown { channel, key, data });
        }
    }

    // --- trains which run into each other -----------------------------------------------------------------------------

    /// The own train has run into one of another machine, as this machine sees it. True: it counts, and what `felt` says may be done to
    /// the own train at once; `ClientEvent::Struck` tells the rest. False: this contact is known already, or trains don't collide in
    /// this session.
    pub fn report_contact(&mut self, contact: Contact) -> bool {
        let collide = self.welcome.as_ref().is_some_and(|welcome| welcome.collisions);
        let round_trip = self.clock.round_trip().unwrap_or(0.1);
        collide
            && self.stage == ClientStage::Playing
            && contact.check().is_ok()
            && self.is_own(contact.ends.vehicle)
            && !self.is_own(contact.ends.other)
            && self.contacts.noticed(&contact, self.now, round_trip)
            && self.send_playing(ClientMessage::Contact(contact))
    }

    pub(super) fn on_struck(&mut self, verdict: Verdict, felt: f64) {
        let round_trip = self.clock.round_trip().unwrap_or(0.1);
        self.contacts.settle(verdict.ends, self.now, round_trip);
        let own = struck(&verdict, felt, |vehicle| self.is_own(vehicle));
        self.events.add(ClientEvent::Struck { verdict, own });
    }

    /// Trains near the own one are shown at the present.
    pub(super) fn see_near(&mut self) {
        let session = self.clock.time();
        if self.stage != ClientStage::Playing || !self.replicas.wants_to_see_near(session) {
            return;
        }
        let own: Vec<(DVec3, f64)> = self
            .own
            .iter()
            .filter_map(|vehicle| self.board.train(*vehicle))
            .map(|motion| (motion.position, self.fleet.length(motion.train)))
            .collect();
        self.replicas.see_near(&own, &self.fleet, session);
    }

    // --- whom one doesn't want to hear ---------------------------------------------------------------------------------

    /// The player doesn't want to hear or read somebody any more, or does again. Nobody else is told.
    pub fn ignore(&mut self, player: PlayerId, ignored: bool) {
        if ignored {
            self.ignored.insert(player);
        } else {
            self.ignored.remove(&player);
        }
    }

    /// Whether somebody isn't heard or read here.
    pub fn ignores(&self, player: PlayerId) -> bool {
        self.ignored.contains(&player)
    }
}
