// SPDX-License-Identifier: MPL-2.0
//! Who stands at the door of a host: handshakes on their way, and connections which are agreed on and haven't said a word yet.
//!
//! There is only so much room, and nobody gets all of it: a school or a household shares an address, but a real player is through in
//! a moment, and whoever finds no room knocks again by themselves after a second.

use iroh::endpoint::IncomingAddr;
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Handshakes at the same time, and from how many on the address of who comes is checked first: then nobody can start one in the
/// name of somebody else.
const MOST_HANDSHAKES: usize = 32;
const EASY_HANDSHAKES: usize = 8;
/// Connections which are agreed on and say nothing.
const MOST_SILENT: usize = 32;

/// Where somebody comes from, as far as it can be told before they are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Origin {
    /// A hash of an address.
    Address([u8; 16]),
    /// Through a relay: all of them together, for there a new key is a new face.
    Relay,
}

impl Origin {
    pub fn of(address: &IncomingAddr) -> Self {
        match address {
            IncomingAddr::Ip(address) => Self::Address(hash_of(address.ip())),
            _ => Self::Relay,
        }
    }

    /// So much of the room is theirs at most: an address gets a quarter, and the relays half, or those who come straight had none.
    fn share(self, room: usize) -> usize {
        match self {
            Self::Address(_) => room / 4,
            Self::Relay => room / 2,
        }
    }
}

/// A hash of an address, not to be read by anybody. In IPv6 everybody has a whole network of addresses.
fn hash_of(address: IpAddr) -> [u8; 16] {
    let hash = match address.to_canonical() {
        IpAddr::V4(address) => blake3::hash(&address.octets()),
        IpAddr::V6(address) => blake3::hash(&address.octets()[..8]),
    };
    let mut short = [0; 16];
    short.copy_from_slice(&hash.as_bytes()[..16]);
    short
}

/// Where somebody is, for the bans of a short time and for wrong passwords. None for this computer: whoever is at it isn't kept out
/// because of another program here.
pub(super) fn place_of(address: IpAddr) -> Option<[u8; 16]> {
    (!address.to_canonical().is_loopback()).then(|| hash_of(address))
}

/// `C`: a connection.
struct Room<C> {
    shaking: HashMap<Origin, usize>,
    silent: VecDeque<(u64, Origin, C)>,
    next: u64,
}

impl<C> Room<C> {
    fn is_easy(&self) -> bool {
        self.shaking.values().sum::<usize>() < EASY_HANDSHAKES
    }

    /// Whether a handshake may begin. It counts from now on.
    fn knock(&mut self, origin: Origin) -> bool {
        let all: usize = self.shaking.values().sum();
        let own = self.shaking.get(&origin).copied().unwrap_or_default();
        let is_room = all < MOST_HANDSHAKES && own < origin.share(MOST_HANDSHAKES);
        if is_room {
            self.shaking.insert(origin, own + 1);
        }
        is_room
    }

    fn shaken(&mut self, origin: Origin) {
        if let Some(own) = self.shaking.get_mut(&origin) {
            *own -= 1;
            if *own == 0 {
                self.shaking.remove(&origin);
            }
        }
    }

    /// A connection which has yet to say something. Gives its number, and the one which has to go for it: the oldest from the same place
    /// if there are too many of them, or else the oldest of all.
    fn wait(&mut self, origin: Origin, connection: C) -> (u64, Option<C>) {
        let own = self.silent.iter().filter(|(_, from, _)| *from == origin).count();
        let place = if own >= origin.share(MOST_SILENT) {
            self.silent.iter().position(|(_, from, _)| *from == origin)
        } else {
            (self.silent.len() >= MOST_SILENT).then_some(0)
        };
        let gone = place.and_then(|place| self.silent.remove(place));
        self.next += 1;
        self.silent.push_back((self.next, origin, connection));
        (self.next, gone.map(|(.., connection)| connection))
    }

    fn spoke(&mut self, number: u64) {
        self.silent.retain(|(one, ..)| *one != number);
    }
}

/// The door of a host, for all who come at once.
pub(super) struct Door<C>(Arc<Mutex<Room<C>>>);

impl<C> Clone for Door<C> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<C> Default for Door<C> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Room {
            shaking: HashMap::new(),
            silent: VecDeque::new(),
            next: 0,
        })))
    }
}

