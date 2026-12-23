// SPDX-License-Identifier: MPL-2.0
//! The tracks of a station as runs, each of which lies on a level of its own, and the branches of the switches between them.

use std::collections::{HashMap, HashSet, VecDeque};

use rsz_core::TrackId;
use rsz_scenery::{TrackKind, Way};
use rsz_track::{MapPath, Network};

use super::axis::{Axis, Leg, is_switch, next, through};
use crate::besides::What;
use crate::map::Map;

/// Tracks farther from the axis than that are of something else, metres.
const ASIDE: f64 = 350.0;
/// A track is looked at each so many metres.
const SPOTS_APART: f64 = 15.0;
/// The most tracks of a picture.
const MOST_TRACKS: usize = 3000;
/// Runs which are together for less than that may share a level, metres.
const TOGETHER: f64 = 2.0;
/// The longest line between two branches which isn't a track to stand on, metres.
const SHORT: f64 = 120.0;

/// Where a leg lies along the axis.
#[derive(Clone, Copy, Debug)]
pub(super) struct Member {
    pub leg: Leg,
    /// Along the axis, where it begins and where it ends, metres.
    pub from: f64,
    pub to: f64,
    /// The part of the path which is in the picture, 0 to 1 from its start.
    pub part: [f64; 2],
}

/// A place of a path by the axis.
#[derive(Clone, Copy, Debug)]
struct Spot {
    /// 0 to 1 from the start of the path.
    share: f64,
    along: f64,
    right: f64,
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

    /// Where it ends, along the axis and to the right of it.
    pub end: (f64, f64),
}

/// A line from the points of one switch to those of another one.
#[derive(Clone, Debug)]
pub(super) struct Crossover {
    pub from: Joint,
    pub to: Joint,
    /// Its paths, and whether they are gone along from their start.
    pub paths: Vec<(MapPath, bool)>,
}

impl Crossover {
    fn has(&self, path: MapPath) -> bool {
        self.paths.iter().any(|(own, _)| *own == path)
    }
}

pub(super) struct Runs {
    pub runs: Vec<Run>,
    pub branches: Vec<Branch>,
    pub crossovers: Vec<Crossover>,
    /// The run and the member each path of a run is.
    pub places: HashMap<MapPath, (usize, usize)>,
}

/// The places of a path by the axis, as far as they are in the picture.
fn placed(map: &Map, axis: &Axis, path: MapPath) -> Option<Vec<Spot>> {
    let points = map.line(path)?;
    let whole: f64 = points.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
    let steps = (whole / SPOTS_APART).ceil().clamp(2.0, 500.0) as usize;
    let mut found = Vec::with_capacity(steps + 1);
    let (mut segment, mut before) = (0, 0.0);
    for step in 0..=steps {
        let share = step as f64 / steps as f64;
        let at = whole * share;
        while segment + 2 < points.len() && before + points[segment].distance(points[segment + 1]) < at {
            before += points[segment].distance(points[segment + 1]);
            segment += 1;
        }
        let (from, to) = (points[segment], *points.get(segment + 1)?);
        let point = from.lerp(to, ((at - before) / from.distance(to).max(1e-9)).clamp(0.0, 1.0));
        let place = axis.place(point).filter(|(_, right)| right.abs() < ASIDE);
        found.extend(place.map(|(along, right)| Spot { share, along, right }));
    }
    (found.len() > 1).then_some(found)
}

