// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0, not in its repository yet): network/replica_stream.cpp (what is told how often)
//! What of the moving things goes to a machine, and when: by the time and not by the frames; what is near often, what is far
//! away seldom, what stands not at all; and less of it all when the line doesn't keep up.
//!
//! Snapshots may be lost. The other side tells which ones have come, and what was in a lost one and wasn't told anew since
//! goes out once more. So the last word on a thing always arrives, and nothing has to be repeated to make sure.

use crate::bounded::Bytes;
use crate::channel::{ChannelId, MAX_PIECE, Piece, piece_interval};
use crate::fleet::Fleet;
use crate::packet::{Ack, Levels, MAX_LEVELS, Record, SnapshotWriter, TrainMotion, WalkerMotion};
use crate::rate::RateLimit;
use rsz_core::glam::DVec3;
use rsz_core::{Frame, PlayerId, VehicleId, WalkerId};
use std::collections::{BTreeMap, VecDeque};

/// Two snapshots to a machine are at least this far apart, s.
const TICK: f64 = 0.05;
/// A train is told of as it starts and stops, and as its speed becomes another one than the others have it go on by [m/s].
const SOONEST: f64 = 0.045;
const SPEED_SLACK: f64 = 0.1;
/// That a train has stopped is told again after this time until the other side has it, s: nothing more comes of it, so there they would have it
/// roll on till the loss is noticed.
const STOPPED_AGAIN: f64 = 0.1;
/// With this much waiting on the ordered way everything goes half as often, with that much the levels stay away, bytes.
const SLOW_LINK: usize = 32 * 1024;
const CLOGGED_LINK: usize = 128 * 1024;
/// What a datagram takes on the line beside its contents (IP, UDP, QUIC), bytes.
pub const PACKET_OVERHEAD: usize = 50;
/// A snapshot is lost when so many after it have come.
const REORDERED: u32 = 3;
const MOST_FLIGHTS: usize = 256;
/// Snapshots sent at once at most.
const MOST_PACKETS: usize = 8;

struct TrainEntry {
    motion: TrainMotion,
    source: PlayerId,
    revision: u64,
}

struct LevelsEntry {
    time: f64,
    source: PlayerId,
    values: BTreeMap<u8, (i32, u64)>,
    revision: u64,
}

struct WalkerEntry {
    motion: WalkerMotion,
    source: PlayerId,
    revision: u64,
    stands: bool,
}

struct PieceEntry {
    piece: Piece,
    place: Option<DVec3>,
    /// 0 for one which has come from the host.
    revision: u64,
    /// Since when it isn't there any more, s of the session: the others have to hear of it.
    gone: Option<f64>,
}

/// So long it's told that a piece is gone, s.
const GONE_KEPT: f64 = 60.0;
/// The most pieces of all channels together.
const MOST_PIECES: usize = 20_000;

/// The newest of everything which moves, whoever told it. In order: what goes out in one packet with what may not depend on chance.
#[derive(Default)]
pub struct Board {
    trains: BTreeMap<VehicleId, TrainEntry>,
    levels: BTreeMap<VehicleId, LevelsEntry>,
    walkers: BTreeMap<WalkerId, WalkerEntry>,
    pieces: BTreeMap<(ChannelId, u32), PieceEntry>,
    /// Grows with every change.
    revision: u64,
}

impl Board {
    /// The newest place of a train. Older ones than what is known change nothing.
    pub fn set_train(&mut self, motion: TrainMotion, source: PlayerId) {
        let known = self.trains.get(&motion.train);
        if known.is_some_and(|known| known.source == source && motion.time <= known.motion.time) {
            return;
        }
        let same = known.is_some_and(|known| {
            known.source == source
                && TrainMotion {
                    time: known.motion.time,
                    ..motion
                } == known.motion
                && motion.speed == 0.0
        });
        if !same {
            self.revision += 1;
        }
        let revision = known
            .filter(|_| same)
            .map_or(self.revision, |known| known.revision);
        self.trains.insert(
            motion.train,
            TrainEntry {
                motion,
                source,
                revision,
            },
        );
    }

