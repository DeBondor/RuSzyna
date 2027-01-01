// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailJoints.cpp, world/TrackJoints.cpp, world/TrackUneven.cpp,
// world/SwitchJoint.h
//! The joints of jointed track (PR 199 of the original, `gfx.railjoints`): where they lie along the tracks the rails run on through, how wide
//! the gap is at a temperature and how loud a wheel goes over it. The rails are as long as the wheels clatter
//! ([`Track::joint_distance`](crate::Track)), and where it isn't a length of rails they are welded.

use rsz_core::TrackId;
use rsz_scenery::{TrackKind, Way};
use serde::{Deserialize, Serialize};

use crate::network::Network;
use crate::track::Track;
use crate::uneven::rail_phase;

/// Shorter distances give the clatter of special places, metres.
pub const SHORTEST_RAIL: f64 = 6.0;
/// Longer ones (999 and the like) stand for welded track, metres.
pub const LONGEST_RAIL: f64 = 60.0;
/// The bolts in their holes let the rails open no wider, metres.
pub const MOST_GAP: f64 = 0.020;
/// The temperature of the rails at which the gaps close, degrees Celsius.
pub const CLOSING_TEMPERATURE: f64 = 45.0;
/// The clatter over a closed joint.
pub const CLOSED_CLATTER: f64 = 0.5;
/// The gap at which a wheel is as loud as the sound was made for, metres.
pub const USUAL_GAP: f64 = 0.007;
/// Half of what a fishplate takes of the rail, metres.
pub const HALF_PLATE: f64 = 0.40;
/// How much a rail grows by a degree, for its length.
const EXPANSION: f64 = 1.15e-5;
/// A joint this close to the end of a track lies on it, metres.
const END_TOLERANCE: f64 = 1e-4;
/// More joints than that on one track aren't looked for.
const MOST_JOINTS: f64 = 1e5;
/// The share of a path the blade of a switch takes of which nothing better is known.
const USUAL_BLADE: f64 = 0.65;

/// Whether a distance between the joints is a length of rails.
pub fn jointed(rail: f64) -> bool {
    rail > SHORTEST_RAIL && rail <= LONGEST_RAIL
}

/// How wide the joints between rails of this length are open, metres, with the rails at this temperature.
pub fn gap(rail: f64, temperature: f64) -> f64 {
    (EXPANSION * rail * (CLOSING_TEMPERATURE - temperature)).clamp(0.0, MOST_GAP)
}

/// By how much a gap has to open or close before it is laid again, metres.
pub const GAP_STEP: f64 = 0.000_25;

/// How loud a wheel goes over a gap, as a factor of the volume.
pub fn clatter(gap: f64) -> f64 {
    CLOSED_CLATTER + (1.0 - CLOSED_CLATTER) * gap.clamp(0.0, MOST_GAP) / USUAL_GAP
}

/// Where the joints are along a track: its start lies at `origin` along the run of the rails, which it follows forwards (`way` 1) or
/// backwards (-1). A joint where two tracks of the run meet belongs to one of them.
pub fn places(origin: f64, way: f64, length: f64, rail: f64) -> Vec<f64> {
    if !(rail > 0.0 && length > 0.0 && origin.is_finite() && length / rail < MOST_JOINTS) {
        return Vec::new();
    }
    let low = if way > 0.0 { origin } else { origin - length };
    let first = ((low - END_TOLERANCE) / rail).ceil() as i64;
    let last = ((low + length - END_TOLERANCE) / rail).ceil() as i64;
    let mut result: Vec<f64> = (first..last)
        .map(|index| {
            let place = index as f64 * rail;
            let along = if way > 0.0 { place - origin } else { origin - place };
            along.clamp(0.0, length)
        })
        .collect();
    result.sort_by(f64::total_cmp);
    result
}

/// An end of a switch or of its blades, where there always is a joint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JointOf {
    /// The start of the switch.
    Start,
    /// The end of a path of it.
    End(u8),
    /// Where the blade of a path ends in the rigid rail.
    Heel(u8),
}

/// A joint of a switch as seen from a place near it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SwitchJoint {
    /// The switch.
    pub switch: TrackId,
    /// Which of its joints.
    pub of: JointOf,
    /// The place from the joint, metres: below zero outside of the switch, above it inside.
    pub at: f64,
    /// No joint after all: the end of a part of a double slip inside of the slip.
    pub solid: bool,
}

impl SwitchJoint {
    fn inside(&self) -> bool {
        matches!(self.of, JointOf::Heel(_)) || self.at >= 0.0
    }

