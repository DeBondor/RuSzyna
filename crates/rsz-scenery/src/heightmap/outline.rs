// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp
//! Outlines drawn on the ground.

use rsz_core::glam::DVec2;

fn cross(o: DVec2, a: DVec2, b: DVec2) -> f64 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

fn in_triangle(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
}

/// The numbers of the corners, counterclockwise.
fn ring(outline: &[DVec2]) -> Vec<u32> {
    let count = outline.len();
    let mut area = 0.0;
    for (index, a) in outline.iter().enumerate() {
        let b = outline[(index + 1) % count];
        area += a.x * b.y - b.x * a.y;
    }
    let mut ring: Vec<u32> = (0..count as u32).collect();
    // a NaN turns it as well, as in the original
    if !(area >= 0.0) {
        ring.reverse();
    }
    ring
}

/// Cuts the first corner off the ring which has no other corner inside.
fn cut_ear(outline: &[DVec2], ring: &mut Vec<u32>, triangles: &mut Vec<u32>) -> bool {
    let at = |index: u32| outline[index as usize];
    for index in 0..ring.len() {
        let before = ring[(index + ring.len() - 1) % ring.len()];
        let here = ring[index];
        let after = ring[(index + 1) % ring.len()];
        let (a, b, c) = (at(before), at(here), at(after));
        if cross(a, b, c) <= 1e-12 {
            continue;
        }
        let inside = |other: &u32| ![before, here, after].contains(other) && in_triangle(at(*other), a, b, c);
        if ring.iter().any(inside) {
            continue;
        }
        triangles.extend([before, here, after]);
        ring.remove(index);
        return true;
    }
    false
}

/// Triangles which cover a simple polygon, as numbers of its corners, three to a triangle, counterclockwise as seen on paper. What
/// is left of an outline which crosses itself goes as a fan.
pub fn triangulate(outline: &[DVec2]) -> Vec<u32> {
    let mut triangles = Vec::new();
    if outline.len() < 3 {
        return triangles;
    }
    let mut ring = ring(outline);
    while ring.len() > 3 && cut_ear(outline, &mut ring, &mut triangles) {}
    for pair in ring.windows(2).skip(1) {
        triangles.extend([ring[0], pair[0], pair[1]]);
    }
    triangles
}

/// Whether the point is inside of the outline.
pub(super) fn contains(outline: &[DVec2], point: DVec2) -> bool {
    let mut inside = false;
    let mut before = outline.last().copied().unwrap_or_default();
    for &corner in outline {
        if (corner.y > point.y) != (before.y > point.y)
            && point.x < (before.x - corner.x) * (point.y - corner.y) / (before.y - corner.y) + corner.x
        {
            inside = !inside;
        }
        before = corner;
    }
    inside
}

