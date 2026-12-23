// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/roadzones.h, vehicle/dynamic/roadzones.cpp
//! The crossing zones of the road collisions: the tracks where a road crosses the rails or another road, found by their shape,
//! with the tracks within a vehicle length of the crossing.
//!
//! Made once from the tracks. A vehicle with no axle on any of these tracks is never looked at.

use std::collections::BTreeMap;

use rsz_core::TrackId;
use rsz_core::glam::{DVec2, DVec3};
use rsz_scenery::{TrackKind, Way as Runs};
use rsz_track::{Network, Segment, Track};

use super::way_crossing::{self, Rules, Way};
use crate::num::plan;

/// Between the points of the axis of a way \[m\].
const SAMPLE_STEP: f64 = 1.0;
/// The room of a vehicle on the rails to each side of the axis \[m\]: half the width of the loading gauge, with the swing of a
/// body in a curve.
const RAIL_HALF_WIDTH: f64 = 1.7;
/// Of a road vehicle on a track with no width \[m\]: half of a lane of 3.5 m.
const LANE_HALF_WIDTH: f64 = 1.75;
/// How far the zone goes on along the tracks joined to the crossing ones \[m\]: a vehicle with its axles on them reaches over
/// the crossing with its body.
const ZONE_MARGIN: f64 = 30.0;
/// The side of a cell of the grid the roads are put in \[m\].
const CELL_SIZE: f64 = 64.0;
/// The most tracks near a crossing.
const NEAR_TRACKS: usize = 64;
/// The most points along a way: a track longer than this many metres is sampled coarser.
const MOST_POINTS: f64 = 100_000.0;
/// The most cells of the grid a road is put in; a road which reaches over more is broken.
const MOST_CELLS: f64 = 1.0e6;

/// A level crossing: where a road goes over a rail track. The driver of a car waits short of it while a train is on it or
/// comes ([`super::crossing_yield`]).
#[derive(Clone, Debug, PartialEq)]
pub struct LevelCrossing {
    /// The road.
    pub road: TrackId,
    /// The rails.
    pub rail: TrackId,
    /// Along the road from its start, where it comes into the room of the rails and where it leaves it \[m\].
    pub on_road: [f64; 2],
    /// The same along the rails \[m\].
    pub on_rail: [f64; 2],
    /// Where the axes of the two come nearest to each other.
    pub point: DVec3,
}

fn is_rail(track: &Track) -> bool {
    track.way == Runs::Rail
}

fn is_road(track: &Track) -> bool {
    track.way == Runs::Road
}

/// Rails or a road, not one made on the run for a vehicle which ran off the end of another one.
fn takes_part(track: &Track) -> bool {
    !track.made && (is_rail(track) || is_road(track))
}

fn half_width(track: &Track) -> f64 {
    if !is_road(track) {
        return RAIL_HALF_WIDTH;
    }
    let width = super::full_width(track);
    if width > 1.0 { 0.5 * width } else { LANE_HALF_WIDTH }
}

fn ways(track: &Track) -> impl Iterator<Item = &Segment> {
    let all = matches!(track.kind, TrackKind::Switch | TrackKind::Cross);
    let count = if all { track.paths.len() } else { 1 };
    track.paths.iter().take(count).filter(|way| way.length() > 0.0)
}

fn sample(way: &Segment) -> Vec<DVec3> {
    let length = way.length();
    let steps = (length / SAMPLE_STEP).ceil().clamp(1.0, MOST_POINTS);
    (0..=steps as u32)
        .map(|step| way.point_at(length * f64::from(step) / steps))
        .collect()
}

/// A rectangle seen from above.
#[derive(Clone, Copy, Debug)]
struct Area {
    low: DVec2,
    high: DVec2,
}

