// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0, not in its repository yet): network/host_session.cpp (hello, refusals, the state for newcomers)
//! Coming in, coming back, leaving and being sent out.

use super::*;
use crate::content::Differences;
use crate::radio::RadioSet;
use crate::state::Ranges;

/// Connections which haven't said who they are, at most.
const MOST_STRANGERS: usize = 8;
const HELLO_WITHIN: f64 = 10.0;
/// Nothing at all came from the other side for this long: the line is broken. A client pings twice in a second.
const SILENCE: f64 = 15.0;
const ANSWER_WITHIN: f64 = 60.0;
/// A big scenery from a slow disk takes minutes.
const LOAD_WITHIN: f64 = 1800.0;
const WORLD_WITHIN: f64 = 300.0;

/// Somebody who is to be let in or not.
#[derive(Clone, Debug, PartialEq)]
pub struct JoinRequest {
    /// For `HostSession::answer_join()`.
    pub request: u32,
    pub name: Name,
    /// The public key of their game.
    pub identity: [u8; 32],
}

/// Somebody who isn't let in any more.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Ban {
    pub identity: [u8; 32],
    /// The name they had, for the list.
    pub name: Name,
    pub reason: Reason,
}

/// What was taken from somebody who has left, so that they haven't got it again by coming in once more. It holds for their key only:
/// whoever makes a new one is a stranger.
#[derive(Clone, Copy, Debug)]
pub(super) struct Restricted {
    identity: [u8; 32],
    role: Role,
    permissions: Permissions,
    muted: bool,
}

/// So many of them are remembered.
const MOST_RESTRICTED: usize = 256;

impl HostSession {
    /// Of those who say nothing the one who has waited for the longest goes.
    pub(super) fn make_room_for_stranger(&mut self) {
        let strangers: Vec<ConnId> = self
            .connections
            .iter()
            // those who wait for their password to be looked at have a limit of their own
            .filter(|(_, one)| one.player.is_none() && one.stage != Stage::Queued)
            .map(|(conn, _)| *conn)
            .collect();
        let silent = strangers
            .iter()
            .copied()
            .find(|conn| self.connections[conn].stage == Stage::Hello);
        // those who are being asked about may stay, but there is an end to them too
        if strangers.len() >= MOST_STRANGERS
            && let Some(oldest) = silent.or(strangers.first().copied())
        {
            self.close(oldest, CloseReason::Refused);
        }
    }

    pub(super) fn on_hello(&mut self, conn: ConnId, hello: Hello) {
        let Some(peer) = self.connections.get(&conn).map(|connection| connection.peer) else {
            return;
        };
        if self.bans.iter().any(|ban| ban.identity == peer.identity) {
            return self.refuse(conn, Refusal::Banned);
        }
        if self.strikes.are_too_many(&peer, self.now) {
            return self.refuse(conn, Refusal::TooManyTries);
        }
        let request = self.replace_older(conn, &peer.identity, &hello.name);
        // the key is proved by the connection, so whoever has it is the player whose place is kept
        let known = self
            .members
            .iter()
            .find(|member| member.peer.is_some_and(|known| known.identity == peer.identity));
        if let Some((player, current)) = known.map(|member| (member.id, member.conn)) {
            if hello.resume.is_none() {
                self.welcome_back(conn, player, hello);
                self.remember_begun_anew(peer.identity);
                return;
            }
            // the older of two games, which wasn't reached by the word that it is replaced and takes its line for broken
            let current = current.and_then(|current| self.connections.get(&current));
            let is_there = current.is_some_and(|current| self.now - current.heard < watch::FALTERING);
            if is_there && self.begun_anew.contains(&peer.identity) {
                return self.close(conn, CloseReason::Replaced);
            }
            return self.welcome_back(conn, player, hello);
        }
        if let Some(connection) = self.connections.get_mut(&conn) {
            connection.hello = Some(hello);
            connection.request = request;
        }
        self.see_stranger(conn);
    }

    fn remember_begun_anew(&mut self, identity: [u8; 32]) {
        self.begun_anew.retain(|other| *other != identity);
        if self.begun_anew.len() >= MAX_PLAYERS {
            self.begun_anew.pop_front();
        }
        self.begun_anew.push_back(identity);
    }

