// SPDX-License-Identifier: MPL-2.0
//! Triangles with a tree over them, for finding the few near a person among a hundred thousand.

use crate::geom::Aabb;
use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

/// What a triangle is to somebody walking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Surface {
    /// Can be stood on where it isn't too steep, and stops the body where it stands in the way.
    Floor,
    /// Stops the body. Somebody who falls onto it stands, but nobody steps up onto it: seats, desks, handrails.
    Solid,
    /// Stops the body and nothing else: made by the builder where a model has a hole.
    Barrier,
}

/// One triangle of a [`Mesh`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Triangle {
    /// `f32` is a hundredth of a millimetre at the end of a coach and a tenth of one 1 km from the origin of a chunk.
    pub points: [[f32; 3]; 3],
    /// What it is made for.
    pub surface: Surface,
}

impl Triangle {
    /// A triangle with corners in metres.
    pub fn new(points: [DVec3; 3], surface: Surface) -> Self {
        Self {
            points: points.map(|p| p.as_vec3().to_array()),
            surface,
        }
    }

    /// The corners.
    pub fn corners(&self) -> [DVec3; 3] {
        self.points
            .map(|p| DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])))
    }

    fn is_finite(&self) -> bool {
        self.points.iter().flatten().all(|v| v.is_finite())
    }
}

#[derive(Clone, Copy, Debug)]
struct Node {
    min: [f32; 3],
    max: [f32; 3],
    /// Leaf: the first triangle. Branch: the right child; the left one is the next node.
    at: u32,
    /// Leaf: how many triangles. Branch: 0.
    count: u32,
}

/// Triangles which don't move against each other, with a bounding volume hierarchy. Building it is deterministic.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "Vec<Triangle>", into = "Vec<Triangle>")]
pub struct Mesh {
    triangles: Vec<Triangle>,
    nodes: Vec<Node>,
}

const LEAF: usize = 4;
const BINS: usize = 12;
/// Below this depth the tree halves the triangles blindly, which bounds the stack of a query whatever the input is.
const SAH_DEPTH: usize = 32;
const STACK: usize = SAH_DEPTH + 34;

impl From<Vec<Triangle>> for Mesh {
    fn from(triangles: Vec<Triangle>) -> Self {
        Self::build(triangles)
    }
}

impl From<Mesh> for Vec<Triangle> {
    fn from(mesh: Mesh) -> Self {
        mesh.triangles
    }
}

impl Mesh {
    /// Triangles with coordinates which aren't numbers are left out.
    pub fn build(mut triangles: Vec<Triangle>) -> Self {
        triangles.retain(Triangle::is_finite);
        triangles.truncate(u32::MAX as usize / 2);
        let mut nodes = Vec::with_capacity(triangles.len());
        if !triangles.is_empty() {
            build_node(&mut triangles, 0, 0, &mut nodes);
        }
        Self { triangles, nodes }
    }

    /// All of them, in an order made for looking them up.
    pub fn triangles(&self) -> &[Triangle] {
        &self.triangles
    }

    /// Whether there is no triangle.
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// The box of all the triangles, empty when there are none.
    pub fn bounds(&self) -> Aabb {
        self.nodes.first().map_or(Aabb::EMPTY, |n| {
            Aabb::new(
                DVec3::from(n.min.map(f64::from)),
                DVec3::from(n.max.map(f64::from)),
            )
        })
    }

    /// Calls `visit` with every triangle whose box touches the given one, always in the same order.
    pub fn near(&self, region: &Aabb, mut visit: impl FnMut(&Triangle)) {
        if self.nodes.is_empty() || region.is_empty() {
            return;
        }
        let (low, high) = (outward(region.min, -1.0), outward(region.max, 1.0));
        let touches = |min: &[f32; 3], max: &[f32; 3]| (0..3).all(|i| min[i] <= high[i] && max[i] >= low[i]);
        let mut stack = [0_u32; STACK];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let at = stack[top] as usize;
            let node = &self.nodes[at];
            if !touches(&node.min, &node.max) {
                continue;
            }
            if node.count > 0 {
                for t in &self.triangles[node.at as usize..(node.at + node.count) as usize] {
                    let (min, max) = bounds_of(t);
                    if touches(&min, &max) {
                        visit(t);
                    }
                }
            } else if top + 2 <= STACK {
                stack[top] = node.at;
                stack[top + 1] = at as u32 + 1;
                top += 2;
            }
        }
    }

    /// How far a ray goes before it comes to a triangle, from whichever side: `way` is a metre long, `least` and `most` are the first and the
    /// last place on it which count, metres.
    pub fn ray(&self, from: DVec3, way: DVec3, least: f64, most: f64) -> Option<f64> {
        if !(from.is_finite() && way.is_finite() && least < most) {
            return None;
        }
        let mut nearest: Option<f64> = None;
        let region = Aabb::of([from + way * least, from + way * most]);
        self.near(&region, |triangle| {
            let [a, b, c] = triangle.corners();
            let (ab, ac) = (b - a, c - a);
            let across = way.cross(ac);
            let flat = ab.dot(across);
            if flat.abs() < 1e-12 {
                return;
            }
            let to = from - a;
            let u = to.dot(across) / flat;
            let over = to.cross(ab);
            let v = way.dot(over) / flat;
            let far = ac.dot(over) / flat;
            let is_hit = u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (least..=most).contains(&far);
            if is_hit && nearest.is_none_or(|nearest| far < nearest) {
                nearest = Some(far);
            }
        });
        nearest
    }
}

