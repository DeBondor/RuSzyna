// SPDX-License-Identifier: MPL-2.0
//! A station straightened into parallel tracks, as on the desk of a dispatcher. The distances along the tracks are shortened
//! where nothing is, so that a station fits into a small picture.

use std::collections::{HashMap, HashSet};

use rsz_core::TrackId;
use rsz_core::glam::Vec2;
use rsz_track::{MapPath, Network};

use crate::besides::{Place, What};
use crate::map::Map;
use crate::plan::{plan, right_of};
use axis::{Axis, Leg};
use runs::Runs;

mod axis;
mod draw;
mod runs;

/// The least between two things which are drawn, columns.
const LEAST: f32 = 0.12;
/// So many metres are a column where nothing is.
const COLUMN: f64 = 90.0;
/// The most columns from one thing to the next.
const MOST: f32 = 2.2;
/// Between two signals of a track, columns.
const SIGNALS_APART: f32 = 0.7;
/// Between the points of two switches one after another, columns.
const SWITCHES_APART: f32 = 0.5;

/// A path of a track in the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Which one.
    pub path: MapPath,
    /// From its start to its end: columns to the right and levels down.
    pub points: Vec<[f32; 2]>,
    /// The part of the path which is in the picture, 0 to 1 from its start.
    pub part: [f64; 2],
}

/// A signal in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchematicSignal {
    /// Its place in the list of the map.
    pub signal: usize,
    /// On the track: the column and the level.
    pub at: [f32; 2],
    /// It is for trains to the right.
    pub to_right: bool,
}

/// A platform in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchematicPlatform {
    /// The columns from which to which.
    pub columns: [f32; 2],
    /// Between two levels, or beside the outermost one.
    pub level: f32,
}

/// Where the line goes on past the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Neighbour {
    /// At the edge of the picture: the column and the level.
    pub at: [f32; 2],
    /// It goes on to the right.
    pub to_right: bool,
    /// The next station there, by its place in the list of the map.
    pub station: Option<usize>,
}

/// A station as parallel tracks.
#[derive(Clone, Debug, PartialEq)]
pub struct Schematic {
    /// The station, by its place in the list of the map.
    pub station: usize,
    /// How many columns it is wide.
    pub columns: f32,
    /// The highest and the lowest level. The main track is on 0.
    pub levels: [f32; 2],
    /// The tracks.
    pub pieces: Vec<Piece>,
    /// The signals.
    pub signals: Vec<SchematicSignal>,
    /// The platforms.
    pub platforms: Vec<SchematicPlatform>,
    /// Where it goes on.
    pub neighbours: Vec<Neighbour>,
    places: HashMap<MapPath, usize>,
}

impl Schematic {
    /// Where a place of a track is in the picture: the column and the level. None for one which isn't in it.
    pub fn at(&self, network: &Network, path: MapPath, distance: f64) -> Option<[f32; 2]> {
        let Piece { points, part, .. } = self.pieces.get(*self.places.get(&path)?)?;
        let length = network.track(path.track)?.path(path.path).length().max(1e-6);
        let share = (distance / length).clamp(0.0, 1.0);
        if share < part[0] - 1e-6 || share > part[1] + 1e-6 {
            return None;
        }
        let share = ((share - part[0]) / (part[1] - part[0]).max(1e-9)) as f32;
        let whole: f32 = points
            .windows(2)
            .map(|pair| Vec2::from(pair[0]).distance(pair[1].into()))
            .sum();
        let mut left = whole * share.clamp(0.0, 1.0);
        for pair in points.windows(2) {
            let (from, to) = (Vec2::from(pair[0]), Vec2::from(pair[1]));
            let step = from.distance(to);
            if left <= step && step > 0.0 {
                return Some(from.lerp(to, left / step).into());
            }
            left -= step;
        }
        points.last().copied()
    }

    /// Whether a path is drawn.
    pub fn has(&self, path: MapPath) -> bool {
        self.places.contains_key(&path)
    }
}

/// The columns by how far along the axis something is.
struct Columns {
    /// Sorted: metres along the axis, and the column.
    keys: Vec<(f64, f32)>,
}

/// Something needs so many columns between two places.
struct Room {
    from: f64,
    to: f64,
    columns: f32,
}

