// SPDX-License-Identifier: MPL-2.0
//! A session this game leads: others come into the world of the player here.

use std::sync::Arc;

use rsz_core::PlayerId;
use rsz_core::glam::DVec3;
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::play::{GameArgs, PASSWORD_VARIABLE, Reach};
use rsz_launcher_core::sessions::{Announcement, announce, withdraw};
use rsz_launcher_core::text::Message;
use rsz_net::crew::HOST;
use rsz_net::host::{Ban, HostConfig, HostEvent, HostSession};
use rsz_net::message::ChatScope;
use rsz_net::net::{Host, Listing, NetConfig};
use rsz_net::packet::VoiceWay;
use rsz_net::roles::{Permission, Permissions, Role};
use rsz_sim::net::{Elsewhere, HostBridge, Terms, beat, channels};
use rsz_sim::{Action, Happening, Leaving, Refusal, Simulation};
use rsz_vfs::UserDir;

use super::party::{Common, LEADER, cab_of, name_of, trains};
use super::scene::{Door, LineState, SessionScene};
use super::{SessionAct, files};
use crate::content::Content;
use crate::text::{say, say_with};
use crate::world::News;

/// The file with the keys of those who may not come in, and the one with the key of this host.
const BANS: &str = "bans.json";
const KEY: &str = "host.key";
/// A list of bans isn't larger.
const MOST_BANS: u64 = 1 << 20;

/// How a session is opened.
#[derive(Clone, Default)]
pub struct LeadWish {
    /// The name of the player here.
    pub name: String,
    /// The most players, the one here among them.
    pub players: Option<u32>,
    /// Who can come in.
    pub reach: Reach,
    /// The UDP port.
    pub port: Option<u16>,
    /// The host is asked before somebody comes in.
    pub ask: bool,
    /// What the others have to know.
    pub password: Option<String>,
    /// Where the key and the bans are kept.
    pub keep: Option<UserDir>,
    /// Where the launcher looks for the way in.
    pub logs: Option<UserDir>,
    /// The add-ons, to say why files differ.
    pub addons: Option<UserDir>,
}

impl std::fmt::Debug for LeadWish {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the password is nobody's business
        f.debug_struct("LeadWish")
            .field("reach", &self.reach)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

/// The password the launcher has given, which isn't on the command line where every program could read it.
pub fn given_password() -> Option<String> {
    std::env::var(PASSWORD_VARIABLE)
        .ok()
        .filter(|password| !password.trim().is_empty())
}

impl LeadWish {
    /// By the command line. Nothing when the player doesn't want others in.
    pub fn of(args: &GameArgs, folders: Option<&Folders>) -> Option<Self> {
        args.host.then(|| Self {
            name: args.player.clone().unwrap_or_default(),
            players: args.players,
            reach: args.reach.unwrap_or_default(),
            port: args.port,
            ask: args.ask,
            password: given_password(),
            keep: folders.and_then(|folders| folders.data.subfolder("sessions").ok()),
            logs: folders.and_then(|folders| folders.logs().ok()),
            addons: folders.and_then(|folders| folders.addons().ok()),
        })
    }
}

/// The session of a game which leads it.
pub struct Lead {
    host: Option<Host>,
    bridge: HostBridge,
    pub(super) common: Common,
    requests: Vec<(u32, String)>,
    wishes: Vec<(PlayerId, Role)>,
    /// The program drives on for a driver whose connection is lost.
    lost_to_program: bool,
    /// The host plays. Until then the time stands still, or their train would stand unattended while their game still loads.
    began: bool,
    announced: Option<Announcement>,
    keep: Option<UserDir>,
    logs: Option<UserDir>,
}

fn load_bans(keep: Option<&UserDir>) -> Vec<Ban> {
    let read = |dir: &UserDir| {
        let bytes = dir.exists(BANS).then(|| dir.read(BANS, MOST_BANS).ok())??;
        serde_json::from_slice(&bytes)
            .inspect_err(|error| tracing::warn!("the list of bans can't be read: {error}"))
            .ok()
    };
    keep.and_then(read).unwrap_or_default()
}

impl Lead {
    /// Opens the session on this simulation. `start` is where people come into the world, and `begun` what the scenery was read by.
    pub fn open(
        simulation: &mut Simulation,
        content: &Content,
        wish: &LeadWish,
        begun: &rsz_sim::load::Wish,
        start: (DVec3, f64),
    ) -> Result<Self, Message> {
        let terms = Terms::of(begun, simulation.rules(), simulation.frames());
        let manifest = files::offer(content, wish.addons.as_ref()).map_err(|failure| failure.message)?;
        let config = HostConfig {
            build: env!("CARGO_PKG_VERSION").to_owned(),
            player: Some(wish.name.clone()),
            password: wish.password.clone(),
            players: wish.players.unwrap_or(8) as usize,
            ask: wish.ask,
            scenario: content.scenery.clone(),
            settings: terms.to_bytes(),
            content: manifest,
            bans: load_bans(wish.keep.as_ref()),
            channels: channels(),
            ..HostConfig::default()
        };
        let net = NetConfig {
            reach: reach(wish.reach),
            port: wish.port,
            key: files::key(wish.keep.as_ref(), KEY),
            ..NetConfig::default()
        };
        let host = Host::open(config, net).map_err(|error| Message::from(error.sentence()))?;
        files::keep_key(wish.keep.as_ref(), KEY, &host.key());
        let mut session = host.lock();
        let bridge = HostBridge::new(simulation, &mut session, terms, start);
        for event in files::events_of_shunters(simulation, content) {
            session.set_event_right(event, Some(Permission::Switches));
        }
        session.set_clock(1.0, true, None);
        drop(session);
        tracing::info!("the session is open");
        let mut lead = Self {
            host: Some(host),
            bridge,
            common: Common::new(LEADER),
            requests: Vec::new(),
            wishes: Vec::new(),
            lost_to_program: false,
            began: false,
            announced: None,
            keep: wish.keep.clone(),
            logs: wish.logs.clone(),
        };
        lead.announce();
        lead.show(simulation);
        Ok(lead)
    }