    /// Somebody who waits to be let in has come once more, for their game was begun anew or the line broke: the older connection goes, or
    /// they would be let in twice. Gives what the host was asked about them already, and when.
    fn replace_older(&mut self, conn: ConnId, identity: &[u8; 32], name: &Name) -> Option<(u32, f64)> {
        let is_older = |(other, one): &(&ConnId, &Connection)| {
            **other != conn
                && one.peer.identity == *identity
                && matches!(one.stage, Stage::Asking { .. } | Stage::Queued)
        };
        let older = self.connections.iter().filter(is_older);
        let older: Vec<(ConnId, Option<(u32, f64)>)> = older
            .map(|(other, one)| {
                let is_same = one.hello.as_ref().is_some_and(|hello| hello.name == *name);
                let asked = match one.stage {
                    Stage::Asking { request } if is_same => Some((request, one.since)),
                    _ => None,
                };
                (*other, asked)
            })
            .collect();
        for (other, _) in &older {
            self.close(*other, CloseReason::Replaced);
        }
        older.into_iter().find_map(|(_, asked)| asked)
    }

    /// Whoever may come in as far as the password goes comes in, or the host is asked.
    pub(super) fn let_in_or_ask(&mut self, conn: ConnId) {
        if self.members.len() >= self.config.players {
            return self.refuse(conn, Refusal::Full);
        }
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        if !self.config.ask {
            return self.admit(conn);
        }
        let asked = connection.request.take();
        let (request, since) = asked.unwrap_or((self.requests + 1, self.now));
        connection.stage = Stage::Asking { request };
        connection.since = since;
        let name = connection.hello.as_ref().map(|hello| hello.name.clone());
        let identity = connection.peer.identity;
        self.send(conn, HostMessage::Pending);
        // the host isn't asked twice about the same person
        if asked.is_none() {
            self.requests = request;
            self.events.add(HostEvent::JoinRequested(JoinRequest {
                request,
                name: name.unwrap_or_default(),
                identity,
            }));
        }
    }

    /// Lets somebody in, or not. False if they aren't there any more.
    pub fn answer_join(&mut self, request: u32, admit: bool) -> bool {
        let asking = Stage::Asking { request };
        let Some(conn) = self
            .connections
            .iter()
            .find(|(_, one)| one.stage == asking)
            .map(|(conn, _)| *conn)
        else {
            return false;
        };
        if !admit {
            self.refuse(conn, Refusal::Declined);
        } else if self.members.len() >= self.config.players {
            self.refuse(conn, Refusal::Full);
        } else {
            self.admit(conn);
        }
        true
    }

    fn admit(&mut self, conn: ConnId) {
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        let peer = connection.peer;
        let name = connection
            .hello
            .take()
            .map(|hello| hello.name)
            .unwrap_or_default();
        while self
            .members
            .iter()
            .any(|member| member.id == PlayerId(self.next_player))
            || self.next_player == 0
        {
            self.next_player = self.next_player.wrapping_add(1);
        }
        let player = PlayerId(self.next_player);
        self.next_player = self.next_player.wrapping_add(1);
        let name = self.free_name(&name, player);
        let mut member = Member::new(player, Some(peer), name, self.config.role);
        let known = |one: &Restricted| one.identity == peer.identity;
        let place = self.restricted.iter().position(known);
        if let Some(before) = place.and_then(|place| self.restricted.remove(place)) {
            member.muted = before.muted;
            if !before.permissions.covers(member.permissions) {
                (member.role, member.permissions) = (before.role, before.permissions);
            }
        }
        self.members.push(member);
        self.enter(conn, player, false);
    }

    /// Somebody whose place is still kept, or whose game broke down while the line seems to be there still.
    fn welcome_back(&mut self, conn: ConnId, player: PlayerId, hello: Hello) {
        if let Some(old) = self.member(player).and_then(|member| member.conn) {
            self.connections.remove(&old);
            self.outputs.push_back(HostOutput::Close {
                conn: old,
                reason: CloseReason::Replaced,
            });
            self.lose(player);
            if self.member(player).is_none() {
                // they hadn't got as far as the world yet: begin anew, with the password and the asking as for anybody
                return self.on_hello(conn, hello);
            }
        }
        self.enter(conn, player, true);
    }

