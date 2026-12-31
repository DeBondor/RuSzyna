// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailProfile.cpp
//! The profiles of the rails, worked out from their measures. `x` is out from the gauge face, away from the track, `y` up from the top
//! of the head.

use super::knots::mix;
use crate::mesh::RailProfile;

/// A rail by its measures, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailMeasures {
    /// From the foot to the top.
    pub height: f64,
    /// The width of the foot.
    pub foot: f64,
    /// The width of the head, at its top and at its widest.
    pub head: [f64; 2],
    /// The height of the head.
    pub head_height: f64,
    /// The thickness of the web.
    pub web: f64,
    /// The height of the edge of the foot.
    pub edge: f64,
}

impl RailMeasures {
    /// 60E1, 60 kg to the metre.
    pub const E60: Self = Self::new(0.172, 0.150, [0.072, 0.0743], 0.051, 0.0165, 0.0115);
    /// 49E1, 49 kg to the metre.
    pub const E49: Self = Self::new(0.149, 0.125, [0.067, 0.070], 0.0515, 0.014, 0.0105);
    /// A light one of old branch lines, about 39 kg to the metre.
    pub const LIGHT: Self = Self::new(0.134, 0.110, [0.060, 0.062], 0.045, 0.012, 0.0095);
    /// R65, of the broad gauge lines.
    pub const R65: Self = Self::new(0.180, 0.150, [0.073, 0.075], 0.0456, 0.018, 0.0112);

    const fn new(height: f64, foot: f64, head: [f64; 2], head_height: f64, web: f64, edge: f64) -> Self {
        Self {
            height,
            foot,
            head,
            head_height,
            web,
            edge,
        }
    }

    /// The one a scenery means by the name of a profile: by the weight in it. 49E1 for none, 60E1 for an unknown one.
    pub fn named(name: Option<&str>) -> Self {
        let Some(name) = name else { return Self::E49 };
        let name = name.to_ascii_lowercase();
        let number: String = (name.chars().skip_while(|c| !c.is_ascii_digit()))
            .take_while(char::is_ascii_digit)
            .collect();
        match number.parse::<u32>() {
            Ok(65) => Self::R65,
            Ok(1..=45) => Self::LIGHT,
            Ok(46..=54) => Self::E49,
            Ok(_) => Self::E60,
            Err(_) if name == "default" => Self::E49,
            Err(_) => Self::E60,
        }
    }

    /// Whether the numbers make a rail.
    fn sound(&self) -> bool {
        let all = [
            self.height,
            self.foot,
            self.head[0],
            self.head[1],
            self.head_height,
            self.web,
            self.edge,
        ];
        all.iter().all(|value| value.is_finite() && *value > 0.001)
            && self.height > self.head_height + 0.045
            && self.web + 0.02 < self.head[0]
            && self.head[0] <= self.head[1]
            && self.head[1] <= self.foot
            && self.edge < 0.02
    }
}

/// A point of a profile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Point {
    pub x: f64,
    pub y: f64,
    pub nx: f64,
    pub ny: f64,
    /// How much of the polish of the wheels it takes, 0 to 1.
    pub worn: f64,
}

/// The size of a rail, out from the gauge face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RailSize {
    /// How far the head reaches out.
    pub head: f64,
    /// How far in from its outer edge its top is rounded off.
    pub shoulder: f64,
    pub height: f64,
    /// The reach of the foot, inwards (below zero) and outwards.
    pub low: f64,
    pub high: f64,
    /// The middle of the web.
    pub web: f64,
    /// From where up the head widens out of the web.
    pub neck: f64,
    /// The top.
    pub crest: f64,
}

impl RailSize {
    /// Whether another one differs by no more than this anywhere it is seen.
    pub fn is_near(&self, other: &Self, by: f64) -> bool {
        let all = |size: &Self| [size.head, size.height, size.low, size.high, size.web, size.crest];
        (all(self).into_iter().zip(all(other))).all(|(a, b)| (a - b).abs() <= by)
    }
}

/// How finely a profile is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fineness {
    Fine,
    Medium,
    Coarse,
}

/// The profiles of one kind of rail.
#[derive(Clone, Debug)]
pub(super) struct RailShape {
    pub size: RailSize,
    fine: Vec<Point>,
    /// With more points across the top, for the edges of the polish.
    divided: Vec<Point>,
    medium: Vec<Point>,
    coarse: Vec<Point>,
    check: Vec<Point>,
}

/// Half an outline: out from the middle of the rail, height over the foot, the normal and the polish.
type Half = Vec<[f64; 5]>;

