// SPDX-License-Identifier: MPL-2.0
//! The axis of a station: the main track through it, and where everything else is by it.

use std::collections::HashSet;

use rsz_core::TrackId;
use rsz_core::glam::DVec2;
use rsz_scenery::{TrackKind, Way};
use rsz_track::{MapPath, Network};

use crate::map::Map;

/// The axis goes on so far past the last switch, metres.
const PAST_SWITCH: f64 = 120.0;
/// After so much without a switch the station is over, metres.
const OPEN_LINE: f64 = 700.0;
/// It reaches so far past the stops at least, metres.
const PAST_STOP: f64 = 250.0;
/// And at most, metres.
const FARTHEST: f64 = 3500.0;
/// The most tracks of a walk.
const MOST_TRACKS: usize = 4000;

/// A path of a track and the way it is gone along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Leg {
    pub path: MapPath,
    pub forwards: bool,
}

impl Leg {
    pub fn turned(self) -> Self {
        Self {
            forwards: !self.forwards,
            ..self
        }
    }

    pub fn length(self, network: &Network) -> f64 {
        network
            .track(self.path.track)
            .map_or(0.0, |track| track.path(self.path.path).length())
    }
}

pub(super) fn is_switch(network: &Network, track: TrackId) -> bool {
    network
        .track(track)
        .is_some_and(|track| track.kind == TrackKind::Switch)
}

/// The path which goes straight through a switch: the one with fewer turns, whichever the scenery calls the main one.
pub(super) fn through(network: &Network, track: TrackId) -> u8 {
    let Some(owner) = network.track(track) else {
        return 0;
    };
    let [first, second, ..] = &owner.paths[..] else {
        return 0;
    };
    let bend = |path: &rsz_track::Segment| {
        let way = |end: usize| path.end_direction(end).normalize_or_zero();
        // the vectors at the ends look into the path, so those of a straight one are opposite
        (way(0) + way(1)).length()
    };
    u8::from(bend(second) + 0.01 < bend(first))
}

/// The next leg along the straight ways of the switches. Nothing at an end, at a branch and at anything but a rail track.
pub(super) fn next(network: &Network, leg: Leg) -> Option<Leg> {
    let (link, _) = network.onward(leg.path.track, leg.path.path, u8::from(leg.forwards))?;
    let track = network.track(link.track)?;
    let path = match track.kind {
        TrackKind::Plain => 0,
        TrackKind::Switch if link.end == 0 => through(network, link.track),
        TrackKind::Switch if link.path == through(network, link.track) => link.path,
        _ => return None,
    };
    let sound = track.way == Way::Rail && !track.made;
    sound.then_some(Leg {
        path: MapPath {
            track: link.track,
            path,
        },
        forwards: link.end == 0,
    })
}

/// The same, but from behind a branch it goes on to the points: for the way out of a station.
fn next_out(network: &Network, leg: Leg) -> Option<Leg> {
    next(network, leg).or_else(|| {
        let (link, _) = network.onward(leg.path.track, leg.path.path, u8::from(leg.forwards))?;
        let from_behind = is_switch(network, link.track) && link.end == 1;
        from_behind.then_some(Leg {
            path: MapPath {
                track: link.track,
                path: link.path,
            },
            forwards: false,
        })
    })
}

/// The main track through a station, and the plan by it: how far along, and how far to the right.
pub(super) struct Axis {
    points: Vec<DVec2>,
    /// How far along each point is, metres.
    along: Vec<f64>,
}