/// `f64` to `f32` rounded away from the box, so that nothing at its edge is missed.
fn outward(v: DVec3, way: f64) -> [f32; 3] {
    v.to_array().map(|x| (x + way * (1e-5 + x.abs() * 1.2e-7)) as f32)
}

type Bounds = ([f32; 3], [f32; 3]);

fn bounds_of(t: &Triangle) -> Bounds {
    let p = &t.points;
    (
        std::array::from_fn(|i| p[0][i].min(p[1][i]).min(p[2][i])),
        std::array::from_fn(|i| p[0][i].max(p[1][i]).max(p[2][i])),
    )
}

fn grow(a: &mut Bounds, b: &Bounds) {
    for i in 0..3 {
        a.0[i] = a.0[i].min(b.0[i]);
        a.1[i] = a.1[i].max(b.1[i]);
    }
}

const NOTHING: Bounds = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);

fn area(b: &Bounds) -> f32 {
    let d: [f32; 3] = std::array::from_fn(|i| (b.1[i] - b.0[i]).max(0.0));
    d[0] * d[1] + d[1] * d[2] + d[2] * d[0]
}

fn middle(t: &Triangle, axis: usize) -> f32 {
    let (min, max) = bounds_of(t);
    0.5 * (min[axis] + max[axis])
}

fn build_node(triangles: &mut [Triangle], offset: usize, depth: usize, nodes: &mut Vec<Node>) {
    let mut bounds = NOTHING;
    let mut middles = NOTHING;
    for t in triangles.iter() {
        let b = bounds_of(t);
        grow(&mut bounds, &b);
        let m = std::array::from_fn(|i| 0.5 * (b.0[i] + b.1[i]));
        grow(&mut middles, &(m, m));
    }
    let at = nodes.len();
    nodes.push(Node {
        min: bounds.0,
        max: bounds.1,
        at: offset as u32,
        count: triangles.len() as u32,
    });
    if triangles.len() <= LEAF {
        return;
    }
    let spread: [f32; 3] = std::array::from_fn(|i| middles.1[i] - middles.0[i]);
    let axis = (0..3).fold(0, |best, i| if spread[i] > spread[best] { i } else { best });
    let split = (depth < SAH_DEPTH && spread[axis] > 1e-6)
        .then(|| split_by_area(triangles, axis, middles.0[axis], spread[axis]))
        .flatten()
        .unwrap_or_else(|| {
            let half = triangles.len() / 2;
            triangles.select_nth_unstable_by(half, |a, b| middle(a, axis).total_cmp(&middle(b, axis)));
            half
        });
    let (left, right) = triangles.split_at_mut(split);
    build_node(left, offset, depth + 1, nodes);
    nodes[at].at = nodes.len() as u32;
    nodes[at].count = 0;
    build_node(right, offset + split, depth + 1, nodes);
}

