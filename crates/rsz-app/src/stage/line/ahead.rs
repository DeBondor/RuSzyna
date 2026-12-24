// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/routeprefetch.h
//! What the player's train comes to within a minute: the surroundings of its route are loaded before they are near.

use rsz_core::Frame;
use rsz_core::glam::DVec3;
use rsz_scenery::near::{ROUTE_STEP, reach};
use rsz_scenery::{TrackKind, Way};
use rsz_track::{Network, State};

use crate::world::scene::Scene;

/// Slower than this nobody needs anything ahead, m/s.
const SLOW: f64 = 3.0;
/// The most tracks which are followed.
const MOST: usize = 600;
/// What is so near to the route is loaded, metres.
const BESIDE: f64 = 400.0;

/// The places a train comes to, one every [`ROUTE_STEP`] metres or so.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ahead(Vec<DVec3>);

impl Ahead {
    /// The way of the train the player is in, by the switches as they lie.
    pub fn of(network: &Network, state: Option<&State>, scene: &Scene) -> Self {
        let Some(Frame::Vehicle(id)) = scene.player.map(|player| player.frame) else {
            return Self::default();
        };
        let Some(motion) = scene.vehicle(id).map(|vehicle| &vehicle.motion) else {
            return Self::default();
        };
        let speed = motion.velocity.length();
        if speed < SLOW {
            return Self::default();
        }
        Self::from(
            network,
            state,
            motion.pose.position,
            motion.velocity / speed,
            reach(speed),
        )
    }

    /// Follows the tracks from a place that way, so many metres.
    fn from(network: &Network, state: Option<&State>, place: DVec3, way: DVec3, far: f64) -> Self {
        let mut points = Vec::new();
        let Some(spot) = network.nearest(place, 4.0, |track| track.way == Way::Rail) else {
            return Self(points);
        };
        let set = |track| state.and_then(|state| Some(state.tracks.get(&track)?.set));
        let (mut track, mut path, mut from) = (spot.track, spot.path, spot.distance);
        let Some(own) = network.track(track) else {
            return Self(points);
        };
        let ahead = own.path(path).placement(from).position.distance(place) < 50.0
            && (own.path(path).point_at(from + 1.0) - own.path(path).point_at(from - 1.0)).dot(way) >= 0.0;
        // the end it leaves by
        let mut end = u8::from(ahead);
        let (mut gone, mut next) = (0.0, ROUTE_STEP);
        for _ in 0..MOST {
            let Some(own) = network.track(track) else { break };
            let along = own.path(path);
            let length = along.length();
            let left = if end == 1 { length - from } else { from };
            while next <= gone + left && next <= far {
                let step = next - gone;
                points.push(along.point_at(if end == 1 { from + step } else { from - step }));
                next += ROUTE_STEP;
            }
            gone += left.max(0.0);
            if gone >= far {
                break;
            }
            let Some((link, _)) = network.onward(track, path, end) else {
                break;
            };
            let Some(other) = network.track(link.track) else {
                break;
            };
            track = link.track;
            path = if other.kind == TrackKind::Switch && link.end == 0 {
                set(track).unwrap_or(network.state(track).set)
            } else {
                link.path
            };
            end = 1 - link.end.min(1);
            from = if end == 1 { 0.0 } else { other.path(path).length() };
        }
        Self(points)
    }

    /// How far something is away for the loading: what lies beside the route is as if it were just near enough. `distance` tells how far it
    /// is from a place.
    pub fn away(&self, eye: DVec3, reach: f64, distance: impl Fn(DVec3) -> f64) -> f64 {
        let away = distance(eye);
        if away >= reach && self.0.iter().any(|place| distance(*place) < BESIDE) {
            reach * 0.95
        } else {
            away
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_scenery::{Options, Scenery};
    use rsz_text::{Diagnostics, MemoryFiles};
    use rsz_track::NoNames;

    use super::*;

    /// Two tracks of a kilometre along z, a switch behind them, and one straight on.
    fn network() -> Network {
        let track = |name: &str, from: f64, to: f64| {
            format!(
                "node -1 0 {name} track normal {} 1.435 0.15 25 20 0 flat vis\nrail 4 none 0.2 0.5 0.5\n0 0.2 {from} 0\n0 0 0\n0 0 0\n0 0.2 {to} 0\n0\nendtrack\n",
                to - from
            )
        };
        let switch = "node -1 0 points track switch 33 1.435 0.15 25 20 0 flat vis\nrail 4 none 0.2 0.5 0.5\n0 0.2 2000 0\n0 0 0\n0 0 0\n0 0.2 2033 0\n0\n0 0.2 2000 0\n0 0 11\n-1.2 0 -11\n1.8 0.2 2032.9 0\n300\nendtrack\n";
        let mut files = MemoryFiles::default();
        let text =
            track("a", 0.0, 1000.0) + &track("b", 1000.0, 2000.0) + switch + &track("c", 2033.0, 5000.0);
        files.insert("scenery/a.scn", text);
        let faults = Diagnostics::default();
        let read = Scenery::read(&files, "a.scn", &Options::default(), &faults).expect("a scenery");
        Network::new(&read.entries, &NoNames, rsz_track::Settings::default(), &faults)
    }

    #[test]
    fn the_route_goes_on_over_the_tracks() {
        let network = network();
        let place = DVec3::new(0.0, 0.2, 500.0);
        let route = Ahead::from(&network, None, place, DVec3::Z, 2400.0);
        let along: Vec<f64> = route.0.iter().map(|point| point.z).collect();
        assert_eq!(along.len(), 12, "{along:?}");
        assert!(
            (along[0] - 700.0).abs() < 1.0 && (along[11] - 2900.0).abs() < 1.0,
            "{along:?}"
        );
        let back = Ahead::from(&network, None, place, DVec3::NEG_Z, 2400.0);
        let along: Vec<f64> = back.0.iter().map(|point| point.z).collect();
        assert_eq!(along.len(), 2, "to the end of the track: {along:?}");
        assert!((along[1] - 100.0).abs() < 1.0);
    }

    #[test]
    fn what_lies_beside_the_route_is_near() {
        let route = Ahead(vec![DVec3::new(0.0, 0.0, 5000.0)]);
        let distance = |of: f64| move |place: DVec3| (place.z - of).abs();
        assert_eq!(route.away(DVec3::ZERO, 1000.0, distance(300.0)), 300.0);
        assert_eq!(route.away(DVec3::ZERO, 1000.0, distance(5100.0)), 950.0);
        assert_eq!(route.away(DVec3::ZERO, 1000.0, distance(3000.0)), 3000.0);
    }
}
