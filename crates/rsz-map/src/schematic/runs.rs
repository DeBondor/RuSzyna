// SPDX-License-Identifier: MPL-2.0
//! The tracks of a station as runs, each of which lies on a level of its own, and the branches of the switches between them.

use std::collections::{HashMap, HashSet, VecDeque};

use rsz_core::TrackId;
use rsz_scenery::{TrackKind, Way};
use rsz_track::{MapPath, Network};

use super::axis::{Axis, Leg, is_switch, next, through};
use crate::map::Map;

/// Tracks farther from the axis than that are of something else, metres.
const ASIDE: f64 = 350.0;
/// The most tracks of a picture.
const MOST_TRACKS: usize = 3000;
/// Runs which are together for less than that may share a level, metres.
const TOGETHER: f64 = 2.0;

/// Where a leg lies along the axis.
#[derive(Clone, Copy, Debug)]
pub(super) struct Member {
    pub leg: Leg,
    /// Along the axis, where it begins and where it ends, metres.
    pub from: f64,
    pub to: f64,
}

/// Tracks one after another, straight over their switches.
#[derive(Clone, Debug)]
pub(super) struct Run {
    pub members: Vec<Member>,
    /// How far to the right of the axis it is, by how far along, sorted.
    offsets: Vec<(f64, f64)>,
    /// The tracks go on past its start and past its end.
    pub goes_on: [Option<Leg>; 2],
    /// The least and the greatest distance along the axis, with those of the branches which end here.
    pub reach: [f64; 2],
    pub level: i32,
}

impl Run {
    pub fn span(&self) -> [f64; 2] {
        let ends = self.members.iter().flat_map(|member| [member.from, member.to]);
        ends.fold([f64::MAX, f64::MIN], |[low, high], at| {
            [low.min(at), high.max(at)]
        })
    }

    /// How far to the right of the axis it is, at a place along it.
    pub fn offset(&self, along: f64) -> f64 {
        let after = self.offsets.partition_point(|(at, _)| *at < along);
        match (
            after.checked_sub(1).and_then(|before| self.offsets.get(before)),
            self.offsets.get(after),
        ) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * ((along - a.0) / (b.0 - a.0).max(1e-9)).clamp(0.0, 1.0),
            (Some(one), None) | (None, Some(one)) => one.1,
            (None, None) => 0.0,
        }
    }
}

/// An end of a branch: the run it comes to, and how far along.
#[derive(Clone, Copy, Debug)]
pub(super) struct Joint {
    pub run: usize,
    pub along: f64,
}

/// The branch of a switch.
#[derive(Clone, Debug)]
pub(super) struct Branch {
    pub path: MapPath,
    /// The points.
    pub from: Joint,
    /// The other end. None: it leads nowhere, or out of the picture.
    pub to: Option<Joint>,
    /// The branch of the other switch, if the two make a crossover.
    pub other: Option<MapPath>,
    /// Where it ends, along the axis and to the right of it.
    pub end: (f64, f64),
}

pub(super) struct Runs {
    pub runs: Vec<Run>,
    pub branches: Vec<Branch>,
    /// The run and the member each path of a run is.
    pub places: HashMap<MapPath, (usize, usize)>,
}

/// Where a path begins and ends by the axis, and its points.
fn placed(map: &Map, axis: &Axis, path: MapPath) -> Option<Vec<(f64, f64)>> {
    let points = map.line(path)?;
    let step = points.len().div_ceil(12).max(1);
    let last = points.len() - 1;
    let picked = (0..last).step_by(step).chain([last]);
    let found: Vec<_> = picked
        .filter_map(|at| axis.place(points[at]))
        .filter(|(_, right)| right.abs() < ASIDE)
        .collect();
    (found.len() > 1 || (last == 1 && found.len() == 1)).then_some(found)
}

