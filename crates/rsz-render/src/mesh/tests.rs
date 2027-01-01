// SPDX-License-Identifier: MPL-2.0

use super::*;
use glam::{Vec2, vec3};
use rsz_model::{Geometry, Vertex};

fn triangle(at: Vec3) -> Kind {
    let corner = |x: f32, y: f32| Vertex {
        position: at + vec3(x, y, 0.0),
        normal: Vec3::Z,
        uv: Vec2::new(x, y),
        tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
    };
    let vertices = vec![corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0)];
    Kind::Mesh(Geometry::new(vertices, None).expect("a triangle"))
}

fn with(mut submodel: Submodel, change: impl FnOnce(&mut Submodel)) -> Submodel {
    change(&mut submodel);
    submodel
}

fn mesh(name: &str, at: Vec3) -> Submodel {
    with(Submodel::new(name, triangle(at)), |s| {
        (s.passes, s.max_distance_squared) = (Passes::Opaque, 1e6)
    })
}

const JOIN_ALL: PrepareOptions<'static> = PrepareOptions {
    join: Some(&|_, _| false),
};

#[test]
fn still_submodels_are_joined_and_moving_ones_are_not() {
    let mut model = Model::default();
    let body = model.add(None, Submodel::new("body", Kind::Group));
    let mut placed = mesh("a", Vec3::ZERO);
    placed.transform = Mat4::from_translation(vec3(0.0, 5.0, 0.0));
    model.add(Some(body), placed);
    model.add(Some(body), mesh("b", Vec3::ZERO));
    let mut wheel = mesh("wheel", Vec3::ZERO);
    wheel.animated = true;
    let wheel = model.add(Some(body), wheel);
    model.add(Some(wheel), mesh("spoke", Vec3::ZERO));

    let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &JOIN_ALL);
    assert_eq!(prepared.parts.len(), 2, "the body, and the wheel with its spoke");
    assert!(
        prepared
            .parts
            .iter()
            .any(|part| part.submodel == Some(wheel.index() as u32) && part.index_count == 6)
    );
    let joined = prepared
        .parts
        .iter()
        .find(|part| part.submodel.is_none())
        .expect("a joined part");
    assert_eq!(joined.index_count, 6);
    assert!(
        (joined.centre.y - 3.0).abs() < 1e-5,
        "moved to the frame of the model: {}",
        joined.centre
    );
    assert!(
        prepared
            .indices
            .iter()
            .all(|&index| (index as usize) < prepared.vertices.len())
    );

    let apart = PreparedModel::new(&model, &ModelMaterials::default(), &PrepareOptions::default());
    assert_eq!(apart.parts.len(), 4);
    assert!((prepared.radius - apart.radius).abs() < 1.5);
}

#[test]
fn what_the_application_changes_stays_alone() {
    let mut model = Model::default();
    let screen = model.add(None, mesh("screen", Vec3::ZERO));
    model.add(Some(screen), mesh("frame", vec3(0.0, 1.0, 0.0)));
    model.add(None, mesh("desk", Vec3::ZERO));
    let options = PrepareOptions {
        join: Some(&|_, submodel: &Submodel| submodel.name == "screen"),
    };
    let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &options);
    // the frame goes with the screen, but doesn't show its picture
    let of_screen: Vec<_> = prepared
        .parts
        .iter()
        .map(|part| (part.submodel, part.origin))
        .collect();
    assert_eq!(prepared.parts.len(), 3);
    for expected in [(Some(0), 0), (Some(0), 1), (None, 2)] {
        assert!(of_screen.contains(&expected), "{of_screen:?}");
    }
}

