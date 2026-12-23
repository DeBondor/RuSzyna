// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackBuckle.h
//! Lateral buckling of continuous welded rail in the heat: the shape of a buckle, when a track gets one and where.
//!
//! The rails, held from growing longer, press along the track with E*A*alpha*dT, and where the bed holds it too weakly
//! the track jumps out to the side. Sources: Kish, Samavedam, "Risk analysis based CWR track buckling safety
//! evaluations"; FRA, "Dynamic buckling test analyses of a high degree CWR track"; PKP PLK ST-T1-A8 (2021).

use std::f64::consts::PI;

use rsz_core::math;
use rsz_scenery::{BedGrade, Buckle, Side, WeldedRail};
use serde::{Deserialize, Serialize};

use crate::num::clamp;

/// The amplitude of a buckle of a straight track, metres.
const STRAIGHT_AMPLITUDE: f64 = 0.4;
/// The length of its main lobe, metres.
pub(crate) const STRAIGHT_LENGTH: f64 = 14.0;
/// A curve goes out less far, to its outside.
const CURVE_AMPLITUDE: f64 = 0.2;
const CURVE_LENGTH: f64 = 11.0;
/// The radius below which a track counts as a curve for the shape, metres.
pub(crate) const CURVE_RADIUS: f64 = 1500.0;
/// Between the buckle and the ends of the track, metres.
const END_MARGIN: f64 = 2.0;
/// How far the side lobes reach from the centre, in lengths of the main lobe.
const REACH: f64 = 1.5;

/// The shape of a buckle: a main lobe with a smaller one of the other way on each side of it, a cosine under a window
/// cos^2, so that the curvature runs on smoothly all along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lobes {
    /// Of the main lobe, metres: positive to the right of who goes from the start of the track.
    pub amplitude: f64,
    /// Of the main lobe between the points where it crosses the line, metres.
    pub length: f64,
    /// Its middle, metres from the start of the track.
    pub centre: f64,
}

/// The wave and the window with their derivatives.
struct Parts {
    wave: [f64; 3],
    window: [f64; 3],
}

impl Lobes {
    /// Whether there is a buckle at all.
    pub fn active(&self) -> bool {
        self.amplitude != 0.0 && self.length > 0.0
    }

    fn parts(&self, distance: f64) -> Parts {
        let from = distance - self.centre;
        let k = PI / self.length;
        let b = PI / (2.0 * REACH * self.length);
        let (sin, cos) = (math::sin(k * from), math::cos(k * from));
        let (sin2, cos2) = (math::sin(2.0 * b * from), math::cos(2.0 * b * from));
        Parts {
            wave: [cos, -k * sin, -k * k * cos],
            window: [0.5 * (1.0 + cos2), -b * sin2, -2.0 * b * b * cos2],
        }
    }

    /// Whether a place is on it.
    pub fn within(&self, distance: f64) -> bool {
        self.active() && (distance - self.centre).abs() < REACH * self.length
    }

    fn sampled(&self, distance: f64, of: impl Fn(&Parts) -> f64) -> f64 {
        if self.within(distance) {
            self.amplitude * of(&self.parts(distance))
        } else {
            0.0
        }
    }

    /// The displacement across the track at a distance along it, metres.
    pub fn offset(&self, distance: f64) -> f64 {
        self.sampled(distance, |p| p.wave[0] * p.window[0])
    }

    /// Its first derivative along the track.
    pub fn slope(&self, distance: f64) -> f64 {
        self.sampled(distance, |p| p.wave[1] * p.window[0] + p.wave[0] * p.window[1])
    }

    /// And the second: the curvature the buckle adds, 1/m, positive bending to the right.
    pub fn bend(&self, distance: f64) -> f64 {
        self.sampled(distance, |p| {
            p.wave[2] * p.window[0] + 2.0 * p.wave[1] * p.window[1] + p.wave[0] * p.window[2]
        })
    }

    /// The curvature averaged over `base` metres around a place, as a bogie feels it over its wheelbase.
    pub fn mean_bend(&self, distance: f64, base: f64) -> f64 {
        if base <= 0.0 {
            return self.bend(distance);
        }
        (self.slope(distance + 0.5 * base) - self.slope(distance - 0.5 * base)) / base
    }

    /// The curvature as a body on two bogies with their pivots `pivots` metres apart feels it.
    pub fn body_bend(&self, distance: f64, pivots: f64, base: f64) -> f64 {
        0.5 * (self.mean_bend(distance - 0.5 * pivots, base) + self.mean_bend(distance + 0.5 * pivots, base))
    }

