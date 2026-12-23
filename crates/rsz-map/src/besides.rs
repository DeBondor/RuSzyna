// SPDX-License-Identifier: MPL-2.0
//! What stands beside the tracks for the trains of one way: signals, stops, limits and kilometre posts, by their tracks.

use rsz_core::glam::DVec3;
use rsz_core::{EventId, MemCellId, TrackId};
use rsz_events::{Events, Passage};
use rsz_scenery::Way;
use rsz_track::wayside::RoutePlace;
use rsz_track::{MapPath, Network};
use serde::{Deserialize, Serialize};

/// How far along the route from the track of its event a sign is looked for, metres.
const SEARCH: f64 = 150.0;
/// The most events of one name read at a place.
const MOST_CHAINED: usize = 64;

/// A place on a track and the way trains go there.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// The track.
    pub track: TrackId,
    /// Its path.
    pub path: u8,
    /// From the start of the path, metres.
    pub distance: f64,
    /// Whether they go towards the end of the path.
    pub forwards: bool,
}

impl Place {
    /// The path it is on.
    pub fn on(&self) -> MapPath {
        MapPath {
            track: self.track,
            path: self.path,
        }
    }

    /// The same for a walk along the route.
    pub fn route(&self) -> RoutePlace {
        RoutePlace {
            track: self.track,
            path: Some(self.path),
            distance: self.distance,
            forwards: self.forwards,
        }
    }

    /// Where it is, and the unit vector of the way trains go, in the world.
    pub fn point(&self, network: &Network) -> Option<(DVec3, DVec3)> {
        let segment = network.track(self.track)?.path(self.path);
        let at = self.distance.clamp(0.0, segment.length());
        let (before, after) = ((at - 0.5).max(0.0), (at + 0.5).min(segment.length()));
        let way = (segment.point_at(after) - segment.point_at(before)).normalize_or_zero();
        Some((segment.point_at(at), if self.forwards { way } else { -way }))
    }
}

/// What stands at a place. The numbers are places in the lists of the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum What {
    Signal(u32),
    /// A station and a stop of it.
    Stop(u32, u32),
    /// A speed limit an event gives.
    Limit(EventId),
    Post(u32),
}

/// Something beside a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Beside {
    pub place: Place,
    pub what: What,
}

/// Something drivers read from an event of a track.
pub(crate) struct Read {
    pub event: EventId,
    pub cell: Option<MemCellId>,
    pub command: String,
    pub place: Place,
}

/// All that drivers read from the tracks, with where it stands.
pub(crate) fn reads(network: &Network, events: &Events) -> Vec<Read> {
    let program = events.program();
    let mut found = Vec::new();
    for track in (0..network.tracks().len()).map(TrackId::from) {
        if network.track(track).is_none_or(|owner| owner.way != Way::Rail) || !program.has_track_events(track)
        {
            continue;
        }
        for (passage, forwards) in [(Passage::ByStart, false), (Passage::ByEnd, true)] {
            for first in program.track_events(track, passage, true) {
                let chain = std::iter::successors(Some(*first), |event| program.next_of_name(*event));
                for event in chain.take(MOST_CHAINED) {
                    let Some(sign) = events.sign(event) else { continue };
                    let Some(place) = place_of(network, track, sign.position, forwards) else {
                        continue;
                    };
                    found.push(Read {
                        event,
                        cell: sign.cell,
                        command: sign.command.to_string(),
                        place,
                    });
                }
            }
        }
    }
    found
}

/// Where a sign stands which an event of a track tells: on the track, or past its end along the route.
fn place_of(network: &Network, track: TrackId, sign: DVec3, forwards: bool) -> Option<Place> {
    let owner = network.track(track)?;
    let away = |path: u8| {
        let segment = owner.path(path);
        segment.point(segment.nearest(sign)).distance(sign)
    };
    let paths = 0..owner.paths.len().min(2) as u8;
    let path = paths.min_by(|one, other| away(*one).total_cmp(&away(*other)))?;
    let at = RoutePlace {
        track,
        path: Some(path),
        distance: owner.path(path).nearest_distance(sign),
        forwards,
    };
    let place = network.nearest_on_route(at, sign, SEARCH).place;
    Some(Place {
        track: place.track,
        path: place.path.unwrap_or(network.state(place.track).set & 1),
        distance: place.distance,
        forwards: place.forwards,
    })
}

/// What stands beside the tracks, sorted by the tracks.
#[derive(Clone, Debug, Default)]
pub(crate) struct Besides(Vec<Beside>);

impl Besides {
    pub fn new(mut all: Vec<Beside>) -> Self {
        all.sort_by(|a, b| {
            let key = |beside: &Beside| {
                (
                    beside.place.track,
                    beside.place.path,
                    beside.place.forwards,
                    beside.what,
                )
            };
            key(a)
                .cmp(&key(b))
                .then(a.place.distance.total_cmp(&b.place.distance))
        });
        all.dedup_by(|a, b| {
            a.what == b.what && a.place.on() == b.place.on() && a.place.forwards == b.place.forwards
        });
        Self(all)
    }

    /// What stands beside a track.
    pub fn on(&self, track: TrackId) -> &[Beside] {
        let from = self.0.partition_point(|beside| beside.place.track < track);
        let count = self.0[from..].partition_point(|beside| beside.place.track == track);
        &self.0[from..from + count]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{LINE, World};

    #[test]
    fn signs_stand_where_their_cells_do_even_past_the_track_which_reads_them() {
        let world = World::read(LINE);
        let reads = reads(&world.network, &world.events);
        let of = |command: &str| {
            reads
                .iter()
                .filter(|read| read.command == command)
                .collect::<Vec<_>>()
        };
        // the cell stands 20 m past the end of the track of its event
        let signal = of("SetVelocity")[0].place;
        assert_eq!(world.name(signal.track), "t2");
        assert!((signal.distance - 20.0).abs() < 1.0 && signal.forwards);
        let (point, way) = signal.point(&world.network).unwrap();
        assert!(point.distance(DVec3::new(0.0, 0.18, 120.0)) < 1.0 && way.z > 0.999);
        let limit = of("RoadVelocity")[0];
        assert!(!limit.place.forwards && limit.cell.is_none());
        assert!(limit.place.point(&world.network).unwrap().1.z < -0.999);
    }

    #[test]
    fn they_are_found_by_their_track() {
        let place = |track, distance| Place {
            track: TrackId(track),
            path: 0,
            distance,
            forwards: true,
        };
        let beside = |track, distance, what| Beside {
            place: place(track, distance),
            what,
        };
        let besides = Besides::new(vec![
            beside(4, 5.0, What::Signal(1)),
            beside(2, 1.0, What::Post(3)),
            beside(4, 5.5, What::Signal(1)),
            beside(4, 1.0, What::Signal(0)),
        ]);
        assert_eq!(besides.on(TrackId(4)).len(), 2);
        assert_eq!(besides.on(TrackId(2)), [beside(2, 1.0, What::Post(3))]);
        assert!(besides.on(TrackId(3)).is_empty() && besides.on(TrackId(9)).is_empty());
    }
}
