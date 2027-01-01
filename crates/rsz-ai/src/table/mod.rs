// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Driver.h (TSpeedPos, SpeedPointFlag), vehicle/ai/speedpos.cpp, vehicle/ai/speedtable.cpp (TablePurger, TableSort)
//! The speed table: what lies along the way of the train, each thing with its distance from the head and the speed it asks for.
//!
//! - this module has the table and its places,
//! - [`scan`] fills it, going along the tracks from the rear of the train on,
//! - [`update`] reads from it how fast to go and where to stop,
//! - [`stops`] is for the stop points and the timetable,
//! - [`signs`] for the signals and the other signs,
//! - [`limits`] keeps the limits at a point (`PointVelocity`) past the sign which gave them.

pub mod limits;
pub mod scan;
pub mod signs;
pub mod stops;
#[cfg(test)]
mod tests;
pub mod update;
mod watch;

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_scenery::{TrackKind, Way};
use rsz_track::{Network, Over};
use serde::{Deserialize, Serialize};

use crate::command::{Reading, SignKind};
use crate::orders::Orders;
use crate::road_turn::{self, Corner};
use crate::scene::SignId;
use crate::signal_passing;
use crate::signal_scope::SpeedEnd;

/// What a place of the table is, and what became of it (`SpeedPointFlag`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PointFlags(pub u32);