    /// Values of a vehicle. Those which aren't told stay as they are.
    pub fn set_levels(&mut self, vehicle: VehicleId, time: f64, values: &[(u8, i32)], source: PlayerId) {
        let entry = self.levels.entry(vehicle).or_insert(LevelsEntry {
            time,
            source,
            values: BTreeMap::new(),
            revision: 0,
        });
        if entry.source != source {
            // the machine which has the train now tells all of them anew
            entry.source = source;
            entry.time = time;
        }
        entry.time = entry.time.max(time);
        for (number, value) in values {
            if entry.values.len() >= MAX_LEVELS && !entry.values.contains_key(number) {
                continue;
            }
            if entry.values.get(number).is_none_or(|(known, _)| known != value) {
                self.revision += 1;
                entry.values.insert(*number, (*value, self.revision));
                entry.revision = self.revision;
            }
        }
    }

    /// The newest place of a person. Older ones than what is known change nothing.
    pub fn set_walker(&mut self, motion: WalkerMotion, source: PlayerId) {
        let known = self.walkers.get(&motion.walker);
        if known.is_some_and(|known| motion.time <= known.motion.time) {
            return;
        }
        let same = known.is_some_and(|known| {
            WalkerMotion {
                time: known.motion.time,
                ..motion
            } == known.motion
        });
        // told once more when they have stopped: the way they go is seen from two reports
        let stands = known.is_some_and(|known| known.stands) && same;
        if !stands {
            self.revision += 1;
        }
        let revision = known
            .filter(|_| stands)
            .map_or(self.revision, |known| known.revision);
        self.walkers.insert(
            motion.walker,
            WalkerEntry {
                motion,
                source,
                revision,
                stands: same,
            },
        );
    }

    /// The newest of something of a channel, on the machine which has it. None: it's gone. False if there are too many.
    pub(crate) fn show_piece(
        &mut self,
        channel: ChannelId,
        key: u32,
        place: Option<DVec3>,
        data: Option<Bytes<MAX_PIECE>>,
        now: f64,
    ) -> bool {
        let known = self.pieces.contains_key(&(channel, key));
        if !known && (data.is_none() || self.pieces.len() >= MOST_PIECES) {
            return data.is_none();
        }
        self.revision += 1;
        let entry = PieceEntry {
            gone: data.is_none().then_some(now),
            piece: Piece {
                channel,
                key,
                count: self.revision as u32,
                data,
            },
            place,
            revision: self.revision,
        };
        match self.pieces.get_mut(&(channel, key)) {
            Some(known) if known.piece.data == entry.piece.data => {
                known.place = place;
                return true;
            }
            Some(known) => *known = entry,
            None => {
                self.pieces.insert((channel, key), entry);
            }
        }
        true
    }

    /// Forgets the pieces which are gone, once everybody has heard of it.
    pub(crate) fn expire_pieces(&mut self, now: f64) {
        self.pieces
            .retain(|_, one| one.gone.is_none_or(|gone| now - gone < GONE_KEPT));
    }

    /// A piece has come from the host. False if a newer one is known.
    pub(crate) fn piece_came(&mut self, piece: Piece, now: f64) -> bool {
        let key = (piece.channel, piece.key);
        match self.pieces.get(&key) {
            Some(known) if piece.count.wrapping_sub(known.piece.count) as i32 <= 0 => return false,
            None if self.pieces.len() >= MOST_PIECES => return false,
            _ => {}
        }
        let entry = PieceEntry {
            gone: piece.data.is_none().then_some(now),
            piece,
            place: None,
            revision: 0,
        };
        self.pieces.insert(key, entry);
        true
    }

    /// The state of the world has all of them anew.
    pub(crate) fn forget_pieces(&mut self) {
        self.pieces.clear();
    }

    /// How a train moves as of the newest report.
    pub fn train(&self, train: VehicleId) -> Option<&TrainMotion> {
        self.trains.get(&train).map(|entry| &entry.motion)
    }

    /// The time of the newest report of a train, if it's by this player.
    pub(crate) fn told_by(&self, train: VehicleId, player: PlayerId) -> Option<f64> {
        self.trains
            .get(&train)
            .filter(|entry| entry.source == player)
            .map(|entry| entry.motion.time)
    }

    /// The newest reports of the trains which this player tells of.
    pub(crate) fn trains_of(&self, player: PlayerId) -> impl Iterator<Item = &TrainMotion> {
        self.trains
            .values()
            .filter(move |entry| entry.source == player)
            .map(|entry| &entry.motion)
    }

