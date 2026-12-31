// SPDX-License-Identifier: MPL-2.0
//! The models of sleepers and timbers and the profiles of rails a scenery names, on made-up ones.

use std::cell::RefCell;

use rsz_core::glam::{Vec2, Vec3, vec3};
use rsz_model::{Geometry, Kind, Model, Submodel, Vertex};

use super::*;
use crate::mesh::RailProfile;

fn vertex(position: Vec3, normal: Vec3) -> Vertex {
    Vertex {
        position,
        normal,
        uv: Vec2::ZERO,
        ..Vertex::default()
    }
}

/// How high the top of the rails is over the points of a path.
const TOP: f64 = 0.18;

/// A box from one corner to the other.
fn block(name: &str, low: Vec3, high: Vec3) -> Submodel {
    let mut vertices = Vec::new();
    for axis in 0..3 {
        for up in [false, true] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let mut normal = Vec3::ZERO;
            normal[axis] = if up { 1.0 } else { -1.0 };
            let corner = |a: bool, b: bool| {
                let mut place = if up { high } else { low };
                place[u] = if a { high[u] } else { low[u] };
                place[v] = if b { high[v] } else { low[v] };
                vertex(place, normal)
            };
            let (a, b, c, d) = (
                corner(false, false),
                corner(true, false),
                corner(true, true),
                corner(false, true),
            );
            let faces = if up {
                [a, b, c, a, c, d]
            } else {
                [a, c, b, a, d, c]
            };
            vertices.extend(faces);
        }
    }
    Submodel::new(
        name,
        Kind::Mesh(Geometry::new(vertices, None).expect("whole triangles")),
    )
}

/// A sleeper 2.5 m long, 0.2 m high under its top, which lies 0.17 m under its origin.
fn sleeper() -> Model {
    let mut model = Model::default();
    model.add(
        None,
        block("sleeper", vec3(-1.25, -0.37, -0.12), vec3(1.25, -0.17, 0.12)),
    );
    model
}

/// A timber of parts: ends of 0.3 m, a middle of 0.5 m, its top at 0.15 m.
fn timber(fastened: bool) -> Model {
    let mut model = Model::default();
    for (name, from, to) in [("begin", 0.4, 0.7), ("main", -0.1, 0.4), ("end", -0.4, -0.1)] {
        model.add(None, block(name, vec3(from, 0.0, -0.13), vec3(to, 0.15, 0.13)));
    }
    if fastened {
        model.add(
            None,
            block("plate", vec3(-0.17, 0.15, -0.08), vec3(0.17, 0.165, 0.08)),
        );
        model.add(
            None,
            block("chair", vec3(0.09, 0.15, -0.08), vec3(0.25, 0.22, 0.08)),
        );
        model.add(
            None,
            block("check", vec3(-0.2, 0.15, -0.08), vec3(0.3, 0.165, 0.08)),
        );
        model.add(
            None,
            block("slide", vec3(-0.25, 0.15, -0.08), vec3(-0.07, 0.18, 0.08)),
        );
    }
    model
}

fn look_with(layout: &Layout, model: Option<&Model>) -> Look {
    let find = |name: &str| {
        model
            .filter(|_| name.starts_with("own/"))
            .map(|model| Arc::new(model.clone()))
    };
    let files = Sources {
        models: &find,
        ..Sources::default()
    };
    Look::with_sources(&layout.build(), &layout.entries, &info, files, Options::default())
}

fn all(look: &Look, level: Level) -> Vec<Chunk> {
    (0..look.chunks().len())
        .map(|index| look.build(ChunkId(index as u32), level))
        .collect()
}

fn count(chunks: &[Chunk], which: fn(&Shape) -> bool) -> usize {
    let places = chunks.iter().flat_map(|chunk| &chunk.places);
    places
        .filter(|own| which(&own.shape))
        .map(|own| own.at.len())
        .sum()
}

fn is_sleeper(shape: &Shape) -> bool {
    matches!(shape, Shape::Sleeper(_))
}

fn is_bearer(shape: &Shape) -> bool {
    matches!(shape, Shape::Bearer(_))
}

