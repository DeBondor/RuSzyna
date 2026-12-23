// SPDX-License-Identifier: MPL-2.0
use rsz_core::glam::Vec3;

use super::*;
use crate::stance::Species;

const KINDS: [Kind; 7] = [
    Kind::Deer,
    Kind::Boar,
    Kind::Sparrow,
    Kind::Raven,
    Kind::Butterfly(Species::OldWorldSwallowtail),
    Kind::Fly,
    Kind::Moth(1),
];

fn at(kind: Kind, clip: Clip, variant: u8, seconds: f32) -> Mesh {
    let mut mesh = Mesh::default();
    shape(
        kind,
        Stance::Clip {
            clip,
            variant,
            seconds,
        },
        &mut mesh,
    );
    mesh
}

/// The farthest a vertex is between two shapes.
fn apart(a: &Mesh, b: &Mesh) -> f32 {
    assert_eq!(a.indices, b.indices);
    let far = |(a, b): (&Vertex, &Vertex)| Vec3::from(a.position).distance(Vec3::from(b.position));
    a.vertices.iter().zip(&b.vertices).map(far).fold(0.0, f32::max)
}

fn bounds(mesh: &Mesh) -> (Vec3, Vec3) {
    let points = || mesh.vertices.iter().map(|vertex| Vec3::from(vertex.position));
    (
        points().fold(Vec3::MAX, Vec3::min),
        points().fold(Vec3::MIN, Vec3::max),
    )
}

#[test]
fn shapes_are_sound_in_every_pose() {
    for kind in KINDS {
        let poses = Poses::new(kind, 12.0);
        let first = &poses.meshes()[0];
        assert!(
            (60..1500).contains(&(first.indices.len() / 3)),
            "{kind:?} {}",
            first.indices.len() / 3
        );
        for mesh in poses.meshes() {
            assert_eq!(mesh.indices, first.indices);
            assert_eq!(mesh.vertices.len(), first.vertices.len());
            assert!(
                mesh.indices
                    .iter()
                    .all(|index| usize::from(*index) < mesh.vertices.len())
            );
            for vertex in &mesh.vertices {
                assert!(vertex.position.iter().all(|value| value.is_finite()));
                assert!((Vec3::from(vertex.normal).length() - 1.0).abs() < 1e-3);
                assert!(vertex.color.iter().all(|value| (0.0..=1.0).contains(value)));
            }
        }
    }
}

#[test]
fn they_are_as_big_as_they_should_be() {
    let size = |mesh: &Mesh| bounds(mesh).1 - bounds(mesh).0;
    let deer = at(Kind::Deer, Clip::DeerStartled, 0, 0.4);
    assert!(
        (1.9..2.6).contains(&size(&deer).y) && (1.3..2.0).contains(&size(&deer).z),
        "{}",
        size(&deer)
    );
    assert!(bounds(&deer).0.y.abs() < 0.03, "it stands on the ground");
    let boar = at(Kind::Boar, Clip::BoarRooting, 0, 0.0);
    assert!(
        (0.7..1.0).contains(&size(&boar).y) && (1.2..1.8).contains(&size(&boar).z),
        "{}",
        size(&boar)
    );
    assert!((-0.06..0.03).contains(&bounds(&boar).0.y));
    let raven = at(Kind::Raven, Clip::RavenGliding, 0, 0.0);
    assert!((1.0..1.4).contains(&size(&raven).x), "{}", size(&raven));
    // the snout of a grazing deer is at the grass
    let snout = |mesh: &Mesh| {
        let front = mesh.vertices.iter().filter(|vertex| vertex.position[2] > 0.65);
        front.map(|vertex| vertex.position[1]).fold(f32::MAX, f32::min)
    };
    assert!(snout(&at(Kind::Deer, Clip::DeerGrazing, 0, 1.0)) < 0.2);
    assert!(snout(&at(Kind::Deer, Clip::DeerGrazing, 0, 7.0)) > 0.9);
}

