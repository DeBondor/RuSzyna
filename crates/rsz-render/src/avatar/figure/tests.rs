// SPDX-License-Identifier: MPL-2.0
//! A body made in code is bent into two poses, and what bent it is found again from the two.

use glam::{Affine3A, Mat4, Quat, Vec2, Vec3, Vec4};
use proptest::prelude::*;
use rsz_model::{Geometry, Kind, Model, Submodel, Vertex};

use super::*;
use crate::avatar::body::{Body, REGIONS, Region};
use crate::avatar::pose::Pose;
use crate::avatar::skeleton::{ARMS, LEGS, SIDES};

/// Into so many pieces the sides of the triangles are cut: the simple person has fewer corners than the bones are told by.
const CUT: usize = 3;

/// A corner with how much it follows which bone.
#[derive(Clone, Copy)]
struct Bend {
    place: Vec3,
    shares: [f32; BONES],
}

impl Bend {
    /// So far from the first corner of a triangle to the second and the third one.
    fn within([a, b, c]: &[Self; 3], [to_b, to_c]: [usize; 2]) -> Self {
        let (to_b, to_c) = (to_b as f32 / CUT as f32, to_c as f32 / CUT as f32);
        let mean = |a: f32, b: f32, c: f32| a + (b - a) * to_b + (c - a) * to_c;
        Self {
            place: a.place + (b.place - a.place) * to_b + (c.place - a.place) * to_c,
            shares: std::array::from_fn(|bone| mean(a.shares[bone], b.shares[bone], c.shares[bone])),
        }
    }

    fn at(&self, places: &[Affine3A; BONES]) -> Vec3 {
        let moved = |bone: usize| places[bone].transform_point3(self.place) * self.shares[bone];
        (0..BONES).map(moved).sum()
    }
}

/// The triangles of the simple person, cut into smaller ones, without what is worn over the clothes.
fn triangles() -> Vec<[Bend; 3]> {
    let body = Body::person();
    let corner = |index: u32| {
        let vertex = &body.vertices[index as usize];
        let [one, other, share, _] = vertex.bones;
        let share = f32::from(share) / 255.0;
        let mut shares = [0.0; BONES];
        shares[one as usize] += 1.0 - share;
        shares[other as usize] += share;
        Bend {
            place: Vec3::from_array(vertex.position),
            shares,
        }
    };
    let worn = [Region::Vest as u8, Region::Cap as u8, Region::Eyes as u8];
    assert!(worn.iter().all(|region| usize::from(*region) < REGIONS));
    let all = body
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|triangle| !worn.contains(&body.vertices[triangle[0] as usize].bones[3]))
        .map(|triangle| triangle.map(corner));
    all.flat_map(|triangle| {
        let within = move |corners: [[usize; 2]; 3]| corners.map(|at| Bend::within(&triangle, at));
        (0..CUT).flat_map(move |i| {
            (0..CUT - i).flat_map(move |j| {
                let up = within([[i, j], [i + 1, j], [i, j + 1]]);
                let down = (i + j + 1 < CUT).then(|| within([[i + 1, j], [i + 1, j + 1], [i, j + 1]]));
                [Some(up), down].into_iter().flatten()
            })
        })
    })
    .collect()
}

fn model(corners: impl Iterator<Item = Vec3>, turned: Mat4) -> Model {
    let vertices: Vec<Vertex> = corners
        .map(|place| Vertex {
            position: turned.transform_point3(place),
            normal: Vec3::Y,
            uv: Vec2::ZERO,
            tangent: Vec4::X,
        })
        .collect();
    let indices = (0..vertices.len() as u32).collect();
    let mut model = Model::default();
    let geometry = Geometry::new(vertices, Some(indices)).unwrap();
    model.add(None, Submodel::new("somebody", Kind::Mesh(geometry)));
    model
}

/// How somebody stands on a platform, and how they sit there.
fn poses() -> [Pose; 2] {
    let (mut stand, mut sit) = (Pose::default(), Pose::default());
    for (side, [upper, forearm, hand]) in ARMS.into_iter().enumerate() {
        let out = SIDES[side];
        stand.turn(upper, 0.10, 0.0, 0.14 * out);
        stand.turn(forearm, -0.35, 0.1 * out, 0.0);
        stand.turn(hand, -0.10, 0.2 * out, 0.0);
        sit.turn(upper, -0.45, 0.1 * out, 0.20 * out);
        sit.turn(forearm, -1.05, -0.3 * out, 0.0);
        sit.turn(hand, 0.25, 0.0, 0.1 * out);
    }
    for (side, [thigh, shin, foot, _]) in LEGS.into_iter().enumerate() {
        let out = SIDES[side];
        stand.turn(thigh, -0.03, 0.0, 0.03 * out);
        stand.turn(shin, 0.06, 0.0, 0.0);
        stand.turn(foot, -0.03, 0.0, 0.0);
        sit.turn(thigh, -1.45, 0.05 * out, 0.08 * out);
        sit.turn(shin, 1.35, 0.0, 0.0);
        sit.turn(foot, 0.10, 0.0, 0.0);
    }
    sit.turn(Bone::Hips, -0.10, 0.0, 0.0);
    sit.turn(Bone::Spine, 0.12, 0.0, 0.0);
    sit.turn(Bone::Chest, 0.09, 0.0, 0.0);
    sit.turn(Bone::Head, -0.08, 0.05, 0.0);
    sit.hips = Vec3::new(0.0, -0.45, -0.1);
    [stand, sit]
}

