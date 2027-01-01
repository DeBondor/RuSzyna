// SPDX-License-Identifier: MPL-2.0
//! What the two sides of a session have in common.

use crate::fleet::Fleet;
use crate::motion::{Playout, ShownTrain, ShownWalker, TrainBuffer, WalkerBuffer};
use crate::packet::{TrainMotion, WalkerMotion};
use rsz_core::glam::DVec3;
use rsz_core::{Frame, PlayerId, VehicleId, WalkerId};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A connection of the host, by a number of the transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnId(pub u64);

/// Who is at the other end of a connection, as the transport has proved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerAddress {
    /// The public key.
    pub identity: [u8; 32],
    /// A hash of the address on the internet, to keep somebody out for a while. None if it isn't known.
    pub place: Option<[u8; 16]>,
}

/// Why a connection is closed, as the transport tells it to the other side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// Somebody left on purpose.
    Goodbye,
    /// Turned away or sent out; the message before says why.
    Refused,
    /// What came can't have been meant.
    Misbehaviour,
    /// Nothing came for too long, or the line broke.
    Lost,
    /// The same player has come in by another connection, which has the place now.
    Replaced,
}

impl CloseReason {
    /// The number which goes over the line.
    pub fn code(self) -> u32 {
        match self {
            CloseReason::Goodbye => 1,
            CloseReason::Refused => 2,
            CloseReason::Misbehaviour => 3,
            CloseReason::Lost => 4,
            CloseReason::Replaced => 5,
        }
    }

    /// The reason by the number; one of a later version is a lost line.
    pub fn from_code(code: u64) -> Self {
        match code {
            1 => CloseReason::Goodbye,
            2 => CloseReason::Refused,
            3 => CloseReason::Misbehaviour,
            5 => CloseReason::Replaced,
            _ => CloseReason::Lost,
        }
    }
}

/// A datagram is this much earlier than the message before it at most, s.
const MOST_EARLY: f64 = 3.0;

/// The person of a player. Numbers above the largest player are of the host: people nobody plays.
pub fn walker_of(player: PlayerId) -> WalkerId {
    WalkerId(u32::from(player.0))
}

/// The player whose person this is, if it's one of a player.
pub fn player_of(walker: WalkerId) -> Option<PlayerId> {
    u16::try_from(walker.0).ok().map(PlayerId)
}

/// What waits for the game to take it. A game which doesn't (it loads a scenery) doesn't fill the memory with it: the oldest
/// goes.
#[derive(Debug)]
pub(crate) struct Inbox<T> {
    items: VecDeque<T>,
    most: usize,
    dropped: u64,
}

impl<T> Inbox<T> {
    pub fn new(most: usize) -> Self {
        Self {
            items: VecDeque::new(),
            most,
            dropped: 0,
        }
    }

    pub fn add(&mut self, item: T) {
        if self.items.len() >= self.most {
            self.items.pop_front();
            self.dropped += 1;
        }
        self.items.push_back(item);
    }

