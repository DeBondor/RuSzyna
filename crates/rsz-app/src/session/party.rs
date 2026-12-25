// SPDX-License-Identifier: MPL-2.0
//! The simulation of a game with whoever shares it.

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use rsz_core::{PlayerId, VehicleId, WalkerId};
use rsz_net::crew::{HOST, Seat};
use rsz_net::fleet::Fleet;
use rsz_net::message::{ChatScope, Player as Known, Presence};
use rsz_net::packet::{Voice, VoiceWay};
use rsz_net::radio::{CHANNELS, RadioKind, RadioSet};
use rsz_net::roles::{Permission, Permissions};
use rsz_net::session::Replicas;
use rsz_sim::net::parcel::walk_state;
use rsz_sim::{Action, Happening, Leaving, Refusal, Simulation, walker_of};
use rsz_walk::WalkState;

use super::SessionAct;
use super::lead::Lead;
use super::scene::{ChatLine, PlayerLine, SessionScene, TrainLine};
use super::visit::Visit;
use super::voice::VoiceInbox;
use crate::text::{plain, say_with};
use crate::world::{News, Pace};

/// The lines of the chat which are kept.
const MOST_CHAT: usize = 200;
/// A voice is shown as speaking for so long after its last frame \[s\].
const SPEAKING: f64 = 0.35;
/// The picture of the session is made anew once in so many frames, if nothing asked for it before.
const SHOWN_EVERY: u32 = 10;

/// The simulation and the session it is in, if any. What it does in a session goes by here; everything else is asked of the
/// simulation, which it stands for.
pub struct Party {
    simulation: Simulation,
    link: Link,
    happenings: Vec<Happening>,
}

enum Link {
    Alone,
    Leads(Box<Lead>),
    Visits(Box<Visit>),
}

impl Deref for Party {
    type Target = Simulation;

    fn deref(&self) -> &Simulation {
        &self.simulation
    }
}

impl DerefMut for Party {
    fn deref_mut(&mut self) -> &mut Simulation {
        &mut self.simulation
    }
}

/// The frame to go to when `done` are done and `due` are due. The game has a beat of its own, a frame each time, and only when the clock
/// of the session runs away from it two come at once, or one is left out: otherwise a beat would now and then have two or none.
pub(super) fn beat(done: u64, due: u64) -> u64 {
    match due.saturating_sub(done) {
        0 => done,
        1..=3 => done + 1,
        4..=12 => done + 2,
        _ => due,
    }
}

impl Party {
    /// A player alone.
    pub fn alone(simulation: Simulation) -> Self {
        Self {
            simulation,
            link: Link::Alone,
            happenings: Vec::new(),
        }
    }

    /// A game others come into.
    pub fn leading(simulation: Simulation, lead: Lead) -> Self {
        Self {
            simulation,
            link: Link::Leads(Box::new(lead)),
            happenings: Vec::new(),
        }
    }

    /// A game of somebody else.
    pub fn visiting(simulation: Simulation, visit: Visit) -> Self {
        Self {
            simulation,
            link: Link::Visits(Box::new(visit)),
            happenings: Vec::new(),
        }
    }

    /// Whether others may be there.
    pub fn is_shared(&self) -> bool {
        !matches!(self.link, Link::Alone)
    }

    /// Whether another game leads.
    pub fn is_visit(&self) -> bool {
        matches!(self.link, Link::Visits(_))
    }

    /// The number of the player here. After a lost connection it may be another one.
    pub fn me(&self) -> PlayerId {
        match &self.link {
            Link::Visits(visit) => visit.common.me,
            _ => LEADER,
        }
    }

    /// The people of the others, where they are shown.
    pub fn people(&self) -> &[(WalkerId, WalkState)] {
        match &self.link {
            Link::Alone => &[],
            Link::Leads(lead) => &lead.common.people,
            Link::Visits(visit) => &visit.common.people,
        }
    }

    /// Goes on by a frame, in a session as its clock says. Returns how many frames were done.
    pub fn step(&mut self) -> u32 {
        match &mut self.link {
            Link::Alone => {
                self.simulation.step();
                1
            }
            Link::Leads(lead) => lead.step(&mut self.simulation, &mut self.happenings),
            Link::Visits(visit) => visit.step(&mut self.simulation, &mut self.happenings),
        }
    }

    /// Does what the player asks for, here or by asking the others.
    pub fn act(&mut self, player: PlayerId, action: &Action) -> Result<(), Refusal> {
        match &mut self.link {
            Link::Alone => self.simulation.act(player, action),
            Link::Leads(lead) => lead.act(&mut self.simulation, action),
            Link::Visits(visit) => visit.act(&mut self.simulation, action),
        }
    }

