// SPDX-License-Identifier: MPL-2.0

use glam::{DMat4, DVec3, Vec2, Vec3, Vec4, vec3};
use rsz_model::simplify::allowed_error;
use rsz_model::{Kind, Model, Passes, Submodel};

use super::*;
use crate::common;
use crate::frame::Instance;
use crate::material::ModelMaterials;
use crate::mesh::PrepareOptions;

const JOIN_ALL: PrepareOptions<'static> = PrepareOptions {
    join: Some(&|_, _| false),
};

/// The angle of a pixel in the pictures of these tests: 1080 lines over 45 degrees.
fn pixel() -> f32 {
    2.0 * 22.5_f32.to_radians().tan() / 1080.0
}

/// A mesh of `size` by `size` squares of a metre around the middle, bent into a wave.
fn wave(name: &str, size: usize, height: f32) -> Submodel {
    let side = size + 1;
    let vertices = (0..side * side).map(|number| {
        let (row, column) = (number / side, number % side);
        let (x, z) = (column as f32 - size as f32 * 0.5, row as f32 - size as f32 * 0.5);
        Vertex {
            position: vec3(x, height * x.sin(), z),
            normal: vec3(-height * x.cos(), 1.0, 0.0).normalize(),
            uv: Vec2::new(column as f32, row as f32) * 0.1,
            tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
        }
    });
    let squares = (0..size * size).flat_map(|number| {
        let first = (number / size * side + number % size) as u32;
        let below = first + side as u32;
        [first, below, first + 1, first + 1, below, below + 1]
    });
    let geometry = Geometry::new(vertices.collect(), Some(squares.collect())).expect("a grid");
    let mut submodel = Submodel::new(name, Kind::Mesh(geometry));
    (submodel.passes, submodel.max_distance_squared) = (Passes::Opaque, 1e8);
    submodel
}

fn simplified(submodels: impl IntoIterator<Item = Submodel>) -> Model {
    let mut model = Model::default();
    for submodel in submodels {
        model.add(None, submodel);
    }
    model.simplify_meshes(true);
    model
}

fn positions(model: &PreparedModel, level: &MeshLevel) -> Vec<Vec3> {
    let range = level.first_index as usize..(level.first_index + level.index_count) as usize;
    let corners = model.indices[range].iter();
    corners
        .map(|&index| model.vertices[index as usize].position.into())
        .collect()
}

#[test]
fn a_model_without_levels_is_made_as_before() {
    let mut raw = Model::default();
    raw.add(None, wave("wave", 30, 0.1));
    let mut with_levels = raw.clone();
    with_levels.simplify_meshes(false);
    let (vertices, indices) = (31 * 31, 30 * 30 * 6);
    for options in [JOIN_ALL, PrepareOptions::default()] {
        let before = PreparedModel::new(&raw, &ModelMaterials::default(), &options);
        assert!(!before.has_levels() && before.levels(0).is_empty());
        assert_eq!((before.vertices.len(), before.places.len()), (vertices, vertices));
        assert_eq!(before.indices.len(), indices);
        // what the levels add lies behind, and the parts stay where they were
        let with = PreparedModel::new(&with_levels, &ModelMaterials::default(), &options);
        assert!(!with.levels(0).is_empty());
        assert_eq!(with.parts(), before.parts());
        assert_eq!(with.ball(), before.ball());
        assert_eq!(with.indices[..indices], before.indices[..]);
        assert_eq!(with.places[..vertices], before.places[..]);
        assert_eq!(with.places.len(), with.vertices.len());
    }
}

#[test]
fn trees_and_meshes_with_bones_have_none() {
    let model = simplified([wave("wave", 30, 0.1)]);
    assert!(!PreparedModel::tree(&model, &ModelMaterials::default()).has_levels());
    let mut rig = rsz_model::rig::Rig::new(&model);
    let skin = rsz_model::rig::Skin {
        skeleton: 0,
        weights: Vec::new(),
    };
    rig.skins.push((model.roots()[0], skin));
    let rigged = rsz_model::eu07m::Rigged {
        model,
        rig,
        components: Vec::new(),
        light_vertices: Vec::new(),
    };
    assert!(!PreparedModel::rigged(&rigged, &ModelMaterials::default(), &JOIN_ALL).has_levels());
}

