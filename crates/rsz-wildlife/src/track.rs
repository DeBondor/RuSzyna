// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/deer.cpp
//! The line ahead of a train on the tracks of `rsz-track`.

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_track::{Follower, Network, State, Track};

use crate::input::{Bed, Place, Switches, Way};

/// The head of the rails is so much over the sleepers, metres.
const RAIL_HEIGHT: f64 = 0.18;
/// The most tracks gone over.
const MOST_TRACKS: usize = 10_000;

/// The tracks ahead of an axle, the way it is turned or the other one.
#[derive(Clone, Copy, Debug)]
pub struct TrackWay<'a> {
    network: &'a Network,
    /// How the switches lie where that isn't as in the network.
    state: Option<&'a State>,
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
            state: None,
            track: axle.track(),
            path: axle.path(),
            distance: axle.distance(),
            forwards: axle.forwards() == ahead,
        }
    }

    /// From a place in the world near a track of rails, the way `forward`, for whoever sees a train but doesn't run it. `state`: how the
    /// switches lie now. Nothing where no track is so near.
    pub fn from_place(
        network: &'a Network,
        state: Option<&'a State>,
        place: DVec3,
        forward: DVec3,
    ) -> Option<Self> {
        /// A track farther from the place isn't the one of the train, metres.
        const NEAR: f64 = 4.0;
        let spot = network.nearest(place, NEAR, |track| track.way == rsz_scenery::Way::Rail)?;
        let path = network.track(spot.track)?.path(spot.path);
        let way = path.point_at((spot.distance + 0.5).min(path.length()))
            - path.point_at((spot.distance - 0.5).max(0.0));
        Some(Self {
            network,
            state,
            track: Some(spot.track),
            path: spot.path,
            distance: spot.distance,
            forwards: way.dot(forward) >= 0.0,
        })
    }

    /// The path a switch is set to.
    fn set(&self, track: TrackId) -> u8 {
        let changed = self.state.and_then(|state| state.tracks.get(&track));
        changed.unwrap_or_else(|| self.network.state(track)).set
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
                        self.set(id) & 1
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

#[cfg(test)]
mod tests {
    use rsz_scenery::{Options, Scenery};
    use rsz_text::{Diagnostics, MemoryFiles};
    use rsz_track::NoNames;

    use super::*;

    /// A straight track of 200 m, a curve of 90 degrees and 300 m in radius to the left of `z`, and one straight on along `x`.
    fn network() -> Network {
        let look = "1.435 0.15 25 20 0 flat vis\nrail 4 none 0.2 0.5 0.5\n";
        let text = format!(
            "node -1 0 a track normal 200 {look} 0 0.2 0 0  0 0 0  0 0 0  0 0.2 200 0  0 endtrack\n\
             node -1 0 b track normal 471.2 {look} 0 0.2 200 0  0 0 165.7  -165.7 0 0  300 0.2 500 0  300 endtrack\n\
             node -1 0 c track normal 1000 {look} 300 0.2 500 0  0 0 0  0 0 0  1300 0.2 500 0  0 endtrack\n"
        );
        let mut files = MemoryFiles::default();
        files.insert("scenery/a.scn", text);
        let faults = Diagnostics::default();
        let read = Scenery::read(&files, "a.scn", &Options::default(), &faults).expect("a scenery");
        Network::new(&read.entries, &NoNames, rsz_track::Settings::default(), &faults)
    }

    #[test]
    fn the_line_ahead_of_a_place_goes_round_the_curve() {
        let network = network();
        let way = TrackWay::from_place(&network, None, DVec3::new(0.5, 1.5, 100.0), DVec3::Z);
        let way = way.expect("it is on the first track");
        let near = way.place(50.0, Switches::AsSet).expect("still on it");
        assert!(
            (near.position - DVec3::new(0.0, 0.2, 150.0)).length() < 0.1,
            "{near:?}"
        );
        // past the curve: straight on it would be at 1000 m of z
        let far = way.place(900.0, Switches::AsSet).expect("on the last track");
        assert!(
            (far.position.z - 500.0).abs() < 1.0 && far.position.x > 600.0,
            "{far:?}"
        );
        assert!(far.forward.dot(DVec3::X) > 0.999);
        // the other way the line soon ends
        let back = TrackWay::from_place(&network, None, DVec3::new(0.0, 0.0, 100.0), DVec3::NEG_Z);
        let back = back.expect("the same track");
        assert!(
            back.place(90.0, Switches::AsSet)
                .is_some_and(|place| place.forward.z < -0.999)
        );
        assert_eq!(back.place(110.0, Switches::AsSet), None);
        assert!(TrackWay::from_place(&network, None, DVec3::new(40.0, 0.0, 100.0), DVec3::Z).is_none());
    }
}