impl Columns {
    fn new(mut keys: Vec<f64>, rooms: &[Room]) -> Self {
        keys.retain(|key| key.is_finite());
        keys.sort_by(f64::total_cmp);
        keys.dedup_by(|a, b| *a - *b < 0.5);
        let place = |along: f64| {
            let after = keys.partition_point(|key| *key < along - 0.5);
            after.min(keys.len().saturating_sub(1))
        };
        let mut before: HashMap<usize, Vec<(usize, f32)>> = HashMap::new();
        for room in rooms {
            let (from, to) = (place(room.from.min(room.to)), place(room.from.max(room.to)));
            if from < to {
                before.entry(to).or_default().push((from, room.columns));
            }
        }
        let mut columns: Vec<f32> = Vec::with_capacity(keys.len());
        for at in 0..keys.len() {
            let Some(last) = at.checked_sub(1) else {
                columns.push(0.0);
                continue;
            };
            let metres = keys[at] - keys[last];
            let natural = columns[last] + ((metres / COLUMN) as f32).clamp(LEAST, MOST);
            let needed = before
                .get(&at)
                .into_iter()
                .flatten()
                .map(|(from, room)| columns[*from] + room);
            columns.push(needed.fold(natural, f32::max));
        }
        Self {
            keys: keys.into_iter().zip(columns).collect(),
        }
    }

    fn at(&self, along: f64) -> f32 {
        let after = self.keys.partition_point(|(key, _)| *key < along);
        match (
            after.checked_sub(1).and_then(|before| self.keys.get(before)),
            self.keys.get(after),
        ) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * ((along - a.0) / (b.0 - a.0)) as f32,
            (Some(one), None) | (None, Some(one)) => one.1,
            (None, None) => 0.0,
        }
    }
}

impl Map {
    /// A station as parallel tracks: the main one straight through, the others beside it in their order. None for a station whose
    /// stops are at no track. The tracks are looked at as they are joined, not as the switches are set, so one picture holds
    /// until the scenery changes.
    pub fn schematic(&self, network: &Network, station: usize) -> Option<Schematic> {
        let own = self.stations.get(station)?;
        let stops: Vec<Place> = own.stops.iter().filter_map(|stop| stop.place).collect();
        let near = || {
            let spot = network.nearest(own.stops.first()?.point, 30.0, |track| {
                track.way == rsz_scenery::Way::Rail
            })?;
            Some(Place {
                track: spot.track,
                path: spot.path,
                distance: spot.distance,
                forwards: true,
            })
        };
        // the stop on the straightest way through: the one from which the axis gets the farthest
        let stop_tracks: HashSet<TrackId> = stops.iter().map(|stop| stop.track).collect();
        let axes = stops
            .iter()
            .copied()
            .take(12)
            .chain(if stops.is_empty() { near() } else { None })
            .map(|stop| {
                let path = MapPath {
                    path: self::axis::through(network, stop.track),
                    ..stop.on()
                };
                let axis = Axis::walk(self, network, Leg { path, forwards: true }, &stop_tracks);
                (axis, stop.track)
            });
        let (axis, first) = axes.reduce(|best, other| {
            if other.0.length() > best.0.length() + 50.0 {
                other
            } else {
                best
            }
        })?;
        if axis.points().len() < 2 {
            return None;
        }
        let mut runs = Runs::new(self, network, &axis, first, &stop_tracks);
        let first_path = MapPath {
            track: first,
            path: self::axis::through(network, first),
        };
        let (axis_run, _) = *runs.places.get(&first_path)?;
        runs.settle(axis_run);
        Some(self.lay_out(network, station, &axis, &runs))
    }