#[test]
fn what_is_joined_is_simplified_together_where_it_stands() {
    let mut large = wave("large", 40, 0.1);
    large.transform = Mat4::from_translation(vec3(100.0, 0.0, 0.0));
    // too small for levels of its own
    let small = wave("small", 3, 0.0);
    let model = simplified([large, small]);
    let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &JOIN_ALL);
    assert_eq!(prepared.parts().len(), 1);
    let own = model
        .iter()
        .next()
        .and_then(|(_, large)| large.geometry())
        .expect("a mesh");
    let levels = prepared.levels(0);
    assert_eq!(levels.len(), own.levels().len());
    for (level, own) in levels.iter().zip(own.levels()) {
        assert_eq!(level.error, own.error);
        assert_eq!(level.index_count as usize, own.indices.len() + 3 * 3 * 6);
        let corners = positions(&prepared, level);
        let (of_large, of_small): (Vec<Vec3>, Vec<Vec3>) =
            corners.into_iter().partition(|corner| corner.x > 50.0);
        assert_eq!((of_large.len(), of_small.len()), (own.indices.len(), 3 * 3 * 6));
        let moved = own
            .indices
            .iter()
            .map(|&index| own.vertices[index as usize].position + Vec3::X * 100.0);
        assert!(of_large.into_iter().zip(moved).all(|(a, b)| a.distance(b) < 1e-4));
    }
}

#[test]
fn each_level_begins_where_its_error_is_a_pixel() {
    let prepared = PreparedModel::new(
        &simplified([wave("wave", 40, 0.1)]),
        &ModelMaterials::default(),
        &JOIN_ALL,
    );
    let levels = prepared.levels(0).to_vec();
    assert!(levels.len() >= 2, "{levels:?}");
    let radius = prepared.ball().1;
    let count = |distance: f32, pixels: f32| {
        let allowed = allowed_error(distance, radius, 1.0, pixel() * pixels);
        let number = prepared.level_number(1, 0, allowed);
        prepared.range_of(number).expect("a mesh").1
    };
    let full = prepared.parts()[0].index_count;
    assert_eq!(count(radius * 0.5, 16.0), full, "the camera is within the model");
    for pixels in [1.0, 2.0] {
        let mut before = full;
        for level in &levels {
            let from = radius + level.error / (pixel() * pixels);
            assert_eq!(count(from - 0.2, pixels), before);
            assert_eq!(count(from + 0.2, pixels), level.index_count);
            assert!(level.index_count < before);
            before = level.index_count;
        }
    }
}

#[test]
fn the_picture_takes_the_level_of_the_distance() {
    let Some(mut stage) = common::Stage::new((640, 1080), common::plain_settings()) else {
        return;
    };
    let prepared = PreparedModel::new(
        &simplified([wave("wave", 40, 0.1)]),
        &ModelMaterials::default(),
        &JOIN_ALL,
    );
    let levels = prepared.levels(0).to_vec();
    let (full, radius) = (prepared.parts()[0].index_count, prepared.ball().1);
    let id = stage.renderer.resources.model("wave");
    stage.renderer.resources.supply_model(id, prepared);
    stage.renderer.resources.keep_model(id);
    let mut drawn = |distance: f32, pixels: f32| {
        stage.renderer.set_settings(crate::Settings {
            model_simplify: pixels,
            ..common::plain_settings()
        });
        let place = DMat4::from_translation(DVec3::new(0.0, 0.0, f64::from(distance)));
        let instances = [Instance::new(1, id, place)];
        let frame = crate::Frame {
            camera: common::north(),
            sky: common::noon(),
            instances: &instances,
            ..crate::Frame::default()
        };
        // the first frame gives the model to the card
        let _ = stage.renderer.render(&frame, &stage.target.target());
        let counts = stage.renderer.render(&frame, &stage.target.target()).counts;
        counts.triangles as u32 * 3
    };
    let first = radius + levels[0].error / pixel();
    let (near, far) = (first - 1.0, first + 1.0);
    let last = levels[levels.len() - 1];
    let farthest = radius + last.error / pixel() + 20.0;
    assert_eq!([near, far, farthest].map(|at| drawn(at, 0.0)), [full; 3]);
    let counts = [full, levels[0].index_count, last.index_count];
    assert_eq!([near, far, farthest].map(|at| drawn(at, 1.0)), counts);
}
