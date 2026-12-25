// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.h, world/Track.cpp
//! What changes on the tracks while the simulation runs, apart from their geometry: switches, joints of turntables,
//! occupancy, damage, speed limits, snow, buckles. A [`State`] holds only the tracks which differ from the scenery, so it is
//! small enough to be saved, or sent to a player who joins.

use std::collections::BTreeMap;

use rsz_core::glam::DVec3;
use rsz_core::{TrackId, VehicleId};
use serde::{Deserialize, Serialize};

use crate::buckle::Lobes;
use crate::heat::Heat;
use crate::network::Network;
use crate::num::clamp;
use crate::swept::Cleared;

/// The end of a track joined to another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// The neighbour.
    pub track: TrackId,
    /// Of its path which is joined: 0, or 1 for the second path of a switch or a crossing.
    pub path: u8,
    /// Of the end of that path: 0 the start, 1 the end. Both paths of a switch start in one point.
    pub end: u8,
}

/// The drive and the blades of a switch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Blades {
    /// Where the drive is, metres: from `-delay` with the main path set to `0.1 + delay` with the branch set.
    pub offset: f32,
    /// Where it goes.
    pub desired: f32,
    /// How fast, m/s.
    pub speed: f32,
    /// How far the second blade still goes after the first one has closed, metres.
    pub delay: f32,
}

/// How far the blades move, metres.
pub(crate) const THROW: f32 = 0.1;

impl Default for Blades {
    fn default() -> Self {
        Self {
            offset: -0.05,
            desired: -0.05,
            speed: 0.1,
            delay: 0.05,
        }
    }
}

impl Blades {
    /// How far each blade is from its place with the main path set, metres: the outer one and the inner one.
    pub fn offsets(&self) -> [f32; 2] {
        [
            if self.offset > THROW { THROW } else { self.offset },
            if self.offset < 0.0 { 0.0 } else { self.offset },
        ]
    }

    /// Whether they still move.
    pub fn moving(&self) -> bool {
        self.offset != self.desired
    }

    /// The path the movable nose of the frog lies for.
    pub fn nose(&self) -> u8 {
        u8::from(self.offset > 0.5 * THROW)
    }

    /// How far the movable nose has gone over to the branch, 0 to 1.
    pub fn nose_throw(&self) -> f64 {
        clamp(f64::from(self.offset / THROW), 0.0, 1.0)
    }

    pub(crate) fn throw(&mut self, path: u8) {
        self.desired = if path == 0 {
            -self.delay
        } else {
            THROW + self.delay
        };
    }

    /// Moves them on. False when they are there.
    pub(crate) fn update(&mut self, dt: f64) -> bool {
        let way = self.desired - self.offset;
        let step = crate::num::sign(f64::from(way)) * dt * f64::from(self.speed);
        self.offset = (f64::from(self.offset) + step) as f32;
        let there = if way < 0.0 {
            self.offset <= self.desired
        } else {
            self.offset >= self.desired
        };
        if there || self.offset.is_nan() {
            self.offset = self.desired;
        }
        !there
    }
}

/// How a turntable or a traverser stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    /// The angle of the model with that of its moving part, degrees.
    pub angle: f32,
    /// How far the moving part has moved, metres.
    pub shift: DVec3,
}

/// A stretch of a track something has gone along: from the least distance to the greatest. None while `from > to`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Stretch {
    from: f64,
    to: f64,
    /// When it was last gone along, seconds of the simulation.
    touched: f64,
}

/// A passage goes on while the vehicles keep coming within this many seconds.
const PASSAGE_GAP: f64 = 30.0;

impl Stretch {
    const NONE: Self = Self {
        from: 1.0,
        to: 0.0,
        touched: -1e9,
    };

    fn go(&mut self, distance: f64, time: f64) {
        if self.from > self.to || time - self.touched > PASSAGE_GAP {
            self.from = distance;
            self.to = distance;
        } else {
            self.from = self.from.min(distance);
            self.to = self.to.max(distance);
        }
        self.touched = time;
    }

    fn all(&self, length: f64) -> bool {
        self.from <= 1.0 && self.to >= length - 1.0
    }

    fn clear(&mut self) {
        (self.from, self.to) = (1.0, 0.0);
    }

    fn holds(&self, distance: f64, slack: f64) -> bool {
        self.from <= self.to && distance >= self.from - slack && distance <= self.to + slack
    }
}

/// The snow which has fallen, as the weather has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snowfall {
    /// All that has fallen so far, metres. Only grows.
    pub brought: f64,
    /// What lies on the open ground, metres.
    pub depth: f64,
    /// How much of it the wind carries, 0 to 1.
    pub drift: f64,
}

/// The snow and the wheels on a track.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Passages {
    /// What had fallen when the whole track was last cleared, and when the stretch below was.
    cleared: [f64; 2],
    snow: Stretch,
    /// When wheels last went all along the track. Negative: never.
    whole: f64,
    wheels: Stretch,
}

