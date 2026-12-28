// SPDX-License-Identifier: MPL-2.0
//! Who comes to the door of a host: those who try passwords, those who come twice, and those who were shown their limits.

mod common;

use common::*;
use rsz_net::bounded::Line;
use rsz_net::client::ClientStage;
use rsz_net::crew::HOST;
use rsz_net::host::{HostConfig, HostEvent, HostOutput, HostSession};
use rsz_net::message::*;
use rsz_net::packet::Packet;
use rsz_net::roles::{Permission, Role};
use rsz_net::session::{ConnId, PeerAddress};
use rsz_net::virtual_net::LineQuality;
use std::collections::BTreeMap;

const PASSWORD: &str = "semafor";
const STEP: f64 = 0.1;

/// A host with a password, and what it said last to each who came.
struct Door {
    host: HostSession,
    now: f64,
    next: u32,
    said: BTreeMap<ConnId, HostMessage>,
}

impl Door {
    fn new(ask: bool) -> Self {
        let config = HostConfig {
            password: Some(PASSWORD.into()),
            players: 32,
            ask,
            ..config()
        };
        Self {
            host: HostSession::new(config, 0.0),
            now: 0.0,
            next: 0,
            said: BTreeMap::new(),
        }
    }

    /// A key nobody has used yet.
    fn key(&mut self) -> [u8; 32] {
        self.next += 1;
        let mut key = [9; 32];
        key[..4].copy_from_slice(&self.next.to_le_bytes());
        key
    }

    /// Somebody comes and says hello.
    fn come(&mut self, identity: [u8; 32], place: Option<[u8; 16]>, password: &str) -> ConnId {
        self.next += 1;
        let conn = ConnId(self.next.into());
        self.host
            .connected(conn, PeerAddress { identity, place }, self.now);
        let hello = Hello {
            build: Line::tidy("x"),
            name: Line::tidy("Somebody"),
            password: Some(password_proof(password, &config().identity, &identity)),
            resume: None,
        };
        self.host
            .receive(conn, &ClientMessage::Hello(hello).encode(), self.now);
        self.hear();
        conn
    }

    /// With a new key through a relay.
    fn guess(&mut self) -> ConnId {
        let key = self.key();
        self.come(key, None, "tarcza")
    }

    fn hear(&mut self) {
        while let Some(output) = self.host.next_output() {
            if let HostOutput::Message { conn, bytes } = output
                && let Ok(message) = HostMessage::decode(&bytes, !self.said.contains_key(&conn))
            {
                // whoever waits and is let in then is greeted by the second message
                self.said.insert(conn, message);
            }
        }
    }

    fn step(&mut self) {
        self.now += STEP;
        // whoever waits is there, and says so twice in a second
        let ping = Packet::Ping { sent: self.now }.encode();
        let waiting = self
            .said
            .iter()
            .filter(|(_, said)| **said == HostMessage::Pending);
        for (conn, _) in waiting {
            self.host.receive_packet(*conn, &ping, self.now);
        }
        self.host.update(self.now);
        self.hear();
    }

    fn is_wrong(&self, conn: ConnId) -> bool {
        self.said.get(&conn) == Some(&HostMessage::Refused(Refusal::PasswordWrong))
    }

    fn is_in(&self, identity: [u8; 32]) -> bool {
        let players = self.host.players();
        players
            .iter()
            .any(|player| self.host.identity(player.id) == Some(identity))
    }

    /// Goes on until they are in, while somebody keeps so many tries waiting. Gives how long it took.
    fn until_in(&mut self, identity: [u8; 32], tries: &mut [ConnId]) -> Option<f64> {
        let since = self.now;
        while self.now - since < 600.0 {
            if self.is_in(identity) {
                return Some(self.now - since);
            }
            self.keep_trying(tries);
            self.step();
        }
        None
    }

    /// Whatever was answered is tried again with a new key.
    fn keep_trying(&mut self, tries: &mut [ConnId]) {
        for one in tries {
            if self.said.get(one) != Some(&HostMessage::Pending) {
                *one = self.guess();
            }
        }
    }
}

