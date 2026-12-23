// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py (_TrackMap, check_on_track)
//! Whether vehicles keep to the rails, by the map of the black box.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use rsz_core::glam::{DVec2, DVec3, Vec3};

use super::Found;
use crate::blackbox::{CouplingFlags, Recording, Track, TrackKind, VehicleNo, VehicleState};

/// Ends of tracks closer than this meet \[m\].
const JOINT: f64 = 0.3;

fn level(point: Vec3) -> DVec2 {
    DVec2::new(f64::from(point.x), f64::from(point.z))
}

/// Where a point lies by a track.
#[derive(Clone, Copy, Debug)]
struct Place {
    track: usize,
    /// How far from its line \[m\].
    offset: f64,
    /// How far along it \[m\].
    along: f64,
}

struct Line {
    points: Vec<DVec2>,
    length: f64,
    low: DVec2,
    high: DVec2,
    ends: [usize; 2],
}

impl Line {
    fn place(&self, track: usize, point: DVec2) -> Place {
        let mut best = Place {
            track,
            offset: f64::INFINITY,
            along: 0.0,
        };
        let mut run = 0.0;
        for pair in self.points.windows(2) {
            let [from, to] = pair else { continue };
            let way = *to - *from;
            let square = way.length_squared();
            let share = if square == 0.0 {
                0.0
            } else {
                ((point - *from).dot(way) / square).clamp(0.0, 1.0)
            };
            let offset = point.distance(*from + way * share);
            let length = way.length();
            if offset < best.offset {
                best = Place {
                    track,
                    offset,
                    along: run + share * length,
                };
            }
            run += length;
        }
        if let [only] = self.points.as_slice() {
            best.offset = point.distance(*only);
        }
        best
    }

    /// The point can't be nearer to the line than this.
    fn at_least(&self, point: DVec2) -> f64 {
        point.distance(point.clamp(self.low, self.high))
    }
}

/// The tracks as a network: ends which meet are one node.
struct Network {
    lines: Vec<Line>,
    /// The other end and the length of each track at a node.
    edges: Vec<Vec<(usize, f64)>>,
}

/// A number to put ways in order by.
#[derive(PartialEq)]
struct Cost(f64);
impl Eq for Cost {}
impl PartialOrd for Cost {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Cost {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl Network {
    fn new(tracks: &[Track]) -> Self {
        let mut nodes: Vec<DVec2> = Vec::new();
        // the nodes by squares of the size of a joint, so that only those around a point are looked at
        let mut squares: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        let mut node_at = |point: DVec2| {
            let square = ((point.x / JOINT).floor() as i64, (point.y / JOINT).floor() as i64);
            let around = (-1..=1).flat_map(|x| {
                (-1..=1).map(move |y| (square.0.saturating_add(x), square.1.saturating_add(y)))
            });
            let near = around.filter_map(|square| squares.get(&square)).flatten();
            let near = near
                .filter(|node| {
                    nodes
                        .get(**node)
                        .is_some_and(|known| known.distance(point) < JOINT)
                })
                .min();
            near.copied().unwrap_or_else(|| {
                nodes.push(point);
                squares.entry(square).or_default().push(nodes.len() - 1);
                nodes.len() - 1
            })
        };
        let mut lines = Vec::new();
        for track in tracks {
            let points: Vec<_> = track.points.iter().map(|point| level(*point)).collect();
            let first = points.first().copied().unwrap_or(DVec2::INFINITY);
            let last = points.last().copied().unwrap_or(DVec2::INFINITY);
            lines.push(Line {
                length: points
                    .windows(2)
                    .map(|pair| if let [a, b] = pair { a.distance(*b) } else { 0.0 })
                    .sum(),
                low: points.iter().fold(DVec2::INFINITY, |low, point| low.min(*point)),
                high: points
                    .iter()
                    .fold(DVec2::NEG_INFINITY, |high, point| high.max(*point)),
                ends: [node_at(first), node_at(last)],
                points,
            });
        }
        let mut edges = vec![Vec::new(); nodes.len()];
        for line in &lines {
            let [first, last] = line.ends;
            for (from, to) in [(first, last), (last, first)] {
                if let Some(edges) = edges.get_mut(from) {
                    edges.push((to, line.length));
                }
            }
        }
        Self { lines, edges }
    }

