// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/windscreenwater.cpp
//! What comes at a pane of glass and what pulls at the water on it: rain and snow, the air of the speed, the weight, the blades.

use glam::{Vec2, Vec3};

use super::Blade;
use super::panes::Pane;

/// How fast rain and snow fall, m/s.
const RAIN_FALL: f32 = 7.0;
const SNOW_FALL: f32 = 1.1;
/// The smallest drop of rain which lands as one of its own, mm; the rest is mist.
pub(super) const LEAST_DROP: f32 = 0.5;
/// Water a flake brings, mm3.
const FLAKE_WATER: f32 = 1.4;

/// The rain or snow as it comes to a square metre of the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Fall {
    /// 0 to 1.
    pub heavy: f32,
    pub snow: bool,
    /// Drops above [`LEAST_DROP`] or flakes in a second.
    pub count: f32,
    /// 1 / the mean of the diameters above the least one, 1/mm.
    pub lambda: f32,
    /// m/s.
    pub speed: f32,
}

impl Fall {
    /// As many drops as the rain gives water, from 1 mm/h to 30 mm/h, in the sizes Marshall and Palmer found.
    pub fn new(heavy: f32, snow: bool) -> Self {
        let heavy = if heavy.is_finite() {
            heavy.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let rate = 1.0 + 29.0 * heavy.powf(1.5);
        let lambda = 4.1 * rate.powf(-0.21);
        let water = rate / 3600.0 * 1e6;
        let count = if heavy <= 0.0 {
            0.0
        } else if snow {
            water * 0.25 / FLAKE_WATER
        } else {
            // the share of the water in the drops above the least one, and their mean volume
            let (x, d) = (lambda * LEAST_DROP, LEAST_DROP);
            let share = (-x).exp() * (1.0 + x + x * x / 2.0 + x * x * x / 6.0);
            let mean = std::f32::consts::PI / 6.0
                * (d * d * d
                    + 3.0 * d * d / lambda
                    + 6.0 * d / (lambda * lambda)
                    + 6.0 / (lambda * lambda * lambda));
            water * share / mean
        };
        Self {
            heavy,
            snow,
            count,
            lambda,
            speed: if snow { SNOW_FALL } else { RAIN_FALL },
        }
    }
}

/// A blade in the pictures: its ends, metres. Both the same: there is none.
pub(super) fn blade_on(pane: &Pane, corner: Vec2, blade: &Blade) -> [f32; 4] {
    let flat = |place: Vec3| {
        let from = place - pane.centre;
        Vec2::new(from.dot(pane.right), from.dot(pane.up)) + pane.half
    };
    let away = |place: Vec3| (place - pane.centre).dot(pane.out).abs();
    let (from, to) = (flat(blade.from), flat(blade.to));
    let middle = (from + to) * 0.5;
    let reaches = away(blade.from).max(away(blade.to)) < 0.2 + pane.bent
        && middle.cmpgt(Vec2::splat(-0.5)).all()
        && middle.cmplt(pane.half * 2.0 + 0.5).all()
        && (to - from).length() > 0.02
        && from.is_finite()
        && to.is_finite();
    if reaches {
        let (from, to) = (from + corner, to + corner);
        [from.x, from.y, to.x, to.y]
    } else {
        [0.0; 4]
    }
}

/// How the air, the rain and the weight act along a pane. `up`, `air`: in the frame of the cab.
pub(super) fn forces(pane: &Pane, up: Vec3, air: Vec3, fall: &Fall) -> ([f32; 4], [f32; 4], [f32; 3]) {
    let flat = |way: Vec3| Vec2::new(way.dot(pane.right), way.dot(pane.up));
    let climb = flat(up);
    let rise = if climb.length() > 0.1 {
        climb.normalize()
    } else {
        Vec2::ZERO
    };
    let along = flat(air);
    let coming = air - up * fall.speed;
    let facing = -coming.dot(pane.out);
    let glancing = flat(coming);
    let flat_share = glancing.length() / coming.length().max(1e-3);
    let forward = glancing.normalize_or(Vec2::X);
    (
        [-climb.x, -climb.y, rise.x, rise.y],
        [along.x, along.y, -air.dot(pane.out), facing],
        [forward.x, forward.y, flat_share],
    )
}

#[cfg(test)]
mod tests {
    use super::super::panes::Panes;
    use super::*;