    pub fn take(&mut self) -> Option<T> {
        self.items.pop_front()
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

/// The trains and people of other machines, as they are to be shown on this one.
pub struct Replicas {
    trains: BTreeMap<VehicleId, TrainBuffer>,
    walkers: BTreeMap<WalkerId, WalkerBuffer>,
    playout: Playout,
    /// Shown at the present because a train of this machine is near.
    near: BTreeSet<VehicleId>,
    near_at: f64,
    /// The moment of the world the trains were shown at last, if the game chooses it.
    frame: Option<f64>,
}

/// Trains of others nearer than this to an own one are shown where they are now and not where they were: the two may meet, m.
const NEAR: f64 = 300.0;

impl Replicas {
    pub(crate) fn new(playout: Playout) -> Self {
        Self {
            trains: BTreeMap::new(),
            walkers: BTreeMap::new(),
            playout,
            near: BTreeSet::new(),
            near_at: f64::NEG_INFINITY,
            frame: None,
        }
    }

    /// `world`: the time of the world now.
    pub(crate) fn train_came(&mut self, motion: TrainMotion, world: f64) {
        let playout = self.playout;
        self.trains
            .entry(motion.train)
            .or_insert_with(|| TrainBuffer::new(playout))
            .add(motion, world);
    }

    /// `session`: the time of the session now, by which people go.
    pub(crate) fn walker_came(&mut self, motion: WalkerMotion, session: f64) {
        let playout = self.playout;
        self.walkers
            .entry(motion.walker)
            .or_insert_with(|| WalkerBuffer::new(playout))
            .add(motion, session);
    }

    /// Everything goes on to this moment of the world and of the session. Once a frame, before anything is shown.
    pub(crate) fn advance(&mut self, world: f64, session: f64) {
        if self.frame.is_none() {
            self.advance_trains(world);
        }
        for walker in self.walkers.values_mut() {
            walker.advance(session);
        }
    }

    fn advance_trains(&mut self, world: f64) {
        for train in self.trains.values_mut() {
            train.advance(world);
        }
    }

    /// The trains are shown as of this moment of the world, that of the frame which is about to be done, and from now on only this moves
    /// them on, not `update()`. The frames of a game are drawn as if they had come evenly, but they are done a few milliseconds sooner or
    /// later: a train shown as of the clock would be too far ahead in one and too far behind in the next, by 1 cm for each ms at 36 km/h.
    pub fn show_trains_at(&mut self, world: f64) {
        self.frame = Some(world);
        self.advance_trains(world);
    }

    pub(crate) fn forget_train(&mut self, train: VehicleId) {
        self.near.remove(&train);
        self.trains.remove(&train);
    }

    pub(crate) fn forget_walker(&mut self, walker: WalkerId) {
        self.walkers.remove(&walker);
    }

    /// Shows a train which was simulated here until now: it goes on from where it is without a leap, and only then falls
    /// behind by as much as the line needs.
    pub(crate) fn go_on_from(&mut self, motion: TrainMotion, world: f64) {
        let world = self.frame.unwrap_or(world);
        let mut buffer = TrainBuffer::new(Playout::Present);
        buffer.add(motion, world);
        buffer.advance(world);
        buffer.set_playout(self.playout);
        self.near.remove(&motion.train);
        self.trains.insert(motion.train, buffer);
    }

    /// Forgets what isn't there any more. A report which came a moment ago may be of something of which only the next message
    /// tells: datagrams overtake messages.
    pub(crate) fn follow(&mut self, fleet: &Fleet, world: f64, session: f64) {
        self.trains.retain(|train, buffer| {
            fleet.train_of(*train) == Some(*train)
                || buffer
                    .latest()
                    .is_some_and(|latest| latest.time > world - MOST_EARLY)
        });
        self.walkers.retain(
            |_, walker| match walker.latest().map(|latest| (latest.frame, latest.time)) {
                Some((Frame::Vehicle(vehicle), time)) => {
                    fleet.get(vehicle).is_some() || time > session - MOST_EARLY
                }
                _ => true,
            },
        );
    }

    /// How the train with this reference vehicle is to be shown. None if it's simulated here, or nothing is known of it.
    pub fn train(&self, train: VehicleId) -> Option<ShownTrain> {
        self.trains.get(&train)?.shown()
    }

    /// All the trains which are shown, by their reference vehicles.
    pub fn trains(&self) -> impl Iterator<Item = (VehicleId, ShownTrain)> + '_ {
        self.trains
            .iter()
            .filter_map(|(train, buffer)| Some((*train, buffer.shown()?)))
    }

    /// How a person is to be shown.
    pub fn walker(&self, walker: WalkerId) -> Option<ShownWalker> {
        self.walkers.get(&walker)?.shown()
    }

    /// All the people who are shown.
    pub fn walkers(&self) -> impl Iterator<Item = (WalkerId, ShownWalker)> + '_ {
        self.walkers
            .iter()
            .filter_map(|(walker, buffer)| Some((*walker, buffer.shown()?)))
    }

    /// Whether it's time for `see_near()`: some times in a second are enough.
    pub(crate) fn wants_to_see_near(&self, session: f64) -> bool {
        !self.trains.is_empty() && !(0.0..0.25).contains(&(session - self.near_at))
    }

    /// Shows the trains which are near one of this machine (`own`: their places and lengths) at the present, and the others as usual again.
    pub(crate) fn see_near(&mut self, own: &[(DVec3, f64)], fleet: &Fleet, session: f64) {
        self.near_at = session;
        for (train, buffer) in &mut self.trains {
            let Some(place) = buffer.latest().map(|latest| latest.position) else {
                continue;
            };
            let length = fleet.length(*train);
            let was_near = self.near.contains(train);
            // so that one at the edge doesn't change all the time
            let spare = if was_near { 1.5 * NEAR } else { NEAR };
            let is_near = own
                .iter()
                .any(|(there, other)| there.distance(place) < length + other + spare);
            if is_near && !was_near {
                buffer.set_playout(Playout::Present);
                self.near.insert(*train);
            } else if was_near && !is_near {
                buffer.set_playout(self.playout);
                self.near.remove(train);
            }
        }
        self.near.retain(|train| self.trains.contains_key(train));
    }

    /// Another way of showing a train. One which is near a train of this machine is shown at the present anyway.
    pub fn set_playout(&mut self, train: VehicleId, playout: Playout) {
        if let Some(buffer) = self.trains.get_mut(&train) {
            buffer.set_playout(playout);
        }
    }

    /// Whether the train was put somewhere at once since this was asked last: its sounds and its smoke begin anew.
    pub fn take_jump(&mut self, train: VehicleId) -> bool {
        self.trains.get_mut(&train).is_some_and(TrainBuffer::take_jump)
    }
}
