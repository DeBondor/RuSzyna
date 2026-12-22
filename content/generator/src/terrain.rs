// SPDX-License-Identifier: MPL-2.0
//! The land around the line: how high it is everywhere, and the surfaces the scenery draws.
//!
//! The land is a net of cross sections of the line. Cuttings and embankments come from one rule: beside the track the land
//! may be at most so much higher or lower as a slope of 1 to 1.5 allows.

use crate::line::{Line, RAIL};
use crate::math::{Dice, V3, num, nums, smooth, v};
use std::fmt::Write;

/// The tunnel, from portal to portal.
pub const TUNNEL: (f64, f64) = (2080.0, 2200.0);
/// The level crossing.
pub const CROSSING: f64 = 1560.0;
/// The ground beside the ballast, from the height of the rail foot.
pub const FORMATION: f64 = -0.32;
/// The inside of the tunnel: half its width, the height of its straight walls, and of its crown, from the ground.
const TUNNEL_SIZE: (f64, f64, f64) = (2.9, 4.6, 7.3);
/// Metres sideways for one metre up.
const SLOPE: f64 = 1.5;
/// The sections go this far beyond the ends of the line.
const BEYOND: f64 = 50.0;
/// Where the net has its lines, from the edge of the level ground beside the tracks.
const ASIDE: [f64; 13] = [
    0.0, 1.2, 3.0, 6.0, 10.0, 16.0, 26.0, 40.0, 60.0, 90.0, 130.0, 180.0, 250.0,
];
/// Half of the width of the road with its shoulders.
const ROAD_HALF: f64 = 3.6;

/// Whether a place of the line is in the tunnel.
pub fn in_tunnel(s: f64) -> bool {
    s > TUNNEL.0 && s < TUNNEL.1
}

/// The height of the land.
#[derive(Clone, Debug)]
pub struct Land<'a> {
    line: &'a Line,
    /// Values of a smooth noise at the corners of a grid.
    noise: Vec<f64>,
}

const NOISE: usize = 64;

impl<'a> Land<'a> {
    pub fn new(line: &'a Line) -> Self {
        let mut dice = Dice::new(20);
        Self {
            line,
            noise: (0..NOISE * NOISE).map(|_| dice.range(-1.0, 1.0)).collect(),
        }
    }

    fn noise(&self, x: f64, z: f64) -> f64 {
        let (i, j) = (x.floor(), z.floor());
        let (fx, fz) = (smooth(0.0, 1.0, x - i), smooth(0.0, 1.0, z - j));
        let at = |a: f64, b: f64| {
            let n = NOISE as f64;
            self.noise[(b.rem_euclid(n) as usize) * NOISE + a.rem_euclid(n) as usize]
        };
        let low = at(i, j) + (at(i + 1.0, j) - at(i, j)) * fx;
        let high = at(i, j + 1.0) + (at(i + 1.0, j + 1.0) - at(i, j + 1.0)) * fx;
        low + (high - low) * fz
    }

    /// The land as it was before the railway came.
    fn natural(&self, s: f64, right: f64) -> f64 {
        let place = self.line.at(s);
        let p = place.beside(right, 0.0);
        let far = right.abs();
        let hill = smooth(1960.0, 2090.0, s) * (1.0 - smooth(2190.0, 2330.0, s));
        // a valley which the line crosses on an embankment
        let valley = smooth(1640.0, 1760.0, s) * (1.0 - smooth(1800.0, 1920.0, s));
        let waves = self.noise(p.x / 70.0, p.z / 70.0) * 1.3 * smooth(4.0, 70.0, far)
            + self.noise(p.x / 190.0 + 9.0, p.z / 190.0) * 3.0 * smooth(20.0, 160.0, far);
        let edge = smooth(140.0, 280.0, far) * 20.0;
        place.at.y + FORMATION + hill * (12.5 - 0.00012 * far * far) - valley * 3.2 + waves + edge
    }

    /// How far to the left and to the right the ground is level for the railway.
    pub fn level(s: f64) -> (f64, f64) {
        let a = smooth(-60.0, 20.0, s) * (1.0 - smooth(700.0, 780.0, s));
        let b = smooth(2990.0, 3070.0, s) * (1.0 - smooth(3780.0, 3860.0, s));
        (3.4 + 22.0 * a + 30.0 * b, 3.4 + 34.0 * a + 24.0 * b)
    }

