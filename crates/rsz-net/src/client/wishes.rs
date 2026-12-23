// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): network/client_session.cpp (the multiplayer branch: what the game says)
//! What the game of a client tells the host, and asks it for.

use super::*;
use crate::bounded::List;
use crate::packet::{TrainMotion, WalkerMotion};
use crate::radio::RadioSet;

/// How often the state of the own train is to be told, for the case that the connection is lost, s.
const CHECKPOINT_EVERY: f64 = 5.0;

impl ClientSession {
    /// The scenery is loaded, and these are its files: now the state of the world may come. The host compares them with its own, and
    /// says what differs.
    pub fn ready(&mut self, manifest: Manifest) {
        self.manifest = Some(manifest.clone());
        if let Some(welcome) = &self.welcome
            && let Some(channel) = crate::channel::misfit(&self.config.channels, &welcome.channels)
        {
            let build = welcome.build.clone();
            return self.end(Ended::AnotherChannel { channel, build });
        }
        if self.stage == ClientStage::Loading && self.line.is_some() {
            self.stage = ClientStage::Receiving;
            self.send(ClientMessage::Ready(manifest));
        }
    }

    /// Leaves the session. A train should be left first, with `leave_train()`.
    pub fn leave(&mut self) {
        self.send(ClientMessage::Goodbye);
        self.end(Ended::Left);
    }

    pub(super) fn send_playing(&mut self, message: ClientMessage) -> bool {
        let playing = self.stage == ClientStage::Playing;
        if playing {
            self.send(message);
        }
        playing
    }

    // --- the own train ---------------------------------------------------------------------------------------------

    /// Wants to sit down in the cab of a vehicle. `SeatAnswer` tells what came of it, and `TrainGranted` comes with the train.
    pub fn take_train(&mut self, vehicle: VehicleId) -> bool {
        self.send_playing(ClientMessage::TakeTrain(vehicle))
    }

    /// Gets up. `state`: of all `own_vehicles()`, which aren't simulated here from now on; empty if there are none.
    pub fn leave_train(&mut self, mode: LeaveMode, state: Vec<u8>) -> bool {
        if self.crew.seat_of(self.player()).is_none() {
            return false;
        }
        let vehicles = self.own_vehicles();
        if vehicles.is_empty() {
            return self.send_playing(ClientMessage::LeaveSeat(mode));
        }
        let at = self.world_time();
        let kind = BlobKind::TrainLeft {
            vehicles: List::first(vehicles.clone()),
            at,
            mode,
        };
        self.give(&vehicles, kind, state)
    }

    /// The state of vehicles for whoever has them from now on (`ClientEvent::HandOver`, `TrainLost`). They aren't simulated here any
    /// more.
    pub fn hand_over(&mut self, vehicles: &[VehicleId], state: Vec<u8>) -> bool {
        let kind = BlobKind::TrainHanded {
            vehicles: List::first(vehicles.to_vec()),
            at: self.world_time(),
        };
        self.give(vehicles, kind, state)
    }

    fn give(&mut self, vehicles: &[VehicleId], kind: BlobKind, state: Vec<u8>) -> bool {
        if self.stage != ClientStage::Playing {
            return false;
        }
        let Some(line) = &mut self.line else {
            return false;
        };
        let gone = line.outgoing.add(kind, &state);
        if gone {
            self.go_on_without(vehicles);
        }
        gone
    }

    /// Whether it's time for `checkpoint()`.
    pub fn wants_checkpoint(&self) -> bool {
        self.now - self.checkpoint_at >= CHECKPOINT_EVERY
            && !self.own.is_empty()
            && self.line.as_ref().is_some_and(|line| line.outgoing.is_empty())
    }

    /// The state of all `own_vehicles()` as it is now: the host goes on from it if the connection is lost.
    pub fn checkpoint(&mut self, state: Vec<u8>) -> bool {
        let (vehicles, at) = (List::first(self.own_vehicles()), self.world_time());
        if vehicles.is_empty() {
            return false;
        }
        self.checkpoint_at = self.now;
        self.line.as_mut().is_some_and(|line| {
            line.outgoing
                .add(BlobKind::Checkpoint { vehicles, at }, &state)
        })
    }

    /// Others may sit down in the cab, or not.
    pub fn open_train(&mut self, open: bool) -> bool {
        self.send_playing(ClientMessage::OpenTrain(open))
    }

    /// Lets one player take the train over, or nobody any more.
    pub fn offer_train(&mut self, to: Option<PlayerId>) -> bool {
        self.send_playing(ClientMessage::OfferTrain(to))
    }

