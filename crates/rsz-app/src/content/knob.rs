// SPDX-License-Identifier: MPL-2.0
//! Where a knob turns whose author never let it: its submodel may stand anywhere, often at the middle of the vehicle, and to turn it about its
//! own axes would throw it out of the cab. Its shape says it: a knob is round, and open or flat on the side it sits on.

use rsz_core::glam::{Mat4, Vec2, Vec3};
use rsz_model::{Animation, Kind, Model, Motion, SubmodelId};

use crate::content::models::LoadedModel;
use crate::content::pieces::{connected, some_of};

/// The name of the submodels the knobs of a submodel become which has more than one, or something which stays.
pub const PIECE: &str = "\u{1}knob of the model";
/// Corners closer than this are one, metres.
const JOINED: f32 = 0.0002;
/// Pieces as near as this to each other are of one knob, metres.
const TOUCH: f32 = 0.0015;
/// A plate is thinner than this share of its size.
const THIN: f32 = 0.12;
/// A plate is so many times larger than anything on it. A flat disc hardly larger than the pointer on it is a part of the knob.
const LARGER: f32 = 2.0;

/// The surfaces of a shell with a hole add up to at least this share of all of them, towards where the hole isn't.
const OPEN: f32 = 0.1;
/// Fewer corners than this are no ring.
const RING: usize = 6;
/// The corners of a ring are as far from its middle but for this share.
const ROUND: f32 = 0.02;
/// No gap between the corners of a ring is wider, radians.
const GAP: f32 = 2.2;
/// So many corners are tried as those a ring goes through.
const TRIED: usize = 40;
/// So many ways are tried as the axis of a knob closed on all sides.
const WAYS: usize = 12;

/// How a knob sits on its panel, in the frame of its submodel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    /// A point of the axis it turns about.
    pub middle: Vec3,
    /// The way from the panel to whoever turns it, of the length 1.
    pub axis: Vec3,
    /// A ring was found in it, whose middle this is; else it is only the middle of a box.
    pub is_round: bool,
}

/// The corners on a circle, seen along an axis.
struct Ring {
    middle: Vec2,
    count: usize,
    radius: f32,
}

/// Finds how the knobs of a submodel sit. Most submodels are one knob and nothing else. Where there are two in one, each at its own window, or a
/// plate with screws, which stays, each knob becomes a submodel of its own.
pub fn free(loaded: &mut LoadedModel, id: SubmodelId) -> Vec<(SubmodelId, Seat)> {
    let whole = |loaded: &LoadedModel| Seat::find(&loaded.model, id).map(|seat| (id, seat));
    let Some(submodel) = loaded.model.get(id) else {
        return Vec::new();
    };
    let Some(geometry) = submodel.geometry().filter(|_| submodel.children().is_empty()) else {
        return whole(loaded).into_iter().collect();
    };
    let places: Vec<Vec3> = geometry.vertices().iter().map(|vertex| vertex.position).collect();
    let corners: Vec<[Vec3; 3]> = geometry.triangles().collect();
    let boxes: Vec<(Vec<u32>, [Vec3; 2])> = connected(&places, geometry.indices(), JOINED)
        .into_iter()
        .filter_map(|piece| {
            let ends = ends(piece.iter().flat_map(|own| corners[*own as usize]))?;
            Some((piece, ends))
        })
        .collect();
    let size = |[low, high]: &[Vec3; 2]| (*high - *low).max_element();
    let is_plate = |number: usize| {
        let own = &boxes[number].1;
        let is_thin = (own[1] - own[0]).min_element() < size(own) * THIN;
        let others = boxes.iter().enumerate().filter(|(other, _)| *other != number);
        let mut others = others.map(|(_, (_, ends))| size(ends));
        is_thin && boxes.len() > 1 && others.all(|other| other * LARGER < size(own))
    };
    let kept: Vec<usize> = (0..boxes.len()).filter(|number| !is_plate(*number)).collect();
    let mut knobs: Vec<(Vec<u32>, [Vec3; 2])> = Vec::new();
    for number in &kept {
        let (mut own, mut around) = boxes[*number].clone();
        while let Some(near) = knobs.iter().position(|(_, ends)| is_near(ends, &around)) {
            let (more, ends) = knobs.remove(near);
            own.extend(more);
            around = [around[0].min(ends[0]), around[1].max(ends[1])];
        }
        knobs.push((own, around));
    }
    if knobs.len() < 2 && kept.len() == boxes.len() {
        return whole(loaded).into_iter().collect();
    }
    let source = submodel.clone();
    let mut left: Vec<bool> = vec![true; corners.len()];
    let mut found = Vec::new();
    for (own, _) in knobs {
        let own_corners: Vec<[Vec3; 3]> = own.iter().map(|own| corners[*own as usize]).collect();
        // what isn't round doesn't turn
        let Some(seat) = Seat::of(&own_corners).filter(|seat| seat.is_round) else {
            continue;
        };
        let Some(mesh) = source.geometry().and_then(|geometry| some_of(geometry, &own)) else {
            continue;
        };
        own.iter().for_each(|own| left[*own as usize] = false);
        let mut knob = source.clone();
        knob.name = PIECE.to_owned();
        knob.kind = Kind::Mesh(mesh);
        knob.animation = Animation::None;
        knob.animated = true;
        knob.transform = Mat4::IDENTITY;
        found.push((loaded.add(id, knob), seat));
    }
    if found.is_empty() {
        return whole(loaded).into_iter().collect();
    }
    let left: Vec<u32> = (0..)
        .zip(left)
        .filter_map(|(number, left)| left.then_some(number))
        .collect();
    let rest = source.geometry().and_then(|geometry| some_of(geometry, &left));
    loaded.model.to_change()[id].kind = rest.map_or(Kind::Group, Kind::Mesh);
    found
}