impl Runs {
    pub fn new(map: &Map, network: &Network, axis: &Axis, first: TrackId, stops: &HashSet<TrackId>) -> Self {
        let tracks = gather(map, network, axis, first, stops);
        let mut runs = Self {
            runs: Vec::new(),
            branches: Vec::new(),
            places: HashMap::new(),
        };
        for track in &tracks {
            let own = if is_switch(network, *track) {
                through(network, *track)
            } else {
                0
            };
            let path = MapPath {
                track: *track,
                path: own,
            };
            if !runs.places.contains_key(&path) {
                runs.add_run(map, network, axis, &tracks, path);
            }
        }
        for track in &tracks {
            if is_switch(network, *track) {
                runs.add_branch(map, network, axis, *track);
            }
        }
        for branch in &runs.branches {
            // so that no other track takes the place where the branch comes down
            for (joint, along) in [(Some(branch.from), branch.end.0), (branch.to, branch.from.along)] {
                if let Some(run) = joint.and_then(|joint| runs.runs.get_mut(joint.run)) {
                    let own = run.span();
                    if along < own[0] || along > own[1] {
                        run.reach = [run.reach[0].min(along), run.reach[1].max(along)];
                    }
                }
            }
        }
        runs
    }

    fn add_run(&mut self, map: &Map, network: &Network, axis: &Axis, tracks: &[TrackId], path: MapPath) {
        let known: HashSet<TrackId> = tracks.iter().copied().collect();
        let mut legs = VecDeque::from([Leg { path, forwards: true }]);
        let mut own = HashSet::from([path]);
        let mut goes_on = [None, None];
        for end in [1, 0] {
            loop {
                let last = if end == 1 {
                    legs.back().copied()
                } else {
                    legs.front().map(|leg| leg.turned())
                };
                let Some(following) = last.and_then(|last| next(network, last)) else {
                    break;
                };
                if !known.contains(&following.path.track) {
                    goes_on[end] = Some(following);
                    break;
                }
                if self.places.contains_key(&following.path) || !own.insert(following.path) {
                    break;
                }
                if end == 1 {
                    legs.push_back(following)
                } else {
                    legs.push_front(following.turned())
                }
            }
        }
        let mut members = Vec::new();
        let mut offsets = Vec::new();
        for leg in legs {
            let Some(mut points) = placed(map, axis, leg.path) else {
                continue;
            };
            if !leg.forwards {
                points.reverse();
            }
            members.push(Member {
                leg,
                from: points[0].0,
                to: points[points.len() - 1].0,
            });
            offsets.extend(points);
        }
        let (Some(first), Some(last)) = (members.first().copied(), members.last().copied()) else {
            return;
        };
        // all runs go the way of the axis
        if last.to < first.from {
            members.reverse();
            for member in &mut members {
                *member = Member {
                    leg: member.leg.turned(),
                    from: member.to,
                    to: member.from,
                };
            }
            goes_on.reverse();
        }
        offsets.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (at, member) in members.iter().enumerate() {
            self.places.insert(member.leg.path, (self.runs.len(), at));
        }
        let mut run = Run {
            members,
            offsets,
            goes_on,
            reach: [0.0; 2],
            level: 0,
        };
        run.reach = run.span();
        self.runs.push(run);
    }

    fn joint(&self, path: MapPath, end: u8) -> Option<Joint> {
        let (run, at) = *self.places.get(&path)?;
        let member = self.runs[run].members[at];
        let along = if (end == 1) == member.leg.forwards {
            member.to
        } else {
            member.from
        };
        Some(Joint { run, along })
    }

    fn add_branch(&mut self, map: &Map, network: &Network, axis: &Axis, track: TrackId) {
        let own = through(network, track);
        let path = MapPath { track, path: 1 - own };
        let Some(from) = self.joint(MapPath { track, path: own }, 0) else {
            return;
        };
        let end = placed(map, axis, path).and_then(|points| points.last().copied());
        let Some(end) = end else { return };
        let mut branch = Branch {
            path,
            from,
            to: None,
            other: None,
            end,
        };
        if let Some((link, _)) = network.onward(track, path.path, 1) {
            let next = MapPath {
                track: link.track,
                path: link.path,
            };
            if is_switch(network, link.track) && link.end == 1 && link.path != through(network, link.track) {
                // a crossover: two branches which make one line
                branch.other = Some(next);
                branch.to = self.joint(
                    MapPath {
                        track: link.track,
                        path: through(network, link.track),
                    },
                    0,
                );
            } else {
                let next = if is_switch(network, link.track) && link.end == 0 {
                    MapPath {
                        track: link.track,
                        path: through(network, link.track),
                    }
                } else {
                    next
                };
                branch.to = self.joint(next, link.end);
            }
        }
        self.branches.push(branch);
    }

