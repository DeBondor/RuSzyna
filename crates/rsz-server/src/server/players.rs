// SPDX-License-Identifier: MPL-2.0
//! The players: who comes and goes, who may come in, and the commands of whoever keeps order.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use rsz_core::PlayerId;
use rsz_net::host::{Ban, HostEvent, HostSession, JoinRequest};
use rsz_net::message::{ChatScope, Player, Presence};
use rsz_net::net::Host;
use rsz_net::roles::Role;

use super::run::ServerLoop;
use crate::command::CommandReply;
use crate::config::{ServerConfig, encode_hex_key};
use crate::log::short_key;
use crate::persistence::save_bans;
use crate::texts::Said;

/// The session itself says no after this time.
const ANSWER_WITHIN: Duration = Duration::from_secs(60);
/// So much of a key is enough to tell it from others.
const SHORTEST_KEY: usize = 8;

/// What the server knows of the players beside the session.
pub(super) struct Roster {
    roles: BTreeMap<[u8; 32], Role>,
    /// What became of those roles while the server runs: whoever was given another one doesn't have the old one again by coming in anew.
    changed: BTreeMap<[u8; 32], Role>,
    /// The names of those who are there, and whether they were greeted.
    known: BTreeMap<PlayerId, (String, bool)>,
    /// Their public keys.
    keys: BTreeMap<PlayerId, [u8; 32]>,
    /// Who waits to be let in.
    requests: Vec<(JoinRequest, Instant)>,
    /// The bans as they are in the file.
    bans: Vec<Ban>,
}

impl Roster {
    pub fn new(config: &ServerConfig, host: &Host) -> Self {
        Self {
            roles: config.role_map(),
            changed: BTreeMap::new(),
            known: BTreeMap::new(),
            keys: BTreeMap::new(),
            requests: Vec::new(),
            bans: host.lock().bans().to_vec(),
        }
    }

    /// Everybody was sent out.
    pub fn begin_anew(&mut self) {
        self.known.clear();
        self.keys.clear();
        self.requests.clear();
    }

    /// The role of somebody who is known by the configuration, as it is by now.
    fn role_of(&self, identity: &[u8; 32]) -> Option<Role> {
        let given = self.roles.get(identity)?;
        Some(*self.changed.get(identity).unwrap_or(given))
    }

    /// Takes note of the roles the players have now: moderators who play change them too.
    fn follow_roles(&mut self, players: &[Player]) {
        for player in players {
            if let Some(identity) = self.keys.get(&player.id)
                && self.role_of(identity).is_some_and(|known| known != player.role)
            {
                self.changed.insert(*identity, player.role);
            }
        }
    }

    /// The place of a request in the list, by its number or the name.
    fn request(&self, target: &str) -> Option<usize> {
        let by_number = target.parse().ok();
        let known = |request: &JoinRequest| {
            Some(request.request) == by_number || request.name.eq_ignore_ascii_case(target)
        };
        let all = self.requests.iter().enumerate();
        let mut found = all.filter(|(_, (request, _))| known(request));
        let first = found.next()?.0;
        // of two with one name the number has to tell which
        found.next().is_none().then_some(first)
    }
}

/// Lets somebody in. Which player they are now is seen by who is new in the list: the name they asked for isn't theirs yet, and somebody else
/// may have it.
fn admit(session: &mut HostSession, roster: &mut Roster, request: &JoinRequest) -> bool {
    let before: Vec<PlayerId> = session.players().iter().map(|player| player.id).collect();
    if !session.answer_join(request.request, true) {
        return false;
    }
    let players = session.players();
    if let Some(new) = players.iter().find(|player| !before.contains(&player.id)) {
        roster.keys.insert(new.id, request.identity);
        if let Some(role) = roster.role_of(&request.identity) {
            session.set_role(new.id, role);
        }
    }
    true
}

/// A player by their number or their name.
fn find(session: &HostSession, target: &str) -> Result<(PlayerId, String), String> {
    let players = session.players();
    let by_number = target.parse().ok().map(PlayerId);
    // a name may look like a number: the number counts, for everybody can choose their name
    let found = players
        .iter()
        .find(|player| Some(player.id) == by_number)
        .or_else(|| {
            players
                .iter()
                .find(|player| player.name.eq_ignore_ascii_case(target))
        });
    found
        .map(|player| (player.id, player.name.to_string()))
        .ok_or_else(|| format!("no player matching '{target}'"))
}

