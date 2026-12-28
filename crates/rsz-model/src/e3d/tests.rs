// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_e3dtext.cpp (the files it makes)
use rsz_core::glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use rsz_text::{Diagnostics, Severity};

use super::*;
use crate::animation::Animation;
use crate::geometry::{Geometry, Vertex};
use crate::load::LoadOptions;
use crate::model::{Kind, Light, Model, Normals, Passes, Skin, Star, Submodel, SubmodelId, Surface};

/// A record of a submodel as the game writes it.
struct Record {
    next: i32,
    child: i32,
    kind: i32,
    name: i32,
    flags: u32,
    matrix: i32,
    vertices: (i32, i32),
    texture: i32,
    indices: (i32, i32),
    /// Other fields, by their numbers.
    fields: Vec<(usize, u32)>,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            next: -1,
            child: -1,
            kind: 4,
            name: -1,
            flags: 0x10,
            matrix: -1,
            vertices: (0, 0),
            texture: 0,
            indices: (0, 0),
            fields: Vec::new(),
        }
    }
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn chunk(tag: &str, body: &[u8]) -> Vec<u8> {
    let mut chunk = tag.as_bytes().to_vec();
    chunk.extend((body.len() as u32 + 8).to_le_bytes());
    chunk.extend(body);
    chunk
}

fn records(records: &[Record]) -> Vec<u8> {
    let mut body = Vec::new();
    for record in records {
        let mut fields = [0_u32; 64];
        let r = record;
        let start = [r.next, r.child, r.kind, r.name, 0, r.flags as i32, r.matrix];
        let start = start.iter().chain([&r.vertices.0, &r.vertices.1, &r.texture]);
        for (field, value) in fields.iter_mut().zip(start) {
            *field = *value as u32;
        }
        (fields[10], fields[11]) = (1.0_f32.to_bits(), (-1.0_f32).to_bits());
        fields[12..20].fill(1.0_f32.to_bits());
        fields[29] = 1e6_f32.to_bits();
        (fields[39], fields[40]) = (r.indices.0 as u32, r.indices.1 as u32);
        for &(field, value) in &r.fields {
            fields[field] = value;
        }
        body.extend(fields.iter().flat_map(|field| field.to_le_bytes()));
    }
    chunk("SUB0", &body)
}

fn file(chunks: &[Vec<u8>]) -> Vec<u8> {
    chunk("E3D0", &chunks.concat())
}

/// Three points a metre apart, by `x`.
fn points() -> Vec<u8> {
    let vertices = [0.0, 1.0, 2.0].map(|x| floats(&[x, 0.0, x, 0.0, 1.0, 0.0, x, 0.5]));
    chunk("VNT0", &vertices.concat())
}

fn read_with(bytes: &[u8], options: &LoadOptions<'_>) -> (Result<Model, Error>, Vec<Severity>) {
    let diagnostics = Diagnostics::default();
    let model = read(bytes, "test.e3d", options, &diagnostics);
    (
        model,
        diagnostics.list().iter().map(|fault| fault.severity).collect(),
    )
}

fn refusal(bytes: &[u8]) -> String {
    read_with(bytes, &LoadOptions::scenery())
        .0
        .unwrap_err()
        .to_string()
}

fn good(bytes: &[u8]) -> Model {
    let (model, faults) = read_with(bytes, &LoadOptions::scenery());
    assert_eq!(faults, []);
    model.unwrap()
}

#[test]
fn a_long_name_is_not_copied_without_end() {
    let long = "n".repeat(1 << 20) + "\0";
    let of = |count: i32, name: i32, texture: i32| {
        let one = |number| Record {
            next: if number + 1 < count { number + 1 } else { -1 },
            kind: 256,
            name,
            texture,
            ..Record::default()
        };
        let all: Vec<Record> = (0..count).map(one).collect();
        let materials = chunk("TEX0", format!("\0{long}").as_bytes());
        file(&[records(&all), chunk("NAM0", long.as_bytes()), materials])
    };
    assert_eq!(good(&of(10, 0, 1)).len(), 10);
    // each has its name, its material, or both for itself
    for (count, name, texture) in [(70, 0, 0), (70, -1, 1), (40, 0, 1)] {
        let refusal = refusal(&of(count, name, texture));
        assert!(refusal.contains("more than 67108864 bytes"), "{refusal}");
    }
}

