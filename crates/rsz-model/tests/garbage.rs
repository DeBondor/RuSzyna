// SPDX-License-Identifier: MPL-2.0
//! Whatever is in a file, reading it ends, and what comes of it holds together.

use proptest::prelude::*;
use rsz_core::glam::{Mat4, Vec3};
use rsz_model::{
    Conditions, Geometry, Kind, Light, LoadOptions, MaterialFile, Model, Motion, Star, Submodel, Surface,
    Surroundings, Vertex, e3d, t3d,
};
use rsz_text::{Diagnostics, NoFiles, Reader};

/// Uses all of a model, so that anything which doesn't hold together shows.
fn use_all(model: &Model) {
    for (id, submodel) in model.iter() {
        assert!(
            submodel
                .parent()
                .is_none_or(|parent| parent < id && model[parent].children().contains(&id))
        );
        if let Some(geometry) = submodel.geometry() {
            assert!(geometry.triangles().len() * 3 == geometry.indices().len());
            geometry.triangles().for_each(drop);
        }
        model.letters(id, "*abc");
        assert!(submodel.name.is_empty() || model.find(&submodel.name).is_some());
    }
    model.pose(&Surroundings::default(), |_| Motion::turn(1.0));
    model
        .parts(|_| true)
        .iter()
        .for_each(|part| drop(part.positions()));
    model.bounds();
    model.radius();
    model.variant_groups();
    model.distance_bounds();
    model.smoke_sources();
    if !model.is_empty() {
        let bytes = e3d::write(model, e3d::Precision::Packed).unwrap();
        let again = e3d::read(&bytes, "again", &LoadOptions::scenery(), &Diagnostics::default()).unwrap();
        assert_eq!(again.len(), model.len());
    }
}

/// A small model with every chunk in it.
fn valid(precision: e3d::Precision) -> Vec<u8> {
    let vertices = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z].map(|position| Vertex {
        position,
        normal: Vec3::Y,
        ..Vertex::default()
    });
    let geometry = Geometry::new(vertices.to_vec(), Some(vec![0, 1, 2, 0, 2, 3])).unwrap();
    let mut model = Model::default();
    let mut body = Submodel::new("body", Kind::Mesh(geometry));
    body.surface = Surface::Material("wall".into());
    let body = model.add(None, body);
    let mut arm = Submodel::new("arm", Kind::Group);
    arm.transform = Mat4::from_translation(Vec3::X);
    let arm = model.add(Some(body), arm);
    model.add(
        Some(arm),
        Submodel::new("Light_On01", Kind::Light(Light::default())),
    );
    let star = Star {
        position: Vec3::X,
        colour: Vec3::ONE,
    };
    model.add(None, Submodel::new("stars", Kind::Stars(vec![star; 3])));
    e3d::write(&model, precision).unwrap()
}

fn read_e3d(bytes: &[u8]) {
    if let Ok(model) = e3d::read(bytes, "garbage", &LoadOptions::scenery(), &Diagnostics::default()) {
        use_all(&model);
    }
}

fn read_t3d(text: &str) {
    let diagnostics = Diagnostics::default();
    let reader = Reader::from_text(&NoFiles, "", "garbage", text, &diagnostics);
    use_all(&t3d::read_from(reader, &LoadOptions::scenery()));
}

const T3D_WORDS: &str = "parent: parent: none a b type: mesh stars freespotlight text dummy name: anim: false wind \
    ambient: diffuse: specular: selfillum: true 255 0 1 -1 0.5 1e30 wire: wiresize: opacity: map: -2 tex/wall \
    maxdistance: mindistance: transform: numverts: numindices: userdata: 3 6 2000000000 -7 nearattenstart: radius: , \" [";
const MAT_WORDS: &str = "texture1: texture_a: texture2_variants: texture99: param1: param_b: shader: opacity: selfillum: \
    size: { } { } [ ] winter: rain: snow: cloudy: other: 1 0.5 x a/b \n \n \" shadow_rank: glossiness:";