macro_rules! flags {
    ($($(#[$doc:meta])* $name:ident = $value:literal,)*) => {
        impl PointFlags {
            $($(#[$doc])* pub const $name: Self = Self($value);)*
        }
    };
}

flags! {
    /// Nothing.
    NONE = 0x0,
    /// It counts.
    ENABLED = 0x1,
    /// A track.
    TRACK = 0x2,
    /// Gone along from its end to its start.
    REVERSE = 0x4,
    /// A switch, a crossing or a turntable.
    SWITCH = 0x8,
    /// Which way the switch was set.
    SWITCH_STATE = 0x10,
    /// The head is past it.
    ELAPSED = 0x20,
    /// The tracks end here.
    TRACK_END = 0x40,
    /// A curve, or the track after one: it is there for the distances.
    CURVE = 0x80,
    /// An event.
    EVENT = 0x100,
    /// A signal for shunting.
    SHUNT_SIGNAL = 0x200,
    /// A stop point (W4).
    PASSENGER_STOP = 0x400,
    /// A signal of the automatic block at stop: it may be passed after a stop.
    AUTOMATIC_BLOCK_STOP = 0x800,
    /// The end of the station for shunting (W5).
    OUTSIDE_STATION = 0x2000,
    /// A signal for trains.
    SIGNAL = 0x4000,
    /// The speed of the line from here on (W27).
    ROAD_SPEED = 0x8000,
    /// A limit for a stretch (W9).
    SECTION_SPEED = 0x20000,
    /// It tells of a limit ahead.
    PROXIMITY_SPEED = 0x40000,
    /// A limit for the head at a point some way past the sign.
    POINT_SPEED = 0x80000,
    /// A sign of [`PointFlags::ROAD_SPEED`] the head has passed, kept till the rear is past it.
    ROAD_SPEED_HELD = 0x100000,
    /// The end of the area of the signal passed last.
    AREA_END = 0x200000,
    /// A switch the head was past as it passed the last signal: one of the signal before.
    SWITCH_BEFORE_SIGNAL = 0x400000,
}

impl PointFlags {
    /// These and the others.
    pub const fn with(self, others: Self) -> Self {
        Self(self.0 | others.0)
    }

    /// These but for the others.
    pub const fn without(self, others: Self) -> Self {
        Self(self.0 & !others.0)
    }

    /// Whether all the others are among these.
    pub const fn has(self, others: Self) -> bool {
        self.0 & others.0 == others.0
    }

    /// Whether any of the others is among these.
    pub const fn any(self, others: Self) -> bool {
        self.0 & others.0 != 0
    }

    /// These with the other ones if so, without them if not.
    fn set(&mut self, others: Self, on: bool) {
        *self = if on {
            self.with(others)
        } else {
            self.without(others)
        };
    }
}

/// What a place of the table is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    /// A track.
    Track(TrackId),
    /// An event which is read ahead.
    Event(SignId),
}

/// A place of the table (`TSpeedPos`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeedPoint {
    /// What it is of. None: the way ended in nothing before any track.
    pub source: Option<Source>,
    /// How far ahead of the head it is \[m\], under 0 behind it; of a track, its nearer end.
    pub distance: f64,
    /// The speed from here on \[km/h\], -1 for any.
    pub velocity: f64,
    /// How long a limit for a stretch is \[m\]; 0 no more than the point, under 0 up to the next one.
    pub section: f64,
    /// How far past the sign the point of a limit is \[m\]; of the end of the rails, the length of the last track.
    pub beyond: f64,
    /// What it is.
    pub flags: PointFlags,
    /// The way over a crossing of roads, by its number in the original: from 1, negative against its direction. 0 for none.
    pub route: i8,
    /// How far before the board the head of the train is to stop \[m\]; none, not reckoned yet.
    pub moved: Option<f64>,
    /// The head had it ahead once: only so it can be passed.
    pub seen_ahead: bool,
    /// The speed the computer keeps to on the curve of a track without a limit \[km/h\], -1 none.
    pub curve_limit: f64,
    /// Where the speed a signal gives ends.
    pub speed_end: SpeedEnd,
    /// Where it is.
    pub position: DVec3,
}

impl Default for SpeedPoint {
    fn default() -> Self {
        Self {
            source: None,
            distance: 0.0,
            velocity: -1.0,
            section: 0.0,
            beyond: 0.0,
            flags: PointFlags::NONE,
            route: 0,
            moved: None,
            seen_ahead: false,
            curve_limit: -1.0,
            speed_end: SpeedEnd::Unknown,
            position: DVec3::ZERO,
        }
    }
}

impl SpeedPoint {
    /// The track it is of.
    pub fn track(&self) -> Option<TrackId> {
        match self.source {
            Some(Source::Track(track)) => Some(track),
            _ => None,
        }
    }

    /// The event it is of.
    pub fn event(&self) -> Option<SignId> {
        match self.source {
            Some(Source::Event(event)) => Some(event),
            _ => None,
        }
    }

    /// It is the end of the rails, a place of its own past that of the last track (`IsTrackEnd`).
    pub fn is_rails_end(&self) -> bool {
        self.flags.any(PointFlags::TRACK_END) && !self.flags.any(PointFlags::TRACK)
    }

    /// It doesn't count any more, but stays where it is (`ResetFlags`).
    pub fn drop_flags(&mut self) {
        self.flags = PointFlags::NONE;
        self.route = 0;
    }

    /// Nothing is left of it (`Clear`).
    pub fn clear(&mut self) {
        let event = self.event().map(Source::Event);
        *self = Self {
            source: event,
            moved: self.moved,
            ..Self::default()
        };
    }

    /// It is so much nearer (`UpdateDistance`).
    pub fn come_nearer(&mut self, distance: f64) {
        self.distance -= distance;
    }

    /// Takes what its event says now (`CommandCheck`).
    pub fn read(&mut self, reading: &Reading) {
        use PointFlags as F;
        let [first, second] = reading.values;
        // the point of a limit is taken anew from the command of now
        self.flags = self.flags.without(F::POINT_SPEED);
        self.beyond = 0.0;
        self.speed_end = reading.speed_end;
        let not_a_stop = F::SHUNT_SIGNAL
            .with(F::PASSENGER_STOP)
            .with(F::AUTOMATIC_BLOCK_STOP);
        match reading.kind {
            SignKind::ShuntVelocity => {
                self.velocity = first;
                self.flags = self.flags.with(F::SHUNT_SIGNAL);
            }
            SignKind::SetVelocity => {
                self.velocity = first;
                self.flags = self.flags.without(not_a_stop).with(F::SIGNAL);
                if first == 0.0 && second != 0.0 {
                    // the stop of the automatic block: after it the train may go on at the second speed
                    self.velocity = second;
                    self.flags = self.flags.with(F::AUTOMATIC_BLOCK_STOP);
                }
            }
            SignKind::SectionVelocity => {
                self.velocity = first;
                self.section = second;
                self.flags = self.flags.with(F::SECTION_SPEED);
            }
            SignKind::RoadVelocity => {
                self.velocity = first;
                self.flags = self.flags.with(F::ROAD_SPEED);
            }
            SignKind::PassengerStopPoint => {
                // whether it is for this train is up to the timetable, which isn't known here
                self.velocity = 0.0;
                self.flags = self.flags.with(F::PASSENGER_STOP);
            }
            SignKind::SetProximityVelocity => {
                self.velocity = -1.0;
                self.flags = self.flags.with(F::PROXIMITY_SPEED);
            }
            SignKind::PointVelocity => {
                self.velocity = first;
                self.beyond = second.max(0.0);
                // not a signal, even if the cell was one before
                self.flags = self
                    .flags
                    .without(not_a_stop.with(F::SIGNAL))
                    .with(F::POINT_SPEED);
            }
            SignKind::OutsideStation => {
                self.velocity = -1.0;
                self.flags = self.flags.with(F::OUTSIDE_STATION);
            }
            SignKind::EmergencyBrake | SignKind::Magnet => self.velocity = -1.0,
            SignKind::SignalAreaEnd => {
                self.velocity = -1.0;
                self.flags = self.flags.with(F::AREA_END);
            }
            SignKind::ChangeDirection | SignKind::Unknown => {
                // the train stops before any other command, and takes it there
                self.velocity = 0.0;
                self.flags = self.flags.without(not_a_stop);
            }
        }
    }

    /// Makes it the place of an event so far ahead (`Set`). `length` is that of the train, `standing`: it stands. Returns true
    /// for one which stops who has these orders: there is no need to look farther.
    pub fn of_event(
        event: SignId,
        reading: &Reading,
        distance: f64,
        length: f64,
        orders: Orders,
        standing: bool,
    ) -> (Self, bool) {
        use PointFlags as F;
        let mut point = Self {
            source: Some(Source::Event(event)),
            distance,
            seen_ahead: signal_passing::seen_ahead_when_found(distance, standing),
            flags: F::EVENT,
            position: reading.position,
            ..Self::default()
        };
        // what is behind the train doesn't count, but for the stop points, which a timetable just given may ask for
        if distance + length < 0.0 && reading.kind != SignKind::PassengerStopPoint {
            return (point, false);
        }
        point.flags = point.flags.with(F::ENABLED);
        point.read(reading);
        let stops = if !orders.any(Orders::TRAIN) {
            (point.flags.any(F::SIGNAL.with(F::SHUNT_SIGNAL)) && point.velocity == 0.0)
                || point.flags.any(F::OUTSIDE_STATION)
        } else {
            orders.any(Orders::OBEY_TRAIN) && point.flags.any(F::SIGNAL) && point.velocity == 0.0
        };
        (point, stops)
    }

    /// Makes it the place of a track so far ahead (`Set`).
    pub fn of_track(network: &Network, track: Option<TrackId>, distance: f64, flags: PointFlags) -> Self {
        use PointFlags as F;
        let mut point = Self {
            distance,
            ..Self::default()
        };
        let Some((id, owner)) = track.and_then(|id| Some((id, network.track(id)?))) else {
            return point;
        };
        point.source = Some(Source::Track(id));
        point.flags = flags.with(F::TRACK);
        if owner.kind != TrackKind::Plain {
            point.flags = point.flags.with(F::SWITCH);
            point.flags.set(F::SWITCH_STATE, network.state(id).set & 1 != 0);
        }
        point.velocity = network.velocity(id);
        if point.flags.any(F::TRACK_END) {
            // a car slows down at the end of its road. The rails end with a place of their own, [`SpeedPoint::rails_end`]
            point.velocity = 20.0;
        }
        let path = owner.path(network.state(id).set & 1);
        point.position = path.end(usize::from(flags.any(F::REVERSE)));
        point
    }

    /// Makes it the end of the rails past their last track, which is so far ahead (`SetTrackEnd`). REF took the last track for it,
    /// whose own speed was lost by that (pull request 1376).
    pub fn rails_end(network: &Network, last: TrackId, distance: f64, reverse: bool) -> Self {
        use PointFlags as F;
        let mut point = Self {
            source: Some(Source::Track(last)),
            // that of the last track, for the search goes on from there: a turntable may join the end
            distance,
            velocity: 0.0,
            flags: F::ENABLED.with(F::TRACK_END),
            ..Self::default()
        };
        point.flags.set(F::REVERSE, reverse);
        if let Some(track) = network.track(last) {
            let path = track.path(network.state(last).set & 1);
            point.beyond = path.length();
            point.position = path.end(usize::from(!reverse));
        }
        point
    }

    /// The speed the computer keeps to on the curve of a track which has no limit \[km/h\], under 0 for none (`LimitCurve`).
    pub fn limit_curve(&mut self, limit: f64) {
        self.curve_limit = limit;
        // a place which only marks how far the search came isn't driven by
        if self.flags.has(PointFlags::ENABLED) && self.velocity < 0.0 && limit >= 0.0 {
            self.velocity = limit;
        }
    }

    /// Looks at it again (`Update`). Returns true when a switch not yet passed was thrown: the way has to be searched from it
    /// again.
    pub fn update(&mut self, network: &Network, read: impl FnOnce(SignId) -> Option<Reading>) -> bool {
        use PointFlags as F;
        if self.distance < 0.0 {
            self.flags = self.flags.with(F::ELAPSED);
        }
        self.seen_ahead = signal_passing::seen_ahead_on_update(self.distance, self.seen_ahead);
        if self.flags.any(F::TRACK) {
            return self.update_track(network);
        }
        // a signal passed needn't be read any more, but the one overrun at stop does: it may let the train go
        if self.flags.any(F::EVENT)
            && (!self.flags.any(F::ELAPSED) || self.velocity == 0.0)
            && let Some(reading) = self.event().and_then(read)
        {
            self.read(&reading);
        }
        false
    }

    fn update_track(&mut self, network: &Network) -> bool {
        use PointFlags as F;
        let Some((id, track)) = self.track().and_then(|id| Some((id, network.track(id)?))) else {
            return false;
        };
        self.velocity = network.velocity(id);
        if self.velocity < 0.0 && self.curve_limit >= 0.0 {
            self.velocity = self.curve_limit;
        }
        if track.way == Way::Rail {
            let set = network.state(id).set & 1 != 0;
            if self.flags.any(F::SWITCH) && set != self.flags.any(F::SWITCH_STATE) {
                self.flags.set(F::SWITCH_STATE, set);
                return !self.flags.any(F::ELAPSED);
            }
        } else if let Some(over) = Over::from_number(self.route) {
            // slower round a corner, by its radius; the turn never lifts a limit, where REF took 30 km/h for every one (pull
            // request 1254). The ways straight on against their direction count as corners too
            self.velocity = road_turn::limit(self.velocity, self.route, Corner::of(track.path(over.path)));
        }
        false
    }

    /// Whether it is a signal for who has these orders (`IsProperSemaphor`).
    pub fn is_signal_for(&self, orders: Orders) -> bool {
        use PointFlags as F;
        if orders.any(Orders::TRAIN) {
            orders.any(Orders::OBEY_TRAIN) && self.flags.any(F::SIGNAL)
        } else {
            self.flags
                .any(F::SIGNAL.with(F::SHUNT_SIGNAL).with(F::OUTSIDE_STATION))
        }
    }

    /// It isn't needed any more: it doesn't count, or is a curve left behind which limited nothing.
    fn is_expendable(&self) -> bool {
        use PointFlags as F;
        let passed_curve = F::ELAPSED.with(F::TRACK).with(F::CURVE);
        !self.flags.any(F::ENABLED)
            || (self.flags.0 & passed_curve.with(F::SWITCH).0 == passed_curve.0 && self.velocity < 0.0)
    }
}

/// The table, and how far the search for its places came.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeedTable {
    /// The places from the rear on. The last one is the track the search stopped at.
    pub points: Vec<SpeedPoint>,
    /// The plain tracks left out of it, which an event may close.
    pub(crate) watched: Vec<watch::Watched>,
    /// The way it was filled, by the ends of the driver's vehicle, 0 to be filled anew (`iTableDirection`).
    pub direction: i8,
    /// The last track looked at (`tLast`).
    pub last_track: Option<TrackId>,
    /// Its speed (`fLastVel`).
    pub last_velocity: f64,
    /// The next signal ahead, as a place of the table (`SemNextIndex`).
    pub next_signal: Option<usize>,
    /// The next one at stop (`SemNextStopIndex`).
    pub next_stop_signal: Option<usize>,
    /// A signal of the automatic block at stop which the train stood at, and may pass (`eSignSkip`).
    pub skipped: Option<SignId>,
    /// What the speed comes from, for the player (`eSignNext`).
    pub sign: Option<SignId>,
    /// How far the train went since the distances were last reckoned \[m\] (`dMoveLen`).
    pub moved: f64,
}

impl Default for SpeedTable {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            watched: Vec::new(),
            direction: 0,
            last_track: None,
            last_velocity: -1.0,
            next_signal: None,
            next_stop_signal: None,
            skipped: None,
            sign: None,
            moved: 0.0,
        }
    }
}