impl Runs {
    pub fn new(map: &Map, network: &Network, axis: &Axis, first: TrackId, stops: &HashSet<TrackId>) -> Self {
        let tracks = gather(map, network, axis, first, stops);
        let mut runs = Self {
            runs: Vec::new(),
            branches: Vec::new(),
            crossovers: Vec::new(),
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
        runs.contract(map, network);
        // so that no other track takes the place where a branch comes down
        let ends = (runs.branches.iter())
            .flat_map(|branch| [(Some(branch.from), branch.end.0), (branch.to, branch.from.along)]);
        let crossed = (runs.crossovers.iter())
            .flat_map(|line| [(Some(line.from), line.to.along), (Some(line.to), line.from.along)]);
        for (joint, along) in ends.chain(crossed) {
            if let Some(run) = joint.and_then(|joint| runs.runs.get_mut(joint.run)) {
                run.reach = [run.reach[0].min(along), run.reach[1].max(along)];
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
            let [first, last] = [points[0], points[points.len() - 1]];
            let part = [first.share.min(last.share), first.share.max(last.share)];
            members.push(Member {
                leg,
                from: first.along,
                to: last.along,
                part,
            });
            offsets.extend(points.iter().map(|spot| (spot.along, spot.right)));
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
                    part: member.part,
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
        let main = |track| MapPath {
            track,
            path: through(network, track),
        };
        let own = main(track);
        let path = MapPath {
            track,
            path: 1 - own.path,
        };
        let Some(from) = self.joint(own, 0) else { return };
        let end =
            placed(map, axis, path).and_then(|points| points.last().map(|spot| (spot.along, spot.right)));
        let Some(end) = end else { return };
        let mut to = None;
        if let Some((link, _)) = network.onward(track, path.path, 1) {
            let next = MapPath {
                track: link.track,
                path: link.path,
            };
            let is_switch = is_switch(network, link.track);
            if is_switch && link.end == 1 && next != main(link.track) {
                // two branches which make one line; the other switch finds it made already
                if self.crossovers.iter().any(|known| known.has(path)) {
                    return;
                }
                if let Some(to) = self.joint(main(link.track), 0) {
                    let paths = vec![(path, true), (next, false)];
                    self.crossovers.push(Crossover { from, to, paths });
                    return;
                }
            } else if is_switch && link.end == 0 {
                to = self.joint(main(link.track), 0);
            } else {
                to = self.joint(next, link.end);
            }
        }
        self.branches.push(Branch { path, from, to, end });
    }

    /// Makes crossovers of the short tracks which only join two branches, as in a slip switch, so that they take no level.
    fn contract(&mut self, map: &Map, network: &Network) {
        let mut ends: HashMap<usize, Vec<usize>> = HashMap::new();
        for (at, branch) in self.branches.iter().enumerate() {
            if let Some(to) = branch.to {
                ends.entry(to.run).or_default().push(at);
            }
        }
        let mut gone_runs = HashSet::new();
        let mut gone_branches = HashSet::new();
        for (at, run) in self.runs.iter().enumerate() {
            let Some([one, other]) = ends.get(&at).map(Vec::as_slice) else {
                continue;
            };
            let (first, last) = (&self.branches[*one], &self.branches[*other]);
            let length: f64 = run.members.iter().map(|member| member.leg.length(network)).sum();
            let is_bare = run.members.iter().all(|member| {
                let track = member.leg.path.track;
                !is_switch(network, track)
                    && map
                        .besides
                        .on(track)
                        .iter()
                        .all(|beside| matches!(beside.what, What::Post(_)))
            });
            let joins = first.from.run != last.from.run && first.from.run != at && last.from.run != at;
            // both at one end would be a fork
            let apart = first
                .to
                .zip(last.to)
                .is_some_and(|(one, other)| (one.along - other.along).abs() > 0.1);
            if length > SHORT || !is_bare || !joins || !apart || run.goes_on != [None, None] {
                continue;
            }
            let along = first
                .to
                .zip(last.to)
                .is_some_and(|(one, other)| one.along < other.along);
            let mut paths = vec![(first.path, true)];
            if along {
                paths.extend(
                    run.members
                        .iter()
                        .map(|member| (member.leg.path, member.leg.forwards)),
                );
            } else {
                paths.extend(
                    run.members
                        .iter()
                        .rev()
                        .map(|member| (member.leg.path, !member.leg.forwards)),
                );
            }
            paths.push((last.path, false));
            self.crossovers.push(Crossover {
                from: first.from,
                to: last.from,
                paths,
            });
            gone_runs.insert(at);
            gone_branches.extend([*one, *other]);
        }
        let mut numbers = Vec::with_capacity(self.runs.len());
        let mut left = 0;
        for at in 0..self.runs.len() {
            numbers.push(left);
            left += usize::from(!gone_runs.contains(&at));
        }
        let mut at = 0;
        self.runs.retain(|_| (!gone_runs.contains(&at), at += 1).0);
        at = 0;
        self.branches
            .retain(|_| (!gone_branches.contains(&at), at += 1).0);
        self.places.retain(|_, (run, _)| !gone_runs.contains(run));
        for (run, _) in self.places.values_mut() {
            *run = numbers[*run];
        }
        let branches = self
            .branches
            .iter_mut()
            .flat_map(|branch| [Some(&mut branch.from), branch.to.as_mut()])
            .flatten();
        let crossovers = self
            .crossovers
            .iter_mut()
            .flat_map(|crossover| [&mut crossover.from, &mut crossover.to]);
        for joint in branches.chain(crossovers) {
            joint.run = numbers[joint.run];
        }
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