    fn lay_out(&self, network: &Network, station: usize, axis: &Axis, runs: &Runs) -> Schematic {
        let level = |run: usize| runs.runs[run].level as f32;
        let mut keys = vec![0.0, axis.length()];
        let mut rooms = Vec::new();
        // where things on a run have to be apart from each other
        let mut on_run: Vec<Vec<(f64, f32)>> = vec![Vec::new(); runs.runs.len()];
        for run in &runs.runs {
            keys.extend(run.span());
        }
        for branch in &runs.branches {
            keys.push(branch.from.along);
            on_run[branch.from.run].push((branch.from.along, SWITCHES_APART));
            if let Some(to) = branch.to {
                keys.push(to.along);
                let apart = (level(branch.from.run) - level(to.run)).abs().max(0.5);
                rooms.push(Room {
                    from: branch.from.along,
                    to: to.along,
                    columns: apart + 0.1,
                });
            }
        }
        for line in &runs.crossovers {
            let (from, to) = (line.from, line.to);
            keys.extend([from.along, to.along]);
            on_run[from.run].push((from.along, SWITCHES_APART));
            on_run[to.run].push((to.along, SWITCHES_APART));
            let apart = (level(from.run) - level(to.run)).abs().max(0.9);
            rooms.push(Room {
                from: from.along,
                to: to.along,
                columns: apart + 0.1,
            });
        }
        let mut signals = Vec::new();
        for (index, run) in runs.runs.iter().enumerate() {
            for member in &run.members {
                let length = member.leg.length(network).max(1e-6);
                for beside in self.besides.on(member.leg.path.track) {
                    let What::Signal(signal) = beside.what else {
                        continue;
                    };
                    if beside.place.path != member.leg.path.path {
                        continue;
                    }
                    let [first, last] = member.part;
                    let share = beside.place.distance / length;
                    if share < first - 1e-6 || share > last + 1e-6 {
                        continue;
                    }
                    let share = (share - first) / (last - first).max(1e-9);
                    let share = if member.leg.forwards { share } else { 1.0 - share };
                    let along = member.from + (member.to - member.from) * share;
                    keys.push(along);
                    on_run[index].push((along, SIGNALS_APART));
                    let to_right = beside.place.forwards == member.leg.forwards;
                    signals.push((signal as usize, along, index, to_right));
                }
            }
        }
        for things in &mut on_run {
            things.sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in things.windows(2) {
                rooms.push(Room {
                    from: pair[0].0,
                    to: pair[1].0,
                    columns: pair[0].1.min(pair[1].1),
                });
            }
        }
        let columns = Columns::new(keys, &rooms);
        let mut pieces = Vec::new();
        for (index, run) in runs.runs.iter().enumerate() {
            for member in &run.members {
                let mut points = vec![
                    [columns.at(member.from), level(index)],
                    [columns.at(member.to), level(index)],
                ];
                if !member.leg.forwards {
                    points.reverse();
                }
                pieces.push(Piece {
                    path: member.leg.path,
                    points,
                    part: member.part,
                });
            }
        }
        for branch in &runs.branches {
            pieces.push(Piece {
                path: branch.path,
                points: branch_points(branch, runs, &columns),
                part: [0.0, 1.0],
            });
        }
        for line in &runs.crossovers {
            pieces.extend(crossover_pieces(line, network, runs, &columns));
        }
        let platforms = self.schematic_platforms(network, station, axis, runs, &columns);
        let lowest = platforms
            .iter()
            .map(|platform| platform.level)
            .chain((0..runs.runs.len()).map(level));
        let levels = lowest.fold([0.0_f32, 0.0_f32], |[low, high], at| [low.min(at), high.max(at)]);
        let mut neighbours = Vec::new();
        for (index, run) in runs.runs.iter().enumerate() {
            for (end, leg) in run.goes_on.iter().enumerate() {
                let along = run.span()[end];
                let at_edge = if end == 0 {
                    along < 30.0
                } else {
                    along > axis.length() - 30.0
                };
                if let Some(leg) = leg.filter(|_| at_edge) {
                    neighbours.push(Neighbour {
                        at: [columns.at(along), level(index)],
                        to_right: end == 1,
                        station: self::axis::neighbour(self, network, leg, station),
                    });
                }
            }
        }
        let signals = signals
            .into_iter()
            .map(|(signal, along, run, to_right)| SchematicSignal {
                signal,
                at: [columns.at(along), level(run)],
                to_right,
            });
        Schematic {
            station,
            columns: columns.keys.last().map_or(0.0, |(_, column)| *column),
            levels,
            places: pieces
                .iter()
                .enumerate()
                .map(|(at, piece)| (piece.path, at))
                .collect(),
            signals: signals.collect(),
            pieces,
            platforms,
            neighbours,
        }
    }

    fn schematic_platforms(
        &self,
        network: &Network,
        station: usize,
        axis: &Axis,
        runs: &Runs,
        columns: &Columns,
    ) -> Vec<SchematicPlatform> {
        let mut found: Vec<SchematicPlatform> = Vec::new();
        let own = &self.stations[station];
        for platform in own
            .platforms
            .iter()
            .filter_map(|platform| self.platforms.get(*platform as usize))
        {
            let corners = platform
                .triangles
                .iter()
                .flatten()
                .filter_map(|corner| axis.place(*corner));
            let (mut low, mut high, mut sum, mut count) = (f64::MAX, f64::MIN, 0.0, 0.0);
            for (along, right) in corners {
                (low, high) = (low.min(along), high.max(along));
                (sum, count) = (sum + right, count + 1.0);
            }
            if high - low < 5.0 {
                continue;
            }
            let (middle, right) = (0.5 * (low + high), sum / count);
            // the track nearest to it, and on which side of that it is
            let beside = |run: &&runs::Run| run.span()[0] < middle && run.span()[1] > middle;
            let near = (runs.runs.iter().filter(beside)).min_by(|a, b| {
                let away = |run: &runs::Run| (run.offset(middle) - right).abs();
                away(a).total_cmp(&away(b))
            });
            let Some(near) = near else { continue };
            let side = if right > near.offset(middle) { 0.5 } else { -0.5 };
            found.push(SchematicPlatform {
                columns: [columns.at(low), columns.at(high)],
                level: near.level as f32 + side,
            });
        }
        if found.is_empty() {
            // no platform is known, only the side of it at best
            for place in own.stops.iter().filter_map(|stop| Some((stop.place?, stop))) {
                let (place, stop) = place;
                let Some((run, _)) = runs.places.get(&place.on()) else {
                    continue;
                };
                let Some((point, way)) = place.point(network) else {
                    continue;
                };
                let Some((along, _)) = axis.place(plan(point)) else {
                    continue;
                };
                let back = axis
                    .place(plan(point) - plan(way) * 60.0)
                    .map_or(along, |(along, _)| along);
                let board = (plan(stop.point) - plan(point)).dot(right_of(plan(way)));
                let right = if stop.sides[0] == stop.sides[1] {
                    board >= 0.0
                } else {
                    stop.sides[1]
                };
                let side = if right == (along >= back) { 0.5 } else { -0.5 };
                found.push(SchematicPlatform {
                    columns: [columns.at(along.min(back)), columns.at(along.max(back))],
                    level: runs.runs[*run].level as f32 + side,
                });
            }
        }
        // those which lie on each other are one
        found.sort_by(|a, b| {
            a.level
                .total_cmp(&b.level)
                .then(a.columns[0].total_cmp(&b.columns[0]))
        });
        found.dedup_by(|later, kept| {
            let one = later.level == kept.level && later.columns[0] <= kept.columns[1] + 0.1;
            if one {
                kept.columns[1] = kept.columns[1].max(later.columns[1]);
            }
            one
        });
        found
    }
}