    /// Does what the player orders without going there: from the map, or a list. Only the right counts then.
    pub fn order(&mut self, player: PlayerId, action: &Action) -> Result<(), Refusal> {
        match &mut self.link {
            Link::Alone => self.simulation.act_from_afar(player, action),
            Link::Leads(lead) => lead.order(&mut self.simulation, action),
            Link::Visits(visit) => visit.order(&mut self.simulation, action),
        }
    }

    /// Other rules from the next frame on, for all of a session. Only who leads it can choose them.
    pub fn set_rules(&mut self, rules: rsz_sim::Rules) -> Result<(), Refusal> {
        match &mut self.link {
            Link::Alone => {
                self.simulation.set_rules(rules);
                Ok(())
            }
            Link::Leads(lead) => lead.set_rules(&mut self.simulation, rules),
            Link::Visits(_) => Err(Refusal::NotAllowed),
        }
    }

    /// What happened since this was asked last, in the order it did.
    pub fn take_happenings(&mut self) -> Vec<Happening> {
        if let Link::Alone = self.link {
            return self.simulation.take_happenings();
        }
        std::mem::take(&mut self.happenings)
    }

    /// What the session has to tell the player.
    pub fn take_news(&mut self) -> Vec<News> {
        match &mut self.link {
            Link::Alone => Vec::new(),
            Link::Leads(lead) => std::mem::take(&mut lead.common.news),
            Link::Visits(visit) => std::mem::take(&mut visit.common.news),
        }
    }

    /// The person of the player had an accident. A game which leads, or is alone, puts them back by itself.
    pub fn hurt(&mut self) {
        if let Link::Visits(visit) = &mut self.link {
            visit.hurt();
        }
    }

    /// How fast the time goes when the player wants this. In a session only who leads it decides, and a menu doesn't stop it.
    pub fn pace(&self, wanted: Pace) -> Pace {
        match &self.link {
            Link::Alone => wanted,
            Link::Leads(lead) => lead.common.pace,
            Link::Visits(visit) => visit.common.pace,
        }
    }

    /// Does something of the session.
    pub fn command(&mut self, act: SessionAct) {
        match &mut self.link {
            Link::Alone => {}
            Link::Leads(lead) => lead.command(&mut self.simulation, act),
            Link::Visits(visit) => visit.command(&mut self.simulation, act),
        }
    }

    /// The session as it is shown. Nothing alone.
    pub fn scene(&self) -> Option<Arc<SessionScene>> {
        match &self.link {
            Link::Alone => None,
            Link::Leads(lead) => Some(Arc::clone(&lead.common.scene)),
            Link::Visits(visit) => Some(Arc::clone(&visit.common.scene)),
        }
    }

    /// Where the voices of the others arrive.
    pub fn voices(&self) -> Option<VoiceInbox> {
        match &self.link {
            Link::Alone => None,
            Link::Leads(lead) => Some(lead.common.voices.clone()),
            Link::Visits(visit) => Some(visit.common.voices.clone()),
        }
    }

    /// The trains the machines of others move, for a saved drive.
    pub fn elsewhere(&self) -> rsz_sim::net::Elsewhere {
        match &self.link {
            Link::Leads(lead) => lead.elsewhere(),
            _ => rsz_sim::net::Elsewhere::default(),
        }
    }
}

impl Drop for Party {
    fn drop(&mut self) {
        // a train goes to the host with the state it has now
        if let Link::Visits(visit) = &mut self.link {
            visit.leave(&mut self.simulation);
        }
    }
}

/// What a session has on both sides of it.
pub(super) struct Common {
    pub me: PlayerId,
    pub news: Vec<News>,
    pub scene: Arc<SessionScene>,
    pub people: Vec<(WalkerId, WalkState)>,
    pub voices: VoiceInbox,
    pub pace: Pace,
    pub chat: Arc<Vec<ChatLine>>,
    lines: u64,
    pub offered: Option<(VehicleId, PlayerId)>,
    pub coupling_asked: Option<PlayerId>,
    speaking: BTreeMap<PlayerId, f64>,
    /// The radio in the hand of who isn't in a cab.
    pub handheld: RadioSet,
    /// The radio the session knows of.
    pub radio: RadioSet,
    known: Option<BTreeMap<PlayerId, (String, bool)>>,
    since_shown: u32,
}

