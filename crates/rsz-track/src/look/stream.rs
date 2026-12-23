// SPDX-License-Identifier: MPL-2.0
//! Which chunks are to be there, how finely, and which can go: by how far they are and how much memory there is.

use std::collections::HashMap;

use rsz_core::glam::DVec3;

use super::{ChunkId, Level, Look};

/// How far each level is drawn, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ranges {
    /// Up to where everything is there.
    pub near: f64,
    /// Up to where there are beams.
    pub middle: f64,
    /// Up to where there are rails.
    pub far: f64,
}

impl Default for Ranges {
    fn default() -> Self {
        Self {
            near: 45.0,
            middle: 300.0,
            far: 1800.0,
        }
    }
}

/// What is to be done now, the nearest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// To be built, or built again at another level; what is there of them stays until then.
    pub build: Vec<(ChunkId, Level)>,
    /// To be thrown away.
    pub drop: Vec<ChunkId>,
}

/// Keeps account of the chunks. It builds nothing itself.
#[derive(Clone, Debug)]
pub struct Stream {
    ranges: Ranges,
    budget: usize,
    held: HashMap<ChunkId, (Level, usize)>,
    /// What chunks took when they were built last.
    known: HashMap<(ChunkId, Level), usize>,
    /// Bytes to a metre of track at each level, as far as they are known.
    rates: [f64; 3],
}

/// So much further away a chunk keeps the level it has, so that it doesn't change to and fro.
const SLACK: f64 = 1.15;

impl Stream {
    /// `budget`: bytes for all chunks together.
    pub fn new(ranges: Ranges, budget: usize) -> Self {
        Self {
            ranges,
            budget,
            held: HashMap::new(),
            known: HashMap::new(),
            rates: [9000.0, 2500.0, 700.0],
        }
    }

    /// Bytes the chunks which are there take.
    pub fn bytes(&self) -> usize {
        self.held.values().map(|(_, bytes)| bytes).sum()
    }

    /// The level a chunk is there at.
    pub fn level(&self, chunk: ChunkId) -> Option<Level> {
        self.held.get(&chunk).map(|(level, _)| *level)
    }

    /// What is wanted with the camera at a place. All in range get the coarsest level first, then the nearest finer ones, as long as the
    /// budget lasts.
    pub fn plan(&self, look: &Look, camera: DVec3) -> Plan {
        let limits = [self.ranges.near, self.ranges.middle, self.ranges.far];
        let mut wanted: Vec<(f64, ChunkId, Level, f64)> = Vec::new();
        for (index, chunk) in look.chunks().iter().enumerate() {
            let id = ChunkId(index as u32);
            let distance = (chunk.centre.distance(camera) - chunk.radius).max(0.0);
            let held = self.level(id);
            let level = Level::ALL.into_iter().zip(limits).find(|(level, limit)| {
                let slack = if held.is_some_and(|held| held <= *level) {
                    SLACK
                } else {
                    1.0
                };
                distance <= limit * slack
            });
            if let Some((level, _)) = level {
                wanted.push((distance, id, level, chunk.length));
            }
        }
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let cost = |id: ChunkId, level: Level, length: f64| {
            let known = self.known.get(&(id, level)).copied();
            known.unwrap_or((self.rates[level as usize] * length) as usize)
        };
        let mut left = self.budget;
        let mut given: Vec<Option<Level>> = Vec::with_capacity(wanted.len());
        for (_, id, _, length) in &wanted {
            let price = cost(*id, Level::Far, *length);
            given.push((price <= left).then_some(Level::Far));
            left -= if price <= left { price } else { 0 };
        }
        for level in [Level::Middle, Level::Near] {
            for ((_, id, most, length), given) in wanted.iter().zip(&mut given) {
                let Some(has) = *given else { continue };
                let more = cost(*id, level, *length).saturating_sub(cost(*id, has, *length));
                if *most <= level && more <= left {
                    left -= more;
                    *given = Some(level);
                }
            }
        }
        let mut plan = Plan::default();
        let mut stays: Vec<ChunkId> = Vec::new();
        for ((_, id, ..), given) in wanted.iter().zip(given) {
            let Some(level) = given else { continue };
            stays.push(*id);
            if self.level(*id) != Some(level) {
                plan.build.push((*id, level));
            }
        }
        stays.sort_unstable();
        plan.drop = self
            .held
            .keys()
            .copied()
            .filter(|id| stays.binary_search(id).is_err())
            .collect();
        plan.drop.sort_unstable();
        plan
    }

    /// A chunk is there now, in place of an older one.
    pub fn built(&mut self, chunk: ChunkId, level: Level, bytes: usize) {
        self.held.insert(chunk, (level, bytes));
        self.known.insert((chunk, level), bytes);
    }

    /// A chunk is there no more.
    pub fn dropped(&mut self, chunk: ChunkId) {
        self.held.remove(&chunk);
    }

    /// These have changed, as [`Look::refresh`] tells: they are built again at the next plan.
    pub fn outdated(&mut self, chunks: &[ChunkId]) {
        for chunk in chunks {
            self.held.remove(chunk);
        }
    }
}