    /// How far to the left and to the right the ground is gravel.
    fn bed(s: f64) -> (f64, f64) {
        let (l, r) = Self::level(s);
        // of the level ground of a station the side with the other tracks, or the platform
        let (tracks, platform) = (9.4 / 22.0, 3.6 / 34.0);
        let (left, right) = if s < 2000.0 {
            (tracks, platform)
        } else {
            (3.6 / 30.0, 9.4 / 24.0)
        };
        (3.4 + (l - 3.4) * left, 3.4 + (r - 3.4) * right)
    }

    /// The surface of the road over the crossing, whose axis crosses the line at a right angle.
    pub fn road(&self, right: f64) -> f64 {
        let track = self.line.at(CROSSING).at.y + RAIL - 0.02;
        let land = self.natural(CROSSING, right) + 0.12;
        track + (land - track) * smooth(5.0, 55.0, right.abs())
    }

    /// The land with cuttings, embankments and the road, but without the hole of the tunnel.
    fn shaped(&self, s: f64, right: f64) -> f64 {
        let level = self.line.at(s).at.y + FORMATION;
        let (l, r) = Self::level(s);
        let away = if right < 0.0 { -right - l } else { right - r }.max(0.0) / SLOPE;
        let h = self.natural(s, right).clamp(level - away, level + away);
        let from_road = ((s - CROSSING).abs() - ROAD_HALF).max(0.0) / SLOPE;
        if from_road > 12.0 {
            return h;
        }
        let road = self.road(right) - 0.14;
        h.clamp(road - from_road, road + from_road)
    }

    /// The height of the ground somebody stands on beside the line; over the tunnel, that of the hill.
    pub fn height(&self, s: f64, right: f64) -> f64 {
        if in_tunnel(s) {
            self.natural(s, right)
        } else {
            self.shaped(s, right)
        }
    }

    /// A point of the ground.
    pub fn at(&self, s: f64, right: f64) -> V3 {
        let p = self.line.beside(s, right, 0.0);
        v(p.x, self.height(s, right), p.z)
    }

    fn sections() -> Vec<f64> {
        let mut out: Vec<f64> = (0..)
            .map(|i| -BEYOND + 25.0 * f64::from(i))
            .take_while(|s| *s <= crate::line::LENGTH + BEYOND)
            .collect();
        // close together where the road crosses
        out.retain(|s| (s - CROSSING).abs() > 14.0);
        out.extend([-14.0, -8.0, -4.6, -ROAD_HALF, 0.0, ROAD_HALF, 4.6, 8.0, 14.0].map(|d| CROSSING + d));
        out.extend([TUNNEL.0, TUNNEL.1]);
        out.sort_by(f64::total_cmp);
        out.dedup();
        out
    }

    fn across(s: f64) -> Vec<f64> {
        let (l, r) = Self::level(s);
        let bed = Self::bed(s);
        // where there is no other gravel the two lines are almost one
        let (bed_l, bed_r) = (bed.0.min(l - 0.02), bed.1.min(r - 0.02));
        let left = ASIDE.iter().rev().map(|a| -l - a);
        left.chain([-bed_l, 0.0, bed_r])
            .chain(ASIDE.iter().map(|a| r + a))
            .collect()
    }

    /// All surfaces, as statements of the scenery.
    pub fn text(&self) -> String {
        let sections = Self::sections();
        let mut out = String::new();
        let lanes = 2 * ASIDE.len() + 2;
        // stretches of eight sections, cut at the portals
        let mut start = 0;
        let mut number = 0;
        while start + 1 < sections.len() {
            let portal = |i: usize| sections[i] == TUNNEL.0 || sections[i] == TUNNEL.1;
            let mut end = start + 1;
            while end + 1 < sections.len() && end - start < 8 && !portal(end) {
                end += 1;
            }
            let covered = in_tunnel((sections[start] + sections[end]) * 0.5);
            for lane in 0..lanes {
                let bed = lane == ASIDE.len() || lane == ASIDE.len() + 1;
                let texture = if bed && !covered {
                    "testowo/zwir"
                } else {
                    "testowo/trawa"
                };
                let _ = write!(
                    out,
                    "node -1 0 te_teren_{number:02}_{lane:02} triangle_strip {texture}"
                );
                for (i, s) in sections[start..=end].iter().enumerate() {
                    let across = Self::across(*s);
                    for (k, r) in [across[lane], across[lane + 1]].into_iter().enumerate() {
                        let p = self.point(*s, r, covered);
                        let n = self.normal(*s, r, covered);
                        let _ = write!(
                            out,
                            "{}\n{} {} {} {}",
                            if i + k == 0 { "" } else { " end" },
                            nums(p, 2),
                            nums(n, 2),
                            num(p.x / 5.0, 2),
                            num(p.z / 5.0, 2)
                        );
                    }
                }
                out.push_str(" endtri\n");
            }
            start = end;
            number += 1;
        }
        self.portal(TUNNEL.0, "te_portal_1", &mut out);
        self.portal(TUNNEL.1, "te_portal_2", &mut out);
        self.lining(&mut out);
        out
    }