#[test]
fn one_clip_goes_over_into_another() {
    let deer = |clip, variant, seconds| at(Kind::Deer, clip, variant, seconds);
    let boar = |clip, variant, seconds| at(Kind::Boar, clip, variant, seconds);
    let mut joints = Vec::new();
    for variant in 0..16 {
        let window = f32::from(variant);
        joints.push((
            deer(Clip::DeerGrazing, 0, window * 0.75),
            deer(Clip::DeerStartled, variant, 0.0),
        ));
        joints.push((
            boar(Clip::BoarRooting, 0, window * 0.5),
            boar(Clip::BoarStartled, variant, 0.0),
        ));
    }
    for look in 0..6 {
        joints.push((
            deer(Clip::DeerStartled, 3, 0.4),
            deer(Clip::DeerFlight, look, 0.0),
        ));
        joints.push((deer(Clip::DeerFlight, look, 5.5), deer(Clip::DeerGrazing, 0, 5.6)));
        joints.push((boar(Clip::BoarStartled, 3, 0.4), boar(Clip::BoarStart, look, 0.0)));
        joints.push((boar(Clip::BoarStart, look, 1.6), boar(Clip::BoarGallop, 0, 0.0)));
    }
    joints.push((boar(Clip::BoarGallop, 0, 0.25), boar(Clip::BoarStop, 0, 0.0)));
    joints.push((boar(Clip::BoarStop, 0, 2.0), boar(Clip::BoarRooting, 0, 0.3)));
    joints.push((
        deer(Clip::DeerGrazing, 0, 11.999),
        deer(Clip::DeerGrazing, 0, 0.0),
    ));
    joints.push((boar(Clip::BoarRooting, 0, 7.999), boar(Clip::BoarRooting, 0, 0.0)));
    let raven = |clip, seconds| at(Kind::Raven, clip, 0, seconds);
    joints.push((
        raven(Clip::RavenBeating, 4.16 / 60.0),
        raven(Clip::RavenGliding, 0.0),
    ));
    let sparrow = |clip, seconds| at(Kind::Sparrow, clip, 0, seconds);
    joints.push((
        sparrow(Clip::SparrowBounding, 0.0),
        sparrow(Clip::SparrowBeating, 0.0),
    ));
    for (index, (a, b)) in joints.iter().enumerate() {
        assert!(apart(a, b) < 0.04, "joint {index}: {}", apart(a, b));
    }
}

#[test]
fn hooves_stand_still_on_the_ground_in_a_gallop() {
    // the lowest points of a hind hoof, while on the ground, go back as fast as the boar goes forward
    let dt = 0.01;
    let lowest = |mesh: &Mesh| {
        mesh.vertices
            .iter()
            .map(|vertex| Vec3::from(vertex.position))
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap()
    };
    let (a, b) = (
        at(Kind::Boar, Clip::BoarGallop, 0, 0.02),
        at(Kind::Boar, Clip::BoarGallop, 0, 0.02 + dt),
    );
    let speed = (lowest(&a).z - lowest(&b).z) / dt;
    assert!((5.5..10.5).contains(&speed), "{speed}");
}

#[test]
fn a_pose_is_found_for_every_instance() {
    let instance = |kind, stance| Instance {
        kind,
        position: rsz_core::glam::DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        scale: 1.0,
        stance,
    };
    for kind in KINDS {
        let poses = Poses::new(kind, 30.0);
        for clip in clips_of(kind) {
            for (variant, seconds) in [(0, 0.0), (0, 0.41), (200, 1e9), (5, f32::NAN)] {
                let stance = Stance::Clip {
                    clip: *clip,
                    variant,
                    seconds,
                };
                assert!(poses.pose(&instance(kind, stance)) < poses.meshes().len());
            }
        }
        assert!(poses.pose(&instance(kind, Stance::Wings(0.3))) < poses.meshes().len());
    }
    let poses = Poses::new(Kind::Boar, 30.0);
    let stance = Stance::Clip {
        clip: Clip::BoarStart,
        variant: 4,
        seconds: 0.5,
    };
    let found = &poses.meshes()[poses.pose(&instance(Kind::Boar, stance))];
    assert!(apart(found, &at(Kind::Boar, Clip::BoarStart, 4, 0.5)) < 1e-3);
}

#[test]
fn a_mesh_is_used_again() {
    let mut mesh = at(Kind::Deer, Clip::DeerGrazing, 0, 0.0);
    let room = (mesh.vertices.capacity(), mesh.indices.capacity());
    for step in 0..100 {
        shape(
            Kind::Deer,
            Stance::Clip {
                clip: Clip::DeerFlight,
                variant: 2,
                seconds: step as f32 * 0.05,
            },
            &mut mesh,
        );
    }
    assert_eq!(room, (mesh.vertices.capacity(), mesh.indices.capacity()));
}