#[test]
fn passwords_through_a_relay_are_tried_slowly_whatever_the_keys() {
    let mut door = Door::new(false);
    // all at once: the first few
    let first: Vec<ConnId> = (0..3000).map(|_| door.guess()).collect();
    let looked_at = first.iter().filter(|conn| door.is_wrong(**conn)).count();
    assert_eq!(looked_at, 10);
    // two each second for an hour, and they never get through
    let mut all = first;
    for step in 0..36_000 {
        if step % 5 == 0 {
            all.push(door.guess());
        }
        door.step();
    }
    let looked_at = all.iter().filter(|conn| door.is_wrong(**conn)).count();
    assert!((590..=611).contains(&looked_at), "{looked_at} in an hour");
    assert_eq!(door.host.players().len(), 1);
    // and nobody is kept: neither those who wait nor their connections
    assert!(door.host.connections().is_empty());
}

#[test]
fn a_friend_behind_a_relay_gets_in_while_somebody_tries_passwords() {
    let mut door = Door::new(false);
    let mut tries: Vec<ConnId> = (0..18).map(|_| door.guess()).collect();
    for _ in 0..600 {
        door.keep_trying(&mut tries);
        door.step();
    }
    // the friend waits in the row like the others, and is told that they were heard
    let friend = door.key();
    let conn = door.come(friend, None, PASSWORD);
    assert_eq!(door.said[&conn], HostMessage::Pending);
    let waited = door.until_in(friend, &mut tries).expect("they come in");
    assert!((60.0..=120.0).contains(&waited), "{waited} s");
    // once they have shown that they know it they don't wait again
    let player = door
        .host
        .connections()
        .iter()
        .find(|(one, _)| *one == conn)
        .expect("in")
        .1;
    assert!(door.host.kick(player, "try again"));
    door.hear();
    door.come(friend, None, PASSWORD);
    assert!(door.is_in(friend));
    // but another password is asked of them anew
    door.host.set_password(Some("another".into()));
    let other = door.key();
    door.come(other, None, "another");
    assert!(!door.is_in(other), "there are others before them");
}

#[test]
fn whoever_is_reached_straight_waits_no_longer() {
    let mut door = Door::new(false);
    let mut tries: Vec<ConnId> = (0..18).map(|_| door.guess()).collect();
    let friend = door.key();
    let conn = door.come(friend, None, PASSWORD);
    door.step();
    assert!(!door.is_in(friend));
    door.host.set_place(conn, [1; 16]);
    assert!(door.is_in(friend));
    // who came with an address never waits
    let other = door.key();
    door.come(other, Some([2; 16]), PASSWORD);
    assert!(door.is_in(other));
    // whoever tries passwords gains little by it: five tries for each address
    let mut wrong = 0;
    for _ in 0..100 {
        door.keep_trying(&mut tries);
        let conn = tries[0];
        door.host.set_place(conn, [3; 16]);
        door.hear();
        wrong += usize::from(door.is_wrong(conn));
        assert_eq!(door.said[&conn], {
            let refusal = if wrong == 5 && !door.is_wrong(conn) {
                Refusal::TooManyTries
            } else {
                Refusal::PasswordWrong
            };
            HostMessage::Refused(refusal)
        });
    }
    assert_eq!(wrong, 5);
}

#[test]
fn friends_who_mistype_a_password_dont_wait() {
    let mut door = Door::new(false);
    for number in 0..30 {
        let key = door.key();
        if number % 4 == 0 {
            let conn = door.come(key, None, "semafro");
            assert!(door.is_wrong(conn));
        }
        door.come(key, None, PASSWORD);
        assert!(door.is_in(key), "{number}");
    }
}

/// The game of somebody who waits for the host's word is begun anew: they are asked about once, and are one player.
#[test]
fn who_says_hello_twice_is_let_in_once() {
    let mut door = Door::new(true);
    let key = door.key();
    let requests = |door: &mut Door| -> Vec<u32> {
        let events = std::iter::from_fn(|| door.host.next_event());
        events
            .filter_map(|event| match event {
                HostEvent::JoinRequested(request) => Some(request.request),
                _ => None,
            })
            .collect()
    };
    let first = door.come(key, None, PASSWORD);
    let asked = requests(&mut door);
    assert_eq!(asked.len(), 1);
    let second = door.come(key, None, PASSWORD);
    assert!(requests(&mut door).is_empty(), "the host was asked already");
    assert_eq!(door.said[&second], HostMessage::Pending);
    assert!(door.host.answer_join(asked[0], true));
    assert!(!door.host.answer_join(asked[0], true));
    door.step();
    assert_eq!(door.host.players().len(), 2);
    let connections: Vec<ConnId> = door.host.connections().iter().map(|one| one.0).collect();
    assert_eq!(connections, [second], "and not {first:?}");
    // nor are they two if the host lets in everybody meanwhile
    let other = door.key();
    door.come(other, None, PASSWORD);
    let asked = requests(&mut door);
    door.host.set_ask(false);
    door.come(other, None, PASSWORD);
    assert_eq!(door.host.players().len(), 3);
    assert!(!door.host.answer_join(asked[0], true));
    assert_eq!(door.host.players().len(), 3);
}

