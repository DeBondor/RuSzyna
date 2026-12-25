// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/skyocclusion.cpp (gather_tracks, update_track_snow)
//! The tracks and roads around the camera as the renderer takes them, and the snow lying on each piece of a track.

use std::collections::BTreeMap;

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_render::ground::{Way, WayKind};
use rsz_scenery::{Surroundings, Way as TrackWay};
use rsz_track::{Cleared, Network, Snowfall};

use crate::content::Content;

/// Tracks and roads are given this far around the camera, metres.
const REACH: f64 = 380.0;
/// A bent track is given in pieces of this length, metres.
const PIECE: f64 = 8.0;
/// Half of the width of a track of 1435 mm which is kept clear, metres.
const TRACK: f32 = 1.3;
/// The most pieces.
const MOST: usize = 40_000;
/// A place so far off the end of a cleared stretch is still cleared, metres.
const SLACK: f64 = 1.0;
/// A shorter piece isn't cut off, metres.
const SHORTEST: f64 = 0.05;
/// Smaller changes of the snow on a track aren't seen, metres.
const STEP: f32 = 0.005;

/// A piece of a way, and which part of a track it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    way: Way,
    /// The track with the distances of both ends. None: no snow gathers on it, for it is a road or in a tunnel.
    part: Option<(TrackId, [f64; 2])>,
}

/// Gathers the tracks and roads around a place, on any thread.
pub fn around(content: &Content, place: DVec3) -> Vec<Stretch> {
    gather(&content.network, place)
}

fn gather(network: &Network, place: DVec3) -> Vec<Stretch> {
    let mut stretches = Vec::new();
    for id in network.near(place, REACH) {
        let Some(track) = network.track(id).filter(|track| track.look.is_some()) else {
            continue;
        };
        let (kind, half_width) = match track.way {
            TrackWay::Rail => (WayKind::Rails, TRACK.max(track.width * 0.5 + 0.55)),
            TrackWay::Road => (WayKind::Road, track.width * 0.5),
            TrackWay::Water => continue,
        };
        if !(half_width > 0.1 && half_width < 60.0) {
            continue;
        }
        let holds_snow = kind == WayKind::Rails && track.surroundings != Surroundings::Tunnel;
        for path in &track.paths {
            let length = path.length();
            let pieces = if path.tightest_radius() == 0.0 {
                // straight in the plan, but it may go up and down
                (length / 50.0).ceil()
            } else {
                (length / PIECE).ceil()
            };
            let pieces = pieces.clamp(1.0, 400.0) as u32;
            let distance = |number: u32| length * f64::from(number) / f64::from(pieces);
            for number in 0..pieces {
                let part = [distance(number), distance(number + 1)];
                let [from, to] = part.map(|distance| path.point_at(distance));
                let near = |end: DVec3| (end.x - place.x).abs().max((end.z - place.z).abs()) < REACH;
                if !(from.is_finite() && to.is_finite() && (near(from) || near(to))) {
                    continue;
                }
                stretches.push(Stretch {
                    way: Way {
                        from,
                        to,
                        half_width,
                        kind,
                        snow: None,
                    },
                    part: holds_snow.then_some((id, part)),
                });
            }
            if stretches.len() > MOST {
                return stretches;
            }
        }
    }
    stretches
}

/// The ways with the snow which came onto them since a train went there. What a passage cleared so far is cut off from the rest.
pub(super) fn with_snow(
    stretches: &[Stretch],
    swept: Option<&BTreeMap<TrackId, Cleared>>,
    snow: &Snowfall,
) -> Vec<Way> {
    let mut ways = Vec::with_capacity(stretches.len());
    for Stretch { way, part } in stretches {
        let Some((track, [from, to])) = *part else {
            ways.push(*way);
            continue;
        };
        let cleared = swept
            .and_then(|swept| swept.get(&track))
            .copied()
            .unwrap_or_default();
        let ends = cleared.stretch.map(|[from, to, _]| [from - SLACK, to + SLACK]);
        let mut begin = from;
        for end in ends.into_iter().flatten().chain([to]) {
            let end = if end >= to - SHORTEST { to } else { end };
            if end < begin + SHORTEST && end != to || begin >= to {
                continue;
            }
            let at = |distance: f64| way.from.lerp(way.to, (distance - from) / (to - from).max(1e-9));
            ways.push(Way {
                from: at(begin),
                to: at(end),
                snow: Some(cleared.depth((begin + end) * 0.5, SLACK, snow) as f32),
                ..*way
            });
            begin = end;
        }
    }
    ways
}

/// Whether the snow on the same ways is seen to be another.
pub(super) fn differ(before: &[Way], now: &[Way]) -> bool {
    before.len() != now.len()
        || before.iter().zip(now).any(|(before, now)| {
            let changed = match (before.snow, now.snow) {
                (Some(before), Some(now)) => (before - now).abs() >= STEP,
                (before, now) => before != now,
            };
            changed || before.from != now.from || before.to != now.to
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNOW: Snowfall = Snowfall {
        brought: 0.3,
        depth: 0.25,
        drift: 0.0,
    };

    fn stretch(part: Option<(TrackId, [f64; 2])>) -> Stretch {
        Stretch {
            way: Way {
                from: DVec3::ZERO,
                to: DVec3::Z * 50.0,
                half_width: TRACK,
                kind: WayKind::Rails,
                snow: None,
            },
            part,
        }
    }

    fn lying(cleared: Cleared, part: [f64; 2]) -> Vec<(f64, f64, f32)> {
        let swept = BTreeMap::from([(TrackId(3), cleared)]);
        let ways = with_snow(&[stretch(Some((TrackId(3), part)))], Some(&swept), &SNOW);
        ways.iter()
            .map(|way| (way.from.z, way.to.z, way.snow.expect("it is known")))
            .collect()
    }

    #[test]
    fn a_track_holds_what_came_since_a_train() {
        // nobody went there: no more than lies around it
        let ways = with_snow(&[stretch(Some((TrackId(3), [0.0, 50.0])))], None, &SNOW);
        assert_eq!((ways.len(), ways[0].snow), (1, Some(0.25)));
        let whole = Cleared {
            whole: 0.25,
            stretch: None,
        };
        assert_eq!(
            lying(whole, [100.0, 150.0]),
            [(0.0, 50.0, (0.3_f64 - 0.25) as f32)]
        );
        // a train is on its way over it
        let under_way = Cleared {
            whole: 0.1,
            stretch: Some([90.0, 119.0, 0.3]),
        };
        let parts = lying(under_way, [100.0, 150.0]);
        assert_eq!(parts, [(0.0, 20.0, 0.0), (20.0, 50.0, (0.3_f64 - 0.1) as f32)]);
        let inside = Cleared {
            whole: 0.1,
            stretch: Some([111.0, 119.0, 0.3]),
        };
        assert_eq!(lying(inside, [100.0, 150.0]).len(), 3);
        assert_eq!(
            lying(under_way, [200.0, 250.0]),
            [(0.0, 50.0, (0.3_f64 - 0.1) as f32)]
        );
        // a road, or a track in a tunnel
        assert_eq!(with_snow(&[stretch(None)], None, &SNOW)[0].snow, None);
    }

    #[test]
    fn only_what_is_seen_is_a_change() {
        let ways = with_snow(&[stretch(Some((TrackId(3), [0.0, 50.0])))], None, &SNOW);
        let with = |snow: f32| {
            vec![Way {
                snow: Some(snow),
                ..ways[0]
            }]
        };
        assert!(!differ(&ways, &with(0.253)) && differ(&ways, &with(0.256)));
        assert!(differ(&ways, &[]));
    }
}
