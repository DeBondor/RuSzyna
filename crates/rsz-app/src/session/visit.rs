// SPDX-License-Identifier: MPL-2.0
//! Going to the session of somebody else: asked at the door, the scenery they play loaded, and then in at once.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::play::GameArgs;
use rsz_launcher_core::sessions::scenery_of;
use rsz_launcher_core::text::Message;
use rsz_net::client::{ClientEvent, ClientSession, ClientStage, Ended};
use rsz_net::code::Invitation;
use rsz_net::content::Manifest;
use rsz_net::message::{ChatScope, Moderation, Player as Known, WorldChange};
use rsz_net::net::{Client, JoinConfig, NetConfig, Reach};
use rsz_net::roles::Role;
use rsz_sim::net::{ClientBridge, Terms, beat, channels};
use rsz_sim::{Action, Happening, Refusal, Simulation};
use rsz_vfs::UserDir;

use super::lead::{given_password, refusal};
use super::party::{Common, cab_of, leaving_of, name_of, trains};
use super::scene::{LineState, SessionScene};
use super::{SessionAct, files};
use crate::content::{Content, LoadFailure, Stage, Watch, Wish};
use crate::text::{say, say_with};
use crate::world::{News, Pace};

/// The file with the key of this player: by it a host knows them again, and gives them their place back.
const KEY: &str = "player.key";
/// So long the way to the host is looked for \[s\] ...
const PATIENCE: f64 = 45.0;
/// ... so long the host may think about it ...
const PATIENCE_ASKED: f64 = 180.0;
/// ... and so long the state of the world may take.
const PATIENCE_WORLD: f64 = 300.0;
const PAUSE: Duration = Duration::from_millis(5);
/// From so many seconds without a word on the player is told that the line falters.
const FALTERS: f64 = 2.5;

/// Whose session to go to, and as whom.
#[derive(Clone)]
pub struct VisitWish {
    /// The way there.
    pub invitation: Invitation,
    /// The name the others see.
    pub name: String,
    /// The password, if there is one.
    pub password: Option<String>,
    /// What the player wants to be.
    pub role: Option<Role>,
    /// The vehicle whose cab they want to begin in, by its name. Without one they come in on foot.
    pub vehicle: Option<String>,
    /// Where the key is kept.
    pub keep: Option<UserDir>,
    /// The add-ons, to say why files differ.
    pub addons: Option<UserDir>,
}

impl std::fmt::Debug for VisitWish {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // neither a code nor a password belongs in a log
        f.debug_struct("VisitWish")
            .field("role", &self.role)
            .finish_non_exhaustive()
    }
}

impl VisitWish {
    /// By the command line. Nothing when the player doesn't go to somebody.
    pub fn of(args: &GameArgs, folders: Option<&Folders>) -> Result<Option<Self>, Message> {
        let Some(join) = &args.join else {
            return Ok(None);
        };
        let invitation = Invitation::parse(join).map_err(|error| Message::from(error.sentence()))?;
        Ok(Some(Self {
            invitation,
            name: args.player.clone().unwrap_or_default(),
            password: given_password(),
            role: args.role.map(Role::from),
            vehicle: args.vehicle.clone(),
            keep: folders.and_then(|folders| folders.data.subfolder("sessions").ok()),
            addons: folders.and_then(|folders| folders.addons().ok()),
        }))
    }
}

/// How far one has to reach for an invitation. Nobody is asked for help on the way when the addresses are of this computer or of the
/// local network.
pub fn reach_for(invitation: &Invitation) -> Reach {
    use std::net::IpAddr;
    let Invitation::Direct { addresses, .. } = invitation else {
        return Reach::Internet;
    };
    let is_near = |address: IpAddr| match address {
        IpAddr::V4(address) => address.is_private() || address.is_link_local() || address.is_loopback(),
        IpAddr::V6(address) => {
            address.is_loopback() || address.is_unique_local() || address.is_unicast_link_local()
        }
    };
    if addresses.is_empty() {
        Reach::Internet
    } else if addresses.iter().all(|address| address.ip().is_loopback()) {
        Reach::Localhost
    } else if addresses.iter().all(|address| is_near(address.ip())) {
        Reach::Local
    } else {
        Reach::Internet
    }
}

