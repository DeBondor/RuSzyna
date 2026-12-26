// SPDX-License-Identifier: MPL-2.0
//! Wipers made of bars on a pane of glass, as a part of something larger.

use rsz_core::glam::Vec2;
use rsz_model::eu07m::Rigged;
use rsz_model::rig::Rig;
use rsz_model::{Submodel, Surface, Surroundings, Vertex};

use super::*;
use crate::content::models::{ModelInfo, SharedModel};
use crate::stage::effects::arms;
use crate::stage::effects::known::WET;

/// The driver sits to the left, as he sees it.
const EYES: Vec3 = Vec3::new(0.3, 3.05, 4.0);
/// The middle of the glass and half of its size.
const GLASS: Vec3 = Vec3::new(0.0, 3.0, 5.0);
const HALF: Vec2 = Vec2::new(0.8, 0.45);

fn mesh(name: &str, corners: Vec<Vec3>) -> Submodel {
    let vertex = |position| Vertex {
        position,
        ..Vertex::default()
    };
    let geometry = Geometry::new(corners.into_iter().map(vertex).collect(), None).expect("whole triangles");
    Submodel::new(name, Kind::Mesh(geometry))
}

fn quad([a, b, c, d]: [Vec3; 4]) -> [Vec3; 6] {
    [a, b, c, a, c, d]
}

/// A bar between two places on the glass, each given from the middle of it and by how far it is before it.
fn bar(from: [f32; 3], to: [f32; 3], width: f32) -> Vec<Vec3> {
    let (from, to) = (GLASS + Vec3::from(from), GLASS + Vec3::from(to));
    let way = (to - from).normalize();
    let side = way.cross(Vec3::Z).normalize() * width * 0.5;
    let out = Vec3::Z * 0.005;
    let around = [side + out, -side + out, -side - out, side - out];
    let mut corners = Vec::new();
    for edge in 0..4 {
        let (a, b) = (around[edge], around[(edge + 1) % 4]);
        corners.extend(quad([from + a, from + b, to + b, to + a]));
    }
    corners.extend(quad(around.map(|corner| from + corner)));
    corners.extend(quad(around.map(|corner| to + corner)));
    corners
}

/// A wall behind the glass, the glass, and some bars which are one submodel with the wall.
fn cab(bars: &[Vec<Vec3>]) -> Model {
    let mut model = Model::default();
    let square = |half: Vec2, z: f32| {
        let corner = |x: f32, y: f32| Vec3::new(GLASS.x + half.x * x, GLASS.y + half.y * y, z);
        quad([
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ])
    };
    let mut pane = mesh("pane", square(HALF, GLASS.z).to_vec());
    pane.surface = Surface::Material(format!("pane{WET}"));
    model.add(None, pane);
    let mut all = square(Vec2::splat(2.0), -5.0).to_vec();
    all.extend(bars.iter().flatten());
    model.add(None, mesh("details", all));
    model
}

fn found(model: &Model) -> (GlassOfCab, Vec<Wiper>) {
    let glass = GlassOfCab::find(model, |_| None);
    assert_eq!(glass.panes.list().len(), 1);
    let wipers = look::find(&[model], &glass, EYES, End::Front);
    (glass, wipers)
}

/// An arm from below the glass to the middle of an upright blade at the right, as the driver sees it.
fn one_arm() -> Vec<Vec<Vec3>> {
    vec![
        bar([-0.45, -0.55, 0.05], [-0.7, -0.02, 0.03], 0.02),
        bar([-0.7, -0.25, 0.012], [-0.7, 0.25, 0.012], 0.02),
    ]
}

fn two_rods() -> Vec<Vec<Vec3>> {
    vec![
        bar([-0.3, -0.55, 0.05], [-0.66, -0.02, 0.03], 0.012),
        bar([-0.24, -0.55, 0.05], [-0.6, -0.02, 0.03], 0.012),
        bar([-0.7, -0.02, 0.03], [-0.6, -0.02, 0.03], 0.012),
        bar([-0.7, -0.25, 0.012], [-0.7, 0.25, 0.012], 0.02),
    ]
}