    /// How far it reaches on each side of its centre, metres.
    pub fn reach(&self) -> f64 {
        if self.active() { REACH * self.length } else { 0.0 }
    }

    /// The largest curvature, 1/m, in the middle of the main lobe.
    pub fn peak_bend(&self) -> f64 {
        (1.0 + 2.0 / (4.0 * REACH * REACH)) * PI * PI * self.amplitude.abs() / (self.length * self.length)
    }

    /// The buckle `values` give on a track of this length, which bends away from the side `outward` (none: straight) with
    /// this radius. `place` and `way` are draws, 0 to 1, for the centre and the side not given. None: it doesn't fit.
    pub fn resolve(
        values: &Buckle,
        length: f64,
        outward: Option<Side>,
        radius: f64,
        place: f64,
        way: f64,
    ) -> Option<Self> {
        if values.amplitude <= 0.0 {
            return None;
        }
        let curve = outward.is_some() && radius > 0.0 && radius < CURVE_RADIUS;
        let lobe = match values.length {
            Some(lobe) => f64::from(lobe),
            None if curve => CURVE_LENGTH,
            None => STRAIGHT_LENGTH,
        };
        let first = REACH * lobe + END_MARGIN;
        let last = length - REACH * lobe - END_MARGIN;
        if last < first {
            return None;
        }
        let centre = match values.centre {
            Some(centre) => clamp(f64::from(centre), first, last),
            None => first + (last - first) * place,
        };
        let drawn = if way < 0.5 { Side::Left } else { Side::Right };
        let sign = match values.side.or(outward).unwrap_or(drawn) {
            Side::Left => -1.0,
            Side::Right => 1.0,
        };
        Some(Self {
            amplitude: sign * 0.001 * f64::from(values.amplitude),
            length: lobe,
            centre,
        })
    }
}

/// How long a track must be for a buckle with a main lobe this long, metres.
pub(crate) fn room(lobe: f64) -> f64 {
    2.0 * (REACH * lobe + END_MARGIN)
}

/// The buckle the temperature makes: as large as a curve or a straight one makes.
pub fn natural(curve: bool) -> Buckle {
    let (amplitude, length) = if curve {
        (CURVE_AMPLITUDE, CURVE_LENGTH)
    } else {
        (STRAIGHT_AMPLITUDE, STRAIGHT_LENGTH)
    };
    Buckle {
        amplitude: (1000.0 * amplitude) as f32,
        length: Some(length as f32),
        centre: None,
        side: None,
    }
}

/// The section of a rail by the name of its profile, square metres. 60E1 if the name tells nothing.
pub fn rail_area(profile: &str) -> f64 {
    let profile = profile.to_ascii_lowercase();
    if profile.contains("49") {
        62.92e-4
    } else if profile.contains("s42") {
        54.2e-4
    } else {
        76.70e-4
    }
}

/// The force along a rail of this section held from growing longer, newtons, `rise` kelvins above its neutral temperature.
pub fn thermal_force(area: f64, rise: f64) -> f64 {
    const MODULUS: f64 = 210e9;
    const EXPANSION: f64 = 1.15e-5;
    MODULUS * area * EXPANSION * rise
}

/// The temperature of a rail, degrees Celsius, from that of the air, the height of the sun over the horizon in degrees and
/// the clouds (0 clear, 1 overcast, above 1 it rains).
pub fn rail_temperature(air: f64, sun: f64, overcast: f64) -> f64 {
    /// A rail in full sun is warmer than the air by as much.
    const SUN_HEATING: f64 = 17.0;
    let sun = math::sin(sun * 0.017_453_292_519_943_295).max(0.0);
    air + SUN_HEATING * sun * (1.0 - clamp(overcast, 0.0, 1.0))
}

/// The rises above the neutral temperature between which a track buckles, kelvins: from `low` on under a train, which
/// takes away part of its hold sideways, from `high` on by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Under a passing train.
    pub low: f64,
    /// By itself.
    pub high: f64,
}

/// What the heat does to a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing.
    Holds,
    /// It buckles under the train.
    UnderTrain,
    /// It buckles by itself.
    ByItself,
}

impl Limits {
    /// By the state of the track; lower in a curve, which presses outwards, and on an uneven line (`side`, millimetres).
    pub fn of(track: &WeldedRail, radius: f64, side: f64) -> Self {
        let grade = if track.worked { BedGrade::Weak } else { track.grade };
        let (low, high) = match grade {
            BedGrade::Good => (40.0, 55.0),
            BedGrade::Average => (32.0, 45.0),
            BedGrade::Weak => (22.0, 32.0),
        };
        let mut less = 0.0;
        let radius = radius.abs();
        if radius > 0.0 && radius < 300.0 {
            less += 6.0;
        } else if radius > 0.0 && radius < 600.0 {
            less += 3.0;
        }
        if side > 15.0 {
            less += 3.0;
        }
        Self {
            low: low - less,
            high: high - less,
        }
    }

