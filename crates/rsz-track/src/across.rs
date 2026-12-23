// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailCrossings.cpp
//! The tracks whose rails cross those of a track on the level: they lie across it and hold it in the heat.

use rsz_core::TrackId;
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;
use rsz_scenery::{TrackKind, Way};

use crate::network::Network;
use crate::num::clamp;
use crate::track::Track;

/// Rails nearer to parallel than this run side by side, radians.
const LEAST_ANGLE: f64 = 0.03;
/// Rails farther apart in height aren't on one level, metres.
const LEVEL: f64 = 0.5;
/// Two tracks which are joined meet within this of their ends, metres.
const JOINT: f64 = 0.5;
/// The most points of a rail; more than the longest track of a scenery has metres.
const MOST_POINTS: f64 = 100_000.0;

/// The inner edge of a rail as a polyline: the points and how far along the path they are.
struct Rail {
    points: Vec<(DVec3, f64)>,
    length: f64,
}

/// Whether a track has rails which are seen.
fn has_rails(track: &Track) -> bool {
    let shape = matches!(track.kind, TrackKind::Plain | TrackKind::Switch);
    track.way == Way::Rail && shape && !track.made && track.look.is_some()
}

fn rails(track: &Track) -> Vec<Rail> {
    let half = 0.5 * f64::from(track.width).abs();
    let mut rails = Vec::new();
    for path in track.paths.iter().take(2) {
        let length = path.length();
        let steps = if path.intervals() == 1 {
            1.0
        } else {
            clamp(length.ceil(), 1.0, MOST_POINTS)
        };
        let frames: Vec<_> = (0..=steps as u32)
            .map(|step| {
                let distance = length * f64::from(step) / steps;
                (path.plan_frame(distance), distance)
            })
            .collect();
        for side in [-half, half] {
            let points = frames
                .iter()
                .map(|((point, across), at)| (*point + side * *across, *at))
                .collect();
            rails.push(Rail { points, length });
        }
    }
    rails
}

/// Where two stretches seen from above cross, as the parts of each. None for those which run side by side.
fn meet(one: [DVec3; 2], other: [DVec3; 2]) -> Option<(f64, f64)> {
    let flat = |point: DVec3| DVec2::new(point.x, point.z);
    let [a, b] = [flat(one[1] - one[0]), flat(other[1] - other[0])];
    let cross = a.perp_dot(b);
    let sine = cross.abs() / (a.length() * b.length());
    // false too for a stretch of no length
    let across = sine > math::sin(LEAST_ANGLE);
    if !across {
        return None;
    }
    let apart = flat(other[0] - one[0]);
    let (s, t) = (apart.perp_dot(b) / cross, apart.perp_dot(a) / cross);
    let on = |part: f64| (0.0..=1.0).contains(&part);
    (on(s) && on(t)).then_some((s, t))
}

/// Whether two rails cross, but for the joint of two tracks which are joined.
fn cross(one: &Rail, other: &Rail, joined: bool) -> bool {
    let near_end = |rail: &Rail, at: f64| at < JOINT || at > rail.length - JOINT;
    one.points.windows(2).any(|ours| {
        let (low, high) = (ours[0].0.min(ours[1].0), ours[0].0.max(ours[1].0));
        other.points.windows(2).any(|theirs| {
            let (first, last) = (theirs[0].0.min(theirs[1].0), theirs[0].0.max(theirs[1].0));
            if first.x > high.x || last.x < low.x || first.z > high.z || last.z < low.z {
                return false;
            }
            let Some((s, t)) = meet([ours[0].0, ours[1].0], [theirs[0].0, theirs[1].0]) else {
                return false;
            };
            let level = ours[0].0.lerp(ours[1].0, s).y - theirs[0].0.lerp(theirs[1].0, t).y;
            let at = [(ours, s), (theirs, t)].map(|(pair, part)| pair[0].1 + part * (pair[1].1 - pair[0].1));
            let at_joint = joined && near_end(one, at[0]) && near_end(other, at[1]);
            level.abs() <= LEVEL && !at_joint
        })
    })
}

