// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sweep_characterisation.cpp
//! The models of a sweep, how they lie and their copies.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use rsz_core::glam::{DVec3, Mat4, Vec2, Vec3};
use rsz_model::{Geometry, Kind, Light, Model, Skin, Submodel, Surface, Vertex};
use rsz_text::{Diagnostics, Location, MemoryFiles};

use super::super::template::items;
use super::super::{HeightAnchor, Neighbours, SideAnchor, Sweep, SweepDefinition, SweepLook, SweepShape};
use super::line::{Line, platform_by};
use super::{check, text_of};

fn vertex(position: [f32; 3], normal: [f32; 3]) -> Vertex {
    Vertex {
        position: position.into(),
        normal: normal.into(),
        uv: Vec2::new(position[0] * 0.25, position[2] * 0.5),
        ..Vertex::default()
    }
}

fn flat(position: [f32; 3]) -> Vertex {
    vertex(position, [0.0, 1.0, 0.0])
}

/// Two triangles across the sides of a piece of a platform, a low one under its far side.
fn slab(length: f32, width: f32, height: f32) -> Vec<Vertex> {
    let far = width + 0.1;
    vec![
        flat([0.1, height, 0.2]),
        vertex([0.1, height, length + 0.2], [0.1, 0.9, 0.0]),
        vertex([far, height + 0.05, 0.2], [0.0, 0.9, 0.3]),
        vertex([far, 0.3, length + 0.2], [1.0, 0.0, 0.0]),
        vertex([far, height, 0.7], [1.0, 0.0, 0.2]),
        vertex([0.2, 0.12, 0.4], [0.0, 0.0, 0.0]),
    ]
}

fn brick() -> Surface {
    Surface::Material("brick".into())
}

fn glass() -> Surface {
    Surface::Material("glass".into())
}

fn skin(number: u32) -> Surface {
    Surface::Skin(Skin::numbered(number).expect("a skin"))
}

fn mesh(name: &str, surface: Surface, vertices: Vec<Vertex>) -> Submodel {
    let geometry = Geometry::new(vertices, None).expect("whole triangles");
    let mut own = Submodel::new(name, Kind::Mesh(geometry));
    own.surface = surface;
    own
}

fn alone(submodel: Submodel) -> Arc<Model> {
    let mut model = Model::default();
    model.add(None, submodel);
    Arc::new(model)
}

pub fn triangle() -> Arc<Model> {
    let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 1.0]].map(flat);
    alone(mesh("root", Surface::Colour, corners.to_vec()))
}

/// The number the test of the original has for a material.
fn number(look: &SweepLook) -> usize {
    match &look.surface {
        Surface::Colour => 0,
        Surface::Material(name) if name == "brick" => 1,
        Surface::Material(_) => 2,
        Surface::Skin(_) if look.skin.is_none() => 0,
        Surface::Skin(skin) => 3 + skin.index(),
    }
}

fn shapes_text(shapes: &[SweepShape]) -> String {
    let mut text = format!("shapes {}\n", shapes.len());
    for shape in shapes {
        let look = &shape.look;
        let _ = writeln!(
            text,
            "shape material {} translucent {} diffuse {} ambient {} specular {} vertices {}",
            number(look),
            u8::from(look.surface == glass()),
            look.diffuse.x,
            look.ambient.y,
            look.specular.z,
            shape.vertices.len()
        );
        for vertex in &shape.vertices {
            let _ = writeln!(
                text,
                "{} / {} / {} {}",
                text_of(vertex.position),
                text_of(vertex.normal.as_dvec3()),
                vertex.uv.x,
                vertex.uv.y
            );
        }
    }
    text
}

/// Models and templates by their names.
#[derive(Default)]
struct Shop {
    models: HashMap<&'static str, Arc<Model>>,
    files: MemoryFiles,
}

impl Shop {
    fn laid(&self, own: &SweepDefinition, with_shapes: bool) -> String {
        let sweep = Sweep::new(own.clone(), &Neighbours::default(), true);
        let find = |name: &str| self.models.get(name).cloned();
        let diagnostics = Diagnostics::default();
        let at = Location::new("test", 1);
        let mut text = match sweep.lay_out(&find, &self.files, &at, &diagnostics) {
            Some(layout) => format!(
                "bounds 1 {} / {} / {}\n",
                text_of(layout.low),
                text_of(layout.high),
                text_of(layout.shift)
            ),
            None => "bounds 0\n".to_owned(),
        };
        if with_shapes {
            let shapes = sweep.shapes(&find, &self.files, ("of the test", &at), &diagnostics);
            text += &shapes_text(&shapes);
        }
        assert!(diagnostics.is_empty(), "{:?}", diagnostics.list());
        text
    }
}