#[test]
fn mesh_with_a_star_under_it_is_read() {
    let turn = [
        0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 1.0,
    ];
    let mut vertices = points();
    vertices.extend(floats(&[0.5, 0.0, -0.1, 1.0, 0.0, 0.0, 0.0, 0.0]));
    let size = vertices.len() as u32;
    vertices[4..8].copy_from_slice(&size.to_le_bytes());
    let bytes = file(&[
        records(&[
            Record {
                child: 1,
                name: 0,
                flags: 0x8010,
                matrix: 0,
                vertices: (3, 0),
                texture: 1,
                ..Record::default()
            },
            Record {
                kind: 258,
                name: 1,
                vertices: (1, 3),
                ..Record::default()
            },
        ]),
        chunk("TRA0", &floats(&turn)),
        vertices,
        chunk("XYZ9", b"passed over"),
        chunk("TEX0", b"\0dir\\oprawa\0"),
        chunk("NAM0", b"Oprawa\0lampa \xB3\0"),
    ]);
    let model = good(&bytes);
    assert_eq!(model.len(), 2);
    let root = &model[model.roots()[0]];
    assert_eq!(
        (root.name.as_str(), &root.surface),
        ("Oprawa", &Surface::Material("dir/oprawa".into()))
    );
    assert_eq!(
        (root.transform, root.passes),
        (Mat4::from_cols_array(&turn), Passes::Opaque)
    );
    assert_eq!((root.normals, root.max_distance_squared), (Normals::Unit, 1e6));
    let geometry = root.geometry().unwrap();
    assert_eq!(geometry.indices(), [0, 1, 2]);
    assert_eq!(geometry.vertices()[2].position, Vec3::new(2.0, 0.0, 2.0));
    assert_eq!(geometry.vertices()[2].uv, Vec2::new(2.0, 0.5));
    assert_eq!(geometry.vertices()[0].tangent.w.abs(), 1.0, "worked out");
    let star = &model[root.children()[0]];
    assert_eq!(star.name, "lampa ł");
    let position = Vec3::new(0.5, 0.0, -0.1);
    assert_eq!(
        star.kind,
        Kind::Stars(vec![Star {
            position,
            colour: Vec3::X
        }])
    );
}

#[test]
fn children_are_drawn_before_the_next_one() {
    let link = |next: i32, child: i32, name: i32| Record {
        next,
        child,
        name,
        kind: 256,
        ..Record::default()
    };
    // a(b(d), c), e: in the order of the table a c b e d
    let table = [
        link(3, 2, 0),
        link(-1, -1, 1),
        link(1, 4, 2),
        link(0, 0, 3),
        link(-1, -1, 4),
    ];
    let bytes = file(&[records(&table), chunk("NAM0", b"a\0c\0b\0e\0d\0")]);
    let model = good(&bytes);
    let names: Vec<&str> = model.iter().map(|(_, submodel)| submodel.name.as_str()).collect();
    assert_eq!(names, ["a", "b", "d", "c", "e"]);
    let parents = ["b", "d", "c", "e"].map(|name| {
        let parent = model[model.find(name).unwrap()].parent();
        parent.map_or("", |parent| &model[parent].name)
    });
    assert_eq!(parents, ["a", "b", "a", ""]);

    // a circle, and one submodel in two places
    let circle = [link(-1, 1, 0), link(-1, 2, 1), link(1, -1, 2)];
    assert_eq!(
        refusal(&file(&[records(&circle)])),
        "the submodels don't make a tree: submodel 1 is referred to again"
    );
    let shared = [link(1, 2, 0), link(-1, 2, 1), link(-1, -1, 2)];
    assert!(refusal(&file(&[records(&shared)])).contains("submodel 2"));
    // a reference to nowhere is only told, as is one nothing refers to
    let (model, faults) = read_with(
        &file(&[records(&[link(9, -1, 0), link(-1, -1, 0)])]),
        &LoadOptions::scenery(),
    );
    assert_eq!((model.unwrap().len(), faults), (1, vec![Severity::Warning; 2]));
}