/// Why it is over, in both languages.
fn why(ended: &Ended) -> Message {
    let own = env!("CARGO_PKG_VERSION");
    let sentence = |language| ended.sentence(own, language).map(Message::from);
    // the sentence holds words in one language, so it is made once for each
    match (
        sentence(rsz_net::Language::Polish),
        sentence(rsz_net::Language::English),
    ) {
        (Some(pl), Some(en)) => Message { pl: pl.pl, ..en },
        _ => say("session.left"),
    }
}

/// Somebody who was let in and hasn't got the scenery yet.
pub struct Arrival {
    client: Client,
    terms: Terms,
    wanted: Manifest,
    wish: VisitWish,
}

/// Goes to the door and waits to be let in.
pub fn knock(wish: VisitWish, watch: &Watch) -> Result<Arrival, LoadFailure> {
    let failed = |message| LoadFailure::Failed(message);
    watch.at(Stage::Door, 0.0);
    let config = JoinConfig {
        password: wish.password.clone(),
        channels: channels(),
        build: env!("CARGO_PKG_VERSION").to_owned(),
        net: NetConfig {
            reach: reach_for(&wish.invitation),
            key: files::key(wish.keep.as_ref(), KEY),
            ..NetConfig::default()
        },
        ..JoinConfig::new(wish.invitation.clone(), &wish.name)
    };
    let client = Client::join(config).map_err(|error| failed(error.sentence().into()))?;
    files::keep_key(wish.keep.as_ref(), KEY, &client.key());
    let mut until = Instant::now() + Duration::from_secs_f64(PATIENCE);
    loop {
        if watch.is_stopped() {
            client.close();
            return Err(LoadFailure::Stopped);
        }
        let event = client.lock().next_event();
        match event {
            Some(ClientEvent::Welcome(welcome)) => {
                let terms = Terms::from_bytes(&welcome.settings);
                let terms = terms.ok_or_else(|| failed(say("session.other_game")))?;
                tracing::info!("let in, {} is played", &*welcome.scenario);
                return Ok(Arrival {
                    client,
                    terms,
                    wanted: welcome.content,
                    wish,
                });
            }
            Some(ClientEvent::Asking) => {
                tracing::info!("at the door, the host is asked");
                watch.at(Stage::Asked, 0.0);
                until = Instant::now() + Duration::from_secs_f64(PATIENCE_ASKED);
            }
            Some(ClientEvent::Ended(ended)) => return Err(failed(why(&ended))),
            Some(_) => {}
            None if Instant::now() > until => return Err(failed(say("session.no_answer"))),
            None => std::thread::sleep(PAUSE),
        }
    }
}

impl Arrival {
    /// The clock of the host, for a scenery which plays today or now.
    pub fn now(&self) -> Option<(rsz_weather::Date, f64)> {
        self.terms.now
    }

    /// What to load to play along. The rest is as the player has it.
    pub fn wish(&self, own: Wish) -> Wish {
        Wish {
            // a scenery the launcher of the host has changed is the one it was made of, for the trains come with the state
            scenery: scenery_of(&self.terms.scenery).to_owned(),
            time: self.terms.time,
            date: self.terms.date,
            weather: self.terms.weather.clone(),
            temperature: self.terms.temperature,
            seed: self.terms.seed,
            buckling: Some(self.terms.buckling),
            ..own
        }
    }

    /// The scenery is there: goes in, and waits for the state of the world.
    pub fn enter(
        self,
        content: &Content,
        simulated: Arc<rsz_sim::load::Content>,
        watch: &Watch,
    ) -> Result<(Simulation, Visit), Message> {
        let own = files::answer(&self.wanted, &content.files, self.wish.addons.as_ref());
        let mut bridge = ClientBridge::new(simulated, self.terms);
        self.client.lock().ready(own);
        let mut simulation = match wait_for_world(&self.client, &mut bridge, watch) {
            Ok(simulation) => simulation,
            Err(message) => {
                self.client.close();
                return Err(message);
            }
        };
        let me = self.client.lock().player();
        let mut visit = Visit {
            client: Some(self.client),
            bridge,
            common: Common::new(me),
            line: LineState::Good,
            over: false,
            left: false,
        };
        if let Some(role) = self.wish.role
            && let Some(client) = &visit.client
        {
            visit.bridge.ask_role(&mut client.lock(), role);
        }
        if let Some(vehicle) = &self.wish.vehicle {
            visit.begin_in(&mut simulation, vehicle);
        }
        // whoever begins in a cab sits there from the first picture on
        visit.bridge.take_seated();
        visit.show(&simulation);
        Ok((simulation, visit))
    }
}