    fn enter(&mut self, conn: ConnId, player: PlayerId, returned: bool) {
        let now = self.now;
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        connection.player = Some(player);
        connection.stage = Stage::Loading;
        connection.since = now;
        if let Some(member) = self.member_mut(player) {
            member.conn = Some(conn);
            member.lost_at = None;
        }
        let config = &self.config;
        let welcome = Welcome {
            build: Line::tidy(&config.build),
            player,
            session: config.session,
            time: self.clock.time(),
            world: self.world,
            kept_for: config.kept_for,
            returned,
            scenario: Text::new(&config.scenario).unwrap_or_default(),
            settings: Bytes::new(config.settings.clone()).unwrap_or_default(),
            content: config.content.clone(),
            channels: crate::channel::versions(&config.channels),
            collisions: config.collisions,
        };
        self.send(conn, HostMessage::Welcome(Box::new(welcome)));
        self.told_players.clear();
        self.publish_players(false);
    }

    /// The name, tidied, or "Player" with a number; and if somebody has it already, with a number too.
    pub(super) fn free_name(&self, wanted: &str, player: PlayerId) -> Name {
        let wanted: Name = Line::tidy(wanted);
        let base = if wanted.is_empty() {
            "Player".to_owned()
        } else {
            wanted.to_string()
        };
        let is_free = |name: &Name| {
            !self
                .members
                .iter()
                .any(|member| member.id != player && member.name.to_lowercase() == name.to_lowercase())
        };
        if !wanted.is_empty() && is_free(&wanted) {
            return wanted;
        }
        let short: String = base.chars().take(24).collect();
        (2..)
            .map(|number: u32| if wanted.is_empty() { number - 1 } else { number })
            .map(|number| Line::tidy(&format!("{short} {number}")))
            .find(is_free)
            .unwrap_or_default()
    }

    pub(super) fn on_ready(&mut self, conn: ConnId, manifest: &Manifest) {
        let differences = Differences::between(&self.config.content, manifest);
        if !differences.is_empty() {
            return self.refuse(conn, Refusal::Content(differences));
        }
        if let Some(connection) = self.connections.get_mut(&conn) {
            connection.stage = Stage::Waiting;
            connection.since = self.now;
        }
        self.ask_for_world();
    }

    fn ask_for_world(&mut self) {
        let waits = self.connections.values().any(|one| one.stage == Stage::Waiting);
        if waits && !self.world_asked && !self.world_packing {
            self.world_asked = true;
            self.events.add(HostEvent::WorldWanted);
        }
    }

    /// The game takes the state of the world at this very moment, with all the events carried out. What changes from now on is
    /// kept for the newcomers. False if nobody waits, then nothing has to be packed. If true, `finish_world()` or `abandon_world()` has to
    /// follow: until then nobody else gets a world.
    pub fn begin_world(&mut self) -> bool {
        self.world_asked = false;
        if self.world_packing {
            return false;
        }
        let waiting: Vec<ConnId> = self
            .connections
            .iter()
            .filter(|(_, one)| one.stage == Stage::Waiting)
            .map(|(conn, _)| *conn)
            .collect();
        // what the others have told already and the game hasn't taken yet isn't in its state
        let untaken: Vec<HostMessage> = self
            .events
            .iter()
            .filter_map(|event| match event {
                HostEvent::Changed { by, change } => Some(HostMessage::Change {
                    by: *by,
                    change: change.clone(),
                }),
                _ => None,
            })
            .collect();
        for conn in &waiting {
            self.send_fleet(*conn);
            if let Some(connection) = self.connections.get_mut(conn) {
                connection.stage = Stage::Packing;
                connection.since = self.now;
                connection.held.clone_from(&untaken);
            }
        }
        self.world_packing = !waiting.is_empty();
        self.world_packing
    }

    /// The state of the moment of `begin_world()`: a section for each channel, opaque here. It's better packed (`WorldState::pack()`)
    /// before the session is locked for this. What was told with `show()` and the weather needn't be in it.
    pub fn finish_world(&mut self, state: impl Into<PackedState>) {
        self.world_packing = false;
        let state = Arc::new(state.into());
        let offer = state.offer();
        let waiting: Vec<ConnId> = self
            .connections
            .iter()
            .filter(|(_, one)| one.stage == Stage::Packing)
            .map(|(conn, _)| *conn)
            .collect();
        for conn in waiting {
            let Some(connection) = self.connections.get_mut(&conn) else {
                continue;
            };
            connection.stage = Stage::Offered;
            connection.since = self.now;
            connection.offered = Some(state.clone());
            if state.is_sendable() {
                for message in &offer {
                    self.send(conn, HostMessage::StateOffer(message.clone()));
                }
            } else {
                tracing::error!(
                    bytes = state.size(),
                    "the state of the world is too large to be sent"
                );
                self.refuse(conn, Refusal::Unavailable);
            }
        }
        self.ask_for_world();
    }