    /// Whether the joint lies between the place it was seen from last and this one.
    pub fn passed_since(&self, last: Option<&Self>) -> bool {
        let Some(last) = last.filter(|last| !self.solid && !last.solid) else {
            return false;
        };
        if self.switch != last.switch {
            // from one switch straight on to another one, each knows its own joints only
            return self.inside() && last.inside();
        }
        self.of == last.of && (self.at < 0.0) != (last.at < 0.0)
    }

    fn nearer(one: Option<Self>, other: Option<Self>) -> Option<Self> {
        match (one, other) {
            (Some(one), Some(other)) => Some(if one.at.abs() <= other.at.abs() {
                one
            } else {
                other
            }),
            (one, other) => one.or(other),
        }
    }
}

/// One of the parts of a double slip, by the way they are named.
fn is_slip(track: &Track) -> bool {
    track
        .name
        .as_deref()
        .is_some_and(|name| name.len() > 2 && name.contains('_') && name.ends_with(['a', 'b', 'c', 'd']))
}

impl Network {
    /// Whether a plain track has joints between its rails.
    pub fn has_rail_joints(&self, track: TrackId) -> bool {
        self.settings.rail_joints
            && self.tracks.get(track.index()).is_some_and(|track| {
                track.kind == TrackKind::Plain
                    && track.way == Way::Rail
                    && !track.is_welded
                    && jointed(f64::from(track.joint_distance))
            })
    }

    /// Whether a switch has joints at its ends and behind its blades: not without [`Settings::switch_joints`](crate::Settings).
    pub fn has_switch_joints(&self, track: TrackId) -> bool {
        self.settings.rail_joints
            && self.settings.switch_joints
            && self.tracks.get(track.index()).is_some_and(|track| {
                track.kind == TrackKind::Switch
                    && track.way == Way::Rail
                    && track.paths.len() == 2
                    && jointed(f64::from(track.joint_distance))
            })
    }

    /// Tells how long the blades of switches are, as [`Look::blade_lengths`](crate::look::Look::blade_lengths) has them; the joints
    /// behind them lie there. Without it they take 65 % of their paths.
    pub fn set_blade_lengths(&mut self, lengths: impl IntoIterator<Item = (TrackId, [f64; 2])>) {
        self.ground.blades = lengths.into_iter().collect();
    }

    fn joint_blade(&self, switch: TrackId, path: u8) -> f64 {
        let length = self.tracks[switch.index()].path(path).length();
        let known = self.ground.blades.get(&switch);
        known.map_or(USUAL_BLADE * length, |blades| {
            blades[usize::from(path & 1)].clamp(0.0, length)
        })
    }

    /// The distance of a place on a track from the joint behind it, metres, by the joints there are: those which dip, those drawn and,
    /// on a switch, those past the blades of its main path. None: the rails are welded. [`Network::rail_phase`] knows only those which dip.
    pub fn joint_phase(&self, track: TrackId, distance: f64) -> Option<f64> {
        let owner = self.tracks.get(track.index())?;
        let rail = f64::from(owner.joint_distance);
        if owner.kind == TrackKind::Switch {
            if !self.has_switch_joints(track) {
                return None;
            }
            // none along the blades, from their end on
            let past = distance - self.joint_blade(track, 0);
            return Some(if past > 0.0 { rail_phase(past, rail) } else { 0.0 });
        }
        if let Some(phase) = self.rail_phase(track, distance) {
            return Some(phase);
        }
        if !self.has_rail_joints(track) {
            return None;
        }
        let (origin, way) = self.rail_run(track)?;
        Some(rail_phase(origin + way * distance, rail))
    }

    /// The joint of a switch nearest to a place on a track: of its own, or of one joined to its ends.
    pub fn joint_of_switch(&self, track: TrackId, path: u8, distance: f64) -> Option<SwitchJoint> {
        let owner = self.tracks.get(track.index())?;
        let switch = owner.kind == TrackKind::Switch;
        if !switch && owner.kind != TrackKind::Plain {
            return None;
        }
        let path = if switch { path & 1 } else { 0 };
        let length = owner.path(path).length();
        if self.has_switch_joints(track) {
            let own = |of, at, solid| {
                Some(SwitchJoint {
                    switch: track,
                    of,
                    at,
                    solid,
                })
            };
            let heel = own(
                JointOf::Heel(path),
                distance - self.joint_blade(track, path),
                false,
            );
            let near = SwitchJoint::nearer(own(JointOf::Start, distance, false), heel);
            return SwitchJoint::nearer(near, own(JointOf::End(path), length - distance, is_slip(owner)));
        }
        let joined = |end: usize, at: f64| {
            let link = self.live[track.index()].links[usize::from(path)][end]?;
            let at_end = link.end != 0;
            self.has_switch_joints(link.track).then(|| SwitchJoint {
                switch: link.track,
                of: if at_end {
                    JointOf::End(link.path & 1)
                } else {
                    JointOf::Start
                },
                at,
                solid: at_end && is_slip(&self.tracks[link.track.index()]),
            })
        };
        SwitchJoint::nearer(joined(0, -distance), joined(1, distance - length))
    }

