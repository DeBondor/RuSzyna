// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/deer.cpp
//! The line ahead of a train on the tracks of `rsz-track`.

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_track::{Follower, Network, Track};

use crate::input::{Bed, Place, Switches, Way};

/// The head of the rails is so much over the sleepers, metres.
const RAIL_HEIGHT: f64 = 0.18;
/// The most tracks gone over.
const MOST_TRACKS: usize = 10_000;

/// The tracks ahead of an axle, the way it is turned or the other one.
#[derive(Clone, Copy, Debug)]
pub struct TrackWay<'a> {
    network: &'a Network,
    track: Option<TrackId>,
    path: u8,
    distance: f64,
    forwards: bool,
}

/// A point of a track, on the way.
struct Point<'a> {
    track: &'a Track,
    path: u8,
    at: f64,
    length: f64,
    forwards: bool,
}

impl<'a> TrackWay<'a> {
    /// From an axle, the way it is turned (`ahead`) or back.
    pub fn new(network: &'a Network, axle: &Follower, ahead: bool) -> Self {
        Self {
            network,
            track: axle.track(),
            path: axle.path(),
            distance: axle.distance(),
            forwards: axle.forwards() == ahead,
        }
    }

    fn walk(&self, distance: f64, switches: Switches) -> Option<Point<'a>> {
        use rsz_scenery::TrackKind;
        let network = self.network;
        if !(distance >= 0.0) {
            return None;
        }
        let (mut id, mut path, mut forwards) = (self.track?, self.path, self.forwards);
        let mut track = network.track(id)?;
        if switches == Switches::Stop && track.kind != TrackKind::Plain {
            return None;
        }
        let mut length = track.path(path).length();
        let mut from = self.distance.clamp(0.0, length);
        let mut left = distance;
        for _ in 0..MOST_TRACKS {
            let room = if forwards { length - from } else { from };
            if left <= room {
                let at = (if forwards { from + left } else { from - left }).clamp(0.0, length);
                return Some(Point {
                    track,
                    path,
                    at,
                    length,
                    forwards,
                });
            }
            left -= room;
            let (link, _) = network.onward(id, path, u8::from(forwards))?;
            id = link.track;
            track = network.track(id)?;
            path = match track.kind {
                TrackKind::Plain => 0,
                // from its points the way it is set, from behind its own
                TrackKind::Switch if switches == Switches::AsSet => {
                    if link.end == 0 {
                        network.state(id).set & 1
                    } else {
                        link.path & 1
                    }
                }
                // a crossing of roads, a turntable, or a switch: the way may go elsewhere by the time the train gets there
                _ => return None,
            };
            forwards = link.end == 0;
            length = track.path(path).length();
            from = if forwards { 0.0 } else { length };
        }
        None
    }
}

impl Way for TrackWay<'_> {
    fn place(&self, distance: f64, switches: Switches) -> Option<Place> {
        let Point {
            track,
            path,
            at,
            length,
            forwards,
        } = self.walk(distance, switches)?;
        let segment = track.path(path);
        let way = segment.point_at((at + 0.5).min(length)) - segment.point_at((at - 0.5).max(0.0));
        let way = if forwards { way } else { -way };
        Some(Place {
            position: segment.point_at(at) - DVec3::Y * RAIL_HEIGHT,
            forward: DVec3::new(way.x, 0.0, way.z).try_normalize()?,
        })
    }

    fn bed(&self, distance: f64) -> Bed {
        let point = self.walk(distance, Switches::AsSet);
        let track = point.map(|point| point.track);
        track
            .and_then(|track| Some((track, track.look.as_ref()?)))
            .map_or(Bed::default(), |(track, look)| Bed {
                flat: 0.5 * track.width.abs() + look.width.abs(),
                slope: look.slope.abs(),
                height: look.height,
            })
    }
}