    /// The state of the moment of `begin_world()` can't be had: whoever waits for it is told so, and those who come later may have more luck.
    pub fn abandon_world(&mut self) {
        self.world_packing = false;
        let waiting = self.connections.iter();
        let waiting: Vec<ConnId> = waiting
            .filter(|(_, one)| one.stage == Stage::Packing)
            .map(|(conn, _)| *conn)
            .collect();
        for conn in waiting {
            self.refuse(conn, Refusal::Unavailable);
        }
        self.ask_for_world();
    }

    /// They say what they haven't got of it. None if that can't have been meant.
    pub(super) fn on_state_wanted(&mut self, conn: ConnId, ranges: &Ranges) -> Option<()> {
        let connection = self.connections.get_mut(&conn)?;
        // once only: the same state again and again would fill the line
        let state = connection.offered.take()?;
        let sender = StateSender::new(state, ranges)?;
        let is_here = sender.is_done();
        connection.state = Some(sender);
        connection.stage = Stage::Receiving;
        connection.since = self.now;
        let player = connection.player?;
        if let Some(member) = self.member_mut(player) {
            member.offered = true;
        }
        if is_here {
            // they have all of it already and play from now on: what they say next may be in the same moment
            self.world_has_gone(conn);
        }
        Some(())
    }

    /// The whole world is on its way to them: what has changed since follows, and they are in.
    pub(super) fn world_has_gone(&mut self, conn: ConnId) {
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        connection.stage = Stage::Playing;
        connection.state = None;
        let held = std::mem::take(&mut connection.held);
        let Some(player) = connection.player else {
            return;
        };
        for message in held {
            self.send(conn, message);
        }
        self.send(conn, HostMessage::Clock(self.world));
        let returned = self
            .member_mut(player)
            .is_some_and(|member| std::mem::replace(&mut member.played, true));
        tracing::info!(player = player.0, returned, "a player is in the world");
        self.events.add(if returned {
            HostEvent::PlayerReturned { player }
        } else {
            HostEvent::PlayerJoined { player }
        });
        self.publish_players(false);
        if returned {
            self.give_seat_back(player);
        }
    }

    fn send_fleet(&mut self, conn: ConnId) {
        let vehicles: Vec<FleetVehicle> = self.fleet.iter().cloned().collect();
        for message in fleet_messages(&vehicles) {
            self.send(conn, message);
        }
        self.send(conn, HostMessage::Seats(List::first(self.crew.seats().to_vec())));
        self.send(conn, HostMessage::Clock(self.world));
        self.send_weather(conn, true);
    }

    pub(super) fn update_joining(&mut self) {
        self.update_waiting();
        let now = self.now;
        let mut late = Vec::new();
        for (conn, one) in &self.connections {
            let waited = now - one.since;
            let refusal = match one.stage {
                _ if now - one.heard > SILENCE => None,
                Stage::Hello if waited > HELLO_WITHIN => None,
                Stage::Asking { .. } if waited > ANSWER_WITHIN => Some(Refusal::Declined),
                Stage::Loading if waited > LOAD_WITHIN => Some(Refusal::Unavailable),
                Stage::Waiting | Stage::Packing | Stage::Offered if waited > WORLD_WITHIN => {
                    Some(Refusal::Unavailable)
                }
                _ => continue,
            };
            late.push((*conn, refusal));
        }
        for (conn, refusal) in late {
            match refusal {
                Some(refusal) => self.refuse(conn, refusal),
                None => self.close(conn, CloseReason::Lost),
            }
        }
        let gone: Vec<PlayerId> = self
            .members
            .iter()
            .filter(|member| {
                member
                    .lost_at
                    .is_some_and(|lost| now - lost > self.config.kept_for)
            })
            .map(|member| member.id)
            .collect();
        for player in gone {
            self.remove(player);
        }
    }

    // --- leaving ---------------------------------------------------------------------------------------------------