/// The least and the greatest corner of a box around points.
fn ends(points: impl Iterator<Item = Vec3>) -> Option<[Vec3; 2]> {
    points.fold(None, |ends, point| {
        let [low, high] = ends.unwrap_or([point; 2]);
        Some([low.min(point), high.max(point)])
    })
}

fn is_near(one: &[Vec3; 2], other: &[Vec3; 2]) -> bool {
    (one[0] - TOUCH).cmple(other[1]).all() && (other[0] - TOUCH).cmple(one[1]).all()
}

impl Seat {
    /// Of a submodel with all that hangs on it. None if nothing is drawn there.
    pub fn find(model: &Model, id: SubmodelId) -> Option<Self> {
        Self::of(&triangles(model, id))
    }

    fn of(triangles: &[[Vec3; 3]]) -> Option<Self> {
        let surfaces: Vec<Vec3> = (triangles.iter())
            .map(|[a, b, c]| (*b - *a).cross(*c - *a) * 0.5)
            .collect();
        let all: f32 = surfaces.iter().map(|surface| surface.length()).sum();
        let points: Vec<Vec3> = triangles.iter().flatten().copied().collect();
        let [low, high] = ends(points.iter().copied())?;
        let open: Vec3 = surfaces.iter().sum();
        let middle = (low + high) * 0.5;
        if open.length() > all * OPEN {
            let axis = open.normalize();
            let ring = ring(&points, axis);
            return Some(Self {
                is_round: ring.is_some(),
                middle: ring.map_or(middle, |ring| ring.at(axis, middle.dot(axis))),
                axis,
            });
        }
        let found = ways(&surfaces)
            .into_iter()
            .filter_map(|axis| Some((axis, ring(&points, axis)?)))
            .reduce(|best, next| if next.1.count > best.1.count { next } else { best });
        let Some((axis, ring)) = found else {
            return Some(Self {
                middle,
                axis: Vec3::Y,
                is_round: false,
            });
        };
        // the ring is where the knob is the widest: at the panel
        let is_of_ring = |point: &&Vec3| {
            let away = (**point - ring.at(axis, point.dot(axis))).length();
            (away - ring.radius).abs() < ring.radius * ROUND
        };
        let heights: Vec<f32> = points
            .iter()
            .filter(is_of_ring)
            .map(|point| point.dot(axis))
            .collect();
        let height = heights.iter().sum::<f32>() / heights.len().max(1) as f32;
        Some(Self {
            middle: ring.at(axis, middle.dot(axis)),
            axis: if middle.dot(axis) < height { -axis } else { axis },
            is_round: true,
        })
    }

    /// It turned by so many turns, less than 0 being clockwise for whoever turns it.
    pub fn turned(&self, turns: f32) -> Motion {
        let turn = Mat4::from_axis_angle(self.axis, turns * std::f32::consts::TAU);
        Motion::Transform(Mat4::from_translation(self.middle) * turn * Mat4::from_translation(-self.middle))
    }
}

impl Ring {
    /// Its middle at a height along the axis it is seen along.
    fn at(&self, axis: Vec3, height: f32) -> Vec3 {
        let (aside, up) = axis.any_orthonormal_pair();
        aside * self.middle.x + up * self.middle.y + axis * height
    }
}