    /// The share of the passes of a train which buckle the track at a rise.
    pub fn chance(&self, rise: f64) -> f64 {
        if self.high <= self.low {
            return if rise >= self.high { 1.0 } else { 0.0 };
        }
        clamp((rise - self.low) / (self.high - self.low), 0.0, 1.0)
    }

    /// What happens at a rise. `train`: one goes over it hard enough; `draw` is the draw of the pass, 0 to 1.
    pub fn decide(&self, rise: f64, train: bool, draw: f64) -> Verdict {
        if rise >= self.high {
            Verdict::ByItself
        } else if train && rise >= self.low && draw < self.chance(rise) {
            Verdict::UnderTrain
        } else {
            Verdict::Holds
        }
    }
}

/// Whether a train stirs the track up: it goes fast, or brakes on it. Kilometres per hour.
pub fn stirs(speed_kmh: f64, braking: bool) -> bool {
    speed_kmh > 40.0 || (braking && speed_kmh > 5.0)
}

/// The key of the draws for a track with this name.
pub fn name_hash(name: &str) -> u64 {
    name.bytes().fold(14_695_981_039_346_656_037, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211)
    })
}

fn scramble(value: u64) -> u64 {
    let mut value = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// What a draw is for, so that the draws for one track don't go together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// A train passing.
    Pass = 1,
    /// Whether the track is a weak spot.
    Site,
    /// Where on the track the buckle is.
    Place,
    /// To which side.
    Way,
}

/// A draw, 0 to 1, always the same for the same track (`key`), seed, purpose and number.
pub fn draw(key: u64, seed: u32, purpose: Purpose, number: u64) -> f64 {
    let value = scramble(key ^ purpose as u64).wrapping_add(u64::from(seed));
    let value = scramble(scramble(value).wrapping_add(number));
    (value >> 11) as f64 / 9_007_199_254_740_992.0
}