/// A tree with everything there is to pass over or to take.
fn tree() -> Arc<Model> {
    let mut model = Model::default();
    let root = model.add(None, mesh("root", brick(), slab(3.1, 1.2, 0.9)));
    let lit = model.add(Some(root), mesh("Light_On00", brick(), slab(9.0, 9.0, 9.0)));
    model.add(Some(lit), mesh("under a light", brick(), slab(8.0, 8.0, 8.0)));
    let mut moved = mesh("moved", glass(), slab(1.0, 0.4, 0.3));
    moved.transform = Mat4::from_translation(Vec3::new(0.5, 0.25, 1.0)) * Mat4::from_rotation_y(0.3);
    let moved = model.add(Some(root), moved);
    let mut child = mesh("child", brick(), slab(0.3, 0.3, 0.3));
    child.transform = Mat4::from_scale(Vec3::new(2.0, 1.0, 3.0));
    model.add(Some(moved), child);
    model.add(Some(root), mesh("a skin", skin(1), slab(0.7, 0.3, 0.2)));
    model.add(Some(root), mesh("the last skin", skin(4), slab(0.6, 0.2, 0.1)));
    model.add(Some(root), mesh("the same again", skin(4), slab(0.5, 0.2, 0.1)));
    let mut distant = mesh("a far level of detail", brick(), slab(20.0, 20.0, 20.0));
    distant.min_distance_squared = 1.0;
    model.add(Some(root), distant);
    model.add(
        Some(root),
        Submodel::new("a light", Kind::Light(Light::default())),
    );
    model.add(Some(root), Submodel::new("no geometry", Kind::Group));
    let mut bare = mesh("no material", Surface::Colour, slab(0.4, 0.4, 0.4));
    bare.diffuse = Vec3::new(0.25, 0.5, 0.75);
    bare.ambient = Vec3::new(0.1, 0.3, 0.2);
    bare.specular = Vec3::new(0.0, 0.0, 0.6);
    model.add(Some(root), bare);
    Arc::new(model)
}

fn side(number: i32) -> SideAnchor {
    match number {
        ..=0 => SideAnchor::Origin,
        1 => SideAnchor::Near,
        2 => SideAnchor::Far,
        3 => SideAnchor::Centre,
        _ => SideAnchor::Point,
    }
}

fn height(number: i32) -> HeightAnchor {
    match number {
        ..=0 => HeightAnchor::Origin,
        1 => HeightAnchor::Bottom,
        2 => HeightAnchor::Top,
        3 => HeightAnchor::Edge,
        _ => HeightAnchor::Point,
    }
}