/// How far a button is pushed in, in the frame of its submodel, if its definition has it go so far that nobody would see it any more: by some of
/// its own depth then. None if it goes as far as it should.
pub fn pushed(model: &Model, id: SubmodelId, way: f32) -> Option<f32> {
    let [low, high] = ends(triangles(model, id).iter().flatten().copied())?;
    let size = high - low;
    let longest = size.max_element();
    (way.abs() > longest * 0.5).then(|| (size.z * 0.5).clamp(longest * 0.02, longest * 0.15))
}

/// The triangles of a submodel and of what hangs on it, in its frame.
fn triangles(model: &Model, id: SubmodelId) -> Vec<[Vec3; 3]> {
    let mut found = Vec::new();
    let mut todo = vec![(id, Mat4::IDENTITY)];
    while let Some((id, place)) = todo.pop() {
        let Some(submodel) = model.get(id) else { continue };
        for child in submodel.children() {
            let own = model.get(*child).map_or(Mat4::IDENTITY, |child| child.transform);
            todo.push((*child, place * own));
        }
        let Some(geometry) = submodel.geometry() else {
            continue;
        };
        let own = geometry
            .triangles()
            .map(|corners| corners.map(|corner| place.transform_point3(corner)));
        found.extend(own.filter(|corners| corners.iter().all(|corner| corner.is_finite())));
    }
    found
}

/// The ways the most of the surface looks, a way and its opposite being one.
fn ways(surfaces: &[Vec3]) -> Vec<Vec3> {
    let mut ways: Vec<(Vec3, f32)> = Vec::new();
    for surface in surfaces {
        let Some(way) = surface.try_normalize() else {
            continue;
        };
        match ways.iter_mut().find(|(known, _)| known.dot(way).abs() > 0.996) {
            Some((_, size)) => *size += surface.length(),
            None => ways.push((way, surface.length())),
        }
    }
    ways.sort_by(|a, b| b.1.total_cmp(&a.1));
    ways.into_iter().take(WAYS).map(|(way, _)| way).collect()
}

/// The circle the most corners are on, seen along an axis.
fn ring(points: &[Vec3], axis: Vec3) -> Option<Ring> {
    let (aside, up) = axis.any_orthonormal_pair();
    let seen = points
        .iter()
        .map(|point| Vec2::new(point.dot(aside), point.dot(up)));
    let seen: Vec<Vec2> = seen.collect();
    let low = seen.iter().copied().reduce(Vec2::min)?;
    let high = seen.iter().copied().reduce(Vec2::max)?;
    let size = (high - low).max_element();
    let mut corners: Vec<Vec2> = Vec::new();
    for point in seen {
        if corners.iter().all(|corner| corner.distance(point) > size * 0.01) {
            corners.push(point);
        }
    }
    let step = corners.len().div_ceil(TRIED).max(1);
    let tried: Vec<Vec2> = corners.iter().step_by(step).copied().collect();
    let mut best: Option<Ring> = None;
    for (first, a) in tried.iter().enumerate() {
        for (second, b) in tried.iter().enumerate().skip(first + 1) {
            for c in tried.iter().skip(second + 1) {
                let Some((middle, radius)) = circle(*a, *b, *c) else {
                    continue;
                };
                if radius > size * 0.6 || radius < size * 0.15 {
                    continue;
                }
                let on = |corner: &&Vec2| (corner.distance(middle) - radius).abs() < radius * ROUND;
                let count = corners.iter().filter(on).count();
                let is_more = best.as_ref().is_none_or(|best| {
                    count > best.count || (count == best.count && radius > best.radius * 1.01)
                });
                if count >= RING && is_more && is_all_round(corners.iter().filter(on), middle) {
                    best = Some(Ring {
                        middle,
                        count,
                        radius,
                    });
                }
            }
        }
    }
    best
}

/// The circle through three points.
fn circle(a: Vec2, b: Vec2, c: Vec2) -> Option<(Vec2, f32)> {
    let (ab, ac) = (b - a, c - a);
    let twice = 2.0 * ab.perp_dot(ac);
    let way = Vec2::new(
        ac.y * ab.length_squared() - ab.y * ac.length_squared(),
        ab.x * ac.length_squared() - ac.x * ab.length_squared(),
    ) / twice;
    way.is_finite().then(|| (a + way, way.length()))
}