/// Somebody standing and sitting, as a file has them: turned by quarters, and somewhere beside the middle.
fn somebody(turned: [f32; 2]) -> [Model; 2] {
    let build = Build::default();
    let all = triangles();
    let [stand, sit] = poses().map(|pose| pose.skinning(&build));
    let turned = turned.map(|turn| {
        Mat4::from_rotation_translation(Quat::from_rotation_y(turn), Vec3::new(0.02, 0.0, -0.03))
    });
    [(stand, turned[0]), (sit, turned[1])].map(|(places, turned)| {
        let corners = all.iter().flatten().map(|corner| corner.at(&places));
        model(corners, turned)
    })
}

#[test]
fn the_bones_which_bent_a_body_are_found_again() {
    let quarter = std::f32::consts::FRAC_PI_2;
    for turned in [[0.0, 0.0], [quarter, -quarter]] {
        let [standing, sitting] = somebody(turned);
        let figure = Figure::new(&standing, &sitting).unwrap_or_else(|error| panic!("{turned:?}: {error}"));
        assert!(figure.off < 0.012, "{turned:?}: {} m off", figure.off);
        let own = Build::default();
        for limb in [
            ARMS[0].to_vec(),
            ARMS[1].to_vec(),
            LEGS[0].to_vec(),
            LEGS[1].to_vec(),
        ] {
            for ends in limb.windows(2).take(2) {
                let long = |build: &Build| build.joint(ends[0]).distance(build.joint(ends[1]));
                let (found, wanted) = (long(&figure.build), long(&own));
                assert!(
                    (found - wanted).abs() < 0.04,
                    "{turned:?} {ends:?}: {found} for {wanted} m"
                );
            }
        }
        // who only stands is where the model stood, but for the breath
        let places = figure.pose(&Motion::default(), 0.0);
        let head = places[figure.submodel(Bone::Head)].w_axis;
        assert!(head.x.abs() < 0.03 && (1.4..1.7).contains(&head.y), "{head}");
    }
}

#[test]
fn whoever_walks_puts_one_foot_before_the_other() {
    let [standing, sitting] = somebody([0.0, 0.0]);
    let figure = Figure::new(&standing, &sitting).unwrap();
    let walk = Motion {
        walk: 1.0,
        way: Vec2::new(0.0, 1.4),
        ..Motion::default()
    };
    let places = figure.pose(&walk, 0.0);
    assert_eq!(places.len(), figure.rigged.model.len());
    let at = |bone: Bone| places[figure.submodel(bone)].w_axis.z;
    assert!(at(Bone::FootLeft) - at(Bone::FootRight) > 0.4);
    assert!(at(Bone::HandRight) - at(Bone::HandLeft) > 0.1);
}

#[test]
fn bones_are_lent_to_another_skin_of_the_same_body() {
    let lender = somebody([0.0, 0.0]);
    let [mut standing, sitting] = somebody([std::f32::consts::PI; 2]);
    let own = Figure::new(&lender[0], &lender[1]).unwrap();
    let lent = Figure::like(&standing, &sitting, [&lender[0], &lender[1]]).unwrap();
    assert!(lent.off < own.off + 0.002, "{} and {}", lent.off, own.off);
    // a box is nobody
    let id = standing.iter().next().map(|(id, _)| id).unwrap();
    let Kind::Mesh(geometry) = &standing[id].kind else {
        panic!("a mesh");
    };
    let count = geometry.indices().len();
    let corner = |index: usize| Vec3::new((index % 7) as f32, (index % 11) as f32, (index % 13) as f32) * 0.1;
    standing = model((0..count).map(corner), Mat4::IDENTITY);
    assert!(Figure::like(&standing, &sitting, [&lender[0], &lender[1]]).is_err());
}

#[test]
fn what_is_no_person_is_refused() {
    let empty = Model::default();
    assert_eq!(Figure::new(&empty, &empty).unwrap_err(), NoFigure::Empty);
    let [standing, sitting] = somebody([0.0, 0.0]);
    let few = model((0..30).map(|index| Vec3::splat(index as f32)), Mat4::IDENTITY);
    assert!(matches!(
        Figure::new(&few, &sitting),
        Err(NoFigure::Unlike(30, _))
    ));
    // who stands in both models has no joints which could be found
    assert!(Figure::new(&standing, &standing).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn garbage_is_an_error_and_no_panic(
        places in prop::collection::vec((any::<[f32; 3]>(), -2.0_f32..2.0, 0.0_f32..2.0), 3..240),
        wild in any::<bool>(),
        turn in -3.0_f32..3.0,
    ) {
        let count = places.len() / 3 * 3;
        let place = |(garbage, x, y): &([f32; 3], f32, f32)| {
            if wild { Vec3::from_array(*garbage) } else { Vec3::new(*x, *y, x * y) }
        };
        let vertices: Vec<Vec3> = places[..count].iter().map(place).collect();
        let standing = model(vertices.iter().copied(), Mat4::IDENTITY);
        let sitting = model(vertices.iter().copied(), Mat4::from_rotation_x(turn));
        let _ = Figure::new(&standing, &sitting);
        let _ = Figure::like(&standing, &sitting, [&sitting, &standing]);
    }
}