#[test]
fn the_parts_of_a_model_and_what_it_is_laid_by() {
    let mut shop = Shop::default();
    shop.models.insert("tree.t3d", tree());
    let mut nothing = Model::default();
    let root = nothing.add(None, Submodel::new("no geometry", Kind::Group));
    nothing.add(Some(root), Submodel::new("nor here", Kind::Group));
    shop.models.insert("nothing.t3d", Arc::new(nothing));
    let mut text = String::new();
    let straight = [Line::new(DVec3::ZERO, 0.0).go(6.4, 0.0)];
    let mut own = SweepDefinition {
        lateral: 1.7,
        height: 0.2,
        widen: false,
        skin: Some("paint".into()),
        bend: false,
        step: 5.0,
        ..platform_by(&straight)
    };
    for (name, model) in [
        ("the tree", "tree.t3d"),
        ("nothing", "nothing.t3d"),
        ("absent", "absent.t3d"),
    ] {
        own.model = model.into();
        let _ = write!(text, "==== {name}\n{}", shop.laid(&own, true));
    }
    own.model = "tree.t3d".into();
    own.point = DVec3::new(0.3, 0.4, 0.5);
    own.scale = DVec3::new(1.5, 0.8, 1.25);
    for variant in 0..32 {
        own.bend = variant % 2 == 0;
        own.along_x = variant & 2 != 0;
        own.flip = variant & 4 != 0;
        own.mirror = variant & 8 != 0;
        own.face = variant & 16 == 0;
        own.side_anchor = side(variant % 7 - 1);
        own.height_anchor = height(variant % 6);
        for lateral in [2.0, -2.0, 0.0] {
            own.lateral = lateral;
            let _ = write!(text, "anchors {variant} {lateral} {}", shop.laid(&own, false));
        }
    }
    // a far side which stands lower or higher than the near one
    for (name, near, far) in [
        ("level.t3d", 0.1, 0.12),
        ("over.t3d", 0.1, 0.5),
        ("under.t3d", 0.5, 0.1),
    ] {
        let top = 0.8;
        let corners = [
            [0.0, near, 0.0],
            [0.1, top, 2.0],
            [0.25, top + 0.1, 1.0],
            [1.0, top + 0.4, 1.0],
            [1.9, far, 0.0],
            [2.0, far + 0.2, 2.0],
        ];
        let model = alone(mesh("root", brick(), corners.map(flat).to_vec()));
        shop.models.insert(name, model);
        for anchor in 0..5 {
            let own = SweepDefinition {
                model: name.into(),
                side_anchor: side(anchor),
                height_anchor: height(4 - anchor),
                lateral: if anchor % 2 == 0 { 1.0 } else { -1.0 },
                ..platform_by(&straight)
            };
            let _ = write!(text, "{name} {anchor} {}", shop.laid(&own, false));
        }
    }
    // templates: the long models bend, the others stand; with none long enough, or in a row, all of them count
    shop.models
        .insert("small.t3d", alone(mesh("root", glass(), slab(0.5, 0.5, 1.5))));
    let node = |place: &str, model: &str| format!("node -1 0 none model {place} {model}.t3d none endmodel ");
    let mixed = node("0 0 0 0", "level") + &node("0.5 0 4 20", "tree") + &node("-1 0 1 0", "small");
    let spread = node("0 0 0 0", "small") + &node("0 0 9 0", "small") + &node("0 0 4 0", "nothing");
    shop.files.insert("scenery/mixed.inc", mixed);
    shop.files.insert("scenery/spread.inc", spread);
    for name in ["mixed.inc", "spread.inc"] {
        for bend in [true, false] {
            let own = SweepDefinition {
                model: name.into(),
                bend,
                side_anchor: SideAnchor::Centre,
                height_anchor: HeightAnchor::Edge,
                ..platform_by(&straight)
            };
            let how = if bend { "bent" } else { "repeated" };
            let _ = write!(text, "==== {name} {how}\n{}", shop.laid(&own, true));
        }
    }
    check("parts", include_str!("golden/parts.txt"), &text);
}