impl Common {
    pub fn new(me: PlayerId) -> Self {
        Self {
            me,
            news: Vec::new(),
            scene: Arc::new(SessionScene {
                me,
                speed: 1.0,
                ..SessionScene::default()
            }),
            people: Vec::new(),
            voices: VoiceInbox::default(),
            pace: Pace::default(),
            chat: Arc::default(),
            lines: 0,
            offered: None,
            coupling_asked: None,
            speaking: BTreeMap::new(),
            handheld: RadioSet {
                on: false,
                kind: RadioKind::Handheld,
                channel: *CHANNELS.start(),
            },
            radio: RadioSet::default(),
            known: None,
            since_shown: SHOWN_EVERY,
        }
    }

    /// Where the others are, from what the session shows of them.
    pub fn follow_people(&mut self, replicas: &Replicas) {
        let me = walker_of(self.me);
        self.people.clear();
        for (id, shown) in replicas.walkers().filter(|(id, _)| *id != me) {
            let state = walk_state(
                shown.frame,
                shown.position,
                shown.velocity,
                (shown.yaw, shown.pitch),
                (shown.posture, shown.action),
            );
            self.people.extend(state.map(|state| (id, state)));
        }
        self.people.sort_by_key(|(id, _)| *id);
    }

    /// The scene is to be made anew in this frame.
    pub fn touch(&mut self) {
        self.since_shown = SHOWN_EVERY;
    }

    /// Whether the scene is to be made anew now.
    pub fn is_due(&mut self) -> bool {
        self.since_shown += 1;
        let due = self.since_shown > SHOWN_EVERY;
        if due {
            self.since_shown = 0;
        }
        due
    }

    pub fn add_line(
        &mut self,
        from: Option<(PlayerId, String)>,
        scope: ChatScope,
        text: rsz_launcher_core::text::Message,
    ) {
        self.lines += 1;
        let lines = Arc::make_mut(&mut self.chat);
        lines.push(ChatLine {
            number: self.lines,
            from,
            scope,
            text,
        });
        let excess = lines.len().saturating_sub(MOST_CHAT);
        lines.drain(..excess);
        self.touch();
    }

    /// Somebody said something in writing.
    pub fn hear(&mut self, players: &[Known], from: PlayerId, scope: ChatScope, text: &str) {
        let name = players
            .iter()
            .find(|player| player.id == from)
            .map_or_else(|| "?".to_owned(), |player| player.name.to_string());
        self.add_line(Some((from, name)), scope, plain(text));
    }

    /// A frame of a voice came.
    pub fn hear_voice(&mut self, voice: Voice, now: f64) {
        if !voice.last {
            self.speaking.insert(voice.from, now);
        }
        self.voices.add(voice);
    }

    /// Who came and who went.
    pub fn follow_players(&mut self, players: &[Known]) {
        let now: BTreeMap<PlayerId, (String, bool)> = players
            .iter()
            .map(|player| {
                let there = !matches!(player.presence, Presence::Away);
                (player.id, (player.name.to_string(), there))
            })
            .collect();
        let Some(before) = self.known.replace(now.clone()) else {
            return;
        };
        let mut words = Vec::new();
        for (id, (name, there)) in now.iter().filter(|(id, _)| **id != self.me) {
            let key = match before.get(id) {
                None => "session.came",
                Some((_, true)) if !there => "session.lost_one",
                Some((_, false)) if *there => "session.back",
                Some(_) => continue,
            };
            words.push(say_with(key, &[("name", name)]));
        }
        for (_, (name, _)) in before.iter().filter(|(id, _)| !now.contains_key(id)) {
            words.push(say_with("session.went", &[("name", name)]));
        }
        for word in words {
            self.news.push(News::Say(word.clone()));
            self.add_line(None, ChatScope::Everybody, word);
        }
        let gone = |id: &PlayerId| !now.contains_key(id);
        self.offered = self.offered.filter(|(_, by)| !gone(by));
        self.coupling_asked = self.coupling_asked.filter(|by| !gone(by));
    }

    /// The radio the player speaks and hears by now: that of the cab they are in, or the one in their hand.
    pub fn radio_now(&self, simulation: &Simulation) -> RadioSet {
        let Some(vehicle) = simulation.desks().of_player(self.me) else {
            return self.handheld;
        };
        let body = simulation.vehicles().fleet().vehicle(vehicle);
        let desk = simulation.desks().get(vehicle);
        let Some((body, desk)) = body.zip(desk) else {
            return self.handheld;
        };
        let state = &body.state;
        let on = state.electrics.low_voltage.battery_on && state.cab.radio && state.cab.radio_fuse;
        RadioSet {
            on,
            kind: RadioKind::Cab,
            channel: u8::try_from(desk.cab.radio_channel())
                .ok()
                .filter(|channel| CHANNELS.contains(channel))
                .unwrap_or(*CHANNELS.start()),
        }
    }