impl Area {
    /// The one a track lies in, widened by the room of a vehicle: each way lies in the ellipse with its ends for the foci and
    /// its length for the sum of the distances to them.
    fn of(track: &Track) -> Option<Self> {
        let mut area: Option<Self> = None;
        for way in ways(track) {
            let (start, end) = (plan(way.end(0)), plan(way.end(1)));
            let chord = (end - start).length();
            let major = 0.5 * way.length().max(chord);
            let minor = (major * major - 0.25 * chord * chord).max(0.0).sqrt();
            let axis = if chord > 1e-6 {
                (end - start) / chord
            } else {
                DVec2::X
            };
            let squares = |a: f64, b: f64| (major * major * a * a + minor * minor * b * b).sqrt();
            let extent = DVec2::new(squares(axis.x, axis.y), squares(axis.y, axis.x));
            let centre = 0.5 * (start + end);
            let (low, high) = (centre - extent, centre + extent);
            area = Some(area.map_or(Self { low, high }, |area| Self {
                low: area.low.min(low),
                high: area.high.max(high),
            }));
        }
        let margin = DVec2::splat(half_width(track));
        let area = area.map(|area| Self {
            low: area.low - margin,
            high: area.high + margin,
        })?;
        (area.low.is_finite() && area.high.is_finite()).then_some(area)
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.low.cmple(other.high).all() && other.low.cmple(self.high).all()
    }

    /// The cells of the grid it reaches into.
    fn cells(&self) -> impl Iterator<Item = (i64, i64)> + use<> {
        let low = (self.low / CELL_SIZE).floor();
        let high = (self.high / CELL_SIZE).floor();
        let count = (high - low + DVec2::ONE).element_product();
        let fits = count <= MOST_CELLS && low.abs().max_element() < 1.0e12;
        let range = |low: f64, high: f64| {
            // nothing for one which can't be real
            if fits { low as i64..high as i64 + 1 } else { 0..0 }
        };
        let across = range(low.y, high.y);
        range(low.x, high.x).flat_map(move |x| across.clone().map(move |z| (x, z)))
    }
}

/// The track and those joined to it within [`ZONE_MARGIN`] of its ends, over every way of a switch.
fn near_tracks(network: &Network, track: TrackId) -> Vec<TrackId> {
    let mut result = vec![track];
    let mut open = vec![(track, 0.0)];
    while let Some((current, reached)) = open.pop() {
        if result.len() >= NEAR_TRACKS {
            break;
        }
        let Some(owner) = network.track(current) else {
            continue;
        };
        let onwards = if current == track {
            0.0
        } else {
            reached + owner.path(0).length()
        };
        if onwards >= ZONE_MARGIN {
            continue;
        }
        let count = if owner.kind == TrackKind::Plain {
            1
        } else {
            owner.paths.len()
        };
        // both ends of each way, one way after another
        for path in 0..count.min(usize::from(u8::MAX)) as u8 {
            for end in [0, 1] {
                let Some((link, _)) = network.onward(current, path, end) else {
                    continue;
                };
                let next = link.track;
                if network.track(next).is_some_and(takes_part) && !result.contains(&next) {
                    result.push(next);
                    open.push((next, onwards));
                }
            }
        }
    }
    result
}

/// The search of the crossings over the tracks.
struct Finder<'a> {
    network: &'a Network,
    /// The crossings of two roads too, not only those of a road and the rails.
    junctions: bool,
    areas: Vec<Option<Area>>,
    /// The roads by the cells they reach into.
    grid: BTreeMap<(i64, i64), Vec<usize>>,
    /// The points along the ways of a track, once it is in a pair.
    points: Vec<Option<Vec<Vec<DVec3>>>>,
}

impl<'a> Finder<'a> {
    fn new(network: &'a Network, junctions: bool) -> Self {
        let tracks = network.tracks();
        let mut grid: BTreeMap<_, Vec<usize>> = BTreeMap::new();
        let areas: Vec<_> = tracks
            .iter()
            .map(|track| takes_part(track).then(|| Area::of(track)).flatten())
            .collect();
        for (index, area) in areas.iter().enumerate() {
            if let Some(area) = area.filter(|_| is_road(&tracks[index])) {
                for cell in area.cells() {
                    grid.entry(cell).or_default().push(index);
                }
            }
        }
        Self {
            network,
            junctions,
            areas,
            grid,
            points: vec![None; tracks.len()],
        }
    }