    /// Tells somebody why not, and closes the connection.
    pub(super) fn refuse(&mut self, conn: ConnId, refusal: Refusal) {
        let reason = match refusal {
            Refusal::Misbehaviour => CloseReason::Misbehaviour,
            _ => CloseReason::Refused,
        };
        self.send(conn, HostMessage::Refused(refusal));
        self.outputs.push_back(HostOutput::Close { conn, reason });
        if let Some(player) = self
            .connections
            .remove(&conn)
            .and_then(|connection| connection.player)
        {
            self.remove(player);
        }
    }

    pub(super) fn misbehaved(&mut self, conn: ConnId, why: &str) {
        let Some(connection) = self.connections.get(&conn) else {
            return;
        };
        tracing::warn!(
            player = connection.player.map(|player| player.0),
            why,
            "a client is sent out"
        );
        let peer = connection.peer;
        self.strikes.add(&peer, self.now, 2);
        self.refuse(conn, Refusal::Misbehaviour);
    }

    pub(super) fn close(&mut self, conn: ConnId, reason: CloseReason) {
        let Some(connection) = self.connections.remove(&conn) else {
            return;
        };
        self.outputs.push_back(HostOutput::Close { conn, reason });
        if let Some(player) = connection.player {
            let silent = self.now - connection.heard;
            tracing::info!(
                player = player.0,
                ?reason,
                silent,
                "the connection of a player is given up"
            );
            if reason == CloseReason::Goodbye {
                self.remove(player);
            } else {
                self.lose(player);
            }
        }
    }

    /// The connection of a player is gone. Whoever was in the world has their place kept.
    pub(super) fn lose(&mut self, player: PlayerId) {
        let now = self.now;
        let Some(member) = self.member_mut(player) else {
            return;
        };
        member.conn = None;
        if !member.played && !member.offered {
            return self.remove(player);
        }
        member.lost_at = Some(now);
        member.radio = RadioSet::default();
        member.offer = None;
        member.coupling = None;
        member.away = None;
        if !member.played {
            // they have nothing in the world yet which somebody would have to look after
            return self.publish_players(false);
        }
        self.board.remove_walker(crate::session::walker_of(player));
        self.replicas.forget_walker(crate::session::walker_of(player));
        self.release_controls(player);
        self.events.add(HostEvent::PlayerLost { player });
        self.lose_driver(player);
        self.publish_players(false);
    }

    /// A player is gone for good.
    pub(super) fn remove(&mut self, player: PlayerId) {
        self.release_controls(player);
        self.leave(player, LeaveMode::Braked);
        self.cancel_wanted(player);
        self.board.remove_walker(crate::session::walker_of(player));
        self.replicas.forget_walker(crate::session::walker_of(player));
        let Some(place) = self.members.iter().position(|member| member.id == player) else {
            return;
        };
        let member = self.members.remove(place);
        self.remember_restricted(&member);
        for other in &mut self.members {
            if other.offer == Some(player) {
                other.offer = None;
            }
            if other.coupling == Some(player) {
                other.coupling = None;
            }
        }
        if member.played {
            self.events.add(HostEvent::PlayerLeft {
                player,
                name: member.name,
            });
        }
        self.publish_players(false);
    }

    /// What was taken from whoever leaves stays taken.
    fn remember_restricted(&mut self, member: &Member) {
        let Some(peer) = member.peer else { return };
        self.restricted.retain(|one| one.identity != peer.identity);
        let usual = self.config.role.permissions();
        if member.muted || !member.permissions.covers(usual) {
            if self.restricted.len() >= MOST_RESTRICTED {
                self.restricted.pop_front();
            }
            self.restricted.push_back(Restricted {
                identity: peer.identity,
                role: member.role,
                permissions: member.permissions,
                muted: member.muted,
            });
        }
    }

    // --- keeping order ---------------------------------------------------------------------------------------------

    /// Sends a player out. They may come back.
    pub fn kick(&mut self, player: PlayerId, reason: &str) -> bool {
        self.send_out(
            player,
            Refusal::Kicked {
                reason: Line::tidy(reason),
            },
        )
    }

    /// Sends a player out for good: their game is known by its key. A new key is quickly made, so for ten minutes nobody comes in from their
    /// address either. Behind a relay there is no address, unless a straight way to them was found ([`HostSession::set_place`]): a
    /// ban holds only the key of whoever was reached through one, and a password or being asked first keeps them out.
    pub fn ban(&mut self, player: PlayerId, reason: &str) -> bool {
        let Some(member) = self.member(player) else {
            return false;
        };
        if let Some(peer) = member.peer {
            self.bans.push(Ban {
                identity: peer.identity,
                name: member.name.clone(),
                reason: Line::tidy(reason),
            });
            self.strikes.add(&peer, self.now, tries::Tries::MOST);
        }
        self.send_out(player, Refusal::Banned)
    }