impl Axis {
    /// Goes both ways from a leg, over the stops, until the switches of the station are behind.
    pub fn walk(map: &Map, network: &Network, from: Leg, stops: &HashSet<TrackId>) -> Self {
        let mut line = Vec::new();
        for leg in [from.turned(), from] {
            let mut legs = vec![leg];
            let mut seen = HashSet::from([leg.path.track]);
            let (mut gone, mut keep, mut last_of_station) = (leg.length(network), PAST_STOP, 0.0);
            while let Some(next) = legs.last().and_then(|last| next_out(network, *last))
                && seen.insert(next.path.track)
                && legs.len() < MOST_TRACKS
            {
                let length = next.length(network);
                if gone - last_of_station > OPEN_LINE && gone > keep || gone > FARTHEST {
                    break;
                }
                gone += length;
                if is_switch(network, next.path.track) {
                    (last_of_station, keep) = (gone, f64::max(keep, gone + PAST_SWITCH));
                }
                if stops.contains(&next.path.track) {
                    (last_of_station, keep) = (gone, f64::max(keep, gone + PAST_STOP));
                }
                legs.push(next);
            }
            let mut half: Vec<DVec2> = Vec::new();
            for leg in &legs {
                let points = map.line(leg.path).unwrap_or_default().iter().copied();
                if leg.forwards {
                    half.extend(points)
                } else {
                    half.extend(points.rev())
                }
            }
            cut(&mut half, keep);
            if line.is_empty() {
                half.reverse();
                line = half;
            } else {
                // both have the track they began with
                let own = map.line(from.path).map_or(0, <[DVec2]>::len);
                line.extend(half.into_iter().skip(own));
            }
        }
        // the first half began with the whole of the first track, and so did the second one
        line.dedup_by(|a, b| a.distance(*b) < 0.01);
        // from the west to the east, or from the south to the north
        if let [first, .., last] = line[..] {
            let way = last - first;
            if way.x < 0.0 && way.x.abs() > 0.2 * way.y.abs()
                || way.x.abs() <= 0.2 * way.y.abs() && way.y < 0.0
            {
                line.reverse();
            }
        }
        let mut along = Vec::with_capacity(line.len());
        let mut gone = 0.0;
        for (at, point) in line.iter().enumerate() {
            gone += at
                .checked_sub(1)
                .map_or(0.0, |before| line[before].distance(*point));
            along.push(gone);
        }
        Self { points: line, along }
    }

    pub fn length(&self) -> f64 {
        self.along.last().copied().unwrap_or_default()
    }

    pub fn points(&self) -> &[DVec2] {
        &self.points
    }

    /// How far along the axis the place nearest to a point is, and how far to the right of it the point is. None for one before
    /// its start or past its end.
    pub fn place(&self, point: DVec2) -> Option<(f64, f64)> {
        let mut best: Option<(f64, f64, f64)> = None;
        for (pair, along) in self.points.windows(2).zip(&self.along) {
            let on = crate::lines::nearest_on(pair[0], pair[1], point);
            let away = on.distance_squared(point);
            if best.is_none_or(|best| away < best.0) {
                let way = (pair[1] - pair[0]).normalize_or_zero();
                let right = crate::plan::right_of(way).dot(point - on);
                let side = if right < 0.0 { -1.0 } else { 1.0 };
                best = Some((away, along + on.distance(pair[0]), side * away.sqrt()));
            }
        }
        let (_, along, right) = best?;
        // past an end what is beside the axis can't be told from what lies ahead of it
        let ends = [
            (0.0, 0, 1),
            (
                self.length(),
                self.points.len() - 1,
                self.points.len().saturating_sub(2),
            ),
        ];
        for (end, at, inner) in ends {
            let out = (self.points[at] - self.points[inner]).normalize_or_zero();
            if (along - end).abs() < 1e-6 && (point - self.points[at]).dot(out) > 1.0 {
                return None;
            }
        }
        Some((along, right))
    }
}

/// Cuts a line after so many metres.
fn cut(line: &mut Vec<DVec2>, length: f64) {
    let mut gone = 0.0;
    for at in 1..line.len() {
        let step = line[at - 1].distance(line[at]);
        if gone + step > length {
            line[at] = line[at - 1].lerp(line[at], (length - gone) / step);
            line.truncate(at + 1);
            return;
        }
        gone += step;
    }
}

/// The next station along the line past an end of a station.
pub(super) fn neighbour(map: &Map, network: &Network, from: Leg, station: usize) -> Option<usize> {
    let mut leg = from;
    let mut seen = HashSet::new();
    while seen.insert(leg.path) && seen.len() < MOST_TRACKS {
        let mut stops: Vec<_> = (map.besides.on(leg.path.track).iter())
            .filter_map(|beside| match beside.what {
                crate::besides::What::Stop(other, _) if other as usize != station => {
                    Some((beside.place.distance, other as usize))
                }
                _ => None,
            })
            .collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, other)) = if leg.forwards { stops.first() } else { stops.last() } {
            return Some(*other);
        }
        leg = next_out(network, leg)?;
    }
    None
}
