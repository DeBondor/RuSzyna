// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailLayer.cpp
//! The faces at the ends of rails: an outline cut into triangles.

use rsz_core::glam::DVec2;

/// How the outline turns at `b`: above zero to the left.
fn turn(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    (b - a).perp_dot(c - a)
}

/// The points before, at and after a place of what is left of an outline.
fn corner(outline: &[DVec2], left: &[usize], at: usize) -> [DVec2; 3] {
    let count = left.len();
    [(at + count - 1) % count, at, (at + 1) % count].map(|i| outline[left[i]])
}

/// Of no width: its points lie on a line.
fn is_thin([a, b, c]: [DVec2; 3]) -> bool {
    let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
    longest <= 0.0 || turn(a, b, c).abs() / longest < 1e-4
}

/// How many times what is left winds around a point.
fn winding(outline: &[DVec2], left: &[usize], point: DVec2) -> i32 {
    (0..left.len())
        .map(|k| {
            let (p, q) = (outline[left[k]], outline[left[(k + 1) % left.len()]]);
            let side = turn(p, q, point);
            if p.y <= point.y && q.y > point.y && side > 0.0 {
                1
            } else if q.y <= point.y && p.y > point.y && side < 0.0 {
                -1
            } else {
                0
            }
        })
        .sum()
}

fn is_ear(outline: &[DVec2], left: &[usize], at: usize, way: f64) -> bool {
    let [a, b, c] = corner(outline, left, at);
    let turned = turn(a, b, c) * way;
    if turned <= 1e-12 {
        return turned >= -1e-12;
    }
    let holds = |p: DVec2| {
        p != a
            && p != b
            && p != c
            && turn(a, b, p) * way > 1e-12
            && turn(b, c, p) * way > 1e-12
            && turn(c, a, p) * way > 1e-12
    };
    // the outline of a planed rail may go over itself, and be narrower than a millimetre: the middle of the ear tells whether it is
    // within what the outline winds around
    !left.iter().any(|k| holds(outline[*k])) && winding(outline, left, (a + b + c) / 3.0) != 0
}

/// The triangles of an outline, as numbers of its points, going round as it does. Parts of no width are left out.
pub(super) fn triangles(outline: &[DVec2]) -> Vec<[usize; 3]> {
    let mut left: Vec<usize> = (0..outline.len()).collect();
    let area: f64 = (0..outline.len())
        .map(|i| outline[i].perp_dot(outline[(i + 1) % outline.len()]))
        .sum();
    let way = if area < 0.0 { -1.0 } else { 1.0 };
    while left.len() > 3 {
        let Some(thin) = (0..left.len()).find(|at| is_thin(corner(outline, &left, *at))) else {
            break;
        };
        left.remove(thin);
    }
    let mut result = Vec::with_capacity(left.len());
    if left.len() < 3 || (left.len() == 3 && is_thin(corner(outline, &left, 0))) {
        return result;
    }
    while left.len() > 3 {
        let ear = (0..left.len())
            .find(|at| is_ear(outline, &left, *at, way))
            .unwrap_or(0);
        let count = left.len();
        result.push([
            left[(ear + count - 1) % count],
            left[ear],
            left[(ear + 1) % count],
        ]);
        left.remove(ear);
    }
    result.push([left[0], left[1], left[2]]);
    result
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::dvec2;

    use super::*;

    fn area(outline: &[DVec2]) -> f64 {
        (triangles(outline).iter())
            .map(|[a, b, c]| 0.5 * turn(outline[*a], outline[*b], outline[*c]))
            .sum()
    }

    #[test]
    fn the_triangles_cover_an_outline_with_notches() {
        // an L, both ways round
        let mut outline = [
            (0.0, 0.0),
            (3.0, 0.0),
            (3.0, 1.0),
            (1.0, 1.0),
            (1.0, 4.0),
            (0.0, 4.0),
        ]
        .map(|(x, y)| dvec2(x, y));
        assert!((area(&outline) - 6.0).abs() < 1e-9);
        assert_eq!(triangles(&outline).len(), 4);
        outline.reverse();
        assert!((area(&outline) + 6.0).abs() < 1e-9);
    }

    #[test]
    fn parts_of_no_width_are_left_out() {
        // a square with a spike which goes up and comes back
        let outline = [
            (0.0, 0.0),
            (1.0, 0.0),
            (1.0, 1.0),
            (0.5, 1.0),
            (0.5, 9.0),
            (0.5, 1.0),
            (0.0, 1.0),
        ]
        .map(|(x, y)| dvec2(x, y));
        assert!((area(&outline) - 1.0).abs() < 1e-9);
        assert!(triangles(&outline).iter().flatten().all(|point| *point != 4));
        assert!(triangles(&[]).is_empty());
        assert!(triangles(&[DVec2::ZERO; 5]).is_empty());
    }
}