/// Whether points are on all sides of a middle.
fn is_all_round<'p>(points: impl Iterator<Item = &'p Vec2>, middle: Vec2) -> bool {
    let mut angles: Vec<f32> = points.map(|point| (*point - middle).to_angle()).collect();
    angles.sort_by(f32::total_cmp);
    let Some(first) = angles.first().copied() else {
        return false;
    };
    let next = angles
        .iter()
        .skip(1)
        .copied()
        .chain([first + std::f32::consts::TAU]);
    angles.iter().zip(next).all(|(angle, next)| next - angle < GAP)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, TAU};

    use rsz_core::glam::Quat;
    use rsz_model::{Geometry, Kind, Submodel, Vertex};

    use super::*;

    /// A knob of sixteen corners with a handle to one side, on a panel at `place`; closed also towards the panel or not.
    fn knob(place: Mat4, is_closed: bool) -> Model {
        let round = |corner: usize, height: f32| {
            let angle = corner as f32 / 16.0 * TAU;
            Vec3::new(angle.sin() * 0.02, height, angle.cos() * 0.02)
        };
        let mut corners = Vec::new();
        for corner in 0..16 {
            let [a, b] = [corner, corner + 1].map(|corner| round(corner, 0.0));
            let [c, d] = [corner, corner + 1].map(|corner| round(corner, 0.01));
            corners.extend([a, b, d, a, d, c, c, d, Vec3::Y * 0.01]);
            if is_closed {
                corners.extend([b, a, Vec3::ZERO]);
            }
        }
        // the handle: a wedge on the top, longer to the front
        let [left, right, tip, top] = [
            Vec3::new(-0.004, 0.01, -0.015),
            Vec3::new(0.004, 0.01, -0.015),
            Vec3::new(0.0, 0.01, 0.032),
            Vec3::new(0.0, 0.03, 0.0),
        ];
        corners.extend([left, tip, top, tip, right, top, right, left, top]);
        if is_closed {
            corners.extend([left, right, tip]);
        }
        let vertex = |corner: Vec3| Vertex {
            position: place.transform_point3(corner),
            ..Vertex::default()
        };
        let geometry =
            Geometry::new(corners.into_iter().map(vertex).collect(), None).expect("whole triangles");
        let mut model = Model::default();
        model.add(None, Submodel::new("knob", Kind::Mesh(geometry)));
        model
    }

    fn seat(model: &Model) -> Seat {
        Seat::find(model, model.find("knob").expect("the knob")).expect("a seat")
    }

    /// As those are which nobody meant to turn: drawn where they are in the vehicle, metres away from the origin of their submodel.
    fn far() -> Mat4 {
        let turn = Quat::from_rotation_x(-0.9) * Quat::from_rotation_z(0.3);
        Mat4::from_rotation_translation(turn, Vec3::new(1.25, 6.86, 2.59))
    }

    #[test]
    fn a_button_is_pushed_in_by_some_of_its_depth_and_not_out_of_the_cab() {
        let model = knob(Mat4::from_rotation_x(FRAC_PI_2), true);
        let id = model.find("knob").expect("the button");
        // it is 47 mm across and 30 mm deep
        assert_eq!(pushed(&model, id, -0.005), None);
        let way = pushed(&model, id, -0.3).expect("it is too far");
        assert!(way > 0.002 && way < 0.01, "{way}");
    }

    #[test]
    fn a_knob_turns_where_it_is_wherever_its_submodel_is() {
        for is_closed in [false, true] {
            let place = far();
            let seat = seat(&knob(place, is_closed));
            let up = place.transform_vector3(Vec3::Y);
            assert!(seat.axis.dot(up) > 0.9999, "{is_closed}: {seat:?} and not {up}");
            let off = seat.middle - place.transform_point3(Vec3::ZERO);
            assert!(off.reject_from(up).length() < 2e-4, "{is_closed}: {off}");
            let Motion::Transform(turn) = seat.turned(-0.25) else {
                panic!("it doesn't turn")
            };
            // a quarter clockwise for whoever looks at it, so the handle goes from the front to the left of the model
            let tip = turn.transform_point3(place.transform_point3(Vec3::Z * 0.032));
            let there = place.transform_point3(Vec3::X * -0.032);
            assert!(tip.distance(there) < 4e-4, "{is_closed}: {tip} and not {there}");
        }
    }

    #[test]
    fn two_knobs_of_one_submodel_turn_each_where_it_is_and_a_plate_stays() {
        let mut corners: Vec<Vec3> = Vec::new();
        for aside in [-0.4, 0.4] {
            let model = knob(Mat4::from_translation(Vec3::X * aside), true);
            let (_, own) = model.iter().next().expect("the knob");
            corners.extend(own.geometry().expect("its mesh").triangles().flatten());
        }
        let plate = [
            [-0.5, -0.1],
            [0.5, 0.1],
            [0.5, -0.1],
            [-0.5, -0.1],
            [-0.5, 0.1],
            [0.5, 0.1],
        ];
        corners.extend(plate.map(|[x, z]| Vec3::new(x, -0.001, z)));
        let vertex = |position: Vec3| Vertex {
            position,
            ..Vertex::default()
        };
        let mesh = Geometry::new(corners.into_iter().map(vertex).collect(), None).expect("whole triangles");
        let mut model = Model::default();
        let id = model.add(None, Submodel::new("levers", Kind::Mesh(mesh)));
        let mut loaded = LoadedModel::of_model(model);
        let knobs = free(&mut loaded, id);
        let mut middles: Vec<f32> = knobs.iter().map(|(_, seat)| seat.middle.x).collect();
        middles.sort_by(f32::total_cmp);
        assert!(middles.len() == 2 && (middles[0] + 0.4).abs() < 1e-3 && (middles[1] - 0.4).abs() < 1e-3);
        for (piece, seat) in &knobs {
            let own = &loaded.model[*piece];
            assert!(own.name == PIECE && own.animated && own.parent() == Some(id));
            let bounds = own.geometry().and_then(Geometry::bounds).expect("its mesh");
            assert!((bounds.max - bounds.min).max_element() < 0.06 && seat.axis.y > 0.999);
        }
        let left = loaded.model[id].geometry().expect("the plate");
        assert_eq!(left.indices().len(), 6);
        assert_eq!(loaded.info.tree.len(), loaded.model.len());
    }

    #[test]
    fn a_pointer_on_a_flat_disc_is_one_knob() {
        let at = |corner: usize| {
            let angle = corner as f32 / 12.0 * TAU;
            Vec3::new(angle.sin(), 0.0, angle.cos()) * 0.015
        };
        let mut corners: Vec<Vec3> = (0..12)
            .flat_map(|corner| [at(corner), at(corner + 1), Vec3::ZERO])
            .collect();
        let [back, front, top] = [[0.002, 0.0, -0.013], [0.0, 0.0, 0.013], [0.0, 0.008, 0.0]].map(Vec3::from);
        corners.extend([back, top, front, front, top, back - Vec3::X * 0.004]);
        let vertex = |position: Vec3| Vertex {
            position,
            ..Vertex::default()
        };
        let mesh = Geometry::new(corners.into_iter().map(vertex).collect(), None).expect("whole triangles");
        let mut model = Model::default();
        let id = model.add(None, Submodel::new("knob", Kind::Mesh(mesh)));
        let mut loaded = LoadedModel::of_model(model);
        let knobs = free(&mut loaded, id);
        assert!(
            knobs.len() == 1 && knobs[0].0 == id && loaded.model.len() == 1,
            "{knobs:?}"
        );
    }

    #[test]
    fn a_ring_is_found_among_other_corners() {
        let points: Vec<Vec3> = (0..12)
            .map(|corner| Quat::from_rotation_z(corner as f32 / 12.0 * TAU) * Vec3::X * 0.02 + Vec3::ONE)
            .chain([
                Vec3::new(1.03, 1.01, 0.0),
                Vec3::new(1.03, 0.99, 0.0),
                Vec3::new(1.01, 1.0, 2.0),
            ])
            .collect();
        let ring = ring(&points, Vec3::Z).expect("a ring");
        assert_eq!(ring.count, 12);
        assert!((ring.radius - 0.02).abs() < 1e-5);
        assert!(ring.at(Vec3::Z, 0.0).distance(Vec3::new(1.0, 1.0, 0.0)) < 1e-5);
        // half a ring says nothing: the rounding of a lever is one
        let half: Vec<Vec3> = (0..12)
            .map(|corner| Quat::from_rotation_z(corner as f32 / 11.0 * 2.0 * FRAC_PI_2) * Vec3::X * 0.02)
            .collect();
        assert!(super::ring(&half, Vec3::Z).is_none());
    }

    #[test]
    fn what_has_no_shape_has_no_seat() {
        let mut model = Model::default();
        let id = model.add(None, Submodel::new("knob", Kind::Group));
        assert_eq!(Seat::find(&model, id), None);
    }
}