    /// Which way a voice goes: over the radio where one is on, or to those who stand near.
    pub fn voice_way(&self, permissions: Permissions) -> Option<VoiceWay> {
        permissions.has(Permission::Voice).then_some(if self.radio.on {
            VoiceWay::Radio {
                channel: self.radio.channel,
            }
        } else {
            VoiceWay::Near
        })
    }

    pub fn player_lines(&mut self, players: &[Known], now: f64) -> Vec<PlayerLine> {
        self.speaking.retain(|_, last| now - *last < SPEAKING);
        players
            .iter()
            .map(|player| PlayerLine {
                id: player.id,
                name: player.name.to_string(),
                role: player.role,
                presence: player.presence,
                muted: player.muted,
                ping: player.ping,
                speaks: self.speaking.contains_key(&player.id),
            })
            .collect()
    }

    /// Takes a new scene, if it is another one.
    pub fn show(&mut self, scene: SessionScene) {
        if *self.scene != scene {
            self.scene = Arc::new(scene);
        }
    }
}

/// Who drives what, by the seats.
pub(super) fn trains(seats: &[Seat], fleet: &Fleet) -> Vec<TrainLine> {
    let mut seats: Vec<&Seat> = seats.iter().collect();
    seats.sort_by_key(|seat| seat.stamp);
    let mut found: Vec<TrainLine> = Vec::new();
    for seat in seats {
        let same = found
            .iter_mut()
            .find(|train| fleet.are_together(train.vehicle, seat.vehicle));
        match same {
            Some(train) => train.crew.push(seat.player),
            None => found.push(TrainLine {
                vehicle: seat.vehicle,
                name: name_of(fleet, seat.vehicle),
                crew: vec![seat.player],
                open: seat.open,
            }),
        }
    }
    found.sort_by_key(|train| train.vehicle);
    found
}

/// The name of a vehicle.
pub(super) fn name_of(fleet: &Fleet, vehicle: VehicleId) -> String {
    fleet
        .get(vehicle)
        .map_or_else(|| format!("#{}", vehicle.0), |known| known.name.to_string())
}

/// The cab of a vehicle a player who stands in it can take: the one somebody drives from, or the nearest.
pub(super) fn cab_of(simulation: &Simulation, me: PlayerId, vehicle: VehicleId) -> Option<u8> {
    [1, 2, 0].into_iter().find(|cab| {
        let action = Action::TakeCab { vehicle, cab: *cab };
        simulation.can_reach(me, &action).is_ok()
    })
}

/// What becomes of a train its driver leaves: one the program drives goes on, one a person drives is braked.
pub fn leaving_of(simulation: &Simulation, vehicle: VehicleId) -> Leaving {
    match simulation.driver(vehicle) {
        Some(driver) if !driver.person => Leaving::ToComputer,
        _ => Leaving::Braked,
    }
}

/// The number of who leads.
pub(super) const LEADER: PlayerId = HOST;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beat_is_a_frame_unless_the_clock_is_far_from_it() {
        // the clock falls now before, now after the beat: still one frame each time
        let mut done = 100;
        let mut steps = Vec::new();
        for due in [101_u64, 103, 103, 105, 105, 107, 107] {
            let next = beat(done, due);
            steps.push(next - done);
            done = next;
        }
        assert_eq!(steps, [1; 7]);
        // it stands: nothing is done
        assert_eq!(beat(100, 100), 100);
        assert_eq!(beat(100, 90), 100);
        // a clock which is a little faster is followed bit by bit
        assert_eq!(beat(100, 105), 102);
        // after a hitch all of it is made up for
        assert_eq!(beat(100, 130), 130);
    }

    #[test]
    fn the_chat_keeps_the_last_lines_and_their_numbers_grow() {
        let mut common = Common::new(PlayerId(1));
        for number in 0..MOST_CHAT + 5 {
            common.add_line(None, ChatScope::Everybody, plain(number.to_string()));
        }
        assert_eq!(common.chat.len(), MOST_CHAT);
        assert_eq!(common.chat.first().map(|line| line.number), Some(6));
        assert!(common.chat.windows(2).all(|two| two[0].number < two[1].number));
    }
}