    fn send_out(&mut self, player: PlayerId, refusal: Refusal) -> bool {
        if player == HOST {
            return false;
        }
        let usual = self.config.role.permissions();
        if let Some(member) = self.member_mut(player)
            && !usual.covers(member.permissions)
        {
            // what they could do beyond the others doesn't wait for them until they come in again
            member.permissions = member.permissions.shared_with(usual);
            member.role = Role::Passenger;
        }
        match self.member(player).map(|member| member.conn) {
            None => return false,
            Some(Some(conn)) => self.refuse(conn, refusal),
            Some(None) => self.remove(player),
        }
        true
    }

    /// Who isn't let in any more.
    pub fn bans(&self) -> &[Ban] {
        &self.bans
    }

    /// Lets somebody in again.
    pub fn unban(&mut self, identity: &[u8; 32]) {
        self.bans.retain(|ban| ban.identity != *identity);
        self.strikes = tries::Tries::default();
    }

    /// Nobody hears or reads the player any more.
    pub fn mute(&mut self, player: PlayerId, muted: bool) {
        if let Some(member) = self.member_mut(player) {
            member.muted = muted;
            self.publish_players(false);
        }
    }

    /// Gives a player another role, with what it may do.
    pub fn set_role(&mut self, player: PlayerId, role: Role) {
        if let Some(member) = self.member_mut(player).filter(|member| member.id != HOST) {
            member.role = role;
        }
        self.set_permissions(player, role.permissions());
    }

    /// Lets a player do more or less than the role does.
    pub fn set_permissions(&mut self, player: PlayerId, permissions: Permissions) {
        if let Some(member) = self.member_mut(player).filter(|member| member.id != HOST) {
            member.permissions = permissions;
            if !permissions.has(Permission::Station) && member.radio.kind == crate::radio::RadioKind::Station
            {
                member.radio = RadioSet::default();
            }
            self.publish_players(false);
        }
    }

    /// For those who come from now on.
    pub fn set_password(&mut self, password: Option<String>) {
        if self.config.password != password {
            self.config.password = password;
            self.guesses.begin_anew();
        }
    }

    /// Whether the host is asked from now on before somebody comes in.
    pub fn set_ask(&mut self, ask: bool) {
        self.config.ask = ask;
    }

    pub(super) fn on_moderation(&mut self, by: PlayerId, wish: Moderation) {
        if !self.within(by, |limits| &mut limits.orders) {
            return;
        }
        let (player, needs) = match &wish {
            Moderation::Kick { player, .. } | Moderation::Unseat { player } => (*player, Permission::Kick),
            Moderation::Ban { player, .. } => (*player, Permission::Ban),
            Moderation::Mute { player, .. } => (*player, Permission::Mute),
            Moderation::Role { player, .. } => (*player, Permission::Roles),
        };
        let (Some(own), Some(other)) = (self.member(by), self.member(player)) else {
            return;
        };
        // nobody touches the host, or one who may do more than they may themselves
        if player == HOST || !own.permissions.has(needs) || !own.permissions.covers(other.permissions) {
            return;
        }
        let own = own.permissions;
        match wish {
            Moderation::Kick { reason, .. } => {
                self.kick(player, &reason);
            }
            Moderation::Ban { reason, .. } => {
                self.ban(player, &reason);
            }
            Moderation::Mute { muted, .. } => self.mute(player, muted),
            Moderation::Role { role, .. } if own.covers(role.permissions()) => self.set_role(player, role),
            Moderation::Role { .. } => {}
            Moderation::Unseat { .. } => self.unseat(player),
        }
    }
}

/// All the vehicles in messages which aren't too long.
pub(super) fn fleet_messages(vehicles: &[FleetVehicle]) -> Vec<HostMessage> {
    let mut messages: Vec<HostMessage> = vehicles
        .chunks(FLEET_CHUNK)
        .enumerate()
        .map(|(number, some)| HostMessage::Fleet {
            first: number == 0,
            vehicles: List::first(some.to_vec()),
        })
        .collect();
    if messages.is_empty() {
        messages.push(HostMessage::Fleet {
            first: true,
            vehicles: List::default(),
        });
    }
    messages
}