    #[test]
    fn heavy_rain_brings_more_and_larger_drops() {
        let (light, heavy) = (Fall::new(0.1, false), Fall::new(1.0, false));
        assert!(
            light.count > 50.0 && heavy.count > 5.0 * light.count,
            "{light:?} {heavy:?}"
        );
        assert!(heavy.lambda < light.lambda, "the mean is larger");
        // the drops bring no more water than falls
        let mean = 3.0 * std::f32::consts::PI / 6.0;
        assert!(heavy.count * mean * 0.1 < 30.0 / 3600.0 * 1e6);
        assert_eq!(Fall::new(0.0, false).count, 0.0);
        assert_eq!(Fall::new(f32::NAN, true).count, 0.0);
        assert!(Fall::new(0.5, true).speed < Fall::new(0.5, false).speed);
    }

    fn windscreen() -> Pane {
        let lean = Vec3::new(0.0, 0.94, -0.34).normalize();
        let corners = [
            Vec3::new(-0.5, 2.0, 5.0),
            Vec3::new(0.5, 2.0, 5.0),
            Vec3::new(0.5, 2.0, 5.0) + lean * 0.8,
            Vec3::new(-0.5, 2.0, 5.0) + lean * 0.8,
        ];
        let triangles = [[0, 1, 2], [0, 2, 3]].map(|which| (which.map(|at| corners[at]), [Vec2::ZERO; 3]));
        Panes::of_mesh(triangles, Vec3::new(0.0, 2.0, 3.0), None).list()[0].clone()
    }

    #[test]
    fn the_air_of_the_speed_meets_the_windscreen() {
        let pane = windscreen();
        let fall = Fall::new(0.5, false);
        let (weight, flow, _) = forces(&pane, Vec3::Y, Vec3::ZERO, &fall);
        assert!(
            weight[1] < -0.9 && weight[0].abs() < 1e-5,
            "water runs down: {weight:?}"
        );
        // standing still the glass that leans back catches a little of the rain
        assert!((1.0..4.0).contains(&flow[3]), "{flow:?}");
        // the cab goes ahead with 40 m/s, so the air comes from there
        let (_, flow, splash) = forces(&pane, Vec3::Y, Vec3::NEG_Z * 40.0, &fall);
        assert!(flow[2] > 35.0 && flow[3] > 35.0, "{flow:?}");
        assert!(flow[1] > 10.0, "and up along the glass: {flow:?}");
        assert!(splash[1] > 0.9);
        // glass at the back gets none of it
        let (_, flow, _) = forces(&pane, Vec3::Y, Vec3::Z * 40.0, &fall);
        assert!(flow[3] < 0.0);
    }

    #[test]
    fn a_blade_is_found_on_the_pane_it_touches() {
        let pane = windscreen();
        let corner = Vec2::new(0.1, 0.2);
        let blade = Blade {
            from: Vec3::new(0.0, 2.05, 5.03),
            to: Vec3::new(0.0, 2.6, 4.83),
        };
        let line = blade_on(&pane, corner, &blade);
        let long = Vec2::new(line[2] - line[0], line[3] - line[1]).length();
        assert!((0.5..0.62).contains(&long), "{line:?}");
        assert!((line[0] - 0.6).abs() < 1e-4, "in the middle: {line:?}");
        let elsewhere = Blade {
            from: blade.from + Vec3::Z,
            to: blade.to + Vec3::Z,
        };
        assert_eq!(blade_on(&pane, corner, &elsewhere), [0.0; 4]);
    }
}
