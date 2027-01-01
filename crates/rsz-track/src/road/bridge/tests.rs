// SPDX-License-Identifier: MPL-2.0

use proptest::prelude::*;

use super::*;

fn bridge(from: f32, to: f32, spans: i32) -> Bridge {
    let mut bridge = Bridge {
        from,
        to: Some(to),
        kind: BridgeKind::Slab,
        spans,
        depth: 1.0,
        feet: [6.0; 3],
        railing: Railing::Steel,
        material: "none".into(),
    };
    bridge.confine();
    bridge
}

/// A straight, level road along z at the height of 6 m, its edges 4 m to each side of the axis.
fn built(look: &Bridge, length: f64, closed: [bool; 2], shared: [bool; 2]) -> [Option<RoadMesh>; 2] {
    let at = |station: f64| Frame {
        position: DVec3::new(0.0, 6.0, station),
        tangent: DVec3::Z,
        left: DVec3::X,
        roll: 0.0,
    };
    let layout = Layout {
        look,
        from: look.from.into(),
        to: look.end(length),
        closed,
        shared,
        levels: [0.0; 2],
        sunk: 0.06,
        step: 2.0,
        at: &at,
        edge: &|_, _| 4.0,
    };
    let mut maker = Maker::new(DVec3::ZERO);
    let [concrete, steel] = ["concrete", "steel"].map(|name| Cover::Material(name.into()));
    layout.build(&mut Builder {
        maker: &mut maker,
        concrete: concrete.clone(),
        steel: steel.clone(),
    });
    let mut found = |cover: Cover| {
        let at = maker.meshes.iter().position(|mesh| mesh.cover == cover)?;
        Some(maker.meshes.swap_remove(at))
    };
    [found(concrete), found(steel)]
}

/// The lowest and the highest corner within a stretch along the road.
fn extent(mesh: &RoadMesh, from: f32, to: f32) -> [DVec3; 2] {
    let within = (mesh.vertices.iter())
        .filter(|vertex| (from..=to).contains(&vertex.position.z))
        .map(|vertex| vertex.position.as_dvec3());
    within.fold([DVec3::INFINITY, DVec3::NEG_INFINITY], |[low, high], point| {
        [low.min(point), high.max(point)]
    })
}