#[test]
fn a_wiper_turns_at_the_end_of_its_arm() {
    let model = cab(&one_arm());
    let (glass, wipers) = found(&model);
    let [wiper] = wipers.as_slice() else {
        panic!("one wiper and not {}", wipers.len())
    };
    assert!(!wiper.has_rods);
    let pivot = (wiper.pivot - GLASS).truncate();
    assert!(pivot.distance(Vec2::new(-0.45, -0.55)) < 0.04, "{pivot}");
    // it goes to the side of the driver, and over what he looks through
    let [low, high] = wiper.blade(1.0);
    assert!(low.x.max(high.x) > 0.3, "{low} {high}");
    let view = arms::view(&glass, EYES, End::Front).expect("there is glass before him");
    assert!(wiper.wipes(view));
    assert!(!wiper.wipes(GLASS + Vec3::new(0.0, 0.0, 2.0)));
    // the wall stays
    let taken: usize = wiper.pieces.iter().map(|piece| piece.triangles.len()).sum();
    assert_eq!(taken, 24);
    assert!(
        wiper
            .pieces
            .iter()
            .all(|piece| piece.triangles.iter().all(|own| *own >= 2))
    );
}

#[test]
fn rods_carry_a_blade_which_stays_upright() {
    let (_, wipers) = found(&cab(&two_rods()));
    let [wiper] = wipers.as_slice() else {
        panic!("one wiper and not {}", wipers.len())
    };
    assert!(
        wiper.has_rods && wiper.pieces.len() == 3,
        "{}",
        wiper.pieces.len()
    );
    for along in [0.0, 0.3, 0.7, 1.0] {
        let [low, high] = wiper.blade(along);
        assert!((low.x - high.x).abs() < 0.01, "it leans at {along}: {low} {high}");
    }
    let [start, end] = [0.0, 1.0].map(|along| wiper.blade(along)[0].x);
    assert!(end - start > 0.5, "{start} to {end}");
}

#[test]
fn two_wipers_with_their_blades_together_are_two() {
    let wiper = |by: f32| {
        [
            bar([-0.2 + by, -0.6, 0.06], [-0.5 + by, -0.36, 0.04], 0.015),
            bar([-0.75 + by, -0.36, 0.015], [-0.25 + by, -0.355, 0.015], 0.015),
        ]
    };
    let mut model = cab(&[wiper(0.0), wiper(0.3)].concat());
    let (_, wipers) = found(&model);
    assert!(wipers.len() <= 2);
    // where they are called so, the edge of the glass is no reason against them
    let id = model.find("details").expect("it is there");
    model[id].name = "wycieraczki".into();
    let (_, wipers) = found(&model);
    let mut pivots: Vec<f32> = wipers.iter().map(|wiper| wiper.pivot.x).collect();
    pivots.sort_by(f32::total_cmp);
    assert_eq!(pivots.len(), 2, "{pivots:?}");
    assert!(
        (pivots[0] + 0.2).abs() < 0.05 && (pivots[1] - 0.1).abs() < 0.05,
        "{pivots:?}"
    );
}

#[test]
fn what_is_around_the_glass_stays() {
    let (x, y) = (HALF.x - 0.02, HALF.y - 0.02);
    let rubber = [
        bar([-x, -y, 0.01], [x, -y, 0.01], 0.03),
        bar([x, -y, 0.01], [x, y, 0.01], 0.03),
        bar([x, y, 0.01], [-x, y, 0.01], 0.03),
        bar([-x, y, 0.01], [-x, -y, 0.01], 0.03),
    ];
    let post = [bar([0.1, -0.6, 0.02], [0.1, 0.6, 0.02], 0.04)];
    let rail = [bar([-0.6, -0.4, 0.05], [0.3, -0.4, 0.05], 0.03)];
    // a blind and a heater are in the cab
    let inside = [bar([-0.3, -0.5, -0.06], [0.1, 0.2, -0.06], 0.02)];
    for (name, bars) in [
        ("rubber", &rubber[..]),
        ("a post", &post),
        ("a rail", &rail),
        ("inside", &inside),
    ] {
        let (_, wipers) = found(&cab(bars));
        assert!(wipers.is_empty(), "{name} is no wiper: {wipers:?}");
    }
    // and is no part of a wiper which touches it
    let (_, wipers) = found(&cab(&[&rubber[..], &one_arm()].concat()));
    let taken: usize = wipers
        .iter()
        .flat_map(|wiper| &wiper.pieces)
        .map(|piece| piece.triangles.len())
        .sum();
    assert_eq!((wipers.len(), taken), (1, 24));
}

#[test]
fn names_tell_a_wiper_from_its_switch() {
    let model = |name: &str| {
        // too far before the glass for something which isn't called so
        let bars = one_arm()
            .into_iter()
            .map(|bar| bar.into_iter().map(|corner| corner + Vec3::Z * 0.4).collect());
        let mut model = cab(&bars.collect::<Vec<Vec<Vec3>>>());
        let id = model.find("details").expect("it is there");
        model[id].name = name.into();
        model
    };
    for (name, count) in [
        ("details", 0),
        ("Wycieraczka01", 1),
        ("wiper_left", 1),
        ("sw-wycieraczki", 0),
    ] {
        assert_eq!(found(&model(name)).1.len(), count, "{name}");
    }
}