/// Both halves of an outline, from the outer edge of the foot over the top to the inner one.
fn both(half: &Half, measures: &RailMeasures) -> Vec<Point> {
    // the gauge is measured 14 mm under the top, about at the width of the top
    let middle = 0.5 * measures.head[0];
    let point = |side: f64, [x, y, nx, ny, worn]: [f64; 5]| Point {
        x: middle + side * x,
        y: y - measures.height,
        nx: side * nx,
        ny,
        worn,
    };
    let mut points: Vec<Point> = half.iter().map(|p| point(1.0, *p)).collect();
    points.extend(half.iter().rev().filter(|p| p[0] > 0.0).map(|p| point(-1.0, *p)));
    points
}

impl RailShape {
    /// The shapes of a rail of these measures; of 60E1 if they make no rail.
    pub fn new(measures: &RailMeasures) -> Self {
        let m = if measures.sound() {
            *measures
        } else {
            RailMeasures::E60
        };
        let (foot, web) = (0.5 * m.foot, 0.5 * m.web);
        let [top, wide] = [0.5 * m.head[0], 0.5 * m.head[1]];
        let slope = std::f64::consts::FRAC_1_SQRT_2;
        // the upper side of the foot falls by 1 to 14 at its edge, by 1 to 2.75 nearer the web
        let break_x = mix(web, foot, 0.42);
        let break_y = m.edge + (foot - break_x) / 14.0;
        let root = break_y + (break_x - web - 0.008) / 2.75;
        let under = m.height - m.head_height;
        let chin = under + (wide - web) / 2.75 * 0.62;
        let head: Half = vec![
            [wide, chin + 0.002, 1.0, 0.0, 0.0],
            [top, m.height - 0.014, 0.995, 0.1, 0.06],
            [top - 0.0015, m.height - 0.0075, 0.9, 0.44, 0.35],
            [top - 0.0065, m.height - 0.0022, 0.46, 0.89, 0.85],
            [top - 0.0145, m.height - 0.0004, 0.05, 0.998, 1.0],
        ];
        let below: Half = vec![
            [foot, 0.0, 1.0, 0.0, 0.0],
            [foot, m.edge - 0.002, 1.0, 0.0, 0.0],
            [foot - 0.002, m.edge, 0.07, 0.997, 0.0],
            [break_x, break_y, 0.2, 0.98, 0.0],
            [web + 0.008, root, 0.5, 0.866, 0.0],
            [web + 0.001, root + 0.011, 0.97, 0.24, 0.0],
            [web, under - 0.012, 1.0, 0.0, 0.0],
            [web + 0.004, under - 0.003, slope, -slope, 0.0],
            [wide - 0.001, chin, 0.34, -0.94, 0.0],
        ];
        let mut divided = below.clone();
        divided.extend(&head);
        let mut fine = divided.clone();
        fine.push([0.0, m.height, 0.0, 1.0, 1.0]);
        // every 5 mm across the top
        let flat = top - 0.0145;
        let steps = (flat / 0.005).ceil().max(1.0);
        divided.extend((1..=steps as i32).map(|i| {
            let x = flat * (1.0 - f64::from(i) / steps);
            [x, m.height, 0.05 * x / flat, 0.999, 1.0]
        }));
        let medium: Half = vec![
            [foot, 0.0, 1.0, 0.0, 0.0],
            [foot, m.edge, slope, slope, 0.0],
            [web + 0.004, root, slope, slope, 0.0],
            [web, under - 0.006, 1.0, 0.0, 0.0],
            [wide, chin, slope, -slope, 0.0],
            [top, m.height - 0.008, 0.95, 0.3, 0.2],
            [top - 0.01, m.height, 0.1, 0.995, 1.0],
        ];
        let coarse: Half = vec![
            [foot, 0.0, 0.9, 0.43, 0.0],
            [mix(web, wide, 0.4), under, 0.98, 0.2, 0.0],
            [top, m.height - 0.006, 0.8, 0.6, 0.3],
            [top - 0.006, m.height, 0.0, 1.0, 1.0],
        ];
        let fine = both(&fine, &m);
        Self {
            size: measure(&fine),
            check: check_profile(&measure(&fine)),
            fine,
            divided: both(&divided, &m),
            medium: both(&medium, &m),
            coarse: both(&coarse, &m),
        }
    }