/// Puts the triangles left of the cheapest of a few planes first. `None` when no plane parts them.
fn split_by_area(triangles: &mut [Triangle], axis: usize, start: f32, spread: f32) -> Option<usize> {
    let bin = |t: &Triangle| (((middle(t, axis) - start) / spread * BINS as f32) as usize).min(BINS - 1);
    let mut bins = [(NOTHING, 0_usize); BINS];
    for t in triangles.iter() {
        let b = &mut bins[bin(t)];
        grow(&mut b.0, &bounds_of(t));
        b.1 += 1;
    }
    let cost = |bins: &[(Bounds, usize)]| {
        let (mut all, mut count) = (NOTHING, 0);
        for (b, n) in bins.iter().filter(|b| b.1 > 0) {
            grow(&mut all, b);
            count += n;
        }
        (area(&all) * count as f32, count)
    };
    let mut best: Option<(f32, usize)> = None;
    for plane in 1..BINS {
        let (left, right) = (cost(&bins[..plane]), cost(&bins[plane..]));
        if left.1 > 0 && right.1 > 0 && best.is_none_or(|b| left.0 + right.0 < b.0) {
            best = Some((left.0 + right.0, plane));
        }
    }
    let plane = best?.1;
    // a stable partition, so that the order of the result depends on the input alone
    let (left, right): (Vec<Triangle>, Vec<Triangle>) = triangles.iter().partition(|t| bin(t) < plane);
    let split = left.len();
    triangles[..split].copy_from_slice(&left);
    triangles[split..].copy_from_slice(&right);
    Some(split)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_ends_at_the_first_wall_in_its_way() {
        let wall = |z: f64| {
            let corners = [[-1.0, 0.0], [1.0, 0.0], [0.0, 2.0]].map(|[x, y]| DVec3::new(x, y, z));
            Triangle::new(corners, Surface::Solid)
        };
        let mesh = Mesh::build(vec![wall(3.0), wall(1.0), wall(2.0)]);
        let from = DVec3::new(0.0, 0.5, 0.0);
        let far = |least, most| mesh.ray(from, DVec3::Z, least, most);
        assert!((far(0.0, 5.0).unwrap() - 1.0).abs() < 1e-9);
        assert!(
            (far(1.5, 5.0).unwrap() - 2.0).abs() < 1e-9,
            "what is nearer doesn't count"
        );
        assert_eq!(far(0.0, 0.9), None);
        assert_eq!(mesh.ray(from, DVec3::NEG_Z, 0.0, 5.0), None);
        assert_eq!(
            mesh.ray(from + DVec3::X * 3.0, DVec3::Z, 0.0, 5.0),
            None,
            "it goes past"
        );
        assert_eq!(mesh.ray(from, DVec3::splat(f64::NAN), 0.0, 5.0), None);
    }
    use rsz_core::Rng;

    fn soup(count: usize, seed: u64) -> Vec<Triangle> {
        let mut rng = Rng::named(seed, "soup");
        (0..count)
            .map(|_| {
                let c = DVec3::new(rng.range(-10.0, 10.0), rng.range(0.0, 3.0), rng.range(-1.5, 1.5));
                let mut p =
                    || c + DVec3::new(rng.range(-0.3, 0.3), rng.range(-0.3, 0.3), rng.range(-0.3, 0.3));
                Triangle::new([p(), p(), p()], Surface::Solid)
            })
            .collect()
    }

    #[test]
    fn finds_what_looking_at_every_triangle_finds() {
        let mesh = Mesh::build(soup(3000, 1));
        let mut rng = Rng::named(2, "boxes");
        for _ in 0..200 {
            let c = DVec3::new(rng.range(-11.0, 11.0), rng.range(-0.5, 3.5), rng.range(-2.0, 2.0));
            let region = Aabb::new(c - DVec3::splat(0.4), c + DVec3::splat(0.4));
            let mut found = Vec::new();
            mesh.near(&region, |t| found.push(*t));
            let expected = mesh
                .triangles()
                .iter()
                .filter(|t| Aabb::of(t.corners()).intersects(&region))
                .count();
            assert!(found.len() >= expected && found.len() <= expected + 1);
        }
    }

    #[test]
    fn copes_with_nothing_with_nonsense_and_with_many_equal_triangles() {
        let all = Aabb::new(DVec3::splat(-1e3), DVec3::splat(1e3));
        let mut n = 0;
        Mesh::build(Vec::new()).near(&all, |_| n += 1);
        assert_eq!(n, 0);
        let mut same = vec![soup(1, 3)[0]; 5000];
        same.push(Triangle {
            points: [[f32::NAN; 3]; 3],
            surface: Surface::Floor,
        });
        let mesh = Mesh::build(same);
        mesh.near(&all, |_| n += 1);
        assert_eq!(n, 5000);
    }

    #[test]
    fn the_same_input_gives_the_same_tree() {
        let (a, b) = (Mesh::build(soup(500, 9)), Mesh::build(soup(500, 9)));
        assert_eq!(a.triangles(), b.triangles());
    }
}