/// The box around the outline.
pub(super) fn bounds(outline: &[DVec2]) -> (DVec2, DVec2) {
    let low = outline.iter().fold(DVec2::MAX, |low, point| low.min(*point));
    let high = outline.iter().fold(DVec2::MIN, |high, point| high.max(*point));
    (low, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dump(outline: &[(f64, f64)]) -> String {
        let outline: Vec<_> = outline.iter().map(|(x, z)| DVec2::new(*x, *z)).collect();
        let triangles = triangulate(&outline);
        let triangles = triangles.chunks(3).map(|triangle| {
            let corners: Vec<_> = triangle.iter().map(ToString::to_string).collect();
            corners.join(" ")
        });
        triangles.collect::<Vec<_>>().join(",")
    }

    // test_heightmap_triangulate_characterisation.cpp
    #[test]
    fn simple_outlines() {
        for (outline, expected) in [
            (&[][..], ""),
            (&[(0., 0.), (1., 0.)], ""),
            (&[(0., 0.), (1., 0.), (0., 1.)], "0 1 2"),
            (&[(0., 0.), (0., 1.), (1., 0.)], "2 1 0"),
            (&[(0., 0.), (1., 0.), (1., 1.), (0., 1.)], "3 0 1,1 2 3"),
            (&[(0., 0.), (0., 1.), (1., 1.), (1., 0.)], "0 3 2,2 1 0"),
            (&[(0., 0.), (1., 0.), (2., 0.)], "0 1 2"),
        ] {
            assert_eq!(dump(outline), expected);
        }
    }

    #[test]
    fn concave_degenerate_and_self_crossing_outlines() {
        for (outline, expected) in [
            (
                &[(0., 0.), (4., 0.), (4., 1.), (1., 1.), (1., 4.), (0., 4.)][..],
                "0 1 2,0 2 3,5 0 3,3 4 5",
            ),
            (
                &[(0., 0.), (2., 0.), (1., 1.), (2., 2.), (0., 2.)],
                "0 1 2,4 0 2,2 3 4",
            ),
            (&[(0., 0.), (1., 1.), (1., 0.), (0., 1.)], "3 0 1,1 2 3"),
            (
                &[(0., 0.), (1., 0.), (2., 0.), (2., 1.), (0., 1.)],
                "4 0 1,4 1 2,2 3 4",
            ),
            (
                &[(0., 0.), (1., 0.), (1., 0.), (1., 1.), (0., 1.)],
                "3 4 0,0 1 2,0 2 3",
            ),
            (
                &[(0., 0.), (2., 0.), (2., 2.), (1., 1.), (1., 3.), (0., 2.)],
                "1 2 3,0 1 3,5 0 3,3 4 5",
            ),
            (
                &[
                    (0., 0.),
                    (3., 0.),
                    (3., 3.),
                    (0., 3.),
                    (1., 1.),
                    (2., 1.),
                    (2., 2.),
                    (1., 2.),
                ],
                "4 5 6,4 6 7,3 4 7,7 0 1,7 1 2,2 3 7",
            ),
        ] {
            assert_eq!(dump(outline), expected);
        }
    }

    /// The generator of the C++ standard library, `std::mt19937`.
    struct Twister([u32; 624], usize);

    impl Twister {
        fn new(seed: u32) -> Self {
            let mut state = [seed; 624];
            for index in 1..624 {
                let before = state[index - 1];
                state[index] = (before ^ (before >> 30))
                    .wrapping_mul(1_812_433_253)
                    .wrapping_add(index as u32);
            }
            Self(state, 624)
        }

        fn next(&mut self) -> u32 {
            if self.1 == 624 {
                for index in 0..624 {
                    let y = (self.0[index] & 0x8000_0000) | (self.0[(index + 1) % 624] & 0x7fff_ffff);
                    let odd = if y & 1 == 1 { 0x9908_b0df } else { 0 };
                    self.0[index] = self.0[(index + 397) % 624] ^ (y >> 1) ^ odd;
                }
                self.1 = 0;
            }
            let mut y = self.0[self.1];
            self.1 += 1;
            y ^= y >> 11;
            y ^= (y << 7) & 0x9d2c_5680;
            y ^= (y << 15) & 0xefc6_0000;
            y ^ (y >> 18)
        }
    }

    #[test]
    fn random_outlines_as_in_the_original() {
        let mut random = Twister::new(12345);
        let mut hash = 1_469_598_103_934_665_603_u64;
        for _ in 0..400 {
            let count = 3 + random.next() % 10;
            let outline: Vec<_> = (0..count)
                .map(|_| {
                    // drawn the second first, as the compilers of the original did
                    let second = f64::from(random.next() % 9) - 4.0;
                    let first = f64::from(random.next() % 9) - 4.0;
                    (first, second)
                })
                .collect();
            for byte in dump(&outline).bytes().chain([0x2c]) {
                hash = (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211);
            }
        }
        assert_eq!(hash, 8_873_827_235_998_291_015);
    }

    #[test]
    fn inside_and_outside() {
        let outline = [(0., 0.), (4., 0.), (4., 4.), (2., 1.), (0., 4.)].map(|(x, z)| DVec2::new(x, z));
        assert!(contains(&outline, DVec2::new(1.0, 1.0)));
        assert!(!contains(&outline, DVec2::new(2.0, 2.0)));
        assert_eq!(bounds(&outline), (DVec2::ZERO, DVec2::splat(4.0)));
    }
}