    /// Gives each run its level: 0 for the axis, above 0 to the right of it, and two which are side by side somewhere never the
    /// same one.
    pub fn settle(&mut self, axis_run: usize) {
        let count = self.runs.len();
        let beside = |runs: &[Run], one: usize, other: usize| -> Option<f64> {
            let (a, b) = (runs[one].reach, runs[other].reach);
            let (low, high) = (a[0].max(b[0]), a[1].min(b[1]));
            // how far the first one is to the right of the other
            (high - low > TOGETHER).then(|| {
                let at = |share: f64| low + (high - low) * share;
                [0.1, 0.3, 0.5, 0.7, 0.9]
                    .map(|share| runs[one].offset(at(share)) - runs[other].offset(at(share)))
                    .iter()
                    .sum::<f64>()
            })
        };
        let mean = |run: &Run| {
            let [low, high] = run.reach;
            [0.0, 0.25, 0.5, 0.75, 1.0]
                .map(|share| run.offset(low + (high - low) * share))
                .iter()
                .sum::<f64>()
                / 5.0
        };
        let side: Vec<f64> = (0..count)
            .map(|run| beside(&self.runs, run, axis_run).unwrap_or_else(|| mean(&self.runs[run])))
            .collect();
        for sign in [1.0, -1.0] {
            let mut order: Vec<usize> = (0..count)
                .filter(|run| *run != axis_run && (side[*run] >= 0.0) == (sign > 0.0))
                .collect();
            order.sort_by(|a, b| {
                (sign * mean(&self.runs[*a]))
                    .total_cmp(&(sign * mean(&self.runs[*b])))
                    .then(a.cmp(b))
            });
            let mut settled: Vec<usize> = Vec::new();
            for run in order {
                let near: Vec<(i32, bool)> = settled
                    .iter()
                    .filter_map(|other| {
                        Some((
                            self.runs[*other].level * sign as i32,
                            sign * beside(&self.runs, run, *other)? >= 0.0,
                        ))
                    })
                    .collect();
                let mut level = near
                    .iter()
                    .filter(|(_, outside)| *outside)
                    .map(|(level, _)| *level)
                    .max()
                    .unwrap_or(0)
                    + 1;
                while near.iter().any(|(other, _)| *other == level) {
                    level += 1;
                }
                self.runs[run].level = level * sign as i32;
                settled.push(run);
            }
        }
    }
}

/// The tracks which can be reached from the first one within the reach of the axis, in the order they are reached.
fn gather(
    map: &Map,
    network: &Network,
    axis: &Axis,
    first: TrackId,
    stops: &HashSet<TrackId>,
) -> Vec<TrackId> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut left = VecDeque::from([first]);
    // a stop on a line which isn't joined to the others belongs to the station too
    let mut stops: Vec<_> = stops.iter().copied().collect();
    stops.sort_unstable();
    left.extend(stops);
    while let Some(track) = left.pop_front() {
        if found.len() >= MOST_TRACKS || !seen.insert(track) {
            continue;
        }
        let Some(owner) = network.track(track) else {
            continue;
        };
        let sound = owner.way == Way::Rail
            && !owner.made
            && matches!(owner.kind, TrackKind::Plain | TrackKind::Switch);
        let own = if owner.kind == TrackKind::Switch {
            through(network, track)
        } else {
            0
        };
        if !sound || placed(map, axis, MapPath { track, path: own }).is_none() {
            continue;
        }
        found.push(track);
        for link in network.state(track).links.iter().flatten().flatten() {
            left.push_back(link.track);
        }
    }
    found
}