    /// Where a person is as of the newest report.
    pub fn walker(&self, walker: WalkerId) -> Option<&WalkerMotion> {
        self.walkers.get(&walker).map(|entry| &entry.motion)
    }

    /// The values of a vehicle which are known.
    pub fn levels(&self, vehicle: VehicleId) -> impl Iterator<Item = (u8, i32)> + '_ {
        self.levels
            .get(&vehicle)
            .into_iter()
            .flat_map(|entry| entry.values.iter().map(|(number, (value, _))| (*number, *value)))
    }

    /// The person isn't there any more.
    pub fn remove_walker(&mut self, walker: WalkerId) {
        self.walkers.remove(&walker);
    }

    /// Forgets the trains and vehicles which aren't there any more.
    pub fn follow(&mut self, fleet: &Fleet) {
        self.trains
            .retain(|train, _| fleet.train_of(*train) == Some(*train));
        self.levels.retain(|vehicle, _| fleet.get(*vehicle).is_some());
        self.walkers.retain(|_, entry| match entry.motion.frame {
            Frame::World => true,
            Frame::Vehicle(vehicle) => fleet.get(vehicle).is_some(),
        });
    }

    /// Where the train of a vehicle is, as far as it's known. The place is that of its reference vehicle.
    pub fn place_of_vehicle(&self, fleet: &Fleet, vehicle: VehicleId) -> Option<DVec3> {
        self.train(fleet.train_of(vehicle)?).map(|motion| motion.position)
    }

    /// Where a person is in the world; one aboard a train is where the train is.
    pub fn place_of_walker(&self, fleet: &Fleet, walker: WalkerId) -> Option<DVec3> {
        let motion = self.walker(walker)?;
        match motion.frame {
            Frame::World => Some(motion.position),
            Frame::Vehicle(vehicle) => self.place_of_vehicle(fleet, vehicle),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Train(VehicleId),
    Levels(VehicleId),
    Walker(WalkerId),
    Piece(ChannelId, u32),
}

#[derive(Default)]
struct Known {
    revision: u64,
    at: f64,
    /// A train which went and stands, and the other side may not have it yet.
    stopped: bool,
    motion: Option<TrainMotion>,
    levels: BTreeMap<u8, u64>,
}

struct Flight {
    number: u32,
    at: f64,
    /// What was in it, by the revision; of the levels each one by itself.
    things: Vec<(Key, u64)>,
    levels: Vec<(VehicleId, u8, u64)>,
}

struct Candidate {
    key: Key,
    priority: f64,
}

/// For whom, and how things are.
pub struct StreamRequest<'a> {
    pub now: f64,
    /// The times of the world and of the session, for the stamps.
    pub world: f64,
    pub session: f64,
    /// What comes from this player isn't told to them.
    pub peer: PlayerId,
    /// What the player looks from. None: everything counts as near.
    pub points: &'a [DVec3],
    /// Bytes which wait on the ordered way.
    pub backlog: usize,
    pub round_trip: f64,
    /// Bytes in a second at most.
    pub limit: f64,
    /// What hasn't changed is told again after this time, s. Mostly nobody needs it.
    pub refresh: f64,
}

/// What one machine has been told.
pub struct PeerStream {
    known: BTreeMap<Key, Known>,
    flights: VecDeque<Flight>,
    number: u32,
    budget: RateLimit,
    next: f64,
    /// Less than 1 while snapshots are being lost.
    scale: f64,
    counted_since: f64,
    came: u32,
    lost: u32,
    total_lost: u64,
}

impl Default for PeerStream {
    fn default() -> Self {
        Self {
            known: BTreeMap::new(),
            flights: VecDeque::new(),
            number: 0,
            budget: RateLimit::new(0.0, 4096.0),
            next: f64::NEG_INFINITY,
            scale: 1.0,
            counted_since: 0.0,
            came: 0,
            lost: 0,
            total_lost: 0,
        }
    }
}

/// How often a train is told of by the distance, s: where it is, and its levels.
fn train_intervals(distance: f64) -> (f64, f64) {
    match distance {
        d if d <= 1000.0 => (0.1, 0.1),
        d if d <= 3000.0 => (0.25, 0.5),
        _ => (0.5, 3.0),
    }
}