impl ServerLoop {
    /// What came from the session and isn't for the simulation.
    pub(super) fn hear(&mut self, event: HostEvent) {
        match event {
            HostEvent::JoinRequested(request) => self.on_request(request),
            HostEvent::PlayerLost { player } => {
                tracing::info!(player = player.0, "connection lost, the place is kept");
            }
            HostEvent::PlayerReturned { player } => tracing::info!(player = player.0, "is back"),
            HostEvent::PlayerFalters { player } => {
                tracing::warn!(
                    player = player.0,
                    "the driver is silent, the server has the train"
                );
            }
            // what is said to a few isn't anybody else's business
            HostEvent::Chat {
                from,
                scope: ChatScope::Everybody,
                text,
            } => tracing::info!(player = from.0, %text, "chat"),
            _ => {}
        }
    }

    fn on_request(&mut self, request: JoinRequest) {
        let is_known = self.roster.roles.contains_key(&request.identity);
        if self.config.session.ask_to_join && !is_known {
            tracing::info!(
                request = request.request,
                name = %request.name,
                key = short_key(&request.identity),
                "wants to come in: `admit` or `deny`"
            );
            self.roster.requests.push((request, Instant::now()));
        } else if let Some(live) = &self.live {
            admit(&mut live.host.lock(), &mut self.roster, &request);
        }
    }

    /// Who came and who left since the last time. The bridge keeps the events which tell of it to itself.
    pub(super) fn look_over_players(&mut self) {
        let Some(live) = &self.live else { return };
        let players = live.host.lock().players();
        let roster = &mut self.roster;
        roster.follow_roles(&players);
        roster
            .requests
            .retain(|(_, since)| since.elapsed() < ANSWER_WITHIN);
        let keys = &mut roster.keys;
        roster.known.retain(|id, (name, _)| {
            let is_there = players.iter().any(|player| player.id == *id);
            if !is_there {
                keys.remove(id);
                tracing::info!(player = id.0, %name, "has left");
            }
            is_there
        });
        for player in &players {
            let (_, greeted) = roster.known.entry(player.id).or_insert_with(|| {
                let key = keys.get(&player.id).map(short_key);
                tracing::info!(player = player.id.0, name = %player.name, role = ?player.role, key, "comes in");
                (player.name.to_string(), false)
            });
            if player.presence == Presence::Playing && !std::mem::replace(greeted, true) {
                let said = Said::Welcome(&self.config.server.name, &player.name);
                let text = said.text(self.config.server.language);
                live.host.lock().say(ChatScope::Everybody, &text);
            }
        }
        self.keep_bans();
    }

    /// Writes the bans down if there are others than in the file: moderators who play make them too.
    pub(super) fn keep_bans(&mut self) {
        let Some(live) = &self.live else { return };
        let bans = live.host.lock().bans().to_vec();
        if bans == self.roster.bans {
            return;
        }
        match save_bans(&self.config.session.bans_file, &bans) {
            Ok(()) => tracing::info!(count = bans.len(), "the bans are written down"),
            Err(error) => tracing::error!(%error, "the bans aren't written down"),
        }
        self.roster.bans = bans;
    }

    // --- commands ----------------------------------------------------------------------------------------------------

    /// Does something to one player.
    fn with_player(
        &self,
        target: &str,
        what: impl FnOnce(&mut HostSession, PlayerId) -> Option<String>,
    ) -> Result<String, String> {
        let live = self.live.as_ref().ok_or("there is no session")?;
        let mut session = live.host.lock();
        let (id, name) = find(&session, target)?;
        let done = what(&mut session, id).ok_or_else(|| format!("nothing is done to {name}"))?;
        tracing::info!(player = id.0, %name, "{done}");
        Ok(format!("#{} {name}: {done}", id.0))
    }