/// Every triangle is seen from the side its normals point to, and has some area.
fn is_sound(mesh: &RoadMesh) -> bool {
    let triangles = mesh.indices.as_chunks::<3>().0;
    !triangles.is_empty()
        && triangles.iter().all(|three| {
            let [a, b, c] = three.map(|corner| mesh.vertices[corner as usize]);
            let across = (b.position - a.position).cross(c.position - a.position);
            across.dot(a.normal) > 0.0
        })
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn an_entry_is_read() {
    let read = Bridge::parse("12.5:40.25:girders:3:1.4:5:8.5:6:wall:beton/most").expect("a bridge");
    let expected = Bridge {
        kind: BridgeKind::Girders,
        depth: 1.4,
        feet: [5.0, 8.5, 6.0],
        railing: Railing::Wall,
        material: "beton/most".into(),
        ..bridge(12.5, 40.25, 3)
    };
    assert_eq!(read, expected);
    // a texture can be given with settings of its own
    let read = Bridge::parse("0:-1:slab:1:1:5:5:5:none:beton:s/most:r").expect("a bridge");
    assert_eq!((read.material.as_str(), read.to), ("beton:s/most:r", None));
}

#[test]
fn what_is_not_an_entry_is_refused() {
    for text in [
        "",
        "1:2",
        "1:20:arch:1:1:5:5:5:none:none",
        "1:20:slab:1:1:5:5:5:rope:none",
        "x:20:slab:1:1:5:5:5:none:none",
        "1:20:slab:1.5:1:5:5:5:none:none",
        "1:20:slab:1:1:5:5:5:none:",
    ] {
        assert_eq!(Bridge::parse(text), None, "{text}");
    }
    let odd = Bridge::parse("nan:20:slab:9999:-3:5:5:inf:none:none").expect("a bridge");
    assert_eq!((odd.from, odd.spans, odd.depth), (0.0, MOST_SPANS, 0.4));
    assert!(odd.feet[2].is_finite());
}

#[test]
fn bridges_are_kept_in_order_and_apart() {
    let mut bridges = vec![
        bridge(60.0, 99.9, 1),
        bridge(10.0, 40.0, 1),
        bridge(30.0, 50.0, 1),
        bridge(49.0, 51.0, 1),
    ];
    normalize(&mut bridges, 100.0);
    let places = |bridges: &[Bridge]| -> Vec<(f32, Option<f32>)> {
        bridges.iter().map(|bridge| (bridge.from, bridge.to)).collect()
    };
    let kept = [(10.0, Some(40.0)), (40.0, Some(50.0)), (60.0, None)];
    assert_eq!(places(&bridges), kept);
    normalize(&mut bridges, 100.0);
    assert_eq!(places(&bridges), kept);
    // past the end of a piece made shorter
    normalize(&mut bridges, 45.0);
    assert_eq!(places(&bridges), [(10.0, Some(40.0)), (40.0, None)]);
}

#[test]
fn parts_on_the_bridges_and_off_them() {
    let bridges = [bridge(0.0, 20.0, 1), bridge(40.0, 60.0, 1)];
    assert_eq!(stretches(&bridges, 100.0, false), [(20.0, 40.0), (60.0, 100.0)]);
    assert_eq!(stretches(&bridges, 100.0, true), [(0.0, 20.0), (40.0, 60.0)]);
    assert_eq!(stretches(&[], 100.0, false), [(0.0, 100.0)]);
}

#[test]
fn the_deck_is_under_the_roadway_and_gets_to_its_edges() {
    let [concrete, steel] = built(&bridge(10.0, 40.0, 1), 100.0, [true; 2], [false; 2]);
    let (concrete, steel) = (concrete.expect("the deck"), steel.expect("the railings"));
    assert!(is_sound(&concrete) && is_sound(&steel));
    // away from the abutments, whose wings get further to the sides
    let [low, high] = extent(&concrete, 15.0, 35.0);
    assert!(near(low.x, -4.4) && near(high.x, 4.4));
    assert!(near(high.y, 6.0 + CORNICE_RISE) && near(low.y, 5.0));
    let [low, high] = extent(&concrete, -1e9, 1e9);
    assert!(near(low.z, 10.0) && near(high.z, 40.0));
    // the abutments go down to the foot set for them
    assert!(near(low.y, 0.0));
    let over = |vertex: &crate::mesh::Vertex| vertex.position.x.abs() < 3.9 && vertex.position.y > 5.95;
    assert!(!concrete.vertices.iter().any(over));
}

#[test]
fn supports_between_the_spans_and_girders_under_a_thin_slab() {
    let look = Bridge {
        kind: BridgeKind::Girders,
        feet: [5.0, 9.0, 5.0],
        ..bridge(0.0, 60.0, 3)
    };
    let [concrete, steel] = built(&look, 60.0, [true; 2], [false; 2]);
    let (concrete, steel) = (concrete.expect("the deck"), steel.expect("the girders"));
    assert!(is_sound(&concrete) && is_sound(&steel));
    let lowest = |mesh: &RoadMesh, from: f32, to: f32| extent(mesh, from, to)[0].y;
    assert!(near(lowest(&concrete, 18.0, 22.0), -3.0));
    assert!(near(lowest(&concrete, 38.0, 42.0), -3.0));
    assert!(near(lowest(&concrete, 25.0, 35.0), 6.0 - SLAB_DEPTH));
    assert!(near(lowest(&steel, 25.0, 35.0), 5.0));
}

#[test]
fn one_which_goes_on_has_no_abutment_there() {
    let look = bridge(0.0, -1.0, 1);
    let lowest = |shared: [bool; 2]| {
        let [concrete, _] = built(&look, 30.0, [true, false], shared);
        extent(&concrete.expect("the deck"), 25.0, 31.0)[0].y
    };
    assert!(near(lowest([false; 2]), 5.0));
    assert!(near(lowest([false, true]), 0.0));
}

#[test]
fn a_wall_along_its_edges() {
    let look = Bridge {
        railing: Railing::Wall,
        ..bridge(0.0, 20.0, 1)
    };
    let [concrete, steel] = built(&look, 20.0, [true; 2], [false; 2]);
    let concrete = concrete.expect("the deck");
    assert!(is_sound(&concrete) && steel.is_none());
    assert!(extent(&concrete, -1e9, 1e9)[1].y > 6.8);
}

proptest! {
    #[test]
    fn any_text_is_read_or_refused(
        texts in prop::collection::vec("(-?[0-9]{1,5}|nan|inf)(:(-?[0-9]{1,5}|nan|1e99)){1}:(slab|girders|x):-?[0-9]{1,12}(:(-?[0-9]{1,3}|inf)){4}:(none|steel|wall):[a-z:]{0,4}", 0..6),
        length in -1.0..1e5,
    ) {
        let mut bridges: Vec<Bridge> = texts.iter().filter_map(|text| Bridge::parse(text)).collect();
        normalize(&mut bridges, length);
        let once = bridges.clone();
        normalize(&mut bridges, length);
        prop_assert_eq!(&bridges, &once);
        if length > 0.0 {
            let whole: f64 = [true, false].iter().flat_map(|over| stretches(&bridges, length, *over))
                .map(|(from, to)| to - from).sum();
            prop_assert!((whole - length).abs() < 1e-6 * length.max(1.0));
        }
    }
}