    /// The shapes of the rail of a file. None if its points make no rail.
    pub fn of_file(file: &RailProfile) -> Option<Self> {
        let points: Vec<Point> = (file.rail.iter())
            .map(|point| {
                let (x, y) = (f64::from(point.position.x), f64::from(point.position.y));
                let (nx, ny) = (f64::from(point.normal.x), f64::from(point.normal.y));
                let long = nx.hypot(ny);
                let (nx, ny) = if long > 1e-3 {
                    (nx / long, ny / long)
                } else {
                    (0.0, 1.0)
                };
                Point {
                    x,
                    y,
                    nx,
                    ny,
                    worn: 0.0,
                }
            })
            .collect();
        let sound = |point: &Point| point.x.abs() < 1.0 && point.y.abs() < 1.0 && point.nx.is_finite();
        if points.len() < 4 || !points.iter().all(sound) {
            return None;
        }
        let size = measure(&points);
        let all = [size.head, size.low, size.high, size.web, size.neck, size.crest];
        let is_rail = all.iter().all(|value| value.is_finite())
            && (0.05..0.4).contains(&size.height)
            && size.head > 0.01
            && size.low < size.web
            && size.web < size.high;
        if !is_rail {
            return None;
        }
        let mut fine = points;
        for point in &mut fine {
            // the wheels roll on the head only, not on the lip across a groove
            if point.x > -0.02 && point.y > size.crest - 0.01 {
                point.worn = point.ny.clamp(0.0, 1.0);
            }
        }
        // every 5 mm across the top
        let mut divided = Vec::with_capacity(fine.len() + 16);
        for pair in fine.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            divided.push(a);
            if a.worn > 0.9 && b.worn > 0.9 {
                let steps = ((b.x - a.x).abs() / 0.005).ceil().clamp(1.0, 40.0) as u32;
                divided.extend((1..steps).map(|step| {
                    let share = f64::from(step) / f64::from(steps);
                    let between = |of: fn(&Point) -> f64| mix(of(&a), of(&b), share);
                    Point {
                        x: between(|p| p.x),
                        y: between(|p| p.y),
                        nx: between(|p| p.nx),
                        ny: between(|p| p.ny),
                        worn: between(|p| p.worn),
                    }
                }));
            }
        }
        divided.extend(fine.last());
        Some(Self {
            size,
            check: check_profile(&size),
            medium: thinned(&fine, 0.003),
            coarse: thinned(&fine, 0.008),
            fine,
            divided,
        })
    }

    /// The outline to draw; `polished` where the polish of the wheels has edges on the head.
    pub fn outline(&self, fineness: Fineness, polished: bool) -> &[Point] {
        match fineness {
            Fineness::Fine if polished => &self.divided,
            Fineness::Fine => &self.fine,
            Fineness::Medium => &self.medium,
            Fineness::Coarse => &self.coarse,
        }
    }

    /// A check rail: a narrow head across the flangeway, on a thin web with a foot turned away from the running rail.
    pub fn check(&self) -> &[Point] {
        &self.check
    }

    /// A block as wide as from -1 to 1, from the foot up to the neck: the spacers between two rails.
    pub fn filler(&self) -> [Point; 6] {
        let (bottom, top) = (-self.size.height + 0.03, self.size.neck);
        [
            (1.0, bottom, 1.0, 0.0),
            (1.0, top, 1.0, 0.0),
            (1.0, top, 0.0, 1.0),
            (-1.0, top, 0.0, 1.0),
            (-1.0, top, -1.0, 0.0),
            (-1.0, bottom, -1.0, 0.0),
        ]
        .map(|(x, y, nx, ny)| Point {
            x,
            y,
            nx,
            ny,
            worn: 0.0,
        })
    }
}