fn walker_interval(distance: f64) -> f64 {
    match distance {
        d if d <= 100.0 => 0.05,
        d if d <= 500.0 => 0.2,
        d if d <= 1500.0 => 1.0,
        _ => 5.0,
    }
}

impl PeerStream {
    /// The snapshots which are due, each one the contents of a datagram. Mostly none.
    pub fn take(&mut self, request: &StreamRequest, board: &Board, fleet: &Fleet) -> Vec<Vec<u8>> {
        let now = request.now;
        if now < self.next {
            return Vec::new();
        }
        self.next = (self.next + TICK).max(now + 0.5 * TICK);
        self.give_up_late(now, request.round_trip);
        self.adapt(now);
        let rate = (request.limit * self.scale).max(1024.0);
        self.budget.set(rate, (0.5 * rate).max(2048.0));
        if self.budget.left(now) <= 0.0 {
            return Vec::new();
        }
        let mut candidates = self.candidates(request, board, fleet);
        candidates.sort_by(|a, b| b.priority.total_cmp(&a.priority));
        let mut packets = Vec::new();
        let mut waiting = candidates.into_iter().peekable();
        while waiting.peek().is_some() && packets.len() < MOST_PACKETS && self.budget.left(now) > 0.0 {
            self.number = self.number.wrapping_add(1);
            let mut writer = SnapshotWriter::new(self.number, request.world, request.session);
            let mut flight = Flight {
                number: self.number,
                at: now,
                things: Vec::new(),
                levels: Vec::new(),
            };
            self.budget.spend(PACKET_OVERHEAD as f64);
            while let Some(candidate) = waiting.peek() {
                if self.budget.left(now) <= 0.0 {
                    break;
                }
                match self.write(candidate.key, now, board, &mut writer, &mut flight) {
                    Some(size) => {
                        self.budget.spend(size as f64);
                        waiting.next();
                    }
                    None => break,
                }
            }
            if writer.is_empty() {
                break;
            }
            packets.push(writer.finish());
            self.flights.push_back(flight);
        }
        while self.flights.len() > MOST_FLIGHTS {
            self.lose_first();
        }
        packets
    }