impl Default for Passages {
    fn default() -> Self {
        Self {
            cleared: [0.0; 2],
            snow: Stretch::NONE,
            whole: -1.0,
            wheels: Stretch {
                touched: -1.0,
                ..Stretch::NONE
            },
        }
    }
}

impl Passages {
    /// What is left of the snow by the trains.
    pub(crate) fn cleared(&self) -> Cleared {
        let stretch = &self.snow;
        Cleared {
            whole: self.cleared[0],
            stretch: (stretch.from <= stretch.to).then_some([stretch.from, stretch.to, self.cleared[1]]),
        }
    }
}

/// What changes on one track.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackState {
    /// The neighbours, by the path and by its end. A plain track has only the first path. Both paths of a switch have the
    /// same one at their start.
    pub links: [[Option<Link>; 2]; 2],
    /// The path a switch is set to. Of a turntable: 1 while it is free to turn.
    pub set: u8,
    /// The blades of a switch.
    pub blades: Blades,
    /// A vehicle ran through the switch.
    pub run_through: bool,
    /// The speed limit, km/h, as events change it. -1: none.
    pub velocity: f64,
    /// The damage: 128 derails, less is the state of the track.
    pub damage: i32,
    /// The vehicles on the track, in the order they came.
    pub vehicles: Vec<VehicleId>,
    /// How a turntable stands, once it has turned.
    pub turn: Option<Turn>,
    /// The buckle.
    pub buckle: Option<Lobes>,
    /// How many trains came onto a track the heat can buckle.
    pub(crate) passes: u64,
    /// The one on it now was drawn to buckle it.
    pub(crate) armed: bool,
    pub(crate) passages: Passages,
}

/// A track made for a vehicle which ran off the end of another one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunOff {
    /// The track it ran off, its path and the end of it.
    pub from: TrackId,
    /// The path.
    pub path: u8,
    /// The end.
    pub end: u8,
    /// Where it begins.
    pub start: DVec3,
    /// Which way it goes; a unit vector.
    pub away: DVec3,
    /// The cant where it begins, degrees.
    pub cant: f64,
}

/// All that has changed since the scenery was loaded.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// The time of the simulation, seconds.
    pub time: f64,
    /// The tracks which differ from the scenery. In a difference of two states, those which changed between them.
    pub tracks: BTreeMap<TrackId, TrackState>,
    /// The axles on the insulated sections which are taken.
    pub axles: BTreeMap<u32, i32>,
    /// The tracks made for vehicles which ran off the end of theirs.
    pub added: Vec<RunOff>,
    /// Of the buckling by the heat.
    pub heat: Heat,
}

impl Network {
    /// What changes on a track.
    pub fn state(&self, track: TrackId) -> &TrackState {
        self.live.get(track.index()).unwrap_or(&self.nothing)
    }

    /// The time of the simulation, seconds.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// All that has changed since the scenery was loaded.
    pub fn save(&self) -> State {
        let changed = |(index, live): (usize, &TrackState)| {
            (self.base.get(index) != Some(live)).then(|| (TrackId::from(index), live.clone()))
        };
        State {
            time: self.time,
            tracks: self.live.iter().enumerate().filter_map(changed).collect(),
            axles: (self.axles.iter().enumerate())
                .filter(|(_, axles)| **axles != 0)
                .map(|(section, axles)| (section as u32, *axles))
                .collect(),
            added: self.added.clone(),
            heat: self.heat.clone(),
        }
    }

    /// Puts everything back as it was saved, of the same scenery with the same settings. What is of another scenery is left
    /// out. The vehicles have to be placed again.
    pub fn restore(&mut self, state: &State) {
        let loaded = self.base.len();
        for index in 0..self.live.len() {
            let known = state.tracks.get(&TrackId::from(index));
            let next = known.or(self.base.get(index)).cloned().unwrap_or_default();
            self.replace(index, next, index < loaded);
        }
        self.forget_added(loaded);
        self.added.clear();
        for off in &state.added {
            if off.from.index() < self.tracks.len() {
                self.add_run_off(*off);
            }
        }
        for (track, saved) in state.tracks.range(TrackId::from(loaded)..) {
            if let Some(live) = self.live.get_mut(track.index()) {
                *live = saved.clone();
            }
        }
        self.axles.fill(0);
        for (section, axles) in &state.axles {
            if let Some(count) = self.axles.get_mut(*section as usize) {
                *count = *axles;
            }
        }
        // what comes from another scenery, or from a file somebody wrote, leads nowhere
        let count = self.tracks.len();
        for live in &mut self.live {
            live.set &= 1;
            for link in live.links.iter_mut().flatten() {
                *link = link.filter(|link| link.track.index() < count && link.path < 2 && link.end < 2);
            }
        }
        self.time = state.time;
        self.heat = state.heat.clone();
        self.relink();
        self.find_swept();
    }