#[test]
fn the_copies_along_a_curve() {
    let mut model = Model::default();
    let root = model.add(None, mesh("root", brick(), slab(3.1, 1.2, 0.9)));
    let second = [[0.0, 0.0, 0.3], [0.4, 0.2, 0.9], [0.2, 0.4, 0.6]].map(flat);
    model.add(Some(root), mesh("second", brick(), second.to_vec()));
    let tinted = [[0.0, 0.0, 0.0], [0.0, 0.2, 0.9], [0.2, 0.4, 0.6]].map(flat);
    let mut tinted = mesh("tinted", brick(), tinted.to_vec());
    tinted.diffuse = Vec3::splat(0.5);
    model.add(Some(root), tinted);
    let post = vec![
        flat([-0.1, 0.0, 0.0]),
        flat([0.1, 0.0, 0.0]),
        vertex([0.0, 2.0, 0.1], [0.0, 0.0, 1.0]),
    ];
    let level = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].map(flat);
    let mut shop = Shop::default();
    shop.models.insert("piece.t3d", Arc::new(model));
    shop.models.insert("post.t3d", alone(mesh("root", glass(), post)));
    shop.models
        .insert("flat.t3d", alone(mesh("root", brick(), level.to_vec())));
    let both = "node -1 0 none model 0 0 0 0 piece.t3d none endmodel node -1 0 none model 0.5 0 2.2 20 post.t3d none endmodel";
    shop.files.insert("scenery/both.inc", both);
    let mut route = Line::new(DVec3::new(10.0, 5.0, -20.0), 0.3);
    let pieces = [
        route.climbing(5.0, 0.0, [0.0, 1.0], 0.01),
        route.canted(5.2, 60.0, [1.0, 5.0]),
    ];
    let mut text = String::new();
    let mut described = |name: &str, model: &str, change: &dyn Fn(&mut SweepDefinition)| {
        let mut own = SweepDefinition {
            model: model.into(),
            widen: false,
            ..platform_by(&pieces)
        };
        change(&mut own);
        let _ = write!(text, "==== {name}\n{}", shop.laid(&own, true));
    };
    described("bent", "piece.t3d", &|_| {});
    described("bent in steps", "piece.t3d", &|own| own.step = 4.4);
    described("bent, leaning with the cant", "piece.t3d", &|own| {
        (own.tilt, own.step) = (true, 11.0);
    });
    described("bent, a platform on the other side", "piece.t3d", &|own| {
        (own.platform, own.lateral, own.step) = (true, -1.725, 11.0);
    });
    described("bent and mirrored", "piece.t3d", &|own| {
        (own.mirror, own.step) = (true, 11.0);
        (own.side_anchor, own.height_anchor) = (SideAnchor::Near, HeightAnchor::Top);
    });
    described("bent on a stretch", "piece.t3d", &|own| {
        (own.from, own.to, own.flip) = (2.0, 6.0, true);
    });
    described("repeated", "post.t3d", &|own| {
        (own.bend, own.step) = (false, 3.3);
    });
    described("repeated, widened, leaning and mirrored", "post.t3d", &|own| {
        (own.bend, own.step) = (false, 3.3);
        (own.widen, own.tilt, own.mirror) = (true, true, true);
    });
    described("repeated with no step", "post.t3d", &|own| {
        (own.bend, own.to) = (false, 0.31);
    });
    described("a template bent", "both.inc", &|own| own.step = 5.0);
    described("a template repeated", "both.inc", &|own| {
        (own.bend, own.step, own.along_x) = (false, 7.0, true);
    });
    described("a model with no length", "flat.t3d", &|_| {});
    described("no stretch", "piece.t3d", &|own| (own.from, own.to) = (3.0, 3.0));
    described("no model", "absent.t3d", &|_| {});
    described("no curve", "piece.t3d", &|own| own.pieces.clear());
    check("copies", include_str!("golden/copies.txt"), &text);
}

#[test]
fn the_models_of_a_template() {
    let mut files = MemoryFiles::default();
    let row = "origin 1 2 3
        node -1 0 none model 4 0 0 30 one.t3d none 1 lights endmodel
        origin 10 0 0 rotate 5 40 15
        node -1 0 none model 4 0 1 30 two.t3d (p1) endmodel
        node -1 0 none model (p2) 0 1 0 one.t3d *2 endmodel
        endorigin rotate 0 0 0
        node -1 0 none triangles skin 0 0 0 0 1 0 0 0 1 1 1 0 1 0 0 1 endtri
        node -1 0 none lines 0 0 0 1 1 0 0 1 1 1 endline
        node -1 0 none sound 1 2 3 a.wav endsound
        node -1 0 none memcell 1 2 3 a 0 0 none endmemcell
        node -1 0 none track normal 1 2 3 end
        node -1 200 none model 0 0 0 0 one.t3d none endmodel
        node 500 -1 none model 0 0 0 0 one.t3d none endmodel
        node -1 0 none model 0 0 0 0 absent.t3d none endmodel
        endorigin endorigin endorigin
        node -1 0 none model 1 1 1 90 two.t3d skin endmodel
        word node -1 0 none model 7 7 7 0 one.t3d none
        ";
    for (name, content) in [
        ("row", row),
        ("empty", ""),
        ("cut", "node -1 0 none model 1 2 3 4 one.t3d"),
        ("unended", "node -1 0 none triangles 1 2 3"),
        ("unended model", "node -1 0 none model 1 2 3 4 one.t3d none 1 2"),
    ] {
        files.insert(&format!("scenery/{name}.inc"), content);
    }
    let models = [("one.t3d", triangle()), ("two.t3d", triangle())];
    let find = |name: &str| {
        let found = models.iter().find(|(own, _)| *own == name);
        found.map(|(_, model)| model.clone())
    };
    let mut text = String::new();
    for model in [
        "one.t3d",
        "absent.t3d",
        "ONE.T3D",
        "row.inc",
        "empty.inc",
        "cut.inc",
        "unended.inc",
        "unended model.inc",
        "inc",
    ] {
        for paint in ["none", "", "paint"] {
            let own = SweepDefinition {
                model: model.into(),
                skin: (paint == "paint").then(|| paint.to_owned()),
                parameters: vec!["brick".into(), "2.5".into()],
                ..platform_by(&[Line::new(DVec3::ZERO, 0.0).go(20.0, 0.0)])
            };
            let _ = writeln!(text, "==== {model} [{paint}]");
            let diagnostics = Diagnostics::default();
            let at = Location::new("test", 1);
            for item in items(&own, &find, &files, &at, &diagnostics) {
                let known = models.iter().find(|(_, model)| Arc::ptr_eq(model, &item.model));
                let name = known.map_or("", |(name, _)| name);
                // the numbers the test of the original has for the four skins of each name
                let first = match item.skin.as_deref() {
                    None => None,
                    Some("paint") => Some(1),
                    Some("brick") => Some(5),
                    Some(_) => Some(9),
                };
                let _ = write!(text, "item {name} skins 0");
                for number in 0..4 {
                    let _ = write!(text, " {}", first.map_or(0, |first| first + number));
                }
                text += " transform";
                for value in item.transform.to_cols_array() {
                    let _ = write!(text, " {value}");
                }
                text.push('\n');
            }
        }
    }
    check("templates", include_str!("golden/templates.txt"), &text);
}

