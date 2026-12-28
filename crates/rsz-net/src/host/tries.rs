// SPDX-License-Identifier: MPL-2.0
//! Who did wrong too often to be listened to, and whose password is looked at when.
//!
//! Somebody is known by their key and by their address. A new key is made in no time, so against trying passwords only the address
//! helps. Behind a relay there is none, and it is the way most players come at first. All of them share one limit then. It is no
//! lock: once it is used up, those who come wait in a row, and one password is looked at every [`Guesses::EVERY`]. So a stranger who
//! tries passwords has some 600 tries in an hour, all their connections together, and a friend waits but gets in. Only a flood of
//! connections pushes others out of the row before their turn: as many come through as is their share of those who come. Whoever is
//! reached straight meanwhile ([`HostSession::set_place`]) waits no longer: they are held to the limit of their address.

use super::*;

/// Counts what somebody did wrong lately, by who and by where they are.
#[derive(Default)]
pub(super) struct Tries {
    list: HashMap<[u8; 32], (u32, f64)>,
}

impl Tries {
    /// So many wrong things, and somebody isn't listened to for a while.
    pub const MOST: u32 = 5;
    /// Forgotten after this time, s.
    const KEPT: f64 = 600.0;
    const MOST_KNOWN: usize = 4096;

    fn keys(peer: &PeerAddress) -> impl Iterator<Item = [u8; 32]> {
        let place = peer.place.map(|place| {
            let mut key = [0; 32];
            key[..16].copy_from_slice(&place);
            key
        });
        [Some(peer.identity), place].into_iter().flatten()
    }

    pub fn are_too_many(&self, peer: &PeerAddress, now: f64) -> bool {
        Self::keys(peer).any(|key| {
            self.list
                .get(&key)
                .is_some_and(|(count, last)| *count >= Self::MOST && now - last < Self::KEPT)
        })
    }

    pub fn add(&mut self, peer: &PeerAddress, now: f64, count: u32) {
        self.list.retain(|_, (_, last)| now - *last < Self::KEPT);
        for key in Self::keys(peer) {
            // keys cost nothing: with a list full of them nobody else would be counted any more
            if self.list.len() >= Self::MOST_KNOWN && !self.list.contains_key(&key) {
                let last = |(key, (_, last)): (&[u8; 32], &(u32, f64))| (*last, *key);
                let oldest = self.list.iter().map(last);
                if let Some((_, oldest)) = oldest.min_by(|one, other| one.0.total_cmp(&other.0)) {
                    self.list.remove(&oldest);
                }
            }
            let entry = self.list.entry(key).or_insert((0, now));
            *entry = (entry.0.saturating_add(count), now);
        }
    }

    pub fn forget(&mut self, peer: &PeerAddress) {
        for key in Self::keys(peer) {
            self.list.remove(&key);
        }
    }
}

/// The wrong passwords of all whose address isn't known.
pub(super) struct Guesses {
    left: RateLimit,
    /// Keys of those who knew the password: they needn't wait for the guesses of others.
    knew: VecDeque<[u8; 32]>,
}

impl Default for Guesses {
    fn default() -> Self {
        Self {
            left: RateLimit::new(1.0 / Self::EVERY, Self::AT_ONCE),
            knew: VecDeque::new(),
        }
    }
}

impl Guesses {
    /// One wrong password in so long \[s\], beyond the first ones: 600 in an hour.
    const EVERY: f64 = 6.0;
    /// So many wrong ones may come before anybody waits: friends mistype too.
    const AT_ONCE: f64 = 10.0;
    /// So many wait at most. The last one of them has their turn after 144 s.
    const MOST_WAITING: usize = 24;
    const MOST_KNOWN: usize = 256;

    /// Whether a password may be looked at now.
    fn may(&mut self, now: f64) -> bool {
        self.left.left(now) >= 1.0
    }

    fn knew(&self, identity: &[u8; 32]) -> bool {
        self.knew.contains(identity)
    }

    fn was_right(&mut self, identity: [u8; 32]) {
        if !self.knew(&identity) {
            self.knew.push_back(identity);
            if self.knew.len() > Self::MOST_KNOWN {
                self.knew.pop_front();
            }
        }
    }

    /// The password is another one now.
    pub fn begin_anew(&mut self) {
        self.knew.clear();
    }
}