    /// The tracks a point lies on, or only the nearest one if it lies on none.
    fn places(&self, position: Vec3, most: f64) -> Vec<Place> {
        let point = level(position);
        let lines = || {
            self.lines
                .iter()
                .enumerate()
                .filter(|(_, line)| !line.points.is_empty())
        };
        let near: Vec<_> = lines()
            .filter(|(_, line)| line.at_least(point) <= most)
            .map(|(track, line)| line.place(track, point))
            .filter(|place| place.offset <= most)
            .collect();
        if !near.is_empty() {
            return near;
        }
        let mut best: Option<Place> = None;
        for (track, line) in lines() {
            if best.is_none_or(|best| line.at_least(point) < best.offset) {
                let place = line.place(track, point);
                if best.is_none_or(|best| place.offset < best.offset) {
                    best = Some(place);
                }
            }
        }
        best.into_iter().collect()
    }

    /// The shortest way along the tracks between two places, if there is one within the limit.
    fn way(&self, one: Place, other: Place, limit: f64) -> f64 {
        if one.track == other.track {
            return (one.along - other.along).abs();
        }
        let (Some(from), Some(to)) = (self.lines.get(one.track), self.lines.get(other.track)) else {
            return f64::INFINITY;
        };
        let ends = |line: &Line, along: f64| [(line.ends[0], along), (line.ends[1], line.length - along)];
        let goal = ends(to, other.along);
        let mut reached: HashMap<usize, f64> = HashMap::new();
        let mut queue = BinaryHeap::new();
        for (node, cost) in ends(from, one.along) {
            let known = reached.entry(node).or_insert(cost);
            *known = known.min(cost);
            queue.push(Reverse((Cost(cost), node)));
        }
        let mut best = f64::INFINITY;
        while let Some(Reverse((Cost(cost), node))) = queue.pop() {
            if cost > reached.get(&node).copied().unwrap_or(f64::INFINITY) || cost >= best.min(limit) {
                continue;
            }
            for (end, rest) in goal {
                if end == node {
                    best = best.min(cost + rest);
                }
            }
            for (next, length) in self.edges.get(node).into_iter().flatten() {
                let there = cost + length;
                if there < reached.get(next).copied().unwrap_or(f64::INFINITY) {
                    reached.insert(*next, there);
                    queue.push(Reverse((Cost(there), *next)));
                }
            }
        }
        if best <= limit { best } else { f64::INFINITY }
    }
}

fn label(track: Option<&Track>) -> String {
    let Some(track) = track else {
        return "no track".to_owned();
    };
    let name = if track.name.is_empty() {
        format!("#{}", track.number)
    } else {
        track.name.clone()
    };
    if track.kind == TrackKind::SwitchWay {
        format!("{name} (way {})", track.way)
    } else {
        name
    }
}

fn nearest(places: &[Place]) -> Option<Place> {
    places
        .iter()
        .copied()
        .reduce(|best, place| if place.offset < best.offset { place } else { best })
}

/// What was the farthest from the rails, or the longest way between two coupled vehicles.
struct Worst {
    size: f64,
    detail: String,
}

pub(super) fn on_track(
    recording: &Recording,
    start: &str,
    exclude: Option<&str>,
    most_offset: f64,
    most_detour: f64,
) -> Result<Found, String> {
    if recording.tracks.is_empty() {
        return Err("the black box has no map of the tracks".to_owned());
    }
    let begins = |name: &str, start: &str| name.to_lowercase().starts_with(&start.to_lowercase());
    let chosen: BTreeMap<VehicleNo, &str> = recording
        .vehicles
        .values()
        .filter(|vehicle| {
            begins(&vehicle.name, start) && !exclude.is_some_and(|exclude| begins(&vehicle.name, exclude))
        })
        .map(|vehicle| (vehicle.number, vehicle.name.as_str()))
        .collect();
    if chosen.is_empty() {
        return Err(format!("the black box has no vehicle named {start}..."));
    }
    let network = Network::new(&recording.tracks);
    let name = |vehicle: VehicleNo| chosen.get(&vehicle).copied().unwrap_or_default();
    // a vehicle is listed when it moved, or once in a minute: all states by their time
    let listed = chosen
        .keys()
        .filter_map(|vehicle| recording.states.get(vehicle))
        .flatten();
    let mut listed: Vec<&(f64, VehicleState)> = listed.collect();
    listed.sort_by(|one, other| one.0.total_cmp(&other.0));

    let mut latest: BTreeMap<VehicleNo, (DVec3, Vec<Place>)> = BTreeMap::new();
    let mut held = BTreeMap::new();
    let mut couplings = recording.couplings.iter().peekable();
    let (mut offset, mut detour): (Option<Worst>, Option<Worst>) = (None, None);
    let mut rest = listed.as_slice();
    while let Some((time, _)) = rest.first() {
        let count = rest.iter().take_while(|(then, _)| then == time).count();
        let (now, later) = rest.split_at(count);
        rest = later;
        for (_, state) in now {
            let places = network.places(state.position, most_offset);
            if let Some(place) =
                nearest(&places).filter(|place| offset.as_ref().is_none_or(|worst| place.offset > worst.size))
            {
                let detail = format!(
                    "{} at t={time:.1}s ({:.1} km/h) {:.2} m off {}",
                    name(state.vehicle),
                    state.speed_kmh.abs(),
                    place.offset,
                    label(recording.tracks.get(place.track))
                );
                offset = Some(Worst {
                    size: place.offset,
                    detail,
                });
            }
            latest.insert(state.vehicle, (state.position.as_dvec3(), places));
        }
        while let Some(record) = couplings.next_if(|record| record.time <= *time) {
            let other = record.other.filter(|_| record.flags.has(CouplingFlags::COUPLER));
            held.insert((record.vehicle, record.side), other);
        }
        for ((one, _), other) in &held {
            let Some(other) = other else { continue };
            let (Some((from, at_one)), Some((to, at_other))) = (latest.get(one), latest.get(other)) else {
                continue;
            };
            let straight = from.distance(*to);
            let ways = at_one.iter().flat_map(|a| at_other.iter().map(move |b| (*a, *b)));
            let way = ways
                .map(|(a, b)| network.way(a, b, straight + 1000.0))
                .fold(f64::INFINITY, f64::min);
            let size = way - straight;
            if detour.as_ref().is_some_and(|worst| size <= worst.size) {
                continue;
            }
            let track =
                |places: &[Place]| label(nearest(places).and_then(|place| recording.tracks.get(place.track)));
            let length = if size.is_infinite() {
                "no way along the tracks".to_owned()
            } else {
                format!("the way along the tracks {size:.1} m longer than the straight line")
            };
            let (first, second) = (name(*one), name(*other));
            let (track_one, track_other) = (track(at_one), track(at_other));
            let detail = format!(
                "{first} and {second}, coupled, at t={time:.1}s on {track_one} and {track_other}: {length}"
            );
            detour = Some(Worst { size, detail });
        }
    }
    let offset = offset.ok_or_else(|| format!("the black box has no state of {start}..."))?;
    let mut faults = Vec::new();
    if offset.size > most_offset {
        faults.push(format!("{}, more than {most_offset} m", offset.detail));
    }
    let mut detail = format!(
        "{} vehicle(s), the farthest off a track {}",
        chosen.len(),
        offset.detail
    );
    if let Some(worst) = detour {
        if worst.size > most_detour {
            faults.push(format!("{}, more than {most_detour} m", worst.detail));
        }
        detail += &format!("; of the coupled ones {}", worst.detail);
    }
    Ok(if faults.is_empty() {
        (true, detail)
    } else {
        (false, faults.join("; "))
    })
}