#[test]
fn a_mesh_made_in_code_leaves_wrong_triangles_out() {
    let corner = |x: f32, y: f32| MeshVertex {
        position: vec3(x, y, 0.0),
        normal: Vec3::Z,
        uv: Vec2::new(x, -y),
    };
    let vertices = [corner(0.0, 0.0), corner(2.0, 0.0), corner(0.0, 2.0)];
    let mut model = PreparedModel::default();
    model.add_mesh(&vertices, &[0, 1, 2, 0, 1, 3, 0], MaterialId(7));
    assert_eq!(
        (model.triangles(), model.parts.len(), model.joints.len()),
        (1, 1, 1)
    );
    assert_eq!(
        model.vertices[0].tangent,
        [127, 0, 0, 0],
        "the texture runs along x"
    );
    assert_eq!(model.vertices[0].normal[3], -32767, "and is mirrored");
    assert!((model.radius - 2_f32.sqrt()).abs() < 1e-5 && model.centre.distance(vec3(1.0, 1.0, 0.0)) < 1e-5);
    model.add_mesh(&vertices, &[0, 1, 2], MaterialId(8));
    assert_eq!(model.indices, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn a_child_is_drawn_no_farther_than_its_parent() {
    let mut model = Model::default();
    let near = with(Submodel::new("near", Kind::Group), |s| {
        s.max_distance_squared = 100.0
    });
    let near = model.add(None, near);
    let child = with(mesh("child", Vec3::ZERO), |s| s.min_distance_squared = 25.0);
    model.add(Some(near), child);
    let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &PrepareOptions::default());
    assert_eq!(
        (prepared.parts[0].nearest, prepared.parts[0].farthest),
        (25.0, 100.0)
    );
}

#[test]
fn different_looks_stay_apart() {
    let mut model = Model::default();
    model.add(None, mesh("a", Vec3::ZERO));
    model.add(
        None,
        with(mesh("b", Vec3::ZERO), |s| s.diffuse = vec3(1.0, 0.0, 0.0)),
    );
    let hidden = with(mesh("light_on", Vec3::ZERO), |s| s.visible = false);
    model.add(None, hidden);
    let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &JOIN_ALL);
    assert_eq!(prepared.parts.len(), 3);
    assert!(prepared.any_hidden);
}

#[test]
fn corners_moved_by_textures_keep_their_numbers() {
    let vertex = GpuVertex::new(Vec3::ZERO, [0.0; 2], Vec3::Y, Vec4::new(1.0, 0.0, 0.0, -1.0));
    assert_eq!(
        [0.0, 6.0, 32765.0].map(|number| vertex.numbered(number).normal[3]),
        [-1, -7, -32766]
    );
    assert_eq!(
        [-1.0, 32766.0, f32::NAN].map(|number| vertex.numbered(number).normal[3]),
        [-32767; 3]
    );

    let mut model = Model::default();
    let body = model.add(None, mesh("body", Vec3::ZERO));
    let mut person = mesh("person", Vec3::X);
    person.surface = Surface::Material("person".into());
    person.transform = Mat4::from_translation(Vec3::Y);
    let Kind::Mesh(geometry) = &person.kind else {
        panic!("a mesh")
    };
    let numbers = (0..geometry.vertices().len())
        .map(|number| Vec4::new(number as f32, 0.0, 0.0, 0.0))
        .collect();
    person.kind = Kind::Mesh(
        geometry
            .clone()
            .with_user_data(numbers)
            .expect("as many as corners"),
    );
    let person = model.add(Some(body), person);
    let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &JOIN_ALL);
    assert!(prepared.moves);
    let part = prepared
        .parts
        .iter()
        .find(|part| part.submodel == Some(person.index() as u32));
    let part = part.expect("the frame of the person stays, the textures give places in it");
    let first = prepared.indices[part.first_index as usize] as usize;
    assert_eq!(prepared.vertices[first + 1].normal[3].abs(), 2);
}

#[test]
fn corners_are_packed() {
    let vertex = GpuVertex::new(
        vec3(1.0, 2.0, 3.0),
        [0.5, 0.25],
        vec3(0.0, 0.0, 2.0),
        Vec4::new(0.0, 3.0, 0.0, -1.0),
    );
    assert_eq!(vertex.normal, [0, 0, 32767, -32767]);
    assert_eq!(vertex.tangent, [0, 127, 0, 0]);
    assert_eq!(size_of::<GpuVertex>(), 32);
}

#[test]
fn only_what_has_several_looks_is_kept_apart_by_its_group() {
    let mut model = Model::default();
    let root = model.add(None, Submodel::new("wagon", Kind::Group));
    for (number, name) in ["box", "box", "frame", "frame"].into_iter().enumerate() {
        let part = with(mesh(name, Vec3::ZERO), |s| {
            s.surface = Surface::Material(name.into());
            s.transform = Mat4::from_translation(vec3(6.0 * number as f32 + 1.0, 0.0, 0.0));
        });
        model.add(Some(root), part);
    }
    let named = [
        ("box".to_owned(), MaterialId(1)),
        ("frame".to_owned(), MaterialId(2)),
    ];
    let plain = ModelMaterials {
        named: named.into(),
        ..ModelMaterials::default()
    };
    let parts = |materials: &ModelMaterials| PreparedModel::new(&model, materials, &JOIN_ALL).parts;
    assert_eq!(parts(&plain).len(), 2, "joined by their materials");
    let varied = parts(&ModelMaterials {
        varied: [MaterialId(1)].into(),
        ..plain
    });
    let groups: Vec<u32> = (varied.iter())
        .filter(|part| part.surface == PartSurface::Material(MaterialId(1)))
        .map(|part| part.variant)
        .collect();
    assert_eq!(varied.len(), 3, "the frames are still joined");
    assert_ne!(groups[0], groups[1]);
}