#[test]
fn what_is_not_a_model_is_refused() {
    assert!(refusal(b"").starts_with("not a binary model"));
    assert!(refusal(b"E3D1....").contains("\"E3D1\""));
    assert!(refusal(b"E3D0").contains("cut short"));
    assert!(refusal(b"E3D0\x20\0\0\0").contains("cut short"));
    assert_eq!(refusal(&file(&[])), "there are no submodels");
    assert_eq!(refusal(&file(&[chunk("SUB0", b"")])), "there are no submodels");
    // a chunk longer than the file, one with a header only in part, and one shorter than its header
    let mut long = chunk("SUB0", &[0; 256]);
    long[4] += 1;
    assert_eq!(
        refusal(&file(&[long])),
        "the file is cut short: the chunk SUB0 at byte 8 ends past the 272 bytes there are"
    );
    assert!(refusal(&file(&[b"SUB0".to_vec()])).contains("a chunk at byte 8"));
    assert!(refusal(&file(&[b"SUB0\x07\0\0\0".to_vec()])).contains("size of 7"));
    assert_eq!(
        refusal(&file(&[points(), points()])),
        "there is a second chunk VNT0"
    );
    for tag in ["SUBX", "TRA2", "IDX3", "VNT3", "VNT7", "TEX1", "NAM1"] {
        assert_eq!(
            refusal(&file(&[chunk(tag, b"")])),
            format!("the version of the chunk {tag} isn't known")
        );
    }
}

#[test]
fn references_past_the_chunks_are_refused() {
    let with = |vertices: (i32, i32), indices: (i32, i32), chunks: &[Vec<u8>]| {
        let record = Record {
            vertices,
            indices,
            ..Record::default()
        };
        let mut all = vec![records(&[record])];
        all.extend(chunks.iter().cloned());
        file(&all)
    };
    let index = |indices: &[u16]| chunk("IDX2", bytemuck::cast_slice(indices));
    assert_eq!(
        good(&with((3, 0), (3, 1), &[points(), index(&[9, 2, 1, 0])])).len(),
        1
    );
    assert_eq!(
        refusal(&with((3, 1), (0, 0), &[points()])),
        "submodel 0 has 3 vertices from 1 on, but there are 3"
    );
    assert!(refusal(&with((3, -1), (0, 0), &[points()])).contains("from -1 on"));
    assert!(refusal(&with((i32::MAX, i32::MAX), (0, 0), &[points()])).contains("vertices"));
    assert!(refusal(&with((3, 0), (3, 1), &[points(), index(&[0, 1, 2])])).contains("indices from 1 on"));
    assert_eq!(
        refusal(&with((3, 0), (3, 0), &[points(), index(&[0, 1, 7])])),
        "submodel 0 has an index 7, but only 3 vertices"
    );
    // without a chunk of indices what is said of them is junk
    let model = good(&with((3, 0), (12345, -99), &[points()]));
    assert_eq!(model[model.roots()[0]].geometry().unwrap().indices(), [0, 1, 2]);
    // without vertices there is no mesh
    assert_eq!(good(&with((3, 0), (0, 0), &[]))[SubmodelId(0)].kind, Kind::Group);

    // many submodels with the same large mesh
    let many: Vec<Record> = (1..=5)
        .map(|next| Record {
            next: if next < 5 { next } else { -1 },
            vertices: (3, 0),
            ..Record::default()
        })
        .collect();
    assert_eq!(
        refusal(&file(&[records(&many), points()])),
        "the submodels have 15 vertices together, but there are 3"
    );
}

#[test]
fn rarer_versions_of_the_chunks_are_read() {
    let shifted = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
    let doubles: Vec<u8> = shifted
        .to_cols_array()
        .iter()
        .flat_map(|&value| f64::from(value).to_le_bytes())
        .collect();
    // records of 320 bytes, the last 64 of which are for something newer
    let mut body = records(&[Record {
        flags: 0x8010,
        matrix: 0,
        vertices: (3, 0),
        next: 1,
        ..Record::default()
    }])[8..]
        .to_vec();
    body.extend([0xEE; 64]);
    body.extend(
        &records(&[Record {
            kind: 256,
            ..Record::default()
        }])[8..],
    );
    body.extend([0xEE; 64]);
    // vertices without tangents, with data for the shader
    let vertices = [0.0, 1.0, 2.0].map(|x| floats(&[x, 0.0, x, 0.0, 1.0, 0.0, x, 0.5, x, 7.0, 8.0, 9.0]));
    let model = good(&file(&[
        chunk("SUB1", &body),
        chunk("TRA1", &doubles),
        chunk("VNT4", &vertices.concat()),
    ]));
    assert_eq!((model.len(), model.submodels[0].transform), (2, shifted));
    let geometry = model.submodels[0].geometry().unwrap();
    assert_eq!(geometry.vertices()[2].position, Vec3::new(2.0, 0.0, 2.0));
    assert_eq!(geometry.user_data()[2], Vec4::new(2.0, 7.0, 8.0, 9.0));
    assert_eq!(geometry.vertices()[0].tangent.w.abs(), 1.0);
}