/// The box in the world around each place of the models.
fn boxes(chunks: &[Chunk]) -> Vec<(DVec3, DVec3)> {
    let mut found = Vec::new();
    for chunk in chunks {
        for own in &chunk.models {
            for at in &*own.at {
                let corners = own.shape.mesh.vertices.iter();
                let corners =
                    corners.map(|corner| at.transform_point3(corner.position).as_dvec3() + chunk.origin);
                found.push(
                    corners.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(low, high), corner| {
                        (low.min(corner), high.max(corner))
                    }),
                );
            }
        }
    }
    found
}

/// A straight track with a model of its own.
fn straight(own: &str, up: f32, bed: f32) -> Layout {
    let mut layout = Layout::default();
    let track = shown(layout.plain("line", at(0.0, 0.0), at(0.0, 60.0)));
    track.sleepers = Some(rsz_scenery::Sleepers {
        spacing: 0.6,
        model: own.into(),
        skin: Some("mossy".into()),
        offset: vec3(0.0, 0.0, up),
        trackbed_height: bed,
    });
    layout
}

#[test]
fn a_track_has_the_sleepers_of_its_model() {
    let layout = straight("own/sleeper", 0.03, -0.1);
    let ours = all(&look_with(&layout, None), Level::Near);
    let theirs = all(&look_with(&layout, Some(&sleeper())), Level::Near);
    let laid = count(&ours, is_sleeper);
    assert!(laid > 90);
    // in the place of those made here, and with no fastenings but its own
    assert!(theirs.iter().all(|chunk| chunk.places.is_empty()));
    let boxes = boxes(&theirs);
    assert_eq!(boxes.len(), laid);
    for (low, high) in &boxes {
        // the origin of the model at the top of the rails, 3 cm up as the scenery has it
        assert!((high.y - (TOP + 0.03 - 0.17)).abs() < 1e-3, "{high}");
        assert!((low.x + 1.25).abs() < 1e-3 && (high.x - 1.25).abs() < 1e-3);
    }
    let shape = &theirs[0].models[0].shape;
    assert_eq!(&*shape.model, "own/sleeper");
    // the skin goes to those submodels which ask for one
    assert_eq!(shape.look.skin, None);
    // the same from the middle distance, none from afar
    let look = look_with(&layout, Some(&sleeper()));
    assert_eq!(self::boxes(&all(&look, Level::Middle)).len(), laid);
    assert!(all(&look, Level::Far).iter().all(|chunk| chunk.models.is_empty()));
}

#[test]
fn the_ballast_lies_as_the_model_wants_it() {
    let top = |up: f32, model: Option<&Model>| {
        let look = look_with(&straight("own/sleeper", 0.0, up), model);
        let chunks = all(&look, Level::Near);
        let beds = chunks
            .iter()
            .flat_map(|chunk| chunk.ballast.iter().map(move |bed| (chunk.origin, bed)));
        beds.flat_map(|(origin, bed)| {
            let corners = bed.mesh.vertices.iter();
            corners.map(move |corner| origin.y + f64::from(corner.position.y))
        })
        .fold(f64::NEG_INFINITY, f64::max)
    };
    let model = sleeper();
    let (level, lower) = (top(0.0, Some(&model)), top(-0.1, Some(&model)));
    assert!((level - lower - 0.1).abs() < 1e-3, "{level} {lower}");
    // with those made here it lies as they need it
    assert!((top(0.0, None) - top(-0.1, None)).abs() < 1e-9);
}

#[test]
fn a_model_which_is_not_there_changes_nothing() {
    let named = straight("lost/sleeper", 0.03, -0.1);
    let mut plain = straight("lost/sleeper", 0.03, -0.1);
    let look = Look::new(&plain.build(), &plain.entries, &info, Options::default());
    for level in Level::ALL {
        assert_eq!(
            all(&look_with(&named, Some(&sleeper())), level),
            all(&look, level)
        );
    }
    // nor does one which is no beam
    let mut tiny = Model::default();
    tiny.add(None, block("dot", Vec3::ZERO, Vec3::splat(0.1)));
    plain = straight("own/sleeper", 0.03, -0.1);
    assert_eq!(
        all(&look_with(&plain, Some(&tiny)), Level::Near),
        all(&look, Level::Near)
    );
}