/// On the plane only: a curved body isn't there yet.
#[test]
fn a_platform_by_a_switch_and_a_curve() {
    let mut shop = Shop::default();
    shop.models.insert("platform.t3d", triangle());
    let mut route = Line::new(DVec3::ZERO, 0.4);
    let own = route.go(50.0, 0.0);
    let mut tracks = Neighbours::default();
    tracks.add(true, false, vec![route.canted(60.0, 200.0, [0.0, 3.0])]);
    let paths = [0.0, 190.0].map(|radius| Line::new(DVec3::ZERO, 0.4).go(27.0, radius));
    tracks.add(true, true, paths.to_vec());
    let own = SweepDefinition {
        step: 9.0,
        ..platform_by(&[own])
    };
    let sweep = Sweep::new(own, &tracks, true);
    let find = |name: &str| shop.models.get(name).cloned();
    let at = Location::new("test", 1);
    let shapes = sweep.shapes(&find, &shop.files, ("", &at), &Diagnostics::default());
    let mut text = format!("on the plane\n{}", shapes_text(&shapes));
    let mut station = 0.0;
    while station < sweep.length() + 2.0 {
        let frame = sweep.frame_at(station);
        let ([a, b], [c, d]) = (frame.gauge.widening, frame.gauge.cant);
        let place = text_of(frame.position);
        let _ = writeln!(text, "at {station} place {place} widening {a} {b} cant {c} {d}");
        station += 5.0;
    }
    check("body", include_str!("golden/body.txt"), &text);
}

#[test]
fn no_more_copies_than_the_corners_allow() {
    let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 1.0]].map(flat);
    let indices = (0..2_000_004).map(|index| index % 3).collect();
    let geometry = Geometry::new(corners.to_vec(), Some(indices)).expect("whole triangles");
    let heavy = alone(Submodel::new("root", Kind::Mesh(geometry)));
    let own = SweepDefinition {
        model: "heavy.t3d".into(),
        widen: false,
        bend: false,
        step: 4.0,
        ..platform_by(&[Line::new(DVec3::ZERO, 0.0).go(10.0, 0.0)])
    };
    let sweep = Sweep::new(own, &Neighbours::default(), true);
    let find = |_: &str| Some(heavy.clone());
    let diagnostics = Diagnostics::default();
    let place = ("of the test", &Location::new("test", 1));
    let shapes = sweep.shapes(&find, &MemoryFiles::default(), place, &diagnostics);
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0].vertices.len(), 2_000_004);
    let told: Vec<String> = diagnostics.list().into_iter().map(|told| told.message).collect();
    let wanted = "Bad sweep: \"of the test\" would make 3 copies of \"heavy.t3d\", only 1 are made";
    assert_eq!(told, [wanted]);
    // and what is drawn has each corner once
    let chunks = shapes[0].chunks(250.0);
    assert_eq!((chunks.len(), chunks[0].vertices.len()), (1, 3));
    assert_eq!(chunks[0].indices.len(), 2_000_004);
}