#[test]
fn what_is_no_number_is_mended() {
    let nan = f32::NAN;
    let vertices = [
        [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, nan, nan, nan, -1.0],
        [1.0, 0.0, 0.0, 0.0, 0.0, 2e34, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
        [
            0.0,
            f32::INFINITY,
            0.0,
            1.0,
            0.0,
            0.0,
            nan,
            0.0,
            0.0,
            1.0,
            0.0,
            1.0,
        ],
    ];
    let record = Record {
        vertices: (3, 0),
        ..Record::default()
    };
    let bytes = file(&[
        records(&[record]),
        chunk("VNT2", &floats(vertices.as_flattened())),
    ]);
    let (model, faults) = read_with(&bytes, &LoadOptions::scenery());
    let model = model.unwrap();
    let vertices = model.submodels[0].geometry().unwrap().vertices();
    assert_eq!(vertices[0].tangent, Vec4::new(0.0, 0.0, 1.0, -1.0));
    assert_eq!(
        (vertices[1].normal, vertices[1].tangent),
        (Vec3::Y, Vec4::new(1.0, 0.0, 0.0, 1.0))
    );
    assert_eq!((vertices[2].position, vertices[2].uv), (Vec3::ZERO, Vec2::ZERO));
    assert_eq!(faults, [Severity::Warning, Severity::Info]);
}

#[test]
fn odd_submodels_are_read_as_the_original_does() {
    let scale = |x: f32, y: f32, w: f32| Mat4::from_scale(Vec3::new(x, y, y)) * w;
    let transforms = [
        scale(2.0, 2.0, 1.0),
        scale(1.0, 2.0, 1.0),
        scale(1.0, 1.0, 2.0),
        scale(f32::NAN, 1.0, 1.0),
    ];
    let transforms: Vec<u8> = transforms
        .iter()
        .flat_map(|matrix| floats(&matrix.to_cols_array()))
        .collect();
    let read = |record: Record, options: &LoadOptions<'_>| {
        let bytes = file(&[
            records(&[record]),
            chunk("TRA0", &transforms),
            points(),
            chunk("TEX0", b"\0wall\0colored"),
            chunk("NAM0", b"cien\0Light_On1\0lamp_on\0Light_on1"),
        ]);
        let (model, faults) = read_with(&bytes, options);
        (model.unwrap().submodels.remove(0), faults)
    };
    let scenery = LoadOptions::scenery();
    let of = |record: Record| read(record, &scenery);
    let mesh = |texture: i32, flags: u32| {
        let vertices = (3, 0);
        let (submodel, faults) = of(Record {
            texture,
            flags,
            vertices,
            ..Record::default()
        });
        (submodel.surface, submodel.passes, faults.len())
    };
    let wall = || Surface::Material("wall".into());
    let skin = |number: u32| Skin::numbered(number).unwrap();
    assert_eq!(mesh(1, 0x20), (wall(), Passes::Translucent, 0));
    assert_eq!(mesh(1, 0x30), (wall(), Passes::Both, 0));
    assert_eq!(mesh(1, 0), (wall(), Passes::ByMaterial, 0));
    assert_eq!(mesh(2, 0), (Surface::Colour, Passes::Opaque, 0));
    assert_eq!(mesh(0, 0), (Surface::Colour, Passes::None, 0));
    assert_eq!(mesh(3, 0x10), (Surface::Colour, Passes::Opaque, 1));
    assert_eq!(
        mesh(-2, 0x2),
        (Surface::Skin(skin(2)), Passes::BySkin(skin(2)), 0)
    );
    assert_eq!(mesh(-1, 0x10), (Surface::Skin(skin(1)), Passes::Opaque, 0));
    assert_eq!(mesh(-5, 0x10), (Surface::Colour, Passes::Opaque, 1));

    let transform = |matrix: i32, flags: u32| {
        let kind = 256;
        let (submodel, faults) = of(Record {
            matrix,
            flags,
            kind,
            ..Record::default()
        });
        (submodel.transform, submodel.normals, faults)
    };
    use Severity::{Info, Warning};
    assert_eq!(
        transform(0, 0x8000),
        (scale(2.0, 2.0, 1.0), Normals::Rescale, vec![Info])
    );
    assert_eq!(
        transform(1, 0x4000),
        (scale(1.0, 2.0, 1.0), Normals::Normalize, vec![Info])
    );
    assert_eq!(
        transform(2, 0x8000),
        (Mat4::IDENTITY, Normals::Unit, vec![]),
        "divided by the last number"
    );
    assert_eq!(
        transform(3, 0x8000),
        (Mat4::IDENTITY, Normals::Unit, vec![Warning])
    );
    assert_eq!(
        transform(0, 0),
        (Mat4::IDENTITY, Normals::Unit, vec![Warning]),
        "no flag, no transform"
    );
    assert_eq!(
        transform(4, 0x8000),
        (Mat4::IDENTITY, Normals::Unit, vec![Warning])
    );

    let shine = vec![(20, 3.0_f32.to_bits()), (21, 0.5_f32.to_bits())];
    let specular = |name: i32| {
        let fields = shine.clone();
        of(Record {
            name,
            fields,
            ..Record::default()
        })
        .0
        .specular
    };
    assert_eq!((specular(0), specular(1)), (Vec3::ZERO, Vec3::new(1.0, 0.5, 0.0)));

    let moves = |name: &str| name == "lamp_on";
    let vehicle = LoadOptions::vehicle(&moves);
    let start = |name: i32, options: &LoadOptions<'_>| {
        let submodel = read(
            Record {
                name,
                ..Record::default()
            },
            options,
        )
        .0;
        (submodel.visible, submodel.animated)
    };
    assert_eq!(
        [1, 2, 3].map(|name| start(name, &scenery)),
        [(false, false), (true, false), (true, false)]
    );
    assert_eq!(
        [1, 2, 3].map(|name| start(name, &vehicle)),
        [(false, false), (false, true), (true, false)]
    );
}