    fn point(&self, s: f64, right: f64, covered: bool) -> V3 {
        let p = self.line.beside(s, right, 0.0);
        let y = if covered {
            self.natural(s, right)
        } else {
            self.shaped(s, right)
        };
        v(p.x, y, p.z)
    }

    fn normal(&self, s: f64, right: f64, covered: bool) -> V3 {
        const D: f64 = 0.8;
        let sideways = self.point(s, right + D, covered) - self.point(s, right - D, covered);
        let ahead = self.point(s + D, right, covered) - self.point(s - D, right, covered);
        sideways.cross(ahead).unit()
    }

    /// The height of the inside of the tunnel over the ground, at a distance from its middle.
    fn arch(right: f64) -> f64 {
        let (half, wall, crown) = TUNNEL_SIZE;
        let x = (right / half).clamp(-1.0, 1.0);
        wall + (crown - wall) * (1.0 - x * x).sqrt()
    }

    /// The points of the arch from left to right.
    fn arch_points() -> Vec<f64> {
        // closer together at the sides, where the arch is steep
        (0..=12)
            .map(|i| -TUNNEL_SIZE.0 * crate::math::cos(std::f64::consts::PI * f64::from(i) / 12.0))
            .collect()
    }

    fn portal(&self, s: f64, name: &str, out: &mut String) {
        let ground = self.line.at(s).at.y + FORMATION;
        let mut xs: Vec<f64> = Self::across(s)
            .into_iter()
            .filter(|r| r.abs() < 32.0 && *r != 0.0)
            .collect();
        xs.extend(Self::arch_points());
        // where the wall is lowest, it ends in a point: enough steps to follow the slope
        xs.extend((4..20).flat_map(|i| [f64::from(i), -f64::from(i)]));
        xs.sort_by(f64::total_cmp);
        xs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        let half = TUNNEL_SIZE.0;
        let bottom = |r: f64, inside: bool| {
            if inside {
                ground + Self::arch(r)
            } else {
                self.shaped(s, r)
            }
        };
        let outward = self.line.at(s).ahead * if s == TUNNEL.0 { -1.0 } else { 1.0 };
        let mut corners: Vec<[V3; 4]> = Vec::new();
        for w in xs.windows(2) {
            let inside = (w[0] + w[1]).abs() * 0.5 < half;
            let top = |r: f64| self.natural(s, r) + 0.25;
            let at = |r: f64, y: f64| {
                let p = self.line.beside(s, r, 0.0);
                v(p.x, y, p.z)
            };
            let (a, b) = (w[0], w[1]);
            if top(a) - bottom(a, inside) < 0.26 && top(b) - bottom(b, inside) < 0.26 {
                continue;
            }
            corners.push([
                at(a, bottom(a, inside)),
                at(b, bottom(b, inside)),
                at(b, top(b)),
                at(a, top(a)),
            ]);
            if !inside && w[0].abs().min(w[1].abs()) < half + 0.01 {
                // the walls of the tunnel go down to the ground beside the opening
                continue;
            }
        }
        let _ = write!(out, "node -1 0 {name} triangles testowo/kamien");
        let mut first = true;
        for q in corners {
            let q = if s == TUNNEL.0 {
                q
            } else {
                [q[1], q[0], q[3], q[2]]
            };
            for t in [[0, 1, 2], [0, 2, 3]] {
                for i in t {
                    let p = q[i];
                    let along = (p - self.line.at(s).at).dot(self.line.at(s).right);
                    let _ = write!(
                        out,
                        "{}\n{} {} {} {}",
                        if first { "" } else { " end" },
                        nums(p, 3),
                        nums(outward, 3),
                        num(along / 3.0, 3),
                        num(p.y / 3.0, 3)
                    );
                    first = false;
                }
            }
        }
        out.push_str(" endtri\n");
    }