/// Whether the heat can buckle the track on its own: one place in so many metres, and wherever the bed was worked on.
/// Elsewhere it holds far beyond the limits of its grade.
pub fn weak_spot(key: u64, seed: u32, length: f64, worked: bool) -> bool {
    const SPACING: f64 = 10_000.0;
    worked || draw(key, seed, Purpose::Site, 0) < length / SPACING
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx;

    #[test]
    fn the_force_in_a_rail_held_from_growing_longer() {
        let force = thermal_force(rail_area(""), 35.0);
        approx(force, 650e3, 0.03);
        approx(force, 665e3, 0.03);
        approx(thermal_force(13.35 * 6.4516e-4, 1.0), 20.0e3, 0.05);
        assert!(thermal_force(rail_area("49E1_rail"), 35.0) < force);
        assert_eq!(rail_area("S42"), 54.2e-4);
    }

    #[test]
    fn a_rail_is_as_warm_as_the_air_at_night_and_warmer_in_the_sun() {
        for (sun, clouds, expected) in [
            (-10.0, 0.0, 30.0),
            (90.0, 0.0, 47.0),
            (90.0, 1.0, 30.0),
            (90.0, 2.0, 30.0),
            (30.0, 0.0, 38.5),
            (60.0, 0.5, 30.0 + 17.0 * math::sin(PI / 3.0) * 0.5),
        ] {
            approx(rail_temperature(30.0, sun, clouds), expected, 1e-9);
        }
    }

    #[test]
    fn the_limits_of_the_grades() {
        let mut track = WeldedRail::default();
        let average = Limits::of(&track, 0.0, 0.0);
        assert_eq!(f64::from(track.neutral) + average.low, 58.0);
        assert_eq!(f64::from(track.neutral) + average.high, 71.0);
        track.grade = BedGrade::Good;
        assert!(Limits::of(&track, 0.0, 0.0).low > 35.0);
        track.worked = true;
        assert_eq!(
            Limits::of(&track, 0.0, 0.0),
            Limits {
                low: 22.0,
                high: 32.0
            }
        );
        let track = WeldedRail::default();
        assert_eq!(Limits::of(&track, 500.0, 0.0).low, 29.0);
        assert_eq!(Limits::of(&track, -250.0, 0.0).low, 26.0);
        assert_eq!(Limits::of(&track, 2000.0, 0.0).low, 32.0);
        assert_eq!(Limits::of(&track, 0.0, 20.0).high, 42.0);
        // FRA, the dynamic test: a curve of 233 m with a misalignment of 19 mm buckled under the train at 34 K
        let fra = Limits::of(&track, 233.0, 19.0);
        assert!(34.0 > fra.low && 34.0 < fra.high);
    }

    const LIMITS: Limits = Limits {
        low: 32.0,
        high: 45.0,
    };

    #[test]
    fn below_the_lower_limit_never_at_the_upper_one_by_itself() {
        for draw in [0.0, 0.3, 0.999] {
            assert_eq!(LIMITS.decide(31.9, true, draw), Verdict::Holds);
            assert_eq!(LIMITS.decide(31.9, false, draw), Verdict::Holds);
            assert_eq!(LIMITS.decide(45.0, false, draw), Verdict::ByItself);
            assert_eq!(LIMITS.decide(44.0, false, draw), Verdict::Holds);
        }
        approx(LIMITS.chance(32.0), 0.0, 1e-9);
        approx(LIMITS.chance(38.5), 0.5, 1e-9);
        approx(LIMITS.chance(50.0), 1.0, 1e-9);
        assert!(!stirs(30.0, false) && stirs(30.0, true) && stirs(60.0, false) && !stirs(3.0, true));
    }

    fn buckled(rise: f64, passes: u64) -> f64 {
        let key = name_hash("tor_1234");
        let buckles = |pass: &u64| {
            LIMITS.decide(rise, true, draw(key, 7, Purpose::Pass, *pass)) == Verdict::UnderTrain
        };
        (1..=passes).filter(buckles).count() as f64
    }

    #[test]
    fn the_share_of_the_passes_grows_with_the_heat() {
        approx(buckled(32.0 + 0.25 * 13.0, 4000), 1000.0, 0.1);
        approx(buckled(32.0 + 0.75 * 13.0, 4000), 3000.0, 0.05);
        assert_eq!(buckled(31.0, 4000), 0.0);
        let key = name_hash("tor_1234");
        for pass in 1..=100 {
            assert_ne!(
                draw(key, 7, Purpose::Pass, pass),
                draw(key, 8, Purpose::Pass, pass)
            );
        }
        let other = name_hash("tor_1235");
        assert_ne!(draw(other, 7, Purpose::Pass, 3), draw(key, 7, Purpose::Pass, 3));
        let draws: Vec<f64> = (1..=1000).map(|pass| draw(key, 7, Purpose::Pass, pass)).collect();
        assert!(draws.iter().all(|draw| (0.0..1.0).contains(draw)));
        approx(
            draws.iter().filter(|draw| **draw < 0.5).count() as f64,
            500.0,
            0.1,
        );
    }

    #[test]
    fn one_weak_spot_in_about_ten_kilometres() {
        let sites = (0..20_000)
            .filter(|track| weak_spot(name_hash(&format!("t{track}")), 3, 500.0, false))
            .count();
        approx(sites as f64, 1000.0, 0.1);
        assert!(weak_spot(name_hash("t1"), 3, 1.0, true));
    }

    #[test]
    fn the_shape() {
        let lobes = Lobes {
            amplitude: 0.4,
            length: 14.0,
            centre: 60.0,
        };
        approx(lobes.offset(60.0), 0.4, 1e-9);
        approx(lobes.slope(60.0), 0.0, 1e-9);
        approx(lobes.offset(53.0), 0.0, 1e-9);
        approx(lobes.offset(67.0), 0.0, 1e-9);
        approx(lobes.offset(74.0), -0.1, 1e-9);
        approx(lobes.offset(46.0), -0.1, 1e-9);
        assert_eq!(lobes.reach(), 21.0);
        for at in [39.0 + 1e-6, 81.0 - 1e-6] {
            approx(lobes.offset(at), 0.0, 1e-6);
            approx(lobes.slope(at), 0.0, 1e-6);
            approx(lobes.bend(at), 0.0, 1e-6);
        }
        assert_eq!((lobes.offset(81.5), lobes.bend(30.0)), (0.0, 0.0));
        let peak = lobes.peak_bend();
        approx(peak, 11.0 / 9.0 * PI * PI * 0.4 / (14.0 * 14.0), 1e-9);
        approx(lobes.bend(60.0), -peak, 1e-9);
        let mut last = lobes.bend(35.0);
        for step in 0..=5000 {
            let bend = lobes.bend(35.0 + 0.01 * f64::from(step));
            assert!(bend.abs() <= peak * 1.0001 && (bend - last).abs() < 0.01 * peak);
            last = bend;
        }
        let step = 0.01;
        for at in [42.0, 50.5, 55.0, 61.0, 66.0, 73.0, 79.0] {
            let (before, here, after) = (
                lobes.offset(at - step),
                lobes.offset(at),
                lobes.offset(at + step),
            );
            approx(lobes.slope(at), (after - before) / (2.0 * step), 1e-4);
            approx(
                lobes.bend(at),
                (after - 2.0 * here + before) / (step * step),
                1e-3,
            );
        }
        assert_eq!(Lobes::default().offset(60.0), 0.0);
        assert!(!Lobes::default().active());
    }

    #[test]
    fn a_bogie_feels_the_mean_over_its_wheelbase() {
        let lobes = Lobes {
            amplitude: 0.3,
            length: 20.0,
            centre: 50.0,
        };
        let peak = lobes.peak_bend();
        assert_eq!(lobes.mean_bend(50.0, 0.0), lobes.bend(50.0));
        assert!(lobes.mean_bend(50.0, 2.5).abs() > 0.95 * peak);
        for at in [32.0, 42.0, 50.0, 57.5, 64.0] {
            let part = |part: i32| lobes.bend(at - 1.25 + (f64::from(part) + 0.5) * 0.001);
            approx(
                lobes.mean_bend(at, 2.5),
                (0..2500).map(part).sum::<f64>() / 2500.0,
                1e-3,
            );
        }
        approx(
            lobes.body_bend(47.0, 0.0, 2.5),
            lobes.mean_bend(47.0, 2.5),
            1e-9,
        );
        assert!(lobes.body_bend(50.0, 17.0, 2.5).abs() < 0.5 * peak);
        let most = (0..=1200)
            .map(|step| lobes.body_bend(20.0 + 0.05 * f64::from(step), 17.0, 2.5).abs())
            .fold(0.0, f64::max);
        assert!(most < 0.95 * peak && most > 0.3 * peak);
    }

    #[test]
    fn the_equivalent_radius() {
        for (amplitude, length, radius, epsilon) in [
            (0.4, 14.0, 41.0, 0.02),
            (0.2, 11.0, 49.6, 0.02),
            (0.3, 20.0, 110.5, 0.01),
        ] {
            let lobes = Lobes {
                amplitude,
                length,
                centre: 0.0,
            };
            approx(1.0 / lobes.peak_bend(), radius, epsilon);
        }
    }

    #[test]
    fn a_buckle_is_laid_away_from_the_ends_and_out_of_a_curve() {
        let read = |text: &str| Buckle::from_attribute(text).unwrap();
        let lay = |text: &str, outward, radius, place, way| {
            Lobes::resolve(&read(text), 200.0, outward, radius, place, way).unwrap()
        };
        let straight = lay("400;18;60", None, 0.0, 0.5, 0.2);
        assert_eq!((straight.centre, straight.length), (60.0, 18.0));
        approx(straight.amplitude, -0.4, 1e-9);
        approx(lay("400;18;60", None, 0.0, 0.5, 0.7).amplitude, 0.4, 1e-9);
        let (left, right) = (Some(Side::Left), Some(Side::Right));
        assert!(lay("400;18;60", right, 400.0, 0.5, 0.2).amplitude > 0.0);
        assert!(lay("400;18;60", left, 400.0, 0.5, 0.7).amplitude < 0.0);
        assert!(lay("400;18;60;-1", right, 400.0, 0.5, 0.7).amplitude < 0.0);
        assert_eq!(lay("400;18;5", None, 0.0, 0.5, 0.2).centre, 29.0);
        assert_eq!(lay("400;18;195", None, 0.0, 0.5, 0.2).centre, 171.0);
        assert_eq!(lay("400;18", None, 0.0, 0.0, 0.2).centre, 29.0);
        assert_eq!(lay("400;18", None, 0.0, 1.0, 0.2).centre, 171.0);
        assert_eq!(lay("200", right, 400.0, 0.5, 0.2).length, CURVE_LENGTH);
        assert_eq!(lay("400", None, 0.0, 0.5, 0.2).length, STRAIGHT_LENGTH);
        assert_eq!(lay("400", right, 3000.0, 0.5, 0.2).length, STRAIGHT_LENGTH);
        let short = |length| Lobes::resolve(&read("400;18;60"), length, None, 0.0, 0.5, 0.2);
        assert!(short(57.9).is_none() && short(58.0).is_some());
        assert_eq!(room(18.0), 58.0);
        assert_eq!(natural(true).amplitude, 200.0);
        assert_eq!(natural(false).length, Some(14.0));
    }
}