impl SpeedTable {
    /// Forgets the way (`TableClear`). What was shown to the player stays, and so does the distance gone.
    pub fn clear(&mut self) {
        *self = Self {
            sign: self.sign,
            moved: self.moved,
            ..Self::default()
        };
    }

    /// The last place, the track the search stopped at (`iLast`).
    pub(crate) fn last(&self) -> Option<usize> {
        self.points.len().checked_sub(1)
    }

    /// Whether an event isn't there yet, or another time so far on, where the tracks go round (`TableNotFound`).
    pub(crate) fn lacks(&self, event: SignId, distance: f64) -> bool {
        let counts = PointFlags::ENABLED.with(PointFlags::EVENT);
        let known = |point: &&SpeedPoint| point.flags.has(counts) && point.event() == Some(event);
        // the distance given is only about right, so there is a large margin
        self.points
            .iter()
            .find(known)
            .is_none_or(|point| distance - point.distance > 100.0)
    }

    /// Throws out what isn't needed any more (`TablePurger`). The last place always stays.
    pub(crate) fn purge(&mut self) {
        let Some(last) = self.last().filter(|last| *last > 0) else {
            return;
        };
        if !self.points[..last].iter().any(SpeedPoint::is_expendable) {
            return;
        }
        let mut kept = 0;
        let mut places = vec![None; self.points.len()];
        for (index, point) in self.points.iter().enumerate() {
            if index == last || !point.is_expendable() {
                places[index] = Some(kept);
                kept += 1;
            }
        }
        let moved = |index: Option<usize>| index.and_then(|index| places.get(index).copied().flatten());
        self.next_signal = moved(self.next_signal);
        self.next_stop_signal = moved(self.next_stop_signal);
        let mut index = 0;
        self.points.retain(|_| {
            index += 1;
            places[index - 1].is_some()
        });
    }