impl Network {
    /// The tracks whose rails cross those of a track on the level, in the order of their numbers. Only tracks which are seen have rails.
    pub fn rails_across(&self, track: TrackId) -> Vec<TrackId> {
        let Some(owner) = self.track(track).filter(|owner| has_rails(owner)) else {
            return Vec::new();
        };
        let mut low = DVec3::MAX;
        let mut high = DVec3::MIN;
        for path in &owner.paths {
            let (start, end) = path.bounds();
            (low, high) = (low.min(start), high.max(end));
        }
        let gauge = f64::from(owner.width).abs();
        let own = rails(owner);
        let reach = 0.5 * low.distance(high) + gauge;
        let mut found = self.near(0.5 * (low + high), reach);
        found.retain(|other| {
            let theirs = &self.tracks()[other.index()];
            if *other == track || !has_rails(theirs) {
                return false;
            }
            let apart = theirs.paths.iter().all(|path| {
                let (start, end) = path.bounds();
                let margin = 0.5 * (gauge + f64::from(theirs.width).abs());
                start.x > high.x + margin
                    || end.x < low.x - margin
                    || start.z > high.z + margin
                    || end.z < low.z - margin
            });
            let joined =
                (self.state(track).links.iter().flatten().flatten()).any(|link| link.track == *other);
            !apart
                && rails(theirs)
                    .iter()
                    .any(|rail| own.iter().any(|own| cross(own, rail, joined)))
        });
        found
    }
}

#[cfg(test)]
mod tests {
    use rsz_scenery::TrackLook;

    use super::*;
    use crate::tests::{Layout, at};
    use crate::{Buckling, Settings};

    fn seen(track: &mut rsz_scenery::Track) {
        track.width = 1.435;
        track.look = Some(TrackLook {
            texture: Some("rail".into()),
            texture_length: 4.0,
            side_texture: None,
            height: 0.2,
            width: 0.5,
            slope: 1.0,
        });
    }

    #[test]
    fn the_tracks_which_lie_across() {
        let mut layout = Layout::default();
        seen(layout.plain("line", at(0.0, 0.0), at(0.0, 200.0)));
        seen(layout.plain("onward", at(0.0, 200.0), at(0.0, 400.0)));
        seen(layout.plain("across", at(-50.0, 60.0), at(50.0, 140.0)));
        let up = DVec3::new(0.0, 6.0, 0.0);
        seen(layout.plain("bridge", at(-50.0, 100.0) + up, at(50.0, 100.0) + up));
        layout.plain("unseen", at(-50.0, 90.0), at(50.0, 90.0));
        seen(layout.plain("beside", at(4.5, 0.0), at(4.5, 200.0)));
        seen(layout.switch("switch", at(0.0, 400.0)));
        let network = layout.build();
        let across = |name| network.rails_across(network.find(name).unwrap());
        assert_eq!(across("line"), [TrackId(2)]);
        assert_eq!(across("across"), [TrackId(0), TrackId(5)]);
        assert!(
            ["onward", "bridge", "unseen", "switch"]
                .iter()
                .all(|name| across(name).is_empty())
        );
    }

    #[test]
    fn a_track_lying_across_holds_one_in_the_heat() {
        let mut layout = Layout::default();
        for (name, x) in [("free", 100.0), ("held", 0.0)] {
            let track = layout.plain(name, at(x, 0.0), at(x, 200.0));
            seen(track);
            track.welded = Some(rsz_scenery::WeldedRail {
                worked: true,
                ..Default::default()
            });
        }
        seen(layout.plain("across", at(-20.0, 90.0), at(20.0, 110.0)));
        let (mut network, _) = layout.build_with(Settings {
            buckling: Buckling::Automatic,
            ..Settings::default()
        });
        network.set_rail_temperature(80.0);
        let mut effects = Vec::new();
        network.update(0.1, &mut effects);
        assert_eq!(network.weak_spots(), [TrackId(0)]);
        assert_eq!(effects, [crate::Effect::Moved { track: TrackId(0) }]);
    }
}