    /// Lets one player couple on to the own train once, or nobody any more. The older seat has both trains then.
    pub fn allow_coupling(&mut self, to: Option<PlayerId>) -> bool {
        self.send_playing(ClientMessage::AllowCoupling(to))
    }

    /// How the own train moves. To be told in every step of the simulation, or some twenty times in a second; what of it goes out is
    /// decided here. The time is that of `world_time()`. False if this machine doesn't simulate it, or if it isn't named by its reference
    /// vehicle (`Fleet::train_of`).
    pub fn report_train(&mut self, motion: TrainMotion) -> bool {
        let is_own = self.fleet.train_of(motion.train) == Some(motion.train) && self.is_own(motion.train);
        if is_own {
            self.board.set_train(motion, self.player());
        }
        is_own
    }

    /// Values of an own vehicle which change bit by bit: pressures, currents, the throttle.
    pub fn report_levels(&mut self, vehicle: VehicleId, values: &[(u8, i32)]) -> bool {
        let is_own = self.is_own(vehicle);
        if is_own {
            self.board
                .set_levels(vehicle, self.world_time(), values, self.player());
        }
        is_own
    }

    /// Where the player's person is. The walker and the time are filled in here: people walk while the world stands, too.
    pub fn report_walker(&mut self, motion: WalkerMotion) -> bool {
        let playing = self.stage == ClientStage::Playing;
        if playing {
            let motion = WalkerMotion {
                walker: walker_of(self.player()),
                time: self.clock.time(),
                ..motion
            };
            self.board.set_walker(motion, self.player());
        }
        playing
    }

    /// What the player looks from, if it's far from their person: what is near to it is told more often.
    pub fn set_view(&mut self, view: Option<DVec3>) {
        self.view = view.filter(|view| crate::wire::is_place(*view));
    }

    // --- the world -------------------------------------------------------------------------------------------------

    /// Something has changed in the own train, or is wished to change in the world. A wish comes back as `Changed` if it's
    /// granted (the weather as `Weather`), and as `OrderRefused` if it isn't. False if it can't be sent, or isn't one a player can tell.
    pub fn change(&mut self, change: WorldChange) -> bool {
        let fits = match &change {
            WorldChange::Vehicle { vehicle, .. } | WorldChange::OffTrack { vehicle, .. } => {
                self.is_own(*vehicle)
            }
            WorldChange::Coupling(CouplingChange::Joined { vehicle, with, .. }) => {
                self.is_own(*vehicle) || self.is_own(with.other)
            }
            WorldChange::Coupling(CouplingChange::Parted { vehicle, .. }) => self.is_own(*vehicle),
            WorldChange::Other { .. } => false,
            _ => true,
        };
        fits && change.check().is_ok() && self.send_playing(ClientMessage::Change(change))
    }

    /// Works a control of a train which another machine simulates. False for one of the own train: that's for the own simulation.
    pub fn operate(&mut self, operation: Operation) -> bool {
        operation.value.is_finite()
            && !self.is_own(operation.vehicle)
            && self.send_playing(ClientMessage::Operate(operation))
    }

    // --- talking ---------------------------------------------------------------------------------------------------

    /// It comes back as `Chat` when it has gone to the others.
    pub fn say(&mut self, scope: ChatScope, text: &str) -> bool {
        let text: ChatText = Line::tidy(text);
        // whoever waits for the scenery may ask how long the others will be there
        let may = matches!(
            self.stage,
            ClientStage::Loading | ClientStage::Receiving | ClientStage::Playing
        );
        if may && !text.is_empty() {
            self.send(ClientMessage::Chat { scope, text });
            return true;
        }
        false
    }

    /// Switches the player's radio.
    pub fn set_radio(&mut self, set: RadioSet) {
        self.radio = Some(set);
        self.send_playing(ClientMessage::Radio(set));
    }

    /// Sends a signal by the player's radio.
    pub fn send_radio_signal(&mut self, signal: RadioSignal) -> bool {
        self.send_playing(ClientMessage::RadioSignal(signal))
    }

    /// A frame of what the player says. `from` and `distance` are filled in by the host.
    pub fn speak(&mut self, voice: Voice) {
        if self.stage == ClientStage::Playing && self.line.is_some() {
            self.outputs
                .push_back(ClientOutput::Packet(Packet::Voice(voice).encode()));
        }
    }

    /// Asks for something only those who keep order may do.
    pub fn moderate(&mut self, wish: Moderation) -> bool {
        self.send_playing(ClientMessage::Moderate(wish))
    }
}