/// The line of a crossover, each of its paths with a part of it by its length.
fn crossover_pieces(line: &runs::Crossover, network: &Network, runs: &Runs, columns: &Columns) -> Vec<Piece> {
    let point = |joint: runs::Joint| Vec2::new(columns.at(joint.along), runs.runs[joint.run].level as f32);
    let (from, to) = (point(line.from), point(line.to));
    // on one level it goes around what lies there
    let corners = if from.y == to.y {
        let in_way = 0.25 * (to.x - from.x);
        vec![
            from,
            from + Vec2::new(in_way, 0.4),
            to + Vec2::new(-in_way, 0.4),
            to,
        ]
    } else {
        vec![from, to]
    };
    let lengths = line.paths.iter().map(|(path, forwards)| {
        Leg {
            path: *path,
            forwards: *forwards,
        }
        .length(network)
    });
    let whole = lengths.clone().sum::<f64>().max(1e-6);
    let mut gone = 0.0;
    let mut pieces = Vec::with_capacity(line.paths.len());
    for ((path, forwards), length) in line.paths.iter().zip(lengths) {
        let ends = [gone / whole, (gone + length) / whole].map(|share| share as f32);
        gone += length;
        let mut points = part_of_line(&corners, ends);
        if !forwards {
            points.reverse();
        }
        pieces.push(Piece {
            path: *path,
            points: points.into_iter().map(Into::into).collect(),
            part: [0.0, 1.0],
        });
    }
    pieces
}

/// A part of a line, from one share of its length to another one.
fn part_of_line(corners: &[Vec2], [from, to]: [f32; 2]) -> Vec<Vec2> {
    let whole: f32 = corners.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
    let mut found = Vec::new();
    let mut gone = 0.0;
    for pair in corners.windows(2) {
        let length = pair[0].distance(pair[1]);
        let share = |share: f32| ((share * whole - gone) / length.max(1e-9)).clamp(0.0, 1.0);
        if gone + length >= from * whole && gone <= to * whole {
            let start = pair[0].lerp(pair[1], share(from));
            if found.last().is_none_or(|last: &Vec2| last.distance(start) > 1e-6) {
                found.push(start);
            }
            found.push(pair[0].lerp(pair[1], share(to)));
        }
        gone += length;
    }
    found
}

/// The way of a branch: straight down to the level of the other track, one column for each level, and then along it.
fn branch_points(branch: &runs::Branch, runs: &Runs, columns: &Columns) -> Vec<[f32; 2]> {
    let from = [
        columns.at(branch.from.along),
        runs.runs[branch.from.run].level as f32,
    ];
    let Some(to) = branch.to else {
        // it leads out of the picture
        let side = if branch.end.1 > runs.runs[branch.from.run].offset(branch.end.0) {
            0.45
        } else {
            -0.45
        };
        let way = if branch.end.0 < branch.from.along {
            -0.45
        } else {
            0.45
        };
        return vec![from, [from[0] + way, from[1] + side]];
    };
    let end = [columns.at(to.along), runs.runs[to.run].level as f32];
    let down = (end[1] - from[1]).abs();
    let across = end[0] - from[0];

    if across.abs() <= down || down == 0.0 {
        return vec![from, end];
    }
    vec![from, [from[0] + down.copysign(across), end[1]], end]
}

#[cfg(test)]
#[path = "schematic/tests.rs"]
mod tests;