fn switch_with_timbers() -> Layout {
    let mut layout = switch();
    for entry in &mut layout.entries {
        if let Item::Track(track) = &mut entry.item
            && track.kind == TrackKind::Switch
        {
            track.timbers = Some(("own/timber".into(), None));
        }
    }
    layout
}

#[test]
fn the_timbers_of_a_switch_are_of_its_model() {
    let layout = switch_with_timbers();
    let ours = all(&look_with(&layout, None), Level::Near);
    let theirs = all(&look_with(&layout, Some(&timber(false))), Level::Near);
    let bearers = count(&ours, is_bearer);
    assert!(bearers > 30);
    // those of the tracks beside share the model, but for a track with none of its timbers near one of the switch
    let left = count(&theirs, is_bearer);
    assert!(left < 10, "{left}");
    let bearers = bearers - left;
    assert_eq!(count(&theirs, is_sleeper), count(&ours, is_sleeper));
    let places = |of: f32| -> Vec<Mat4> {
        let models = theirs.iter().flat_map(|chunk| &chunk.models);
        let own = models.filter(|own| (own.shape.mesh.vertices[0].position.x - of).abs() < 1e-6);
        own.flat_map(|own| own.at.iter().copied()).collect()
    };
    // each has both ends at their own size, and in the middle pieces near to theirs
    for end in [0.4, -0.4] {
        let ends = places(end);
        assert_eq!(ends.len(), bearers);
        assert!(ends.iter().all(|at| (at.x_axis.length() - 1.0).abs() < 1e-3));
    }
    let middles = places(-0.1);
    assert!(middles.len() > 2 * bearers);
    assert!(middles.iter().all(|at| (0.6..1.6).contains(&at.x_axis.length())));
    // together as long as the beams made here
    let long: f32 = middles.iter().map(|at| 0.5 * at.x_axis.length()).sum::<f32>() + 0.6 * bearers as f32;
    let beams = ours.iter().flat_map(|chunk| &chunk.places);
    let beams = beams.filter(|own| is_bearer(&own.shape)).flat_map(|own| &own.at);
    let rest = theirs.iter().flat_map(|chunk| &chunk.places);
    let rest = rest.filter(|own| is_bearer(&own.shape)).flat_map(|own| &own.at);
    let wanted: f32 =
        beams.map(|at| at.x_axis.length()).sum::<f32>() - rest.map(|at| at.x_axis.length()).sum::<f32>();
    assert!((long - wanted).abs() < 0.01 * wanted, "{long} {wanted}");
    // under the feet of the rails
    let foot = TOP - RailShape::new(&RailMeasures::E49).size.height;
    for (_, high) in boxes(&theirs) {
        assert!((high.y - foot).abs() < 1e-3, "{high} {foot}");
    }
}

#[test]
fn the_fastenings_of_a_model_hold_the_rails() {
    let layout = switch_with_timbers();
    let bare = all(&look_with(&layout, Some(&timber(false))), Level::Near);
    let look = look_with(&layout, Some(&timber(true)));
    let fastened = all(&look, Level::Near);
    let bearers = count(&all(&look_with(&layout, None), Level::Near), is_bearer);
    let more = boxes(&fastened).len() - boxes(&bare).len();
    assert!(more > 3 * bearers, "{more} on {bearers} timbers");
    assert!(boxes(&all(&look, Level::Middle)).len() == boxes(&bare).len());
    // the rails lie on the plates, and the timbers are as much lower
    let foot = TOP - RailShape::new(&RailMeasures::E49).size.height;
    let tops: Vec<f64> = boxes(&fastened).iter().map(|(_, high)| high.y - foot).collect();
    let near = |to: f64| tops.iter().filter(|top| (**top - to).abs() < 2e-3).count();
    assert!(near(0.0) > bearers && near(-0.015) > 2 * bearers);
}