    /// The state of a track set to another one, with the path it stands for.
    fn replace(&mut self, index: usize, next: TrackState, relay: bool) {
        let old = std::mem::replace(&mut self.live[index], next);
        let next = &self.live[index];
        if next.blades.moving() {
            self.moving.insert(index as u32);
        } else {
            self.moving.remove(&(index as u32));
        }
        let (bent, thrown) = (
            old.turn != next.turn || old.buckle != next.buckle,
            old.blades != next.blades,
        );
        if relay && bent {
            self.relay(index);
        } else if thrown {
            self.alter(index);
        }
    }

    /// Remembers that the snow was cleared from a track at a distance.
    pub fn clear_snow(&mut self, track: TrackId, path: u8, distance: f64, snow: &Snowfall) {
        let Some(length) = self
            .tracks
            .get(track.index())
            .map(|track| track.path(path).length())
        else {
            return;
        };
        let passages = &mut self.live[track.index()].passages;
        passages.snow.go(distance, self.time);
        passages.cleared[1] = snow.brought;
        if passages.snow.all(length) {
            passages.cleared[0] = snow.brought;
            passages.snow.clear();
        }
        self.swept.insert(track.index() as u32);
        self.sweeps += 1;
    }

    /// The depth of the snow on a track at a distance, metres. `slack`: how far off the end of a cleared stretch is still
    /// cleared.
    pub fn snow_at(&self, track: TrackId, distance: f64, slack: f64, snow: &Snowfall) -> f64 {
        let passages = &self.state(track).passages;
        passages.cleared().depth(distance, slack, snow)
    }

    /// Remembers that wheels went over a track at a distance: its rails are clean there.
    pub fn wheels_over(&mut self, track: TrackId, path: u8, distance: f64) {
        let Some(length) = self
            .tracks
            .get(track.index())
            .map(|track| track.path(path).length())
        else {
            return;
        };
        let passages = &mut self.live[track.index()].passages;
        passages.wheels.go(distance, self.time);
        if passages.wheels.all(length) {
            passages.whole = self.time;
            passages.wheels.clear();
        }
    }

    /// The seconds since wheels last went over a track at a distance. None: never.
    pub fn since_wheels(&self, track: TrackId, distance: f64) -> Option<f64> {
        let passages = &self.state(track).passages;
        let mut when = passages.whole;
        if passages.wheels.holds(distance, 1.0) {
            when = when.max(passages.wheels.touched);
        }
        (when >= 0.0).then(|| (self.time - when).max(0.0))
    }
}

impl State {
    /// What has changed since an earlier state, for who has that one: [`State::apply`] on it gives this one.
    #[must_use]
    pub fn since(&self, earlier: &Self) -> Changes {
        let differs = |(track, state): (&TrackId, &TrackState)| {
            (earlier.tracks.get(track) != Some(state)).then(|| (*track, Some(state.clone())))
        };
        let gone = (earlier.tracks.keys())
            .filter(|track| !self.tracks.contains_key(track))
            .map(|track| (*track, None));
        Changes {
            time: self.time,
            tracks: self.tracks.iter().filter_map(differs).chain(gone).collect(),
            axles: (self.axles != earlier.axles).then(|| self.axles.clone()),
            added: (self.added != earlier.added).then(|| self.added.clone()),
            heat: (self.heat != earlier.heat).then(|| self.heat.clone()),
        }
    }

    /// Puts changes on top of this state.
    pub fn apply(&mut self, changes: &Changes) {
        self.time = changes.time;
        for (track, state) in &changes.tracks {
            match state {
                Some(state) => self.tracks.insert(*track, state.clone()),
                None => self.tracks.remove(track),
            };
        }
        if let Some(axles) = &changes.axles {
            self.axles.clone_from(axles);
        }
        if let Some(added) = &changes.added {
            self.added.clone_from(added);
        }
        if let Some(heat) = &changes.heat {
            self.heat.clone_from(heat);
        }
    }
}

/// The difference of two states.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Changes {
    /// The time of the later one, seconds.
    pub time: f64,
    /// The tracks which differ; none for one which is as the scenery has it again.
    pub tracks: BTreeMap<TrackId, Option<TrackState>>,
    /// The axles on the sections, if they differ.
    pub axles: Option<BTreeMap<u32, i32>>,
    /// The tracks made on the way, if there are others.
    pub added: Option<Vec<RunOff>>,
    /// Of the buckling by the heat, if it differs.
    pub heat: Option<Heat>,
}

impl Changes {
    /// Whether nothing changed but the time.
    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty() && self.axles.is_none() && self.added.is_none() && self.heat.is_none()
    }
}