    pub(super) fn list_players(&self) -> Result<String, String> {
        let live = self.live.as_ref().ok_or("there is no session")?;
        let session = live.host.lock();
        let players = session.players();
        let mut lines = vec![format!("{} player(s)", players.len())];
        for player in &players {
            let seat = session.seats().iter().find(|seat| seat.player == player.id);
            let cab = seat.and_then(|seat| self.simulation.vehicles().vehicle(seat.vehicle));
            let cab = cab.map_or(String::new(), |vehicle| format!(" cab={}", vehicle.name()));
            let muted = if player.muted { " muted" } else { "" };
            let key = self.roster.keys.get(&player.id).map(encode_hex_key);
            let key = key.map_or(String::new(), |key| format!(" key={key}"));
            lines.push(format!(
                "  #{} {} role={:?} state={:?} ping={}ms{muted}{cab}{key}",
                player.id.0, player.name, player.role, player.presence, player.ping
            ));
        }
        Ok(lines.join("\n"))
    }

    pub(super) fn kick(&self, target: &str, reason: &str) -> Result<String, String> {
        self.with_player(target, |session, id| {
            session.kick(id, reason).then(|| "kicked".to_owned())
        })
    }

    pub(super) fn ban(&mut self, target: &str, reason: &str) -> Result<String, String> {
        let done = self.with_player(target, |session, id| {
            session.ban(id, reason).then(|| "banned".to_owned())
        });
        self.keep_bans();
        done
    }

    pub(super) fn unban(&mut self, target: &str) -> Result<String, String> {
        let live = self.live.as_ref().ok_or("there is no session")?;
        let mut session = live.host.lock();
        let wanted = target.to_lowercase();
        let is_meant = |ban: &&Ban| {
            ban.name.to_lowercase() == wanted
                || (wanted.len() >= SHORTEST_KEY && encode_hex_key(&ban.identity).starts_with(&wanted))
        };
        let found: Vec<[u8; 32]> = session
            .bans()
            .iter()
            .filter(is_meant)
            .map(|ban| ban.identity)
            .collect();
        for identity in &found {
            session.unban(identity);
        }
        drop(session);
        self.keep_bans();
        if found.is_empty() {
            Err(format!("no ban matching '{target}'"))
        } else {
            Ok(format!("{} ban(s) lifted", found.len()))
        }
    }

    pub(super) fn list_bans(&self) -> Result<String, String> {
        let live = self.live.as_ref().ok_or("there is no session")?;
        let session = live.host.lock();
        let mut lines = vec![format!("{} ban(s)", session.bans().len())];
        for ban in session.bans() {
            let key = short_key(&ban.identity);
            lines.push(format!("  {key} name={} reason={}", ban.name, ban.reason));
        }
        Ok(lines.join("\n"))
    }

    pub(super) fn mute(&self, target: &str, muted: bool) -> Result<String, String> {
        self.with_player(target, |session, id| {
            session.mute(id, muted);
            Some(if muted { "muted" } else { "heard again" }.to_owned())
        })
    }

    pub(super) fn give_role(&mut self, target: &str, role: Role) -> Result<String, String> {
        let mut players = Vec::new();
        let done = self.with_player(target, |session, id| {
            session.set_role(id, role);
            players = session.players();
            Some(format!("is a {role:?} now"))
        });
        self.roster.follow_roles(&players);
        done
    }

    pub(super) fn list_requests(&self) -> CommandReply {
        let requests = &self.roster.requests;
        let mut lines = vec![format!("{} wait(s) to be let in", requests.len())];
        for (request, since) in requests {
            let (key, seconds) = (short_key(&request.identity), since.elapsed().as_secs());
            lines.push(format!(
                "  {} {} key={key} since={seconds}s",
                request.request, request.name
            ));
        }
        CommandReply::ok(lines.join("\n"))
    }

    pub(super) fn answer(&mut self, target: &str, is_admitted: bool) -> Result<String, String> {
        let live = self.live.as_ref().ok_or("there is no session")?;
        let place = self
            .roster
            .request(target)
            .ok_or_else(|| format!("nobody, or more than one, waits as '{target}': see `requests`"))?;
        let (request, _) = self.roster.requests.remove(place);
        let mut session = live.host.lock();
        let is_there = if is_admitted {
            admit(&mut session, &mut self.roster, &request)
        } else {
            session.answer_join(request.request, false)
        };
        match (is_there, is_admitted) {
            (false, _) => Err("they don't wait any more".into()),
            (true, true) => Ok("let in".into()),
            (true, false) => Ok("sent away".into()),
        }
    }
}