    /// Puts the places in the order of their distances, but for the last one and the track it ends (`TableSort`). The events of a track come into the
    /// table before the track.
    pub(crate) fn sort(&mut self) {
        if self.points.len() < 3 {
            return;
        }
        // the end of the rails stays with the last track before it
        let kept = match self.points[..] {
            [.., before, last]
                if last.is_rails_end()
                    && before.flags.any(PointFlags::TRACK)
                    && before.source == last.source =>
            {
                2
            }
            _ => 1,
        };
        let sorted = self.points.len() - kept;
        let event_at = |index: Option<usize>, points: &[SpeedPoint]| {
            index
                .filter(|index| *index < sorted)
                .and_then(|index| points[index].event())
        };
        let events = [self.next_signal, self.next_stop_signal].map(|index| event_at(index, &self.points));
        self.points[..sorted].sort_by(|one, other| one.distance.total_cmp(&other.distance));
        let find = |event: SignId| {
            self.points[..sorted]
                .iter()
                .position(|point| point.event() == Some(event))
        };
        let [next, stop] = events.map(|event| event.map(find));
        if let Some(place) = next {
            self.next_signal = place;
        }
        if let Some(place) = stop {
            self.next_stop_signal = place;
        }
    }

    /// The way the driver picked over a crossing of roads (`CrossRoute`), 0 for none.
    pub fn route_over(&self, crossing: TrackId) -> i8 {
        let counts = PointFlags::ENABLED.with(PointFlags::TRACK);
        self.points
            .iter()
            .find(|point| point.flags.has(counts) && point.track() == Some(crossing))
            .map_or(0, |point| point.route)
    }
}