/// The world as the host sends it, or why it doesn't come.
fn wait_for_world(client: &Client, bridge: &mut ClientBridge, watch: &Watch) -> Result<Simulation, Message> {
    let until = Instant::now() + Duration::from_secs_f64(PATIENCE_WORLD);
    loop {
        if watch.is_stopped() {
            return Err(say("session.left"));
        }
        let progress = {
            let mut session = client.lock();
            bridge.step(&mut session);
            let progress = session.progress();
            progress.map(|progress| f64::from(progress.share()))
        };
        if let Some(share) = progress {
            watch.at(Stage::World, 0.8 + 0.2 * share);
        }
        if let Some(error) = bridge.failure() {
            tracing::error!("{error}");
            return Err(say_with("session.no_world", &[("reason", &error.to_string())]));
        }
        if let Some(simulation) = bridge.take_simulation() {
            return Ok(simulation);
        }
        for event in bridge.take_events() {
            if let ClientEvent::Ended(ended) = event {
                return Err(why(&ended));
            }
        }
        if Instant::now() > until {
            return Err(say("session.no_answer"));
        }
        std::thread::sleep(PAUSE);
    }
}

/// The session of a game which plays along.
pub struct Visit {
    client: Option<Client>,
    bridge: ClientBridge,
    pub(super) common: Common,
    line: LineState,
    /// The session has ended.
    over: bool,
    /// ... because the player wanted so.
    left: bool,
}

impl Visit {
    /// Asks to begin in a cab, and waits a moment for the answer. Without it one begins on foot.
    fn begin_in(&mut self, simulation: &mut Simulation, vehicle: &str) {
        let Some(client) = &self.client else { return };
        self.bridge.begin_in(&mut client.lock(), vehicle);
        let until = Instant::now() + Duration::from_secs(5);
        while self.bridge.began().is_none() && Instant::now() < until {
            self.bridge.step_with(simulation, &mut client.lock(), beat);
            std::thread::sleep(PAUSE);
        }
        if self.bridge.began() != Some(true) {
            tracing::info!("no place in {vehicle}, the player begins on foot");
        }
    }

    pub(super) fn step(&mut self, simulation: &mut Simulation, happenings: &mut Vec<Happening>) -> u32 {
        let Some(client) = &self.client else { return 0 };
        let mut session = client.lock();
        let done = self.bridge.step_with(simulation, &mut session, beat);
        let now = session.time();
        while let Some(voice) = session.next_voice() {
            self.common.hear_voice(voice, now);
        }
        self.common.follow_people(session.replicas());
        let clock = session.world_clock();
        self.common.pace = Pace {
            paused: clock.paused,
            speed: clock.speed,
        };
        happenings.append(&mut self.bridge.take_happenings());
        if let Some((frame, position, yaw)) = self.bridge.take_placed() {
            self.common.news.push(News::Place { frame, position, yaw });
        }
        if let Some((vehicle, cab)) = self.bridge.take_seated() {
            self.common.news.push(News::Sit(vehicle, cab));
        }
        let events = self.bridge.take_events();
        for event in events {
            self.common.touch();
            self.over |= matches!(event, ClientEvent::Ended(_));
            hear(&mut self.common, &session, event, self.left);
        }
        let line = match session.stage() {
            ClientStage::Reconnecting => LineState::Lost,
            ClientStage::Playing if self.bridge.stage() == rsz_sim::net::Stage::Playing => {
                match session.silence() {
                    Some(silence) if silence > FALTERS => LineState::Silent(silence as u32),
                    _ => LineState::Good,
                }
            }
            ClientStage::Ended => self.line,
            _ => LineState::Returning,
        };
        if line != self.line {
            self.line = line;
            self.common.touch();
        }
        let radio = self.common.radio_now(simulation);
        if radio != self.common.radio && session.stage() == ClientStage::Playing {
            self.common.radio = radio;
            session.set_radio(radio);
            self.common.touch();
        }
        drop(session);
        if self.common.is_due() {
            self.show(simulation);
        }
        done
    }