    /// What of the simulation has to be so for a session: called before it is made.
    pub fn rules(rules: rsz_sim::Rules) -> rsz_sim::Rules {
        rules.for_session()
    }

    /// Tells the launcher the ways in, again whenever they change.
    fn announce(&mut self) {
        let Some(host) = &self.host else { return };
        let listed = host.listing() == Listing::Listed;
        let now = Announcement {
            process: std::process::id(),
            code: host.code().filter(|_| listed).map(|code| code.to_string()),
            link: host.invitation().link(),
        };
        if self.announced.as_ref() == Some(&now) {
            return;
        }
        if let Some(logs) = &self.logs
            && let Err(failure) = announce(logs, &now)
        {
            tracing::warn!("the launcher can't be told of the session: {failure}");
        }
        self.announced = Some(now);
    }

    pub(super) fn step(&mut self, simulation: &mut Simulation, happenings: &mut Vec<Happening>) -> u32 {
        let Some(host) = &self.host else { return 0 };
        let mut session = host.lock();
        if !std::mem::replace(&mut self.began, true) {
            session.set_clock(1.0, false, None);
        }
        let done = self.bridge.step_to(simulation, &mut session, beat);
        let now = session.time();
        while let Some(voice) = session.next_voice() {
            self.common.hear_voice(voice, now);
        }
        self.common.follow_people(session.replicas());
        let clock = session.world_clock();
        self.common.pace = crate::world::Pace {
            paused: clock.paused,
            speed: clock.speed,
        };
        happenings.append(&mut self.bridge.take_happenings());
        for (player, role) in self.bridge.take_role_wishes() {
            self.wishes.retain(|(other, _)| *other != player);
            self.wishes.push((player, role));
            self.common.touch();
        }
        let events = self.bridge.take_events();
        for event in events {
            self.common.touch();
            hear(&mut self.common, &mut self.requests, &session, event);
        }
        let radio = self.common.radio_now(simulation);
        if radio != self.common.radio {
            self.common.radio = radio;
            session.set_radio(radio);
            self.common.touch();
        }
        drop(session);
        if self.common.is_due() {
            self.announce();
            self.show(simulation);
        }
        done
    }

    fn show(&mut self, simulation: &Simulation) {
        let Some(host) = &self.host else { return };
        let door = Door {
            code: host
                .code()
                .filter(|_| host.listing() == Listing::Listed)
                .map(|code| code.to_string()),
            code_failed: host.listing() == Listing::Failed,
            link: host.invitation().link(),
            findable: host.is_findable(),
            ..Door::default()
        };
        let traffic = self.traffic();
        let session = host.lock();
        let players = session.players();
        self.common.follow_players(&players);
        self.wishes
            .retain(|(wanted, _)| players.iter().any(|player| player.id == *wanted));
        let config = session.config();
        let clock = session.world_clock();
        let scene = SessionScene {
            number: config.session,
            leads: true,
            me: HOST,
            permissions: Permissions::ALL,
            line: LineState::Good,
            traffic,
            door: Some(Door {
                asks: config.ask,
                has_password: config.password.is_some(),
                most: config.players,
                ..door
            }),
            players: self.common.player_lines(&players, session.time()),
            requests: self.requests.clone(),
            role_wishes: self.wishes.clone(),
            lost_to_program: self.lost_to_program,
            bans: session
                .bans()
                .iter()
                .map(|ban| (ban.identity, ban.name.to_string()))
                .collect(),
            trains: trains(session.seats(), session.fleet()),
            offered: self
                .common
                .offered
                .map(|(vehicle, by)| (vehicle, name_of(session.fleet(), vehicle), by)),
            coupling_asked: self.common.coupling_asked,
            chat: Arc::clone(&self.common.chat),
            paused: clock.paused,
            speed: clock.speed,
            radio: self.common.radio_now(simulation),
            voice_way: self.common.voice_way(Permissions::ALL),
        };
        drop(session);
        self.common.show(scene);
    }

