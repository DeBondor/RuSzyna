// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackUneven.h
//! How an uneven track strays from its design: a field of waves over the whole world, the same for who draws the rails
//! and for who rides on them.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use rsz_core::glam::DVec3;
use rsz_core::math;

use crate::num::clamp;

/// Amplitude of the field up and down for a millimetre of `uneven`, metres.
pub const UP_PER_MM: f64 = 0.00229;
/// The same to the sides.
pub const SIDE_PER_MM: f64 = 0.0031;
/// The share of the vertical amplitude the rails settle apart by.
const CROSS_SHARE: f64 = 0.35;
/// The length over which a track goes from the value at its end to its own, metres.
const FADE: f64 = 20.0;
/// The depth of the dip at a joint for a millimetre of `uneven`, millimetres.
pub(crate) const DIP_SHARE: f64 = 0.4;
/// The reach of the dip on each side of a joint, metres.
pub(crate) const DIP_REACH: f64 = 3.0;
/// The largest unevenness, millimetres.
pub(crate) const MOST: f64 = 100.0;

/// How uneven a track is at a place, millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Amounts {
    /// Up and down.
    pub up: f64,
    /// To the sides.
    pub side: f64,
    /// One rail against the other.
    pub cross: f64,
}

impl Amounts {
    pub(crate) const MOST: Self = Self {
        up: MOST,
        side: MOST,
        cross: MOST,
    };

    /// The lower one of each.
    #[must_use]
    pub fn least(self, other: Self) -> Self {
        Self {
            up: self.up.min(other.up),
            side: self.side.min(other.side),
            cross: self.cross.min(other.cross),
        }
    }

    /// Whether there is any.
    pub fn any(self) -> bool {
        self.up > 0.0 || self.side > 0.0 || self.cross > 0.0
    }

    /// The shakes of the cab which the ride on such a track stands in for, so they shouldn't be made up as well: the sway
    /// from the lateral acceleration, and the jolts drawn at random.
    pub fn replaced_shakes(self) -> (bool, bool) {
        (self.side > 0.0, self.up > 0.0 || self.side > 0.0)
    }
}