    /// The walls, the ceiling and the floor of the tunnel.
    fn lining(&self, out: &mut String) {
        let half = TUNNEL_SIZE.0;
        let mut profile = vec![(-half, 0.0)];
        profile.extend(Self::arch_points().into_iter().map(|r| (r, Self::arch(r))));
        profile.push((half, 0.0));
        profile.push((-half, 0.0));
        let steps = 6;
        for (i, w) in profile.windows(2).enumerate() {
            let ((r0, h0), (r1, h1)) = (w[0], w[1]);
            let floor = i + 2 == profile.len();
            let texture = if floor { "testowo/zwir" } else { "testowo/beton" };
            let _ = write!(out, "node -1 0 te_tunel_{i:02} triangle_strip {texture}");
            for k in 0..=steps {
                let s = TUNNEL.0 + (TUNNEL.1 - TUNNEL.0) * f64::from(k) / f64::from(steps);
                let place = self.line.at(s);
                // going around from the left over the crown to the right, the inside is on the right hand
                let n = (place.right * (h1 - h0) - v(0.0, r1 - r0, 0.0)).unit();
                for (j, (r, h)) in [(r1, h1), (r0, h0)].into_iter().enumerate() {
                    let _ = write!(
                        out,
                        "{}\n{} {} {} {}",
                        if k == 0 && j == 0 { "" } else { " end" },
                        nums(place.beside(r, FORMATION + h), 3),
                        nums(n, 3),
                        num(if (r1 - r0).abs() > (h1 - h0).abs() { r } else { h } / 3.0, 3),
                        num((s - TUNNEL.0) / 3.0, 3)
                    );
                }
            }
            out.push_str(" endtri\n");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_track_lies_on_the_ground() {
        let line = Line::new();
        let land = Land::new(&line);
        let mut s = 0.0;
        while s < crate::line::LENGTH {
            for r in [-2.0, 0.0, 2.0] {
                let under = land.height(s, r) - line.at(s).at.y;
                if in_tunnel(s) {
                    assert!(
                        under > TUNNEL_SIZE.2 + FORMATION,
                        "the hill over the tunnel at {s}: {under}"
                    );
                } else if (s - CROSSING).abs() > 5.0 {
                    assert!((under - FORMATION).abs() < 1e-9, "at {s}: {under}");
                }
            }
            s += 7.0;
        }
    }

    #[test]
    fn the_road_meets_the_rails() {
        let line = Line::new();
        let land = Land::new(&line);
        let head = line.at(CROSSING).at.y + RAIL;
        assert!((land.road(0.0) - head + 0.02).abs() < 1e-9);
        for r in [-200.0, -60.0, -20.0, 0.0, 9.0, 35.0, 120.0] {
            assert!((land.road(r) - land.height(CROSSING, r) - 0.14).abs() < 1e-9);
        }
    }

    #[test]
    fn nothing_is_too_steep() {
        let line = Line::new();
        let land = Land::new(&line);
        for i in 0..150 {
            let s = f64::from(i) * 26.0;
            for r in -200..200 {
                let r = f64::from(r);
                let rise = land.height(s, r + 1.0) - land.height(s, r);
                assert!(rise.abs() < 0.8, "at {s} {r}: {rise}");
            }
        }
    }

    #[test]
    fn surfaces_face_up_and_the_lining_inward() {
        let line = Line::new();
        let text = Land::new(&line).text();
        let mut strips = 0;
        for node in text.split("node -1 0 ").filter(|n| !n.is_empty()) {
            let mut words = node.split_whitespace();
            let (name, kind, _) = (words.next().unwrap(), words.next().unwrap(), words.next());
            let numbers: Vec<f64> = words.filter_map(|w| w.parse().ok()).collect();
            let points: Vec<(V3, V3)> = numbers
                .chunks(8)
                .map(|c| (v(c[0], c[1], c[2]), v(c[3], c[4], c[5])))
                .collect();
            let strip = kind == "triangle_strip";
            let step = if strip { 1 } else { 3 };
            for (i, t) in points.windows(3).enumerate().step_by(step) {
                let mut n = (t[1].0 - t[0].0).cross(t[2].0 - t[0].0);
                if strip && i % 2 == 1 {
                    n = -n;
                }
                if n.length() < 0.05 {
                    continue;
                }
                let n = n.unit();
                assert!(n.dot(t[0].1) > 0.3, "{name} {i}: {n:?} {:?}", t[0].1);
                if name.starts_with("te_teren") {
                    assert!(n.y > 0.4, "{name} {i}: {n:?}");
                }
            }
            strips += 1;
        }
        assert!(strips > 300);
    }
}