fn words(list: &'static str) -> impl Strategy<Value = String> {
    let words: Vec<&str> = list.split(' ').filter(|word| !word.is_empty()).collect();
    proptest::collection::vec(proptest::sample::select(words), 0..200).prop_map(|words| words.join(" "))
}

/// A whole submodel, a word of which may be another one.
fn damaged_t3d() -> impl Strategy<Value = String> {
    let text = "Parent: none Type: Mesh Name: a Anim: false Ambient: 1 2 3 Diffuse: 1 2 3 Specular: 0 0 0 SelfIllum: false \
        Wire: false WireSize: 1 Opacity: 0 Map: wall MaxDistance: 9 MinDistance: 0 Transform: 1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 \
        NumVerts: 6 1 0 0 0 0 0 1 0 0 1 0 0 1 0 0 1 1 0 0 0 0 0 0 1 0 0 1 0 0 1 1 0 \
        Parent: a Type: Stars Name: b Anim: wind Diffuse: 1 2 3 SelfIllum: 1 MaxDistance: 9 MinDistance: 0 \
        Transform: 1 0 0 0 0 1 0 0 0 0 1 0 5 0 0 1 NumVerts: 1 1 0 0 0 255 0";
    let words: Vec<&str> = text.split_whitespace().collect();
    let others: Vec<&str> = T3D_WORDS.split(' ').filter(|word| !word.is_empty()).collect();
    let changes = proptest::collection::vec((0..words.len(), proptest::sample::select(others)), 0..4);
    changes.prop_map(move |changes| {
        let mut words = words.clone();
        for (at, word) in changes {
            words[at] = word;
        }
        words.join(" ")
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn bytes_are_no_binary_model(bytes in proptest::collection::vec(any::<u8>(), 0..600)) {
        let mut file = b"E3D0".to_vec();
        file.extend((bytes.len() as u32 + 16).to_le_bytes());
        file.extend(b"SUB0");
        file.extend((bytes.len() as u32 + 8).to_le_bytes());
        file.extend(&bytes);
        read_e3d(&bytes);
        read_e3d(&file);
    }

    #[test]
    fn damaged_binary_models_are_read_or_refused(
        packed in any::<bool>(),
        // whole fields, for a changed byte alone seldom makes a number which matters
        changes in proptest::collection::vec((any::<proptest::sample::Index>(), -3_i32..300), 1..6),
        wild in proptest::option::of((any::<proptest::sample::Index>(), any::<[u8; 4]>())),
        cut in proptest::option::weighted(0.1, any::<proptest::sample::Index>()),
    ) {
        let precision = if packed { e3d::Precision::Packed } else { e3d::Precision::Full };
        let mut bytes = valid(precision);
        let fields = bytes.len() / 4;
        let changes = changes.into_iter().map(|(at, value)| (at, value.to_le_bytes()));
        for (at, value) in changes.chain(wild) {
            let at = at.index(fields) * 4;
            bytes[at..at + 4].copy_from_slice(&value);
        }
        if let Some(cut) = cut {
            bytes.truncate(cut.index(bytes.len()));
        }
        read_e3d(&bytes);
    }

    #[test]
    fn words_in_any_order_are_no_text_model(text in words(T3D_WORDS)) {
        read_t3d(&text);
    }

    #[test]
    fn damaged_text_models_are_read(text in damaged_t3d()) {
        read_t3d(&text);
    }

    #[test]
    fn any_text_is_read(text in "\\PC{0,200}") {
        read_t3d(&text);
        let diagnostics = Diagnostics::default();
        MaterialFile::read(Reader::from_text(&NoFiles, "", "garbage", &text, &diagnostics));
    }

    #[test]
    fn words_in_any_order_are_some_material(text in words(MAT_WORDS)) {
        let diagnostics = Diagnostics::default();
        let file = MaterialFile::read(Reader::from_text(&NoFiles, "", "garbage", &text, &diagnostics));
        let material = file.resolve(&Conditions::default(), None);
        for texture in &material.textures {
            assert!(!texture.names.is_empty());
            assert!((0..5).all(|variant| texture.names.iter().any(|name| name == material.texture_name(texture, variant))));
        }
        material.default_shader();
    }
}
