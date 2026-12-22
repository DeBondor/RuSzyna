// SPDX-License-Identifier: MPL-2.0
//! Cutting a box out of a triangle, which is how a wall gets a doorway.

use crate::geom::Aabb;
use rsz_core::glam::DVec3;

/// What is left of a triangle outside of a box, as triangles. `None` when the box doesn't touch it.
pub(super) fn outside(t: &[DVec3; 3], b: &Aabb) -> Option<Vec<[DVec3; 3]>> {
    if !Aabb::of(*t).intersects(b) {
        return None;
    }
    let mut inside: Vec<DVec3> = t.to_vec();
    let mut out: Vec<Vec<DVec3>> = Vec::new();
    for axis in 0..3 {
        for (sign, bound) in [(1.0, b.min[axis]), (-1.0, b.max[axis])] {
            let side = |p: DVec3| sign * (p[axis] - bound);
            let (keep, away) = split(&inside, side);
            if area(&away) > 1e-10 {
                out.push(away);
            }
            inside = keep;
            if area(&inside) <= 1e-10 {
                // nothing of it was within the box, so it stays whole
                return None;
            }
        }
    }
    Some(
        out.iter()
            .flat_map(|p| (1..p.len() - 1).map(move |i| [p[0], p[i], p[i + 1]]))
            .filter(|t| area(t) > 1e-10)
            .collect(),
    )
}

fn area(p: &[DVec3]) -> f64 {
    (1..p.len().max(1) - 1)
        .map(|i| (p[i] - p[0]).cross(p[i + 1] - p[0]).length() * 0.5)
        .sum()
}

fn split(p: &[DVec3], side: impl Fn(DVec3) -> f64) -> (Vec<DVec3>, Vec<DVec3>) {
    let (mut front, mut back) = (Vec::with_capacity(p.len() + 1), Vec::new());
    for (i, a) in p.iter().enumerate() {
        let b = p[(i + 1) % p.len()];
        let (da, db) = (side(*a), side(b));
        if da >= 0.0 {
            front.push(*a);
        }
        if da <= 0.0 {
            back.push(*a);
        }
        if da * db < 0.0 {
            let m = *a + (b - *a) * (da / (da - db));
            front.push(m);
            back.push(m);
        }
    }
    (front, back)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_a_doorway_and_keeps_the_rest() {
        let wall = [
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(0.0, 0.0, 10.0),
            DVec3::new(0.0, 4.0, 0.0),
        ];
        let door = Aabb::new(DVec3::new(-0.5, 0.5, 1.0), DVec3::new(0.5, 2.0, 2.0));
        let left = outside(&wall, &door).unwrap();
        let sum: f64 = left.iter().map(|t| area(t)).sum();
        assert!((sum - (20.0 - 1.5)).abs() < 1e-9, "{sum}");
        for t in &left {
            let middle = (t[0] + t[1] + t[2]) / 3.0;
            assert!(!door.contains(middle));
        }
        assert!(outside(&wall, &Aabb::new(DVec3::splat(1.0), DVec3::splat(2.0))).is_none());
        // the box touches the box of the triangle, but not the triangle
        let beside = Aabb::new(DVec3::new(-0.5, 3.5, 8.0), DVec3::new(0.5, 4.0, 9.0));
        assert!(outside(&wall, &beside).is_none());
        let all = Aabb::new(DVec3::splat(-1.0), DVec3::splat(20.0));
        assert!(outside(&wall, &all).unwrap().is_empty());
    }
}