    /// The roads a track may cross, each pair once: the rails any of them, a road those after it, and itself where it has more
    /// ways than one.
    fn candidates(&self, index: usize) -> Vec<usize> {
        let track = &self.network.tracks()[index];
        let road = is_road(track);
        let Some(area) = self.areas[index].filter(|_| self.junctions || !road) else {
            return Vec::new();
        };
        let own_ways = ways(track).count() > 1;
        let mut result: Vec<_> = (area.cells())
            .filter_map(|cell| self.grid.get(&cell))
            .flatten()
            .copied()
            .filter(|other| {
                if road {
                    *other > index || (*other == index && own_ways)
                } else {
                    *other != index
                }
            })
            .filter(|other| self.areas[*other].is_some_and(|other| area.overlaps(&other)))
            .collect();
        result.sort_unstable();
        result.dedup();
        result
    }

    fn sample(&mut self, index: usize) {
        if self.points[index].is_none() {
            self.points[index] = Some(ways(&self.network.tracks()[index]).map(sample).collect());
        }
    }

    fn crosses(&mut self, index: usize, other: usize) -> bool {
        self.sample(index);
        self.sample(other);
        let tracks = self.network.tracks();
        let (first, second) = (&tracks[index], &tracks[other]);
        // two roads may go on from each other; a road and the rails never do
        let rules = Rules {
            shared_ends: !is_rail(first) && !is_rail(second),
            ..Rules::default()
        };
        let of = |index: usize| self.points[index].as_deref().unwrap_or_default();
        of(index).iter().enumerate().any(|(way, points)| {
            // the ways of one crossroads with each other, each pair once
            let skip = if index == other { way + 1 } else { 0 };
            of(other).iter().skip(skip).any(|others| {
                let one = Way {
                    points,
                    half_width: half_width(first),
                };
                let two = Way {
                    points: others,
                    half_width: half_width(second),
                };
                !way_crossing::find_overlaps(one, two, &rules).is_empty()
            })
        })
    }

    /// The pairs of the tracks found crossing, in the order of the tracks.
    fn find(&mut self) -> Vec<(usize, usize)> {
        let mut result = Vec::new();
        for index in 0..self.areas.len() {
            for other in self.candidates(index) {
                if self.crosses(index, other) {
                    result.push((index, other));
                }
            }
        }
        result
    }
}

/// Where a road goes over a rail track: the first overlap; none for a road of more ways than one, whose ways at a crossing
/// aren't told apart.
fn level_crossing(network: &Network, rail: TrackId, road: TrackId) -> Option<LevelCrossing> {
    let (rails, roads) = (network.track(rail)?, network.track(road)?);
    let mut own = ways(roads);
    let (Some(way), None) = (own.next(), own.next()) else {
        return None;
    };
    let points = sample(way);
    let over = Way {
        points: &points,
        half_width: half_width(roads),
    };
    ways(rails).find_map(|way| {
        let points = sample(way);
        let under = Way {
            points: &points,
            half_width: half_width(rails),
        };
        let overlap = way_crossing::find_overlaps(under, over, &Rules::default())
            .into_iter()
            .next()?;
        Some(LevelCrossing {
            road,
            rail,
            on_road: overlap.second,
            on_rail: overlap.first,
            point: overlap.point,
        })
    })
}

/// The crossing zones of all the tracks.
#[derive(Clone, Debug, Default)]
pub struct RoadZones {
    by_track: Vec<Vec<TrackId>>,
    crossings: Vec<LevelCrossing>,
    by_road: BTreeMap<TrackId, Vec<usize>>,
    rail_crossings: usize,
    road_crossings: usize,
}

impl RoadZones {
    /// Of all the tracks, with the crossings of two roads or only those of a road and the rails.
    pub fn new(network: &Network, junctions: bool) -> Self {
        let mut zones = Self {
            by_track: vec![Vec::new(); network.tracks().len()],
            ..Self::default()
        };
        for (first, second) in Finder::new(network, junctions).find() {
            let (first, second) = (TrackId::from(first), TrackId::from(second));
            // of the two the second is always a road
            if network.track(first).is_some_and(is_rail) {
                zones.rail_crossings += 1;
                if let Some(crossing) = level_crossing(network, first, second) {
                    zones
                        .by_road
                        .entry(second)
                        .or_default()
                        .push(zones.crossings.len());
                    zones.crossings.push(crossing);
                }
            } else {
                zones.road_crossings += 1;
            }
            let near = [near_tracks(network, first), near_tracks(network, second)];
            for (from, to) in [(&near[0], &near[1]), (&near[1], &near[0])] {
                for track in from {
                    let Some(list) = zones.by_track.get_mut(track.index()) else {
                        continue;
                    };
                    for other in to {
                        if !list.contains(other) {
                            list.push(*other);
                        }
                    }
                }
            }
        }
        zones
    }