    fn candidates(&mut self, request: &StreamRequest, board: &Board, fleet: &Fleet) -> Vec<Candidate> {
        let now = request.now;
        let slower = if request.backlog > SLOW_LINK { 2.0 } else { 1.0 };
        let nearest = |place: DVec3, reach: f64| {
            request
                .points
                .iter()
                .map(|point| (point.distance(place) - reach).max(0.0))
                .min_by(f64::total_cmp)
                .unwrap_or(0.0)
        };
        let mut found = Vec::new();
        // half a tick early rather than half a tick late: the ticks don't fall on the intervals
        let mut consider = |key: Key,
                            known: Option<&Known>,
                            revision: u64,
                            interval: f64,
                            early: bool,
                            again: f64,
                            distance: f64| {
            let near = 1000.0 / (1000.0 + distance);
            let priority = match known {
                // never told, or lost: at once, the near ones before the others
                None => 100.0 * near,
                Some(known) if known.revision == 0 => 10.0 * near,
                Some(known) if known.revision >= revision && now - known.at < again => return,
                Some(known) if known.revision >= revision => near,
                Some(known) => {
                    let interval = if early { SOONEST } else { interval } * slower;
                    let passed = now - known.at;
                    if passed < interval - 0.5 * TICK {
                        return;
                    }
                    passed / interval * near
                }
            };
            found.push(Candidate { key, priority });
        };
        let mut distances = BTreeMap::new();
        for (train, entry) in &board.trains {
            // the train may lie to either side of its reference vehicle
            let distance = nearest(entry.motion.position, fleet.length(*train));
            distances.insert(*train, distance);
            if entry.source == request.peer {
                continue;
            }
            let key = Key::Train(*train);
            let known = self.known.get(&key);
            let early = known.and_then(|known| known.motion).is_some_and(|told| {
                let goes = told.speed + told.acceleration * (entry.motion.time - told.time);
                (goes - entry.motion.speed).abs() > SPEED_SLACK && distance <= 1000.0
                    || (told.speed == 0.0) != (entry.motion.speed == 0.0)
                    || told.run != entry.motion.run
            });
            let has_stopped = known.is_some_and(|known| known.stopped);
            let again = if has_stopped {
                STOPPED_AGAIN - 0.5 * TICK
            } else {
                request.refresh
            };
            consider(
                key,
                known,
                entry.revision,
                train_intervals(distance).0,
                early,
                again,
                distance,
            );
        }
        if request.backlog <= CLOGGED_LINK {
            for (vehicle, entry) in &board.levels {
                if entry.source == request.peer {
                    continue;
                }
                let distance = fleet
                    .train_of(*vehicle)
                    .and_then(|train| distances.get(&train))
                    .copied()
                    .unwrap_or(f64::from(u16::MAX));
                let key = Key::Levels(*vehicle);
                consider(
                    key,
                    self.known.get(&key),
                    entry.revision,
                    train_intervals(distance).1,
                    false,
                    request.refresh,
                    distance,
                );
            }
        }
        for (walker, entry) in &board.walkers {
            if entry.source == request.peer {
                continue;
            }
            let distance = match entry.motion.frame {
                Frame::World => nearest(entry.motion.position, 0.0),
                Frame::Vehicle(vehicle) => fleet
                    .train_of(vehicle)
                    .and_then(|train| distances.get(&train))
                    .copied()
                    .unwrap_or(0.0),
            };
            let key = Key::Walker(*walker);
            consider(
                key,
                self.known.get(&key),
                entry.revision,
                walker_interval(distance),
                false,
                request.refresh,
                distance,
            );
        }
        for ((channel, number), entry) in &board.pieces {
            // one which came from the host isn't told back to it
            if entry.revision == 0 {
                continue;
            }
            let key = Key::Piece(*channel, *number);
            let known = self.known.get(&key);
            // of one which is gone nobody has to hear who has never heard of it
            if known.is_none() && entry.gone.is_some() {
                continue;
            }
            let distance = entry.place.map_or(0.0, |place| nearest(place, 0.0));
            let interval = piece_interval(entry.place, distance);
            let refresh = request.refresh;
            consider(key, known, entry.revision, interval, false, refresh, distance);
        }
        let all = distances.len() + board.levels.len() + board.walkers.len() + board.pieces.len();
        if self.known.len() > 2 * all + 64 {
            self.known.retain(|key, _| match key {
                Key::Train(train) => board.trains.contains_key(train),
                Key::Levels(vehicle) => board.levels.contains_key(vehicle),
                Key::Walker(walker) => board.walkers.contains_key(walker),
                Key::Piece(channel, number) => board.pieces.contains_key(&(*channel, *number)),
            });
        }
        found
    }

    /// Returns none if it doesn't fit into this packet.
    fn write(
        &mut self,
        key: Key,
        now: f64,
        board: &Board,
        writer: &mut SnapshotWriter,
        flight: &mut Flight,
    ) -> Option<usize> {
        let (record, revision, motion) = match key {
            Key::Train(train) => {
                let entry = board.trains.get(&train)?;
                (Record::Train(entry.motion), entry.revision, Some(entry.motion))
            }
            Key::Walker(walker) => {
                let entry = board.walkers.get(&walker)?;
                (Record::Walker(entry.motion), entry.revision, None)
            }
            Key::Piece(channel, number) => {
                let entry = board.pieces.get(&(channel, number))?;
                (Record::Piece(entry.piece.clone()), entry.revision, None)
            }
            Key::Levels(vehicle) => {
                let entry = board.levels.get(&vehicle)?;
                let told = self.known.get(&key).map(|known| &known.levels);
                let mut changed: Vec<_> = entry
                    .values
                    .iter()
                    .filter(|(number, (_, revision))| {
                        told.and_then(|told| told.get(number))
                            .is_none_or(|told| told < revision)
                    })
                    .collect();
                if changed.is_empty() {
                    // all of it once more
                    changed = entry.values.iter().collect();
                }
                let values = changed
                    .iter()
                    .map(|(number, (value, _))| (**number, *value))
                    .collect();
                let levels = Levels {
                    vehicle,
                    time: entry.time,
                    values: crate::bounded::List::first(values),
                };
                let size = writer.add(&Record::Levels(levels))?;
                let known = self.known.entry(key).or_default();
                for (number, (_, revision)) in changed {
                    known.levels.insert(*number, *revision);
                    flight.levels.push((vehicle, *number, *revision));
                }
                known.revision = entry.revision;
                known.at = now;
                return Some(size);
            }
        };
        let size = writer.add(&record)?;
        let known = self.known.entry(key).or_default();
        known.revision = revision;
        known.at = now;
        let went = known.motion.is_some_and(|told| told.speed != 0.0);
        known.stopped = (known.stopped || went) && motion.is_some_and(|motion| motion.speed == 0.0);
        known.motion = motion;
        flight.things.push((key, revision));
        Some(size)
    }