/// An outline without the points which lie less than this off the line between those left.
fn thinned(points: &[Point], off: f64) -> Vec<Point> {
    let mut keep = vec![false; points.len()];
    let mut waiting = vec![(0, points.len().saturating_sub(1))];
    while let Some((first, last)) = waiting.pop() {
        (keep[first], keep[last]) = (true, true);
        let (a, b) = (points[first], points[last]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let long = dx * dx + dy * dy;
        let far = |p: &Point| {
            let along = if long > 0.0 {
                (((p.x - a.x) * dx + (p.y - a.y) * dy) / long).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (p.x - a.x - along * dx).hypot(p.y - a.y - along * dy)
        };
        let farthest = (first + 1..last).max_by(|i, j| far(&points[*i]).total_cmp(&far(&points[*j])));
        if let Some(middle) = farthest.filter(|i| far(&points[*i]) > off) {
            waiting.extend([(first, middle), (middle, last)]);
        }
    }
    let kept = points.iter().zip(keep).filter(|(_, keep)| *keep);
    kept.map(|(point, _)| *point).collect()
}

fn check_profile(size: &RailSize) -> Vec<Point> {
    let (across, up) = (size.head / 0.0735, size.height / 0.172);
    [
        [-0.041, -0.170, 1.0, 0.0, 0.0],
        [-0.041, -0.010, 0.707, 0.707, 0.45],
        [-0.051, 0.000, 0.0, 1.0, 0.1],
        [-0.071, 0.000, 0.0, 1.0, 0.05],
        [-0.081, -0.010, -0.707, 0.707, 0.0],
        [-0.081, -0.045, -0.707, -0.707, 0.0],
        [-0.066, -0.060, -0.707, -0.707, 0.0],
        [-0.066, -0.150, -0.707, 0.707, 0.0],
        [-0.101, -0.170, -1.0, 0.0, 0.0],
    ]
    .map(|[x, y, nx, ny, worn]| Point {
        x: -0.041 + (x + 0.041) * across,
        y: y * up,
        nx,
        ny,
        worn,
    })
    .to_vec()
}

/// The size of a rail by its outline.
fn measure(points: &[Point]) -> RailSize {
    let highest = |value: fn(&Point) -> f64, among: &dyn Fn(&Point) -> bool| {
        (points.iter().filter(|p| among(p)))
            .map(value)
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let top = highest(|p| p.y, &|_| true);
    let bottom = -highest(|p| -p.y, &|_| true);
    let height = top - bottom;
    let middle = top - 0.5 * height;
    let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.y != b.y && (a.y - middle) * (b.y - middle) <= 0.0 {
            let x = a.x + (b.x - a.x) * (middle - a.y) / (b.y - a.y);
            (from, to) = (from.min(x), to.max(x));
        }
    }
    let head = highest(|p| p.x, &|p| p.y > top - 0.3 * height);
    let flat = highest(|p| p.x, &|p| p.y > top - 0.0005);
    let neck = -highest(|p| -p.y, &|p| {
        p.y > middle && (p.x < from - 0.0005 || p.x > to + 0.0005)
    });
    RailSize {
        head,
        shoulder: (head - flat).clamp(0.0, (0.5 * head).max(0.0)),
        height,
        low: -highest(|p| -p.x, &|_| true),
        high: highest(|p| p.x, &|_| true),
        web: 0.5 * (from + to),
        neck,
        crest: top,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rails_have_the_size_of_the_norm() {
        let size = RailShape::new(&RailMeasures::E60).size;
        assert!((size.height - 0.172).abs() < 1e-9);
        assert!((size.high - size.low - 0.150).abs() < 1e-9);
        // the values the original goes by, taken from its profile of the same rail
        assert!((size.low + 0.0385).abs() < 0.001 && (size.high - 0.1115).abs() < 0.001);
        assert!((size.head - 0.0735).abs() < 0.001 && (size.web - 0.0365).abs() < 0.001);
        assert!((size.neck + 0.0467).abs() < 0.012, "{}", size.neck);
        assert!(size.shoulder > 0.005 && size.shoulder < 0.02);
    }

    #[test]
    fn names_give_rails_by_their_weight() {
        for (name, rail) in [
            (Some("S60"), RailMeasures::E60),
            (Some("s49"), RailMeasures::E49),
            (Some("default"), RailMeasures::E49),
            (Some("s39"), RailMeasures::LIGHT),
            (Some("R-65"), RailMeasures::R65),
            (Some("anything"), RailMeasures::E60),
            (None, RailMeasures::E49),
        ] {
            assert_eq!(RailMeasures::named(name), rail, "{name:?}");
        }
    }

    #[test]
    fn outlines_go_round_and_broken_measures_make_a_rail() {
        let broken = RailMeasures {
            head: [f64::NAN, 0.0],
            ..RailMeasures::E49
        };
        assert_eq!(
            RailShape::new(&broken).size,
            RailShape::new(&RailMeasures::E60).size
        );
        for measures in [
            RailMeasures::E60,
            RailMeasures::E49,
            RailMeasures::LIGHT,
            RailMeasures::R65,
        ] {
            let shape = RailShape::new(&measures);
            for fineness in [Fineness::Fine, Fineness::Medium, Fineness::Coarse] {
                for polished in [false, true] {
                    let points = shape.outline(fineness, polished);
                    let twice: f64 = (0..points.len())
                        .map(|i| {
                            let (a, b) = (points[i], points[(i + 1) % points.len()]);
                            a.x * b.y - b.x * a.y
                        })
                        .sum();
                    // round one way, with an area like that of the steel: 7.85 t to the cubic metre
                    let weight = 0.5 * twice * 7850.0;
                    assert!(
                        weight > 25.0 && weight < if fineness == Fineness::Coarse { 130.0 } else { 90.0 },
                        "{measures:?} {fineness:?} {weight}"
                    );
                }
            }
        }
    }
}