/// The game of the host can't write its world down: who waits for it is told so, and the next one comes in all the same.
#[test]
fn a_world_which_cant_be_made_keeps_nobody_else_out() {
    let mut door = Door::new(false);
    let wants_world = |door: &mut Door| {
        let key = door.key();
        let conn = door.come(key, None, PASSWORD);
        let ready = ClientMessage::Ready(manifest("1")).encode();
        door.host.receive(conn, &ready, door.now);
        let mut events = std::iter::from_fn(|| door.host.next_event());
        assert!(events.any(|event| event == HostEvent::WorldWanted));
        assert!(door.host.begin_world());
        conn
    };
    let first = wants_world(&mut door);
    door.host.abandon_world();
    door.step();
    assert_eq!(door.said[&first], HostMessage::Refused(Refusal::Unavailable));
    assert_eq!(door.host.players().len(), 1);
    let second = wants_world(&mut door);
    door.host.finish_world(vec![1, 2, 3]);
    door.hear();
    assert!(matches!(door.said[&second], HostMessage::StateOffer(_)));
}

fn of(play: &Play, index: usize) -> Player {
    let id = play.player(index);
    let players = play.net.host.players();
    players.into_iter().find(|one| one.id == id).expect("they play")
}

/// Leaves and comes in again with the same key.
fn come_again(play: &mut Play, index: usize) -> usize {
    let number = index as u8 + 1;
    let before = play.net.host.players().len();
    if play.session(index).stage() == ClientStage::Playing {
        play.session(index).leave();
        play.run(0.5);
        assert_eq!(play.net.host.players().len(), before - 1);
    }
    play.enter(number, LineQuality::GOOD)
}

#[test]
fn what_was_taken_from_somebody_isnt_given_back_by_coming_in_again() {
    let mut play = Play::new(config(), trains(1, 1), 1);
    let first = play.enter(1, LineQuality::GOOD);
    let id = play.player(first);
    play.net.host.set_role(id, Role::Passenger);
    play.net.host.mute(id, true);
    let again = come_again(&mut play, first);
    let known = of(&play, again);
    assert_eq!((known.role, known.muted), (Role::Passenger, true));
    assert!(!known.permissions.has(Permission::Drive));
    assert_ne!(known.id, HOST);
    // it lasts through any number of times, and until the host says otherwise
    play.session(again).leave();
    play.run(0.5);
    let again = play.enter(1, LineQuality::GOOD);
    assert_eq!(of(&play, again).role, Role::Passenger);
    let id = play.player(again);
    play.net.host.set_role(id, Role::Driver);
    play.net.host.mute(id, false);
    play.session(again).leave();
    play.run(0.5);
    let again = play.enter(1, LineQuality::GOOD);
    let known = of(&play, again);
    assert_eq!((known.role, known.muted), (Role::Driver, false));
    assert!(known.permissions.has(Permission::Drive));
}

#[test]
fn what_was_given_to_somebody_doesnt_wait_for_them() {
    let mut play = Play::new(config(), trains(1, 1), 1);
    // who kept order is a player like the others when they come again
    let first = play.enter(1, LineQuality::GOOD);
    play.net.host.set_role(play.player(first), Role::Moderator);
    let again = come_again(&mut play, first);
    assert_eq!(of(&play, again).role, Role::Driver);
    // whoever is sent out has nothing beyond the others, and not what was taken from them
    let id = play.player(again);
    play.net.host.set_role(id, Role::Dispatcher);
    assert!(play.net.host.kick(id, "enough"));
    play.run(0.5);
    let again = play.enter(1, LineQuality::GOOD);
    let known = of(&play, again);
    assert_eq!(known.role, Role::Passenger);
    for permission in [Permission::Events, Permission::Drive] {
        assert!(!known.permissions.has(permission), "{permission:?}");
    }
    assert!(known.permissions.has(Permission::Chat));
}