    pub(super) fn act(&mut self, simulation: &mut Simulation, action: &Action) -> Result<(), Refusal> {
        let host = self.host.as_ref().ok_or(Refusal::Impossible)?;
        self.bridge.act(simulation, &mut host.lock(), action)
    }

    pub(super) fn order(&mut self, simulation: &mut Simulation, action: &Action) -> Result<(), Refusal> {
        let host = self.host.as_ref().ok_or(Refusal::Impossible)?;
        self.bridge.order(simulation, &mut host.lock(), action)
    }

    pub(super) fn set_rules(
        &mut self,
        simulation: &mut Simulation,
        rules: rsz_sim::Rules,
    ) -> Result<(), Refusal> {
        let host = self.host.as_ref().ok_or(Refusal::Impossible)?;
        self.bridge.set_rules(simulation, &mut host.lock(), rules);
        Ok(())
    }

    pub(super) fn elsewhere(&self) -> Elsewhere {
        self.host
            .as_ref()
            .map(|host| HostBridge::elsewhere(&host.lock()))
            .unwrap_or_default()
    }

    pub(super) fn traffic(&self) -> (u64, u64) {
        let Some(host) = &self.host else { return (0, 0) };
        host.traffic().iter().fold((0, 0), |(sent, received), one| {
            (sent + one.sent, received + one.received)
        })
    }

    pub(super) fn command(&mut self, simulation: &mut Simulation, act: SessionAct) {
        let Some(host) = &self.host else { return };
        let mut session = host.lock();
        let common = &mut self.common;
        // a frame of a voice comes fifty times a second and changes nothing which is seen
        if !matches!(act, SessionAct::Speak(_)) {
            common.touch();
        }
        match act {
            SessionAct::Say(scope, text) => {
                session.say(scope, &text);
                let players = session.players();
                common.hear(&players, HOST, scope, &text);
            }
            SessionAct::Answer { request, admit } => {
                session.answer_join(request, admit);
                self.requests.retain(|(number, _)| *number != request);
            }
            SessionAct::Kick(player, reason) => {
                session.kick(player, &reason);
            }
            SessionAct::Ban(player, reason) => {
                session.ban(player, &reason);
                keep_bans(self.keep.as_ref(), session.bans());
            }
            SessionAct::Unban(identity) => {
                session.unban(&identity);
                keep_bans(self.keep.as_ref(), session.bans());
            }
            SessionAct::Mute(player, muted) => session.mute(player, muted),
            SessionAct::Role(player, role) => {
                session.set_role(player, role);
                self.wishes.retain(|(other, _)| *other != player);
            }
            SessionAct::Unseat(player) => session.unseat(player),
            SessionAct::OpenTrain(open) => session.open_train(open),
            SessionAct::OfferTrain(to) => session.offer_train(to),
            SessionAct::TakeOffered(vehicle) => {
                common.offered = None;
                let done = match cab_of(simulation, HOST, vehicle) {
                    Some(cab) => self
                        .bridge
                        .act(simulation, &mut session, &Action::TakeCab { vehicle, cab }),
                    None => Err(Refusal::TooFar),
                };
                if let Err(why) = done {
                    common.news.push(News::Say(refusal(why)));
                }
            }
            SessionAct::AllowCoupling(to) => {
                common.coupling_asked = None;
                session.allow_coupling(to);
            }
            // the world of the host is here: they are put there at once
            SessionAct::TakeOver(_) => {}
            SessionAct::AskFirst(ask) => session.set_ask(ask),
            SessionAct::Password(password) => session.set_password(password),
            SessionAct::Findable(findable) => {
                drop(session);
                if let Err(error) = host.set_findable(findable) {
                    common.news.push(News::Say(say_with(
                        "session.not_findable",
                        &[("reason", &error.to_string())],
                    )));
                }
            }
            SessionAct::LostToProgram(on) => {
                self.lost_to_program = on;
                self.bridge
                    .set_of_lost(if on { Leaving::ToComputer } else { Leaving::Braked });
            }
            // who leads may do everything already
            SessionAct::AskRole(_) => {}
            SessionAct::Pause(paused) => {
                let speed = common.pace.speed;
                session.set_clock(speed, paused, None);
                common.pace.paused = paused;
            }
            SessionAct::Speed(speed) => {
                session.set_clock(speed, common.pace.paused, None);
                common.pace.speed = speed;
            }
            SessionAct::Radio(set) => common.handheld = set,
            SessionAct::Speak(voice) => session.speak(voice),
            SessionAct::StopAll => {
                let places = simulation.folk().feet(rsz_sim::walker_of(HOST));
                if let Some(place) = places {
                    let stop = Action::RadioStop(place);
                    if let Err(why) = self.bridge.act(simulation, &mut session, &stop) {
                        common.news.push(News::Say(refusal(why)));
                    }
                }
            }
            SessionAct::Leave => {
                drop(session);
                self.close();
            }
        }
    }