    fn show(&mut self, _simulation: &Simulation) {
        let Some(client) = &self.client else { return };
        let traffic = client.traffic();
        let session = client.lock();
        let players: Vec<Known> = session.players().to_vec();
        let me = session.player();
        self.common.me = me;
        self.common.follow_players(&players);
        let permissions = players
            .iter()
            .find(|player| player.id == me)
            .map(|player| player.permissions)
            .unwrap_or_default();
        let clock = session.world_clock();
        let scene = SessionScene {
            number: session.welcome().map_or(0, |welcome| welcome.session),
            leads: false,
            me,
            permissions,
            line: self.line,
            traffic,
            players: self.common.player_lines(&players, session.time()),
            trains: trains(session.seats(), session.fleet()),
            offered: self
                .common
                .offered
                .map(|(vehicle, by)| (vehicle, name_of(session.fleet(), vehicle), by)),
            coupling_asked: self.common.coupling_asked,
            chat: Arc::clone(&self.common.chat),
            paused: clock.paused,
            speed: clock.speed,
            radio: self.common.radio,
            voice_way: self.common.voice_way(permissions),
            ..SessionScene::default()
        };
        drop(session);
        self.common.show(scene);
    }

    pub(super) fn act(&mut self, simulation: &mut Simulation, action: &Action) -> Result<(), Refusal> {
        let client = self.client.as_ref().ok_or(Refusal::Impossible)?;
        self.bridge.act_with(simulation, &mut client.lock(), action)
    }

    pub(super) fn order(&mut self, simulation: &mut Simulation, action: &Action) -> Result<(), Refusal> {
        let client = self.client.as_ref().ok_or(Refusal::Impossible)?;
        self.bridge.order_with(simulation, &mut client.lock(), action)
    }

    pub(super) fn hurt(&mut self) {
        if let Some(client) = &self.client {
            self.bridge.hurt(&mut client.lock());
        }
    }

    /// Only who may set the time can: the host is asked.
    fn set_clock(&mut self, speed: Option<f64>, paused: Option<bool>) {
        let Some(client) = &self.client else { return };
        let mut session = client.lock();
        let mut clock = session.world_clock();
        clock.speed = speed.unwrap_or(clock.speed);
        clock.paused = paused.unwrap_or(clock.paused);
        if clock != session.world_clock() && !session.change(WorldChange::Clock(clock)) {
            self.common.news.push(News::Say(refusal(Refusal::Impossible)));
        }
    }

    pub(super) fn command(&mut self, simulation: &mut Simulation, act: SessionAct) {
        match act {
            SessionAct::Pause(paused) => return self.set_clock(None, Some(paused)),
            SessionAct::Speed(speed) => return self.set_clock(Some(speed), None),
            _ => {}
        }
        let Some(client) = &self.client else { return };
        let mut session = client.lock();
        let common = &mut self.common;
        if !matches!(act, SessionAct::Speak(_)) {
            common.touch();
        }
        let reason = |text: &str| rsz_net::bounded::Line::tidy(text);
        let sent = match act {
            // it comes back when it has gone to the others
            SessionAct::Say(scope, text) => session.say(scope, &text),
            SessionAct::Kick(player, text) => session.moderate(Moderation::Kick {
                player,
                reason: reason(&text),
            }),
            SessionAct::Ban(player, text) => session.moderate(Moderation::Ban {
                player,
                reason: reason(&text),
            }),
            SessionAct::Mute(player, muted) => session.moderate(Moderation::Mute { player, muted }),
            SessionAct::Role(player, role) => session.moderate(Moderation::Role { player, role }),
            SessionAct::Unseat(player) => session.moderate(Moderation::Unseat { player }),
            SessionAct::OpenTrain(open) => session.open_train(open),
            SessionAct::OfferTrain(to) => session.offer_train(to),
            SessionAct::TakeOffered(vehicle) => {
                common.offered = None;
                let done = match cab_of(simulation, session.player(), vehicle) {
                    Some(cab) => {
                        let take = Action::TakeCab { vehicle, cab };
                        self.bridge.act_with(simulation, &mut session, &take)
                    }
                    None => Err(Refusal::TooFar),
                };
                if let Err(why) = done {
                    common.news.push(News::Say(refusal(why)));
                }
                true
            }
            SessionAct::TakeOver(vehicle) => {
                if simulation.desks().of_player(session.player()).is_some() {
                    common.news.push(News::Say(say("session.leave_first")));
                } else if let Some(name) = simulation.vehicles().vehicle(vehicle).map(|one| one.name()) {
                    self.bridge.begin_in(&mut session, name);
                }
                true
            }
            SessionAct::AllowCoupling(to) => {
                common.coupling_asked = None;
                session.allow_coupling(to)
            }
            SessionAct::AskRole(role) => {
                self.bridge.ask_role(&mut session, role);
                common.news.push(News::Say(say("session.role_asked")));
                true
            }
            SessionAct::Radio(set) => {
                common.handheld = set;
                true
            }
            SessionAct::Speak(voice) => {
                session.speak(voice);
                true
            }
            SessionAct::StopAll => session.change(WorldChange::StopAll),
            SessionAct::Leave => {
                self.left = true;
                drop(session);
                self.leave(simulation);
                return;
            }
            // these are for who leads
            SessionAct::Answer { .. }
            | SessionAct::Unban(_)
            | SessionAct::AskFirst(_)
            | SessionAct::Password(_)
            | SessionAct::Findable(_)
            | SessionAct::LostToProgram(_)
            | SessionAct::Pause(_)
            | SessionAct::Speed(_) => false,
        };
        if !sent {
            common.news.push(News::Say(refusal(Refusal::Impossible)));
        }
    }