#[test]
fn lights_are_read_with_the_power_of_both_ages() {
    let light = |fields: &[(usize, f32)], flags: u32| {
        let mut fields: Vec<(usize, u32)> = fields
            .iter()
            .map(|&(field, value)| (field, value.to_bits()))
            .collect();
        fields.push((44, flags));
        let record = Record {
            kind: 257,
            flags: 0x4010,
            fields,
            ..Record::default()
        };
        let model = good(&file(&[records(&[record])]));
        let submodel = model[SubmodelId(0)].clone();
        assert_eq!((submodel.passes, submodel.animated), (Passes::Both, true));
        let Kind::Light(light) = submodel.kind else {
            panic!("not a light")
        };
        (light, submodel.diffuse.x)
    };
    let (old, colour) = light(&[(41, 2.0), (43, -1.0)], 0);
    assert_eq!((old.power, colour, old.radius), (2.0, 0.5, 0.0));
    let (own, colour) = light(&[(41, 2.0), (42, 3.0), (43, 0.1)], 0b1011);
    assert_eq!((own.power, colour, own.radius), (3.0, 1.0, 0.1));
    assert!(own.shades_own_model && !own.casts_shadows && !own.soft_falloff && own.unseen);
    assert_eq!(light(&[], 0).0.power, 1.0);
    let cones = |falloff: f32, hotspot: f32| {
        let light = light(&[(36, falloff), (37, hotspot)], 0).0;
        (light.cos_falloff, light.cos_hotspot)
    };
    assert_eq!(cones(0.7, 0.9), (0.7, 0.9));
    let (falloff, hotspot) = cones(120.0, 90.0);
    assert!((falloff - 0.5).abs() < 1e-6 && (hotspot - 0.5_f32.sqrt()).abs() < 1e-6);
    assert_eq!(cones(360.0, 30.0), (-1.0, -1.0));
}

#[test]
fn strips_and_fans_become_triangles() {
    let triangles = |kind: i32| {
        let record = Record {
            kind,
            vertices: (3, 0),
            indices: (5, 0),
            ..Record::default()
        };
        let model = good(&file(&[
            records(&[record]),
            points(),
            chunk("IDX1", &[0, 1, 2, 1, 0]),
        ]));
        model[SubmodelId(0)].geometry().unwrap().indices().to_vec()
    };
    assert_eq!(triangles(5), [0, 1, 2, 2, 1, 1, 2, 1, 0]);
    assert_eq!(triangles(6), [0, 1, 2, 0, 2, 1, 0, 1, 0]);
}

