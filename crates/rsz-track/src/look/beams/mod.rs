// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/SleeperLayout.cpp, world/TrackSleepers.cpp
//! Sleepers and the timbers of switches and crossings. The tracks whose plain sleepers would meet are laid together: lines of timbers
//! across all of their rails, turned to the bisectors of frogs and crossings, and plain sleepers square to each track where no timber
//! carries it, in step with the timbers.

mod features;
mod group;
mod lines;
mod paths;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use rsz_core::glam::{DVec2, DVec3};

use super::gauge::plan;
use super::rules::{END_GAP, HALF_WIDTH};
use super::world::World;

/// A sleeper or a timber.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Beam {
    /// The middle of its top face at both ends.
    pub from: DVec3,
    pub to: DVec3,
    /// Across it, along the tracks it carries.
    pub along: DVec3,
    /// A sleeper of a track running alone and square to it.
    pub plain: bool,
    /// The stretch the feet of the rails take, along it from its first end.
    pub core: [f64; 2],
    /// Where on its track it was laid: the path and the distance along it.
    pub path: usize,
    pub at: f64,
    /// The track whose model of timbers it is of, where it is no plain sleeper.
    pub panel: Option<usize>,
}

/// The beams of tracks laid together, by the track each is laid with.
#[derive(Debug, Default)]
pub(super) struct Laid {
    pub beams: HashMap<usize, Vec<Beam>>,
}

impl Laid {
    /// The track most timbers laid with one are of the model of.
    pub fn panel(&self, track: usize) -> Option<usize> {
        let mut counts: Vec<(usize, usize)> = Vec::new();
        let timbers = self.beams.get(&track).into_iter().flatten();
        for panel in timbers.filter(|beam| !beam.plain).filter_map(|beam| beam.panel) {
            match counts.iter_mut().find(|(known, _)| *known == panel) {
                Some((_, count)) => *count += 1,
                None => counts.push((panel, 1)),
            }
        }
        let most = counts.iter().map(|(_, count)| *count).max()?;
        counts
            .iter()
            .find(|(_, count)| *count == most)
            .map(|(panel, _)| *panel)
    }
}

/// A beam in plan.
#[derive(Clone, Copy, Debug)]
pub(super) struct BeamBox {
    pub centre: DVec2,
    pub axis: DVec2,
    pub half: f64,
}

impl BeamBox {
    pub fn of(beam: &Beam) -> Self {
        let span = plan(beam.to - beam.from);
        Self {
            centre: plan(0.5 * (beam.from + beam.to)),
            axis: span.normalize_or(DVec2::X),
            half: 0.5 * span.length(),
        }
    }

    /// Whether two beams keep clear of each other, with a little room between them: an axis of either keeps them apart.
    pub fn apart(&self, other: &Self) -> bool {
        let offset = other.centre - self.centre;
        [self.axis, self.axis.perp(), other.axis, other.axis.perp()]
            .into_iter()
            .any(|axis| {
                let reach = |b: &Self| {
                    b.half * b.axis.dot(axis).abs() + (HALF_WIDTH - 0.01) * b.axis.perp_dot(axis).abs()
                };
                offset.dot(axis).abs() > reach(self) + reach(other)
            })
    }

    pub fn holds(&self, point: DVec2) -> bool {
        let offset = point - self.centre;
        offset.dot(self.axis).abs() <= self.half && self.axis.perp_dot(offset).abs() <= HALF_WIDTH
    }
}

/// Things in the square cells of a grid.
#[derive(Debug)]
pub(super) struct PlanGrid<T> {
    size: f64,
    cells: HashMap<(i64, i64), Vec<T>>,
}

impl<T: Clone> PlanGrid<T> {
    pub fn new(size: f64) -> Self {
        Self {
            size,
            cells: HashMap::new(),
        }
    }

    fn key(&self, point: DVec2) -> (i64, i64) {
        let cell = (point / self.size).floor();
        (cell.x as i64, cell.y as i64)
    }

    fn keys(&self, centre: DVec2, reach: f64) -> impl Iterator<Item = (i64, i64)> + use<T> {
        let (low, high) = (self.key(centre - reach), self.key(centre + reach));
        (low.0..=high.0).flat_map(move |x| (low.1..=high.1).map(move |z| (x, z)))
    }

    pub fn insert(&mut self, centre: DVec2, reach: f64, value: &T) {
        for key in self.keys(centre, reach) {
            self.cells.entry(key).or_default().push(value.clone());
        }
    }

    pub fn at(&self, point: DVec2) -> &[T] {
        self.cells.get(&self.key(point)).map_or(&[], Vec::as_slice)
    }

    pub fn all_about(&self, centre: DVec2, reach: f64, holds: impl Fn(&T) -> bool) -> bool {
        self.keys(centre, reach)
            .all(|key| self.cells.get(&key).is_none_or(|here| here.iter().all(&holds)))
    }
}

impl World {
    /// The tracks whose plain sleepers would meet those of a track.
    fn mates(&self, track: usize) -> &[usize] {
        self.memo[track].mates.get_or_init(|| {
            let rail = &self.rails[track];
            let Some(own) = rail.beams else {
                return Vec::new();
            };
            let near: Vec<usize> = (self.near(track, 2.0 * own.half + 1.0).into_iter())
                .filter(|other| self.rails[*other].beams.is_some())
                .collect();
            if near.is_empty() {
                return Vec::new();
            }
            let ours = self.sampled(track);
            near.into_iter()
                .filter(|other| {
                    let theirs = self.sampled(*other);
                    ours.iter().any(|one| {
                        theirs.iter().any(|other| {
                            let margin = one.half + other.half + HALF_WIDTH + END_GAP;
                            one.low.cmple(other.high + margin).all()
                                && other.low.cmple(one.high + margin).all()
                                && [(one, other), (other, one)].into_iter().any(|(a, b)| {
                                    (a.points.iter().zip(&a.distances)).any(|(point, at)| {
                                        b.near(*point, margin)
                                            && self.shares_with(a, *point, a.heading(*at), b)
                                    })
                                })
                        })
                    })
                })
                .collect()
        })
    }

    /// The tracks laid together with a track, in their order.
    fn group(&self, track: usize) -> Vec<usize> {
        let mut group = vec![track];
        let mut next = 0;
        while next < group.len() {
            for other in self.mates(group[next]) {
                if !group.contains(other) {
                    group.push(*other);
                }
            }
            next += 1;
        }
        group.sort_unstable();
        group
    }

    /// The beams laid with a track.
    pub fn beams(&self, track: usize) -> Arc<Laid> {
        if self.rails[track].beams.is_none() {
            return Arc::default();
        }
        (self.memo[track].beams.get_or_init(|| {
            let group = self.group(track);
            // whoever comes first lays them, the others wait
            let slot: Arc<OnceLock<Arc<Laid>>> = {
                let mut laying = self
                    .laying
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                laying.entry(group[0]).or_default().clone()
            };
            slot.get_or_init(|| Arc::new(group::lay(self, &group))).clone()
        }))
        .clone()
    }
}
