// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackBedJoint.cpp, world/Track.cpp
//! How the ballast of two joined tracks which lie at different heights, or are of other widths, is led together: over a ramp of 30 degrees,
//! half of the step on each side of the joint. New with PR 195 of the original; before, the two ended in a step.

use rsz_core::glam::{DVec2, DVec3, dvec2};

/// The points of the section of the ballast: the foot and the shoulder on the right, the middle, the shoulder and the foot on the left.
/// `x` is metres to the right of the track, `y` up from the top of the rails.
pub(super) type Section = [DVec2; 5];

/// How steep a ramp is: the tangent of 30 degrees.
const SLOPE: f64 = 0.577_350_269_189_625_8;
/// A smaller step isn't seen, metres.
const LEAST: f64 = 0.001;

/// What the ballast of a track is moved by at one of its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Ramp {
    /// Each point of the section at the joint.
    pub shift: Section,
    /// How far into the track, metres.
    pub length: f64,
}

/// The ramp of a track towards the one joined to it. `facing`: both are joined by their starts or both by their ends, so the right of one
/// is the left of the other. None where there is no step.
pub(super) fn meet_halfway(own: &Section, theirs: &Section, facing: bool, limit: f64) -> Option<Ramp> {
    let mut shift = [DVec2::ZERO; 5];
    let mut step = 0.0_f64;
    for (index, shift) in shift.iter_mut().enumerate() {
        let theirs = if facing {
            let point = theirs[theirs.len() - 1 - index];
            dvec2(-point.x, point.y)
        } else {
            theirs[index]
        };
        *shift = 0.5 * (theirs - own[index]);
        step = step.max(shift.length());
    }
    let length = (step / SLOPE).min(limit);
    (step >= LEAST && step.is_finite() && length > 0.0).then_some(Ramp { shift, length })
}

impl Ramp {
    /// How much of the shift there is at a distance from the joint, 1 to 0.
    pub fn share(&self, away: f64) -> f64 {
        (1.0 - away / self.length).max(0.0)
    }

    /// Moves a point of the section, and leans its normal back as the ramp climbs along `inward`, from the joint into the track.
    pub fn lay(
        &self,
        index: usize,
        share: f64,
        across: DVec3,
        inward: DVec3,
        place: &mut DVec3,
        normal: &mut DVec3,
    ) {
        let shift = self.shift[index] * share;
        *place += across * shift.x + DVec3::Y * shift.y;
        *normal = (*normal + inward * (shift.y / self.length * normal.y)).normalize_or(*normal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(up: f64, half: f64) -> Section {
        [
            dvec2(half + 0.5, up - 0.5),
            dvec2(half, up),
            dvec2(0.0, up + 0.01),
            dvec2(-half, up),
            dvec2(-half - 0.5, up - 0.5),
        ]
    }

    // the cases and numbers of tests/unit/test_track_bed_joint.cpp

    #[test]
    fn a_step_is_climbed_at_30_degrees_half_on_each_side() {
        let (low, high) = (section(-0.08, 2.0), section(0.0, 2.0));
        let up = meet_halfway(&low, &high, false, 5.0).expect("a ramp");
        let down = meet_halfway(&high, &low, false, 5.0).expect("a ramp");
        assert!((up.length - 0.04 / 30.0_f64.to_radians().tan()).abs() < 1e-9);
        assert!((down.length - up.length).abs() < 1e-12);
        for index in 0..5 {
            let (mut one, mut other) = (low[index].extend(0.0), high[index].extend(0.0));
            let (mut first, mut second) = (DVec3::Y, DVec3::Y);
            // the joint is the end of the lower one and the start of the higher one, both run along z
            up.lay(index, up.share(0.0), DVec3::X, DVec3::NEG_Z, &mut one, &mut first);
            down.lay(
                index,
                down.share(0.0),
                DVec3::X,
                DVec3::Z,
                &mut other,
                &mut second,
            );
            assert!(one.distance(other) < 1e-9 && first.distance(second) < 1e-9);
            // lit as one slope, leaning back from where it climbs
            assert!((first.z + 0.5).abs() < 1e-9, "{first}");
        }
        assert!((low[1].y + up.shift[1].y + 0.04).abs() < 1e-12);
        assert_eq!((up.share(up.length), up.share(3.0)), (0.0, 0.0));
    }

    #[test]
    fn no_step_no_ramp() {
        let own = section(-0.05, 2.0);
        assert_eq!(meet_halfway(&own, &own, false, 5.0), None);
        assert_eq!(meet_halfway(&own, &section(-0.0485, 2.0), false, 5.0), None);
        assert_eq!(meet_halfway(&own, &section(0.0, 2.0), false, 0.0), None);
    }

    #[test]
    fn tracks_joined_end_to_end_and_of_another_width_meet() {
        let (mut narrow, wide) = (section(-0.05, 1.8), section(0.02, 2.2));
        narrow[0].x += 0.3;
        let one = meet_halfway(&narrow, &wide, true, 2.0).expect("a ramp");
        let other = meet_halfway(&wide, &narrow, true, 2.0).expect("a ramp");
        for index in 0..5 {
            let met = wide[4 - index] + other.shift[4 - index];
            assert!((narrow[index] + one.shift[index]).distance(dvec2(-met.x, met.y)) < 1e-12);
        }
    }

    #[test]
    fn a_ramp_is_no_longer_than_its_limit() {
        let (low, high) = (section(0.0, 2.0), section(1.0, 2.0));
        let ramp = meet_halfway(&low, &high, false, 10.0).expect("a ramp");
        assert!((ramp.length - 0.5 / 30.0_f64.to_radians().tan()).abs() < 1e-9);
        assert!((ramp.share(0.25) - (1.0 - 0.25 / ramp.length)).abs() < 1e-12);
        let short = meet_halfway(&low, &high, false, 0.3).expect("a ramp");
        assert!((short.length - 0.3).abs() < 1e-12);
    }
}