#[test]
fn a_freed_wiper_moves_and_the_rest_stays() {
    for bars in [one_arm(), two_rods()] {
        let model = cab(&bars);
        let (_, list) = found(&model);
        let wipers = Wipers {
            models: vec!["other".into(), "cab".into()],
            list: list
                .into_iter()
                .map(|mut wiper| {
                    wiper.pieces.iter_mut().for_each(|piece| piece.model = 1);
                    wiper
                })
                .collect(),
        };
        let mut loaded = LoadedModel {
            info: Arc::new(ModelInfo::of(&model)),
            model: SharedModel::from(Rigged {
                rig: Rig::new(&model),
                model: model.clone(),
                components: Vec::new(),
                light_vertices: Vec::new(),
            }),
            materials: Vec::new(),
            leaves: None,
            cut_out: HashSet::new(),
        };
        assert!(wipers.free(&mut loaded, &model, "other").is_empty());
        let moving = wipers.free(&mut loaded, &model, "cab");
        assert_eq!(moving.len(), wipers.list[0].pieces.len());
        assert_eq!(loaded.info.tree.len(), loaded.model.len());
        let count = |model: &Model| -> usize {
            let meshes = model.iter().filter_map(|(_, submodel)| submodel.geometry());
            meshes.map(|geometry| geometry.indices().len() / 3).sum()
        };
        assert_eq!(
            count(&model),
            count(&loaded.model),
            "nothing is lost and nothing is twice"
        );
        let details = loaded.model.find("details").expect("it is there");
        let left = loaded.model[details]
            .geometry()
            .expect("the wall")
            .indices()
            .len();
        assert_eq!(left, 6, "only the wall stays");

        let still: Vec<_> = moving
            .iter()
            .filter_map(|own| wipers.motion(own, [0.0, 1.0]))
            .collect();
        assert!(still.is_empty(), "the switch of the other end");
        let motions: HashMap<_, _> = moving
            .iter()
            .filter_map(|own| Some((own.submodel, wipers.motion(own, [1.0, 0.0])?)))
            .collect();
        let pose = loaded.info.tree.pose(&Surroundings::default(), |id| {
            motions.get(&id).copied().unwrap_or_default()
        });
        assert_eq!(pose[details.index()], Mat4::IDENTITY);
        // the blade is where the water is wiped
        let [low, high] = wipers.list[0].blade(1.0);
        let corners = moving.iter().flat_map(|own| {
            let geometry = loaded.model[own.submodel].geometry().expect("a mesh");
            let place = pose[own.submodel.index()];
            geometry
                .vertices()
                .iter()
                .map(move |vertex| place.transform_point3(vertex.position))
        });
        let corners: Vec<Vec3> = corners.collect();
        for end in [low, high] {
            let nearest = corners
                .iter()
                .map(|corner| corner.distance(end))
                .fold(f32::MAX, f32::min);
            assert!(nearest < 0.2, "the blade ends {nearest} m from {end}");
        }
        assert!(
            corners.iter().all(|corner| corner.z > GLASS.z),
            "nothing goes into the glass"
        );
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]

    #[test]
    fn any_triangles_are_looked_at(
        places in proptest::collection::vec((-1.2f32..1.2, -0.9f32..0.9, -0.1f32..0.3), 0..240),
        named in proptest::bool::ANY,
    ) {
        let corners: Vec<Vec3> = places.iter().map(|(x, y, z)| GLASS + Vec3::new(*x, *y, *z)).collect();
        let whole = corners.len() / 3 * 3;
        // slender ones, of which wipers are
        let slender = corners[..whole].chunks(3).flat_map(|own| [own[0], own[1], own[1] + (own[2] - own[1]) * 0.05]);
        let mut model = cab(&[slender.collect()]);
        if named {
            let id = model.find("details").expect("it is there");
            model[id].name = "wiper".into();
        }
        for wiper in found(&model).1 {
            for along in [0.0, 0.5, 1.0] {
                proptest::prop_assert!(wiper.blade(along).iter().all(|end| end.is_finite()));
                proptest::prop_assert!(wiper.pieces.iter().all(|piece| piece.at(along).is_finite()));
            }
        }
    }
}