/// A model with some of everything, in the order it is drawn in.
fn everything(user_data: bool) -> Model {
    let vertex = |i: usize| Vertex {
        position: Vec3::new(i as f32, 0.5, -0.25),
        normal: Vec3::Y,
        uv: Vec2::new(0.5, i as f32 * 0.25),
        tangent: Vec4::new(1.0, 0.0, 0.0, -1.0),
    };
    let geometry = |count: usize| {
        let indices = (0..count as u32 - 2).flat_map(|i| [i, i + 1, i + 2]).collect();
        Geometry::new((0..count).map(vertex).collect(), Some(indices)).unwrap()
    };
    let mut model = Model::default();
    let mut body = Submodel::new("Nadwozie łódź", Kind::Mesh(geometry(5)));
    if user_data {
        let data = vec![Vec4::new(0.0, 0.25, 0.5, 1.0); 5];
        body.kind = Kind::Mesh(geometry(5).with_user_data(data).unwrap());
    }
    body.surface = Surface::Material("wall".into());
    body.passes = Passes::ByMaterial;
    (body.ambient, body.diffuse) = (Vec3::new(0.25, 0.5, 1.0), Vec3::new(1.0, 0.5, 0.25));
    (body.specular, body.light_level) = (Vec3::new(0.5, 0.0, 1.0), 0.0);
    (body.min_distance_squared, body.max_distance_squared) = (100.0, 40_000.0);
    let body = model.add(None, body);
    let mut hand = Submodel::new("wskazówka", Kind::Group);
    hand.animation = Animation::Minutes;
    hand.animated = true;
    let turn = Quat::from_rotation_x(0.5);
    hand.transform = Mat4::from_rotation_translation(turn, Vec3::new(1.0, 2.0, 3.0));
    let hand = model.add(Some(body), hand);
    let mut light = Submodel::new(
        "Light_On00",
        Kind::Light(Light {
            power: 0.5,
            radius: 0.1,
            near_fade: Some((1.0, 2.0)),
            decay: 2,
            decay_radius: 50.0,
            cos_falloff: 0.25,
            cos_hotspot: 0.75,
            casts_shadows: false,
            shades_own_model: true,
            soft_falloff: true,
            unseen: true,
        }),
    );
    (light.visible, light.self_illumination) = (false, 0.75);
    model.add(Some(hand), light);
    let second = Skin::numbered(2).unwrap();
    let mut glass = Submodel::new("", Kind::Mesh(geometry(3)));
    if user_data {
        glass.kind = Kind::Mesh(geometry(3).with_user_data(vec![Vec4::ONE; 3]).unwrap());
    }
    (glass.surface, glass.passes) = (Surface::Skin(second), Passes::BySkin(second));
    model.add(Some(body), glass);
    // Japanese has no place in the code page of the others
    model.add(None, Submodel::new("表示", Kind::Text));
    let star = Star {
        position: Vec3::ONE,
        colour: Vec3::new(1.0, 0.0, 1.0),
    };
    let mut stars = Submodel::new("stars", Kind::Stars(vec![star; 2]));
    stars.surface = Surface::Material("stars".into());
    model.add(None, stars);
    model
}

#[test]
fn what_is_written_is_read_back() {
    for user_data in [false, true] {
        let model = everything(user_data);
        let bytes = write(&model, Precision::Full).unwrap();
        assert_eq!(good(&bytes), model);
        // the packed one is off by a little in the normals only: the rest is exact in halves
        let packed = write(&model, Precision::Packed).unwrap();
        assert!(packed.len() < bytes.len());
        assert_eq!(good(&packed), model);
    }
    assert_eq!(write(&Model::default(), Precision::Full), Err(WriteError::Empty));
}

#[test]
fn large_meshes_get_wider_indices() {
    for (count, tag) in [(256, "IDX1"), (257, "IDX2"), (65_536, "IDX2"), (65_537, "IDX4")] {
        let vertices = vec![
            Vertex {
                tangent: Vec4::W,
                normal: Vec3::Y,
                ..Vertex::default()
            };
            count
        ];
        let last = count as u32 - 1;
        let mut model = Model::default();
        let geometry = Geometry::new(vertices, Some(vec![0, 1, last])).unwrap();
        model.add(None, Submodel::new("large", Kind::Mesh(geometry)));
        let bytes = write(&model, Precision::Packed).unwrap();
        assert!(
            bytes.windows(4).any(|window| window == tag.as_bytes()),
            "{count} {tag}"
        );
        assert_eq!(good(&bytes).submodels[0].geometry().unwrap().indices()[2], last);
    }
}
