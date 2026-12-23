// SPDX-License-Identifier: MPL-2.0
//! Players who fall silent: noticed soon, and nothing is lost by a false alarm.
//!
//! A machine which plays is heard at least twice in a second, so a few seconds without a word are more than bad luck on the line.
//! It goes by steps: first the others are told, then the train goes over to the host, which brakes it, and only after a long
//! time the connection is given up. As long as it isn't, a driver who is heard again gets the train back with the state of their
//! own machine, which has driven on: for them hardly anything has happened.
//!
//! A game which hangs while its line lives is noticed by its train: it's told of as it was long ago.

use super::*;

/// Nothing has come from somebody for this long: the others see that the line falters, s.
pub(super) const FALTERING: f64 = 2.5;
/// ... and after this time the host takes the train, s.
const TAKEN_AFTER: f64 = 6.0;
/// The train is told of, but the newest there is of it is this old, s.
const HANGS: f64 = 8.0;
/// Somebody who is heard again has to bring the state of the train within this time, s. If not, it goes on from the state of the host.
const BRINGS_WITHIN: f64 = 3.0;
/// How often it's looked after, s.
const WATCHED_EVERY: f64 = 0.2;
/// For so long a state of this machine isn't wanted for vehicles whose driver has brought their own, s.
pub(super) const BROUGHT_KEPT: f64 = 10.0;

/// The train of somebody who is still connected was taken over.
#[derive(Clone, Copy, Debug)]
pub(super) struct Away {
    /// Heard again since then.
    heard: Option<f64>,
    /// The line lives, the game doesn't: only the state of the train says that it's back.
    hangs: bool,
}

impl HostSession {
    pub(super) fn watch(&mut self) {
        let now = self.now;
        if now - self.watched_at < WATCHED_EVERY {
            return;
        }
        self.watched_at = now;
        self.brought.retain(|(_, _, since)| now - since < BROUGHT_KEPT);
        let playing: Vec<(PlayerId, f64)> = self
            .connections
            .values()
            .filter(|one| one.stage == Stage::Playing)
            .filter_map(|one| Some((one.player?, now - one.heard)))
            .collect();
        for (player, silent) in &playing {
            match self.member(*player).and_then(|member| member.away) {
                None => self.watch_driver(*player, *silent),
                Some(away) => self.watch_return(*player, *silent, away),
            }
        }
        let faltering: Vec<PlayerId> = playing
            .iter()
            .map(|(player, _)| *player)
            .filter(|player| {
                self.member(*player)
                    .is_some_and(|member| self.presence(member) == Presence::Faltering)
            })
            .collect();
        if faltering != self.faltering {
            self.faltering = faltering;
            self.publish_players(false);
        }
    }

    fn watch_driver(&mut self, player: PlayerId, silent: f64) {
        let Some(vehicle) = self.crew.seat_of(player).map(|seat| seat.vehicle) else {
            return;
        };
        if self.simulator(vehicle) != player {
            return;
        }
        let hangs = !self.world.paused
            && self
                .fleet
                .train_of(vehicle)
                .and_then(|train| self.board.told_by(train, player))
                .is_some_and(|told| self.world_time() - told > HANGS * self.world.rate().max(1.0));
        if silent > TAKEN_AFTER || hangs {
            tracing::info!(
                player = player.0,
                silent,
                "the train of a silent driver is taken over"
            );
            if let Some(member) = self.member_mut(player) {
                member.away = Some(Away {
                    heard: None,
                    hangs: silent <= TAKEN_AFTER,
                });
            }
            self.release_controls(player);
            self.events.add(HostEvent::PlayerFalters { player });
            self.lose_driver(player);
        }
    }

    fn watch_return(&mut self, player: PlayerId, silent: f64, away: Away) {
        let now = self.now;
        // somebody else has taken the seat meanwhile, or it was left
        if self.crew.seat_of(player).is_none_or(|seat| !seat.absent) {
            return self.set_away(player, None);
        }
        let heard = if silent > FALTERING {
            None
        } else {
            away.heard.or(Some(now))
        };
        if !away.hangs && heard.is_some_and(|since| now - since > BRINGS_WITHIN) {
            self.set_away(player, None);
            return self.give_seat_back(player);
        }
        self.set_away(player, Some(Away { heard, ..away }));
    }

    pub(super) fn set_away(&mut self, player: PlayerId, away: Option<Away>) {
        if let Some(member) = self.member_mut(player) {
            member.away = away;
        }
    }

    /// The state of a train has come from a driver who had fallen silent: they go on with it as if nothing had been. False if it
    /// isn't that.
    pub(super) fn brings_back(
        &mut self,
        player: PlayerId,
        vehicles: &[VehicleId],
        state: &TrainState,
    ) -> bool {
        if self.member(player).is_none_or(|member| member.away.is_none()) {
            return false;
        }
        let Some(seat) = self.crew.seat_of(player).copied().filter(|seat| seat.absent) else {
            return false;
        };
        self.set_away(player, None);
        let is_wanted = self
            .wanted
            .iter()
            .any(|one| self.fleet.are_together(one.vehicle, seat.vehicle));
        let is_theirs = self
            .crew
            .driver(&self.fleet, seat.vehicle)
            .is_some_and(|driver| driver.player == player);
        if state.state.is_empty() || is_wanted || !is_theirs || !vehicles.contains(&seat.vehicle) {
            self.give_seat_back(player);
            return false;
        }
        self.crew.set_absent(player, false);
        let back: Vec<VehicleId> = vehicles
            .iter()
            .copied()
            .filter(|vehicle| self.simulator(*vehicle) == player)
            .collect();
        let now = self.now;
        self.brought
            .extend(back.iter().map(|vehicle| (*vehicle, player, now)));
        // before anything the game of the host may give
        self.settle_simulators();
        self.send_state(player, back, None, state);
        true
    }

    /// Which of the vehicles somebody has brought back themselves just now.
    pub(super) fn is_brought(&self, vehicle: VehicleId, player: PlayerId) -> bool {
        self.brought
            .iter()
            .any(|(one, by, _)| *one == vehicle && *by == player)
    }
}