impl<C> Door<C> {
    fn room(&self) -> MutexGuard<'_, Room<C>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// So few come that the address needn't be checked first.
    pub fn is_easy(&self) -> bool {
        self.room().is_easy()
    }

    /// Lets a handshake begin. None if there is no room for one from there.
    pub fn knock(&self, origin: Origin) -> Option<Handshake<C>> {
        // one which is made and dropped gives a place back, so it's made only if there was one
        let is_room = self.room().knock(origin);
        is_room.then(|| Handshake {
            door: self.clone(),
            origin,
        })
    }

    /// The connection is agreed on, and says nothing yet. The second is one to be closed for it.
    pub fn wait(&self, origin: Origin, connection: C) -> (Silent<C>, Option<C>) {
        let (number, gone) = self.room().wait(origin, connection);
        let door = self.clone();
        (Silent { door, number }, gone)
    }
}

/// A handshake on its way. Its place is free again when this is dropped.
pub(super) struct Handshake<C> {
    door: Door<C>,
    origin: Origin,
}

impl<C> Drop for Handshake<C> {
    fn drop(&mut self) {
        self.door.room().shaken(self.origin);
    }
}

/// A connection which hasn't said anything. Its place is free again when this is dropped.
pub(super) struct Silent<C> {
    door: Door<C>,
    number: u64,
}

impl<C> Drop for Silent<C> {
    fn drop(&mut self) {
        self.door.room().spoke(self.number);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Origin = Origin::Address([1; 16]);

    #[test]
    fn no_address_takes_all_the_room() {
        let door = Door::<u32>::default();
        let one: Vec<_> = std::iter::from_fn(|| door.knock(HOME)).collect();
        assert_eq!(one.len(), 8);
        assert!(!door.is_easy());
        let relayed: Vec<_> = std::iter::from_fn(|| door.knock(Origin::Relay)).collect();
        assert_eq!(relayed.len(), 16);
        // there is room for those who come from elsewhere
        let other = door.knock(Origin::Address([2; 16]));
        assert!(other.is_some());
        // a place is free as soon as the connection is agreed on: a class of 32 comes in bit by bit
        drop(one);
        assert!(door.knock(HOME).is_some());
        drop((relayed, other));
        assert!(door.is_easy() && door.room().shaking.is_empty());
        // ... and all together have an end too
        let all = (0..100).filter_map(|number| door.knock(Origin::Address([number; 16])));
        assert_eq!(all.collect::<Vec<_>>().len(), MOST_HANDSHAKES);
    }

    #[test]
    fn who_says_nothing_makes_room_for_the_next_from_there() {
        let door = Door::default();
        let friend = door.wait(Origin::Address([2; 16]), 1000);
        assert_eq!(friend.1, None);
        let mut kept = Vec::new();
        for number in 0..20_u32 {
            let (silent, gone) = door.wait(HOME, number);
            assert_eq!(gone, number.checked_sub(8));
            kept.push(silent);
        }
        // nobody else had to go for them
        assert!(door.room().silent.iter().any(|(.., one)| *one == 1000));
        drop(kept);
        assert_eq!(door.room().silent.len(), 1);
        // from everywhere at once: the oldest of all
        let kept: Vec<_> = (0..40)
            .map(|number| door.wait(Origin::Address([10 + number; 16]), u32::from(number)))
            .collect();
        assert_eq!(kept[30].1, None);
        assert_eq!((kept[31].1, kept[32].1), (Some(1000), Some(0)));
    }

    #[test]
    fn this_computer_is_no_place_and_a_network_is_one() {
        let place = |text: &str| place_of(text.parse().unwrap());
        assert_eq!(place("127.0.0.1"), None);
        assert_eq!(place("::1"), None);
        assert_eq!(place("::ffff:127.0.0.1"), None);
        assert_eq!(place("::ffff:10.1.2.3"), place("10.1.2.3"));
        assert_ne!(place("10.1.2.3"), place("10.1.2.4"));
        assert_eq!(place("2001:db8:1:2::1"), place("2001:db8:1:2:ffff::9"));
        assert_ne!(place("2001:db8:1:2::1"), place("2001:db8:1:3::1"));
    }
}