    /// The tracks whose vehicles a vehicle on a track can run into. A crossroads whose ways cross has itself among them.
    pub fn of_track(&self, track: TrackId) -> &[TrackId] {
        self.by_track.get(track.index()).map_or(&[], Vec::as_slice)
    }

    /// The level crossings a road goes over, with their numbers.
    pub fn crossings_of(&self, road: TrackId) -> impl Iterator<Item = (usize, &LevelCrossing)> {
        (self.by_road.get(&road).into_iter().flatten())
            .filter_map(|index| Some((*index, self.crossings.get(*index)?)))
    }

    /// All level crossings, by their numbers.
    pub fn crossings(&self) -> &[LevelCrossing] {
        &self.crossings
    }

    /// The pairs of tracks found crossing: a road and the rails, and two roads.
    pub fn counts(&self) -> (usize, usize) {
        (self.rail_crossings, self.road_crossings)
    }

    /// Whether nothing crosses anywhere.
    pub fn is_empty(&self) -> bool {
        self.rail_crossings + self.road_crossings == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Layout, at};
    use crate::num::near_eps;

    fn crossing() -> Network {
        let mut layout = Layout::default();
        layout.plain("rails", at(0.0, -100.0), at(0.0, 100.0));
        layout.road("road", at(-40.0, 10.0), at(40.0, 10.0), 7.0);
        layout.road("road on", at(40.0, 10.0), at(140.0, 10.0), 7.0);
        layout.road("side", at(100.0, 10.0), at(100.0, 80.0), 6.0);
        layout.road("far", at(900.0, 0.0), at(900.0, 80.0), 6.0);
        layout.build()
    }

    #[test]
    fn a_road_over_the_rails_is_a_level_crossing_with_the_tracks_near_it() {
        let network = crossing();
        let zones = RoadZones::new(&network, false);
        assert_eq!(zones.counts(), (1, 0));
        let id = |name| network.find(name).expect("the track is there");
        // a vehicle on the road past the crossing one still reaches over the rails: its track is joined to it
        assert_eq!(zones.of_track(id("rails")), [id("road"), id("road on")]);
        assert_eq!(zones.of_track(id("road on")), [id("rails")]);
        assert!(zones.of_track(id("side")).is_empty() && zones.of_track(id("far")).is_empty());
        let (number, found) = zones
            .crossings_of(id("road"))
            .next()
            .expect("it crosses the rails");
        assert_eq!((number, found.rail), (0, id("rails")));
        assert!(plan(found.point - at(0.0, 10.0)).length() < 1e-6, "{found:?}");
        // 1.7 m of the rails and 3.5 m of the road with its shoulder of 0.9 m to each side, rounded out to the points a
        // metre apart
        for (value, expected) in found
            .on_rail
            .iter()
            .chain(&found.on_road)
            .zip([103.0, 117.0, 33.0, 47.0])
        {
            assert!(near_eps(*value, expected, 0.01), "{found:?}");
        }
        assert!(zones.crossings_of(id("rails")).next().is_none());
    }

    #[test]
    fn two_roads_meet_at_a_junction_only_when_asked_for() {
        let network = crossing();
        let zones = RoadZones::new(&network, true);
        assert_eq!(zones.counts(), (1, 1));
        let id = |name| network.find(name).expect("the track is there");
        assert_eq!(zones.of_track(id("side")), [id("road on"), id("road")]);
        assert!(!zones.is_empty());
        let nothing = RoadZones::new(&Layout::default().build(), true);
        assert!(nothing.is_empty() && nothing.of_track(id("side")).is_empty());
    }
}