    /// Everybody is told that it is over.
    fn close(&mut self) {
        if let Some(host) = self.host.take() {
            if let Some(logs) = &self.logs {
                withdraw(logs);
            }
            keep_bans(self.keep.as_ref(), host.lock().bans());
            host.close();
        }
    }
}

impl Drop for Lead {
    fn drop(&mut self) {
        self.close();
    }
}

fn keep_bans(keep: Option<&UserDir>, bans: &[Ban]) {
    let Some(dir) = keep else { return };
    if bans.is_empty() && !dir.exists(BANS) {
        return;
    }
    let written = serde_json::to_vec_pretty(bans)
        .map_err(|error| error.to_string())
        .and_then(|bytes| dir.write(BANS, &bytes).map_err(|error| error.to_string()));
    if let Err(error) = written {
        tracing::warn!("the list of bans can't be kept: {error}");
    }
}

/// Why something isn't done, as the player reads it.
pub(super) fn refusal(why: Refusal) -> Message {
    let [en, pl] = why.text();
    Message {
        key: why.key().to_owned(),
        pl: pl.to_owned(),
        en: en.to_owned(),
    }
}

/// The reach of a session in the words of `rsz-net`.
pub(super) fn reach(reach: Reach) -> rsz_net::Reach {
    match reach {
        Reach::Localhost => rsz_net::Reach::Localhost,
        Reach::Local => rsz_net::Reach::Local,
        Reach::Internet => rsz_net::Reach::Internet,
    }
}

fn hear(common: &mut Common, requests: &mut Vec<(u32, String)>, session: &HostSession, event: HostEvent) {
    match event {
        HostEvent::JoinRequested(request) => {
            let name = request.name.to_string();
            common
                .news
                .push(News::Say(say_with("session.asks_in", &[("name", &name)])));
            requests.push((request.request, name));
        }
        HostEvent::Chat { from, scope, text } => common.hear(&session.players(), from, scope, &text),
        HostEvent::Offered { vehicle, by } => common.offered = Some((vehicle, by)),
        HostEvent::CouplingAsked { by, .. } => common.coupling_asked = Some(by),
        HostEvent::RadioSignal {
            from,
            signal: rsz_net::message::RadioSignal::Tone(_),
            ..
        } => {
            let players = session.players();
            let name = players.iter().find(|player| player.id == from);
            let name = name.map_or_else(String::new, |player| player.name.to_string());
            common.add_line(
                None,
                ChatScope::Radio,
                say_with("session.calls", &[("name", &name)]),
            );
        }
        _ => {}
    }
}

/// What a way of a voice is called.
pub fn way_name(way: Option<VoiceWay>) -> Message {
    match way {
        None => say("session.voice.none"),
        Some(VoiceWay::Near) => say("session.voice.near"),
        Some(VoiceWay::Train) => say("session.voice.train"),
        Some(VoiceWay::Radio { channel }) => {
            say_with("session.voice.radio", &[("channel", &channel.to_string())])
        }
    }
}

/// The name of a role.
pub fn role_name(role: Role) -> Message {
    match role {
        Role::Passenger => say("session.role.passenger"),
        Role::Driver => say("session.role.driver"),
        Role::Shunter => say("session.role.shunter"),
        Role::Conductor => say("session.role.conductor"),
        Role::Dispatcher => say("session.role.dispatcher"),
        Role::Moderator => say("session.role.moderator"),
    }
}