    /// How loud the wheels go over the joints of a track with its rails at this temperature, as a factor; 1 where none are drawn.
    pub fn joint_clatter(&self, track: TrackId, temperature: f64) -> f64 {
        if !self.has_rail_joints(track) && !self.has_switch_joints(track) {
            return 1.0;
        }
        let rail = self
            .tracks
            .get(track.index())
            .map_or(0.0, |track| f64::from(track.joint_distance));
        clatter(gap(rail, temperature))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // the cases and numbers of tests/unit/test_rail_joints.cpp

    #[test]
    fn the_gap_closes_in_the_heat_and_stops_at_the_bolts() {
        assert!((1000.0 * (gap(25.0, 10.0) - gap(25.0, 20.0)) - 2.875).abs() < 1e-9);
        assert!((1000.0 * gap(25.0, 20.0) - 7.19).abs() < 0.01);
        assert!(gap(30.0, 20.0) > gap(25.0, 20.0));
        assert_eq!((gap(25.0, CLOSING_TEMPERATURE), gap(25.0, 60.0)), (0.0, 0.0));
        assert_eq!(gap(25.0, -30.0), MOST_GAP);
    }

    #[test]
    fn the_wider_the_gap_the_louder_the_clatter() {
        assert_eq!((clatter(0.0), clatter(USUAL_GAP), clatter(-1.0)), (0.5, 1.0, 0.5));
        assert!(clatter(0.0144) > 1.4);
        assert_eq!(clatter(1.0), clatter(MOST_GAP));
        assert!(clatter(MOST_GAP) < 2.0);
    }

    #[test]
    fn only_a_length_of_rails_has_joints() {
        assert!([12.0, 25.0, 40.0, 60.0].into_iter().all(jointed));
        assert!(![-1.0, 0.0, 4.0, 6.0, 999.0, f64::NAN].into_iter().any(jointed));
    }

    #[test]
    fn joints_run_on_across_tracks_with_one_where_two_meet() {
        assert_eq!(places(0.0, 1.0, 60.0, 25.0), [0.0, 25.0, 50.0]);
        assert_eq!(places(60.0, 1.0, 40.0, 25.0), [15.0]);
        // laid against the run: the joint at 75 of it from its end at 100
        assert_eq!(places(100.0, -1.0, 40.0, 25.0), [25.0]);
        assert_eq!(places(0.0, 1.0, 25.0, 25.0), [0.0]);
        assert_eq!(places(50.0, -1.0, 25.0, 25.0), [25.0]);
        assert_eq!(places(50.0 + 1e-9, 1.0, 25.0, 25.0).len(), 1);
        assert_eq!(places(50.0 - 1e-9, 1.0, 25.0, 25.0).len(), 1);
        assert!(places(0.0, 1.0, 1e12, 7.0).is_empty() && places(f64::NAN, 1.0, 10.0, 7.0).is_empty());
    }

    #[test]
    fn an_axle_passes_the_joint_at_an_end_of_a_switch_once() {
        let see = |switch: u32, of: JointOf, at: f64, solid: bool| SwitchJoint {
            switch: TrackId(switch),
            of,
            at,
            solid,
        };
        let (start, end) = (JointOf::Start, JointOf::End(0));
        let (ahead, past) = (see(1, start, -0.4, false), see(1, start, 0.3, false));
        assert!(past.passed_since(Some(&ahead)) && ahead.passed_since(Some(&past)));
        assert!(!past.passed_since(Some(&past)) && !past.passed_since(None));
        assert!(!see(1, start, 5.0, false).passed_since(Some(&past)));
        // another end or another switch come near
        assert!(!see(1, end, -0.4, false).passed_since(Some(&past)));
        assert!(!see(2, start, -0.4, false).passed_since(Some(&past)));
        // from one switch straight on to another
        let (left, next) = (see(1, end, 0.4, false), see(2, start, 0.3, false));
        assert!(next.passed_since(Some(&left)) && left.passed_since(Some(&next)));
        assert!(see(2, JointOf::Heel(0), -0.2, false).passed_since(Some(&left)));
        assert!(!next.passed_since(Some(&see(1, end, -0.2, false))));
        assert!(!see(2, start, -0.2, false).passed_since(Some(&see(1, end, 0.3, false))));
        // inside of a double slip
        assert!(!see(2, JointOf::End(1), 0.3, true).passed_since(Some(&see(1, end, 0.4, true))));
        assert!(!see(1, end, 0.3, true).passed_since(Some(&see(1, end, -0.4, true))));
    }
}