    /// Says goodbye. A train goes to the host with the state it has, and not with one some seconds old.
    pub(super) fn leave(&mut self, simulation: &mut Simulation) {
        let Some(client) = self.client.take() else { return };
        if !self.over {
            let mut session = client.lock();
            if let Some(vehicle) = simulation.desks().of_player(session.player()) {
                let leaving = Action::LeaveCab(leaving_of(simulation, vehicle));
                let _ = self.bridge.act_with(simulation, &mut session, &leaving);
            }
        }
        client.close();
    }
}

fn hear(common: &mut Common, session: &ClientSession, event: ClientEvent, left: bool) {
    match event {
        ClientEvent::Chat { from, scope, text } => common.hear(session.players(), from, scope, &text),
        ClientEvent::Offered { vehicle, by } => common.offered = Some((vehicle, by)),
        ClientEvent::CouplingAsked { by, .. } => common.coupling_asked = Some(by),
        ClientEvent::ConnectionLost => {
            tracing::warn!("the connection with the host is lost");
            common.news.push(News::Say(say("session.line_lost")));
        }
        ClientEvent::Returned { kept, .. } => {
            tracing::info!(kept, "the connection with the host is back");
            common.offered = None;
            common.coupling_asked = None;
            let key = if kept {
                "session.returned"
            } else {
                "session.returned_anew"
            };
            common.news.push(News::Say(say(key)));
        }
        ClientEvent::RadioSignal {
            from,
            signal: rsz_net::message::RadioSignal::Tone(_),
            ..
        } => {
            let name = session.players().iter().find(|player| player.id == from);
            let name = name.map_or_else(String::new, |player| player.name.to_string());
            common.add_line(
                None,
                ChatScope::Radio,
                say_with("session.calls", &[("name", &name)]),
            );
        }
        ClientEvent::Ended(ended) if !left => {
            let message = why(&ended);
            tracing::info!("the session is over: {}", message.en);
            common.news.push(News::Over(message));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_far_away_is_asked_for_a_way_to_the_next_room() {
        let direct = |addresses: &[&str]| Invitation::Direct {
            host: [1; 32],
            addresses: addresses
                .iter()
                .map(|one| one.parse().expect("an address"))
                .collect(),
        };
        assert_eq!(reach_for(&direct(&["127.0.0.1:5"])), Reach::Localhost);
        assert_eq!(
            reach_for(&direct(&["127.0.0.1:5", "192.168.1.7:5"])),
            Reach::Local
        );
        assert_eq!(reach_for(&direct(&["10.0.0.1:5", "[fe80::1]:5"])), Reach::Local);
        assert_eq!(reach_for(&direct(&["10.0.0.1:5", "8.8.8.8:5"])), Reach::Internet);
        assert_eq!(reach_for(&direct(&[])), Reach::Internet);
    }

    #[test]
    fn the_end_is_told_in_both_languages() {
        let message = why(&Ended::Lost);
        assert!(message.pl.contains("Połączenie") && message.en.contains("connection"));
        assert_eq!(why(&Ended::Left).key, "session.left");
    }
}