    /// The other side says what has come.
    pub fn acknowledge(&mut self, ack: &Ack) {
        // one which wasn't sent
        if ack.newest > self.number {
            return;
        }
        let mut kept = VecDeque::new();
        while let Some(flight) = self.flights.pop_front() {
            if flight.number > ack.newest {
                kept.push_back(flight);
                continue;
            }
            let before = ack.newest - flight.number;
            if before == 0 || (before <= 64 && ack.mask & 1 << (before - 1) != 0) {
                self.came += 1;
                for (key, revision) in &flight.things {
                    if let Some(known) = self.known.get_mut(key) {
                        known.stopped &= known.revision != *revision;
                    }
                }
            } else if before > REORDERED {
                self.lose(&flight);
            } else {
                kept.push_back(flight);
            }
        }
        self.flights = kept;
    }

    fn lose_first(&mut self) {
        if let Some(flight) = self.flights.pop_front() {
            self.lose(&flight);
        }
    }

    /// What was in it goes out again, unless something newer of it has gone since.
    fn lose(&mut self, flight: &Flight) {
        self.lost += 1;
        self.total_lost += 1;
        for (key, revision) in &flight.things {
            if let Some(known) = self
                .known
                .get_mut(key)
                .filter(|known| known.revision == *revision)
            {
                known.revision = 0;
            }
        }
        for (vehicle, number, revision) in &flight.levels {
            if let Some(known) = self.known.get_mut(&Key::Levels(*vehicle))
                && known.levels.get(number) == Some(revision)
            {
                known.levels.remove(number);
                known.revision = 0;
            }
        }
    }

    fn give_up_late(&mut self, now: f64, round_trip: f64) {
        let longest = (4.0 * round_trip).clamp(1.0, 5.0);
        while self.flights.front().is_some_and(|first| now - first.at > longest) {
            self.lose_first();
        }
    }

    /// Less when snapshots are lost, and slowly more again.
    fn adapt(&mut self, now: f64) {
        if now - self.counted_since < 1.0 {
            return;
        }
        let all = self.came + self.lost;
        if all >= 5 && f64::from(self.lost) > 0.1 * f64::from(all) {
            self.scale = (self.scale * 0.8).max(0.25);
        } else {
            self.scale = (self.scale + 0.05).min(1.0);
        }
        (self.came, self.lost, self.counted_since) = (0, 0, now);
    }

    /// How many snapshots were lost on the way so far.
    pub fn lost(&self) -> u64 {
        self.total_lost
    }
}

/// Which snapshots have come.
#[derive(Debug, Default)]
pub struct AckKeeper {
    newest: Option<u32>,
    mask: u64,
    untold: bool,
}

impl AckKeeper {
    /// A snapshot came. False if it's an old one or came before.
    pub fn came(&mut self, number: u32) -> bool {
        let Some(newest) = self.newest else {
            self.newest = Some(number);
            self.untold = true;
            return true;
        };
        if number > newest {
            let ahead = number - newest;
            // the newest one so far becomes a bit of the mask
            self.mask = match ahead {
                1..=63 => self.mask << ahead | 1 << (ahead - 1),
                64 => 1 << 63,
                _ => 0,
            };
            self.newest = Some(number);
        } else {
            let before = newest - number;
            if before == 0 || before > 64 || self.mask & 1 << (before - 1) != 0 {
                return false;
            }
            self.mask |= 1 << (before - 1);
        }
        self.untold = true;
        true
    }

    /// What to tell the sender, if anything new has come since the last time.
    pub fn take(&mut self, view: Option<[i32; 3]>) -> Option<Ack> {
        if !std::mem::take(&mut self.untold) {
            return None;
        }
        Some(Ack {
            newest: self.newest?,
            mask: self.mask,
            view,
        })
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