impl HostSession {
    /// Somebody new has said hello: their password is looked at, now or when it's their turn.
    pub(super) fn see_stranger(&mut self, conn: ConnId) {
        let Some(connection) = self.connections.get(&conn) else {
            return;
        };
        let peer = connection.peer;
        let has_none = connection
            .hello
            .as_ref()
            .is_none_or(|hello| hello.password.is_none());
        if self.config.password.is_some()
            && !has_none
            && peer.place.is_none()
            && !self.guesses.knew(&peer.identity)
            && !self.guesses.may(self.now)
        {
            return self.let_wait(conn);
        }
        self.judge(conn);
    }

    fn let_wait(&mut self, conn: ConnId) {
        let now = self.now;
        if let Some(connection) = self.connections.get_mut(&conn) {
            connection.stage = Stage::Queued;
            connection.since = now;
        }
        // so that they see that they were heard
        self.send(conn, HostMessage::Pending);
        if self.waiting().count() > Guesses::MOST_WAITING
            && let Some(oldest) = self.next_waiting()
        {
            self.refuse(oldest, Refusal::TooManyTries);
        }
    }

    fn waiting(&self) -> impl Iterator<Item = (ConnId, f64)> + '_ {
        let all = self.connections.iter();
        all.filter(|(_, one)| one.stage == Stage::Queued)
            .map(|(conn, one)| (*conn, one.since))
    }

    /// Who has waited for the longest.
    fn next_waiting(&self) -> Option<ConnId> {
        self.waiting()
            .min_by(|one, other| one.1.total_cmp(&other.1))
            .map(|(conn, _)| conn)
    }

    /// Looks at the passwords of those whose turn it is.
    pub(super) fn update_waiting(&mut self) {
        while let Some(next) = self.next_waiting() {
            if self.config.password.is_some() && !self.guesses.may(self.now) {
                return;
            }
            self.judge(next);
        }
    }

    /// Whether somebody knows the password. If so they are let in, or the host is asked.
    fn judge(&mut self, conn: ConnId) {
        let Some(connection) = self.connections.get(&conn) else {
            return;
        };
        let peer = connection.peer;
        if let Some(password) = &self.config.password {
            let Some(proof) = connection.hello.as_ref().and_then(|hello| hello.password) else {
                return self.refuse(conn, Refusal::PasswordNeeded);
            };
            let right = password_proof(password, &self.config.identity, &peer.identity);
            // compared in the same time whatever is in it
            if blake3::Hash::from(proof) != blake3::Hash::from(right) {
                self.strikes.add(&peer, self.now, 1);
                if peer.place.is_none() && !self.guesses.knew(&peer.identity) {
                    self.guesses.left.take(self.now, 1.0);
                }
                return self.refuse(conn, Refusal::PasswordWrong);
            }
            self.strikes.forget(&peer);
            self.guesses.was_right(peer.identity);
        }
        self.let_in_or_ask(conn);
    }

    /// Where somebody is who came through a relay, once a straight way to them was found: a hash of their address, as in
    /// [`PeerAddress::place`]. What they do wrong counts for the address from then on, and so does a ban.
    pub fn set_place(&mut self, conn: ConnId, place: [u8; 16]) {
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        if connection.peer.place.is_some() {
            return;
        }
        connection.peer.place = Some(place);
        let (peer, stage, player) = (connection.peer, connection.stage, connection.player);
        if let Some(member) = player.and_then(|player| self.member_mut(player)) {
            member.peer = Some(peer);
        }
        if stage != Stage::Queued {
            return;
        }
        if self.strikes.are_too_many(&peer, self.now) {
            self.refuse(conn, Refusal::TooManyTries);
        } else {
            self.judge(conn);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(number: u32, place: Option<[u8; 16]>) -> PeerAddress {
        let mut identity = [0; 32];
        identity[..4].copy_from_slice(&number.to_le_bytes());
        PeerAddress { identity, place }
    }

    /// Keys nobody needs again don't take the places of the addresses.
    #[test]
    fn a_heap_of_keys_hides_no_address() {
        let mut tries = Tries::default();
        for number in 0..Tries::MOST_KNOWN as u32 + 500 {
            tries.add(&peer(number, None), f64::from(number) * 0.001, 2);
        }
        assert_eq!(tries.list.len(), Tries::MOST_KNOWN);
        let place = Some([7; 16]);
        for number in 0..Tries::MOST {
            assert!(!tries.are_too_many(&peer(10_000 + number, place), 10.0));
            tries.add(&peer(10_000 + number, place), 10.0, 1);
        }
        assert!(tries.are_too_many(&peer(20_000, place), 10.0));
        assert_eq!(tries.list.len(), Tries::MOST_KNOWN);
        // it ends some time
        assert!(!tries.are_too_many(&peer(20_000, place), 10.0 + Tries::KEPT));
    }
}