impl From<rsz_scenery::UnevenPath> for Amounts {
    fn from(path: rsz_scenery::UnevenPath) -> Self {
        Self {
            up: f64::from(path.up),
            side: f64::from(path.side),
            cross: f64::from(path.cross),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Wave {
    x: f64,
    z: f64,
    phase: f64,
    share: f64,
}

fn waves<const COUNT: usize>(turn: f64, lengths: [f64; COUNT], shares: [f64; COUNT]) -> [Wave; COUNT] {
    let golden = PI * (3.0 - 5.0_f64.sqrt());
    std::array::from_fn(|i| {
        let number = TAU / lengths[i];
        let place = i as f64;
        let heading = turn + golden * place;
        Wave {
            x: number * math::cos(heading),
            z: number * math::sin(heading),
            phase: golden * (place + 1.0) * (1.0 + 3.0 * turn),
            share: shares[i],
        }
    })
}

fn sum(waves: &[Wave], point: DVec3) -> f64 {
    let height = |wave: &Wave| wave.share * math::sin(wave.x * point.x + wave.z * point.z + wave.phase);
    // from 0 on, as the original adds them
    waves.iter().fold(0.0, |total, wave| total + height(wave))
}

/// The waves the ground under every uneven track is made of.
#[derive(Clone, Debug)]
pub struct Field {
    up: [Wave; 8],
    x: [Wave; 8],
    z: [Wave; 8],
    tilt_x: [Wave; 3],
    tilt_z: [Wave; 3],
}

impl Default for Field {
    fn default() -> Self {
        const LENGTHS: [f64; 8] = [7.0, 10.1, 14.5, 20.9, 30.1, 43.4, 62.5, 90.0];
        const SHARES: [f64; 8] = [0.0435, 0.0617, 0.082, 0.1045, 0.1294, 0.1579, 0.1909, 0.23];
        const TILTS: [f64; 3] = [23.9, 31.7, 41.9];
        Self {
            up: waves(
                0.0,
                [8.0, 11.6, 16.9, 24.6, 35.8, 52.0, 75.6, 110.0],
                [0.0761, 0.1058, 0.1393, 0.176, 0.2175, 0.2651, 0.3215, 0.3887],
            ),
            x: waves(1.1, LENGTHS, SHARES),
            z: waves(2.3, LENGTHS, SHARES),
            tilt_x: waves(0.7, TILTS, [1.0 / 3.0; 3]),
            tilt_z: waves(2.9, TILTS, [1.0 / 3.0; 3]),
        }
    }
}

impl Field {
    /// The field at a point, up to about 1 along each axis.
    pub fn at(&self, point: DVec3) -> DVec3 {
        DVec3::new(sum(&self.x, point), sum(&self.up, point), sum(&self.z, point))
    }

    /// How far the rails settle apart at a point of a track with this vector across it.
    pub fn level(&self, point: DVec3, across: DVec3) -> f64 {
        CROSS_SHARE * (across.x * sum(&self.tilt_x, point) + across.z * sum(&self.tilt_z, point))
    }

    /// How the field up and down turns a track about its axis.
    pub fn roll(&self, point: DVec3, across: DVec3, gauge: f64) -> f64 {
        let half = across * (0.5 * gauge);
        (sum(&self.up, point - half) - sum(&self.up, point + half)) / gauge
    }
}

/// A value along a track: `full` inside, going over to the values at the ends near them.
fn along(full: f64, start: f64, end: f64, distance: f64, length: f64) -> f64 {
    let smooth = |share: f64| {
        let share = clamp(share, 0.0, 1.0);
        share * share * (3.0 - 2.0 * share)
    };
    let ends = if length > 0.0 {
        start + (end - start) * smooth(distance / length)
    } else {
        start
    };
    ends + (full - ends) * smooth(distance / FADE).min(smooth((length - distance) / FADE))
}

/// The same for all of the amounts. `ends` are the values at the start and at the end.
pub fn amounts_along(full: Amounts, ends: [Amounts; 2], distance: f64, length: f64) -> Amounts {
    let [start, end] = ends;
    Amounts {
        up: along(full.up, start.up, end.up, distance, length),
        side: along(full.side, start.side, end.side, distance, length),
        cross: along(full.cross, start.cross, end.cross, distance, length),
    }
}

/// The dip at the joint near a place, metres. `phase` is the distance from the joint behind, `rail` the length of a rail,
/// `depth` that of the dips in the track, `ends` at its ends, millimetres.
pub(crate) fn joint_dip(
    phase: f64,
    rail: f64,
    depth: f64,
    ends: [f64; 2],
    distance: f64,
    length: f64,
) -> f64 {
    let from_joint = if rail - phase < phase { rail - phase } else { phase };
    if from_joint >= DIP_REACH {
        return 0.0;
    }
    0.001 * dip(from_joint) * along(depth, ends[0], ends[1], distance, length)
}

/// The shape of a dip, 1 at the joint.
fn dip(from_joint: f64) -> f64 {
    if from_joint >= DIP_REACH {
        return 0.0;
    }
    let height = math::cos(FRAC_PI_2 * from_joint / DIP_REACH);
    height * height
}

/// The distance from the joint behind.
pub(crate) fn rail_phase(along: f64, rail: f64) -> f64 {
    let phase = along % rail;
    if phase < 0.0 { phase + rail } else { phase }
}

/// How much of the displacement of the rails a point of the ballast takes, by its depth under them. The foot stays.
pub(crate) fn bed_share(depth: f64, rail: f64, height: f64) -> f64 {
    if height > 0.0 {
        clamp(1.0 - (depth - rail) / height, 0.0, 1.0)
    } else {
        1.0
    }
}

/// The offset without its share along the track.
pub(crate) fn across_only(offset: DVec3, across: DVec3) -> DVec3 {
    across * offset.dot(across) + DVec3::new(0.0, offset.y, 0.0)
}

/// The cant where two tracks meet: halfway, but a switch takes that of the plain track.
pub(crate) fn joint_roll(own: f32, their: f32, switch: bool, their_switch: bool) -> f32 {
    if switch == their_switch {
        0.5 * (own + their)
    } else if switch {
        their
    } else {
        own
    }
}

#[cfg(test)]
mod tests {
    use rsz_scenery::Uneven;

    use super::*;
    use crate::approx;
    use crate::segment::across_of;

    fn amounts(up: f64, side: f64, cross: f64) -> Amounts {
        Amounts { up, side, cross }
    }

    #[test]
    fn the_cab_keeps_what_the_ride_does_not_stand_in_for() {
        let cases = [
            ((18.0, 18.0, 18.0), (true, true)),
            ((0.0, 0.0, 0.0), (false, false)),
            ((18.0, 0.0, 0.0), (false, true)),
            ((0.0, 18.0, 0.0), (true, true)),
            ((0.0, 0.0, 18.0), (false, false)),
        ];
        for ((up, side, cross), expected) in cases {
            assert_eq!(amounts(up, side, cross).replaced_shakes(), expected);
        }
    }

    fn deviation(values: &[f64]) -> f64 {
        let count = values.len() as f64;
        let mean = values.iter().sum::<f64>() / count;
        (values.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / count).sqrt()
    }

    fn peak(values: &[f64]) -> f64 {
        let mut values: Vec<f64> = values.iter().map(|value| value.abs()).collect();
        values.sort_by(f64::total_cmp);
        values[values.len() * 999 / 1000]
    }

    fn chord(line: &[f64], half: usize) -> impl Iterator<Item = f64> + '_ {
        (half..line.len() - half).map(move |i| line[i] - 0.5 * (line[i - half] + line[i + half]))
    }

    /// Appendix 1 of Id-14, class C at 80 km/h: 18 mm vertically, 17 mm sideways, 16 mm of twist on 5 m, gauge +10/-8 mm,
    /// 20 mm of cross level, J = 5.3.
    #[test]
    fn measures_as_the_limits_for_its_value() {
        const LINES: usize = 36;
        const BASE: usize = 10;
        let field = Field::default();
        let (up_mm, side_mm) = (UP_PER_MM * 18.0 * 1000.0, SIDE_PER_MM * 18.0 * 1000.0);
        let mut found = [0.0; 8];
        for line in 0..LINES {
            let number = line as f64;
            let heading = PI * (number + 0.37) / LINES as f64;
            let start = DVec3::new(
                7919.0 * math::sin(number * 1.7),
                0.0,
                6577.0 * math::cos(number * 2.3),
            );
            let along = DVec3::new(math::cos(heading), 0.0, math::sin(heading));
            let across = DVec3::new(-along.z, 0.0, along.x);
            let points: Vec<DVec3> = (0..4000)
                .map(|i| start + along * (f64::from(i) * 0.5))
                .collect();
            let rail = |sign: f64| -> (Vec<f64>, Vec<f64>) {
                let stray = |point: &DVec3| {
                    let stray = field.at(*point + across * (sign * 0.5 * 1.435));
                    let up = (stray.y - sign * 0.5 * field.level(*point, across)) * up_mm;
                    (up, stray.dot(across) * side_mm)
                };
                points.iter().map(stray).unzip()
            };
            let rails = [rail(1.0), rail(-1.0)];
            let (up, side) = ([&rails[0].0, &rails[1].0], [&rails[0].1, &rails[1].1]);
            let verticals: Vec<f64> = up.iter().flat_map(|line| chord(line, BASE)).collect();
            let horizontals: Vec<f64> = side.iter().flat_map(|line| chord(line, BASE)).collect();
            let levels: Vec<f64> = (0..points.len()).map(|i| up[0][i] - up[1][i]).collect();
            let gauges: Vec<f64> = (0..points.len()).map(|i| side[0][i] - side[1][i]).collect();
            let twists: Vec<f64> = (0..points.len() - BASE)
                .map(|i| levels[i + BASE] - levels[i])
                .collect();
            let centres: Vec<DVec3> = points.iter().map(|point| field.at(*point)).collect();
            let away: Vec<f64> = centres.iter().map(|stray| stray.y * up_mm).collect();
            let aside: Vec<f64> = centres
                .iter()
                .map(|stray| stray.dot(across) * side_mm)
                .collect();
            let j = (deviation(&verticals)
                + deviation(&horizontals)
                + deviation(&twists)
                + 0.5 * deviation(&gauges))
                / 3.5;
            let peaks = [&verticals, &horizontals, &twists, &gauges, &levels, &away, &aside].map(|v| peak(v));
            for (sum, value) in found.iter_mut().zip(peaks.into_iter().chain([j])) {
                *sum += value / LINES as f64;
            }
        }
        let [vertical, horizontal, twist, gauge, level, away, aside, j] = found;
        approx(vertical, 18.0, 0.1);
        approx(horizontal, 17.0, 0.2);
        approx(twist, 16.0, 0.2);
        approx(gauge, 10.0, 0.2);
        approx(level, 20.0, 0.1);
        approx(j, 5.3, 0.2);
        assert!(away < 60.0 && aside < 50.0, "{away} {aside}");
    }

    #[test]
    fn a_place_strays_the_same_every_time() {
        let field = Field::default();
        let place = DVec3::new(1234.5, 0.0, -678.9);
        let stray = field.at(place);
        approx(stray.x, 0.158_385_385_505, 1e-9);
        approx(stray.y, 0.356_190_053_667, 1e-9);
        approx(stray.z, 0.200_372_098_150, 1e-9);
        approx(field.level(place, DVec3::X), 0.35 * -0.178_598_957_983, 1e-9);
        approx(field.level(place, DVec3::Z), 0.35 * -0.868_291_889_902, 1e-9);
    }

    #[test]
    fn tracks_laid_towards_each_other_meet_at_one_cant() {
        let field = Field::default();
        let place = DVec3::new(812.25, 0.0, 3071.5);
        let across = DVec3::new(0.6, 0.0, -0.8);
        approx(field.level(place, -across), -field.level(place, across), 1e-9);
        approx(
            field.roll(place, -across, 1.435),
            -field.roll(place, across, 1.435),
            1e-9,
        );
        let mut last = field.level(place, DVec3::X);
        for step in 1..=3600 {
            let heading = TAU * f64::from(step) / 3600.0;
            let value = field.level(place, DVec3::new(math::cos(heading), 0.0, math::sin(heading)));
            assert!((value - last).abs() < 0.002);
            last = value;
        }
    }

    #[test]
    fn the_field_stays_within_its_bound() {
        let field = Field::default();
        let (mut most, mut highest) = (0.0_f64, 0.0_f64);
        for i in 0..20_000 {
            let i = f64::from(i);
            let stray = field.at(DVec3::new(i * 3.7 - 30_000.0, 0.0, i * -2.9 + 41_000.0));
            most = most.max(stray.x.abs()).max(stray.z.abs());
            highest = highest.max(stray.y.abs());
        }
        assert!(most <= 1.0 && most > 0.5);
        assert!(highest <= 1.69 && highest > 0.5);
    }

    #[test]
    fn the_attribute_goes_by_the_entry_it_is_written_into() {
        let declared = |text: &str, switch: bool, path: usize| {
            Amounts::from(Uneven::from_attribute(text, switch).path(!switch, path))
        };
        assert_eq!(declared("18;;22;19", true, 0), amounts(22.0, 19.0, 0.0));
        assert_eq!(declared("18;;22;19", true, 1).up, 22.0);
        assert_eq!(declared("14;35;16;17", true, 1), amounts(35.0, 35.0, 0.0));
        assert_eq!(declared("18;;30", false, 0), amounts(18.0, 30.0, 18.0));
        assert_eq!(declared("500;-3;x", false, 0), amounts(0.0, 100.0, 100.0));
    }

    #[test]
    fn each_component_comes_to_its_neighbours_along_a_track() {
        let full = amounts(18.0, 16.0, 14.0);
        let ends = [amounts(5.0, 4.0, 3.0), amounts(7.0, 8.0, 9.0)];
        assert_eq!(amounts_along(full, ends, 0.0, 500.0), ends[0]);
        assert_eq!(amounts_along(full, ends, 250.0, 500.0), full);
        assert_eq!(amounts_along(full, ends, 500.0, 500.0), ends[1]);
        assert_eq!(
            amounts(14.0, 9.0, 0.0).least(amounts(7.0, 35.0, 3.0)),
            amounts(7.0, 9.0, 0.0)
        );
    }

    #[test]
    fn axles_do_not_stray_along_the_track() {
        let across = DVec3::new(0.6, 0.0, -0.8);
        let along = DVec3::new(0.8, 0.0, 0.6);
        let moved = across_only(across * 0.03 + along * 0.05 + DVec3::new(0.0, 0.02, 0.0), across);
        approx(moved.dot(along), 0.0, 1e-9);
        approx(moved.dot(across), 0.03, 1e-9);
        approx(moved.y, 0.02, 1e-9);
    }

    #[test]
    fn a_path_of_no_length_gives_no_vector_across() {
        let none = DVec3::ZERO;
        assert_eq!(across_of(none, none), none);
        approx(across_of(DVec3::new(3.0, 0.0, 4.0), none).length(), 1.0, 1e-9);
        assert_eq!(across_of(none, DVec3::Z * 10.0), DVec3::NEG_X);
        approx(across_of(DVec3::Y * 5.0, DVec3::Z * 10.0).length(), 1.0, 1e-9);
    }

    #[test]
    fn the_cant_at_a_joint() {
        assert_eq!(joint_roll(0.1, -0.1, true, true), 0.0);
        approx(joint_roll(0.2, 0.4, false, false).into(), 0.3, 1e-6);
        assert_eq!(joint_roll(0.1, 0.0, true, false), 0.0);
        assert_eq!(joint_roll(0.0, 0.1, false, true), 0.0);
    }

    #[test]
    fn the_value_along_a_track_meets_its_neighbours() {
        assert_eq!(along(20.0, 5.0, 7.0, 0.0, 500.0), 5.0);
        assert_eq!(along(20.0, 5.0, 7.0, 500.0, 500.0), 7.0);
        assert_eq!(along(20.0, 5.0, 7.0, 250.0, 500.0), 20.0);
        assert_eq!(along(20.0, 20.0, 20.0, 3.0, 500.0), 20.0);
        // a short track between ends of no value hardly strays
        assert!(along(20.0, 0.0, 0.0, 2.5, 5.0) < 1.0);
        // a switch of more than the track: the track starts at the value of the switch
        assert_eq!(along(18.0, 35.0, 18.0, 0.0, 500.0), 35.0);
        assert_eq!(along(18.0, 35.0, 18.0, FADE, 500.0), 18.0);
        approx(along(18.0, 35.0, 35.0, 0.25, 0.5), 35.0, 0.01);
        assert_eq!(along(35.0, 7.0, 35.0, 0.0, 30.0), 7.0);
        assert_eq!(along(35.0, 7.0, 35.0, 30.0, 30.0), 35.0);
        let mut last = along(18.0, 35.0, 0.0, 0.0, 500.0);
        for step in 1..=2000 {
            let value = along(18.0, 35.0, 0.0, f64::from(step) * 0.25, 500.0);
            assert!((value - last).abs() < 0.5);
            last = value;
        }
    }

    #[test]
    fn the_foot_of_the_ballast_stays_where_it_was() {
        let (rail, height) = (0.18, 0.38);
        assert_eq!(bed_share(0.0, rail, height), 1.0);
        assert_eq!(bed_share(rail, rail, height), 1.0);
        approx(bed_share(rail + 0.5 * height, rail, height), 0.5, 1e-9);
        approx(bed_share(rail + height, rail, height), 0.0, 1e-9);
        assert_eq!(bed_share(rail + 2.0 * height, rail, height), 0.0);
        assert_eq!(bed_share(rail + 1.0, rail, 0.0), 1.0);
    }

    #[test]
    fn the_rails_dip_around_a_joint() {
        assert_eq!(dip(0.0), 1.0);
        approx(dip(1.0), 0.75, 0.01);
        assert_eq!(dip(DIP_REACH), 0.0);
        approx(rail_phase(26.0, 25.0), 1.0, 1e-9);
        approx(rail_phase(-1.0, 25.0), 24.0, 1e-9);
        approx(
            joint_dip(24.0, 25.0, 6.0, [6.0; 2], 24.0, 500.0),
            0.006 * dip(1.0),
            1e-9,
        );
        assert_eq!(joint_dip(12.0, 25.0, 6.0, [6.0; 2], 12.0, 500.0), 0.0);
    }
}