#[test]
fn a_whole_model_is_stretched_to_the_timbers() {
    let layout = switch_with_timbers();
    let theirs = all(&look_with(&layout, Some(&sleeper())), Level::Near);
    let bearers = count(&all(&look_with(&layout, None), Level::Near), is_bearer);
    assert_eq!(boxes(&theirs).len() + count(&theirs, is_bearer), bearers);
    let scales = theirs.iter().flat_map(|chunk| &chunk.models);
    let longest = scales
        .flat_map(|own| own.at.iter())
        .fold(0.0_f32, |most, at| most.max(at.x_axis.length()));
    assert!(longest > 1.5 && longest < 8.6 / 2.5);
}

#[test]
fn rails_have_the_profile_of_the_file() {
    let mut layout = Layout::default();
    shown(layout.plain("line", at(0.0, 0.0), at(0.0, 60.0))).rail_profile = Some("low".into());
    shown(layout.plain("other", at(10.0, 0.0), at(10.0, 60.0)));
    let text: String = [
        "0.110 -0.120 1 0 0",
        "0.055 -0.100 1 1 0",
        "0.055 -0.040 1 -1 0",
        "0.090 -0.035 1 0 0",
        "0.090 0 0 1 0",
        "0 0 0 1 0",
        "0 -0.035 -1 0 0",
        "0.035 -0.040 -1 -1 0",
        "0.035 -0.100 -1 1 0",
        "-0.020 -0.120 -1 0 0",
    ]
    .join("\n");
    let asked = RefCell::new(Vec::new());
    let find = |name: &str| {
        asked.borrow_mut().push(name.to_owned());
        (name == "low").then(|| RailProfile::parse(&format!("{text}\n{text}")))?
    };
    let files = Sources {
        profiles: &find,
        ..Sources::default()
    };
    let network = layout.build();
    let look = Look::with_sources(&network, &layout.entries, &info, files, Options::default());
    assert_eq!(*asked.borrow(), ["low", "default"]);
    let lowest = |look: &Look, side: std::ops::Range<f64>| {
        let mut low = f64::INFINITY;
        for chunk in all(look, Level::Near) {
            for (_, mesh) in chunk
                .batches
                .iter()
                .filter(|(surface, _)| *surface == Surface::Steel)
            {
                for corner in &mesh.vertices {
                    let place = corner.position.as_dvec3() + chunk.origin;
                    if side.contains(&place.x) {
                        low = low.min(place.y);
                    }
                }
            }
        }
        low
    };
    assert!((lowest(&look, -5.0..5.0) - TOP + 0.12).abs() < 1e-3);
    assert!((lowest(&look, 5.0..15.0) - TOP + 0.149).abs() < 1e-3);
    // without the file by the name alone
    let plain = Look::new(&network, &layout.entries, &info, Options::default());
    assert!((lowest(&plain, -5.0..5.0) - TOP + 0.172).abs() < 1e-3);
}

#[test]
#[ignore = "prints what it costs"]
fn what_models_and_profiles_cost() {
    let layout = switch_with_timbers();
    for (what, model) in [("made here", None), ("of a model", Some(timber(true)))] {
        let look = look_with(&layout, model.as_ref());
        for level in Level::ALL {
            let triangles: usize = all(&look, level).iter().map(|chunk| chunk.triangles(level)).sum();
            println!("a switch and three tracks, beams {what}, {level:?}: {triangles} triangles");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    #[test]
    fn any_model_is_laid_or_left(corners in prop::collection::vec(prop::array::uniform3(-3.0_f32..3.0), 3..30), parts in any::<bool>()) {
        let mut model = Model::default();
        let whole = corners.len() / 3 * 3;
        for name in if parts { ["begin", "main", "end", "plate"] } else { ["a", "b", "c", "d"] } {
            let vertices = corners[..whole].iter().map(|at| vertex(Vec3::from(*at), Vec3::Y)).collect();
            model.add(None, Submodel::new(name, Kind::Mesh(Geometry::new(vertices, None).expect("whole triangles"))));
        }
        let mut layout = switch_with_timbers();
        shown(layout.plain("far", at(50.0, 0.0), at(50.0, 20.0))).timbers = Some(("own/other".into(), None));
        for chunk in all(&look_with(&layout, Some(&model)), Level::Near) {
            for own in &chunk.models {
                prop_assert!(own.at.iter().all(|at| at.is_finite()));
            }
        }
    }
}
