// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_world_import.cpp, tests/unit/test_placed_blocks.cpp, tests/unit/test_georeference.cpp
use std::f64::consts::PI;

use rsz_text::Diagnostics;

use super::*;

const DEGREE: f64 = PI / 180.0;
const RADIUS: f64 = 6_371_000.0;
/// Half a side of a square of a scenery.
const HALF: f64 = 500.0;

fn ball() -> Body {
    Body::ball(RADIUS).unwrap()
}

fn at(latitude: f64, longitude: f64, azimuth: f64, height: f64) -> Placement {
    Placement {
        latitude: latitude * DEGREE,
        longitude: longitude * DEGREE,
        azimuth: azimuth * DEGREE,
        height,
    }
}

/// Along a great circle of the ball.
fn arc(a: Position, b: Position) -> f64 {
    let chord = (a.to_metres() - b.to_metres()).length();
    2.0 * RADIUS * (chord / (2.0 * RADIUS)).asin()
}

fn near(a: DVec3, b: DVec3, most: f64) {
    assert!((a - b).length() < most, "{a} isn't {b}");
}

#[test]
fn the_distance_from_the_zero_is_kept_in_every_direction() {
    let (body, placement) = (ball(), at(52.0, 21.0, 0.0, 0.0));
    let zero = placement.place(&body, DVec3::ZERO);
    for rho in [1.0, 1000.0, 65_000.0, 130_000.0_f64] {
        for turn in [0.0, 0.7, 2.0, -2.9_f64] {
            let local = DVec3::new(-rho * turn.sin(), 0.0, rho * turn.cos());
            let apart = arc(zero, placement.place(&body, local)) - rho;
            assert!(apart.abs() < 3e-6, "{rho} {turn}: {apart}");
        }
    }
}

#[test]
fn lengths_across_shrink_as_the_projection_says() {
    let (body, placement) = (ball(), at(10.0, 0.0, 0.0, 0.0));
    for rho in [65_000.0, 130_000.0_f64] {
        let step = 1e-4;
        let on = |turn: f64| placement.place(&body, DVec3::new(-rho * turn.sin(), 0.0, rho * turn.cos()));
        let share = arc(on(0.3), on(0.3 + step)) / (rho * step);
        let delta = rho / RADIUS;
        assert!((share / (delta.sin() / delta) - 1.0).abs() < 1e-6);
        assert!(((1.0 - share) / (delta * delta / 6.0) - 1.0).abs() < 2e-2);
    }
    // under 2 cm in a kilometre at 65 km
    assert!((65_000.0 / RADIUS).powi(2) / 6.0 * 1000.0 < 0.02);
}

#[test]
fn the_north_goes_where_the_azimuth_points_and_heights_along_the_vertical() {
    let east = at(0.0, 0.0, 90.0, 0.0).place(&ball(), DVec3::new(0.0, 0.0, 1000.0));
    let east = east.to_metres();
    assert!(east.y > 999.0 && east.z.abs() < 1e-6);
    let raised = at(30.0, 40.0, 0.0, 200.0);
    let local = DVec3::new(300.0, 25.0, -400.0);
    let point = raised.place(&ball(), local).to_metres();
    assert!((point.length() - (RADIUS + 225.0)).abs() < 1e-5);
    let high = raised.place(&Body::EARTH, local).to_metres();
    assert!((Body::EARTH.to_geodetic(high).height - 225.0).abs() < 1e-4);
}

#[test]
fn on_the_earth_the_distance_is_kept_to_the_east_and_to_the_north() {
    let (body, placement) = (Body::EARTH, at(51.3, 20.1, 0.0, 0.0));
    let mut before = placement.place(&body, DVec3::ZERO);
    let mut length = 0.0;
    for step in 1..=650 {
        let next = placement.place(&body, DVec3::new(-100.0 * f64::from(step), 0.0, 0.0));
        length += (next - before).to_metres().length();
        before = next;
    }
    assert!((length - 65_000.0).abs() < 1e-3, "{length}");
    // against the length of the meridian, reckoned apart
    let north = placement.place(&body, DVec3::new(0.0, 0.0, 65_000.0));
    let reached = body.to_geodetic(north.to_metres()).latitude;
    let e2 = body.eccentricity_squared();
    let piece = (reached - placement.latitude) / 10_000.0;
    let meridian: f64 = (0..10_000)
        .map(|k| {
            let phi = placement.latitude + (f64::from(k) + 0.5) * piece;
            let w = 1.0 - e2 * phi.sin() * phi.sin();
            body.semi_axes().0 * (1.0 - e2) / (w * w.sqrt()) * piece
        })
        .sum();
    assert!((meridian - 65_000.0).abs() < 1e-3, "{meridian}");
}

#[test]
fn the_sceneries_of_the_grid_join_each_other_exactly() {
    let of = |east, north| SceneryPlacement::new(Body::FICTIONAL, Some(Georeference::Eu07 { east, north }));
    // the same point, 3 km to the east and 2 km to the north of the zero of one of them
    let here = DVec3::new(-3000.0, 12.5, 2000.0);
    let there = DVec3::new(
        -(514.0 - 459.0) * 1000.0 - 3000.0,
        12.5,
        (441.0 - 503.0) * 1000.0 + 2000.0,
    );
    assert_eq!(of(514.0, 441.0).place(here), of(459.0, 503.0).place(there));
    let zero = of(500.0, 500.0).geodetic(DVec3::ZERO);
    assert!((zero.latitude - 52.0 * DEGREE).abs() < 1e-12);
    assert!((zero.longitude - 19.0 * DEGREE).abs() < 1e-12);
}

#[test]
fn the_frame_is_square_everywhere_and_goes_the_way_the_points_go() {
    let placement = SceneryPlacement::new(Body::FICTIONAL, None);
    let zero = placement.frame(DVec3::ZERO);
    let local = placement
        .body
        .local_frame(placement.place(DVec3::ZERO))
        .transpose();
    for axis in 0..3 {
        near(zero.col(axis), local.col(axis), 1e-6);
    }
    for point in [
        DVec3::ZERO,
        DVec3::new(-30_000.0, 12.0, 40_000.0),
        DVec3::new(65_000.0, -3.0, -65_000.0),
    ] {
        let frame = placement.frame(point);
        let [x, y, z] = [frame.x_axis, frame.y_axis, frame.z_axis];
        assert!([x, y, z].iter().all(|axis| (axis.length() - 1.0).abs() < 1e-9));
        assert!(x.dot(y).abs() < 1e-9 && y.dot(z).abs() < 1e-9);
        near(x.cross(y), z, 1e-9);
        let placed = placement.place(point);
        near(y, placement.body.up(placed), 1e-12);
        for step in [DVec3::X, DVec3::Y, DVec3::Z] {
            near(placement.place(point + step) - placed, frame * step, 1e-4);
        }
    }
}

#[test]
fn a_scenery_which_does_not_say_where_it_is_lies_in_the_middle_of_poland() {
    let placement = SceneryPlacement::new(Body::FICTIONAL, None);
    assert_eq!(placement.placement.azimuth, 0.0);
    let is = |local, latitude: f64, longitude: f64, most: f64| {
        let place = placement.geodetic(local);
        assert!((place.latitude / DEGREE - latitude).abs() < most, "{place:?}");
        assert!((place.longitude / DEGREE - longitude).abs() < most, "{place:?}");
    };
    is(DVec3::ZERO, 52.0, 19.0, 1e-10);
    assert!(placement.geodetic(DVec3::ZERO).height.abs() < 1e-6);
    is(DVec3::new(0.0, 0.0, 10_000.0), 52.0899, 19.0, 5e-5);
    is(DVec3::new(-10_000.0, 0.0, 0.0), 52.0, 19.1456, 1e-4);
}

#[test]
fn points_are_found_again() {
    let georeferences = [
        None,
        Some(Georeference::Puwg1992 {
            east: 672_000.0,
            north: 208_000.0,
        }),
        Some(Georeference::Eu07 {
            east: 514.0,
            north: 441.0,
        }),
    ];
    for georeference in georeferences {
        let placement = SceneryPlacement::new(Body::FICTIONAL, georeference);
        for point in [
            DVec3::ZERO,
            DVec3::new(120.0, 4.0, -350.0),
            DVec3::new(-9_500.0, 180.0, 6_200.0),
            DVec3::new(48_000.0, -20.0, -61_000.0),
            DVec3::new(-140_000.0, 900.0, 95_000.0),
        ] {
            near(placement.locate(placement.place(point)), point, 1e-4);
        }
        let ground = DVec3::new(3000.0, 0.0, 2000.0);
        let above = placement.place(ground) + placement.frame(ground).y_axis * 55.0;
        near(placement.locate(above), ground + DVec3::Y * 55.0, 1e-3);
    }
}

#[test]
fn a_scenery_in_puwg_goes_to_its_place_with_the_lengths_of_its_files() {
    let (east, north) = (488_000.0, 320_000.0);
    let placement = SceneryPlacement::new(Body::FICTIONAL, Some(Georeference::Puwg1992 { east, north }));
    let zero = placement.geodetic(DVec3::ZERO);
    let expected = Projection::PUWG_1992.to_geodetic(east, north);
    assert!((zero.latitude - expected.latitude).abs() < 1e-12);
    assert!((zero.longitude - expected.longitude).abs() < 1e-12);
    assert!((zero.latitude / DEGREE - 50.7468).abs() < 5e-4);
    assert!((zero.longitude / DEGREE - 18.8299).abs() < 2e-4);
    // a kilometre to the north and one to the east are so on the grid, to its scale
    for (local, step) in [
        (DVec3::new(0.0, 0.0, 1000.0), (0.0, 1000.0)),
        (DVec3::new(-1000.0, 0.0, 0.0), (1000.0, 0.0)),
    ] {
        let place = placement.geodetic(local);
        let moved = Projection::PUWG_1992.to_grid(place.latitude, place.longitude);
        let (x, y) = (moved.x - east, moved.y - north);
        assert!((x * step.1 - y * step.0).abs() < 1.0);
        assert!((x.hypot(y) / 1000.0 / Projection::PUWG_1992.scale - 1.0).abs() < 1e-4);
    }
    let far = placement.place(DVec3::new(-12_000.0, 0.0, 16_000.0));
    assert!(((far - placement.place(DVec3::ZERO)).length() / 20_000.0 - 1.0).abs() < 1e-5);
}

#[test]
fn two_sceneries_with_the_same_land_put_it_within_the_scale_of_the_grid() {
    let of =
        |east, north| SceneryPlacement::new(Body::FICTIONAL, Some(Georeference::Puwg1992 { east, north }));
    let (one, other) = (of(488_000.0, 320_000.0), of(464_000.0, 368_000.0));
    let shift = DVec3::new(24_000.0, 0.0, 48_000.0);
    for point in [DVec3::ZERO, DVec3::new(-1_500.0, 0.0, 800.0)] {
        let gap = (one.place(point + shift) - other.place(point)).length();
        assert!(gap < 1e-3 * (point + shift).length(), "{gap}");
    }
}

/// The corners of a square, and the middles of its edges.
fn edge(middle: DVec3) -> impl Iterator<Item = DVec3> {
    let steps = [-1.0, 0.0, 1.0];
    let all = steps.into_iter().flat_map(move |x| steps.map(|z| (x, z)));
    all.filter(|step| *step != (0.0, 0.0))
        .map(move |(x, z)| middle + DVec3::new(x, 0.0, z) * HALF)
}

#[test]
fn a_square_goes_onto_the_body_as_a_whole_to_a_few_centimetres() {
    let placement = SceneryPlacement::new(ball(), None);
    for middle in [
        DVec3::ZERO,
        DVec3::new(-1500.0, 0.0, 2500.0),
        DVec3::new(48_500.0, 0.0, -61_500.0),
    ] {
        let block = placement.block(middle);
        assert_eq!(block.placed, placement.place(middle));
        assert_eq!(block.point(middle), block.placed);
        let point = middle + DVec3::new(321.0, 12.5, -478.0);
        near(block.local(block.point(point)), point, 1e-8);
        near(block.vector(DVec3::Y), placement.frame(middle).y_axis, 1e-15);
        let shrink = middle.length_squared() / (6.0 * RADIUS * RADIUS);
        for point in edge(middle) {
            let miss = (block.point(point) - placement.place(point)).length();
            let away = (point - middle).length();
            let bend = away * away / (2.0 * RADIUS);
            assert!(miss >= bend * 0.99, "{miss} {bend}");
            assert!(miss <= bend * 1.01 + away * shrink, "{miss} {bend}");
        }
    }
    let corner = 2.0 * HALF * HALF / (2.0 * RADIUS);
    assert!((placement.bend(HALF) / corner - 1.0).abs() < 0.01);
    assert!(placement.bend(HALF) < MOST_BEND);
    let small = SceneryPlacement::new(Body::ball(20_000.0).unwrap(), None);
    assert!(small.bend(HALF) > MOST_BEND);
}

#[test]
fn neighbours_meet_at_their_edges() {
    let placement = SceneryPlacement::new(ball(), None);
    for middle in [
        DVec3::new(500.0, 0.0, 500.0),
        DVec3::new(40_500.0, 0.0, -30_500.0),
    ] {
        let overlap = 2.0 * HALF * middle.length_squared() / (6.0 * RADIUS * RADIUS);
        let block = |x: f64, z: f64| placement.block(middle + DVec3::new(x, 0.0, z) * 2.0 * HALF);
        let own = block(0.0, 0.0);
        for step in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            let side = middle + DVec3::new(HALF, 0.0, step * HALF);
            near(own.point(side), block(1.0, 0.0).point(side), overlap * 1.5 + 1e-4);
        }
        let shared = middle + DVec3::new(HALF, 0.0, HALF);
        for other in [block(1.0, 0.0), block(0.0, 1.0), block(1.0, 1.0)] {
            near(own.point(shared), other.point(shared), overlap * 2.0 + 1e-4);
        }
    }
}

#[test]
fn a_chunk_goes_onto_the_body_with_its_normals() {
    let origin = DVec3::new(-2500.0, 0.0, 7500.0);
    let flat: Vec<Vertex> = [(-120.0, -120.0), (120.0, -120.0), (120.0, 120.0)]
        .map(|(x, z)| Vertex {
            position: [x, 1.0, z],
            normal: [0.0, 1.0, 0.0],
            uv: [x, z],
        })
        .to_vec();
    // as a whole its corners, 170 m away, lie 2.3 mm over their places; on a small ball it goes there point by point
    for (body, most) in [(ball(), 2.5e-3), (Body::ball(20_000.0).unwrap(), 1e-4)] {
        let placement = SceneryPlacement::new(body, None);
        let mut vertices = flat.clone();
        let placed = placement.place_chunk(origin, &mut vertices);
        assert_eq!(placed, placement.place(origin));
        let up = placement.frame(origin).y_axis;
        for (vertex, old) in vertices.iter().zip(&flat) {
            let world = placed + Vec3::from(vertex.position).as_dvec3();
            let exact = placement.place(origin + Vec3::from(old.position).as_dvec3());
            near(world, exact, most);
            near(Vec3::from(vertex.normal).as_dvec3(), up, 1e-6);
            assert_eq!(vertex.uv, old.uv);
        }
    }
}

#[test]
fn on_the_body_a_track_has_the_slope_it_has_on_the_plane() {
    // what lets the simulation go on in the plane of the scenery
    let placement = SceneryPlacement::new(Body::FICTIONAL, None);
    for middle in [
        DVec3::new(800.0, 120.0, -300.0),
        DVec3::new(40_000.0, 90.0, 52_000.0),
    ] {
        for slope in [0.0, 0.006, -0.025_f64] {
            // the axles of a vehicle 20 m apart
            let ahead = DVec3::new(0.6, slope, 0.8).normalize();
            let front = placement.place(middle + ahead * 10.0);
            let rear = placement.place(middle - ahead * 10.0);
            let on_body = placement
                .body
                .track_gradient((front - rear).normalize(), placement.place(middle));
            // 120 m up all lengths along the ground are longer by 2e-5, and a slope is flatter by as much
            assert!((on_body + ahead.y).abs() < 1e-6, "{on_body} {}", ahead.y);
        }
    }
}

#[test]
fn only_the_mark_of_the_file_itself_counts_and_only_one_in_poland() {
    let of = |text: &str| {
        let header = crate::read_header(text.as_bytes(), "test.scn", &Diagnostics::default());
        georeference_of(&header)
    };
    let puwg = |east, north| Some(Georeference::Puwg1992 { east, north });
    assert_eq!(of("//$g PUWG1992 488 320\n"), puwg(488_000.0, 320_000.0));
    assert_eq!(
        of("//$n A\r\n//$g PUWG1992 488123.5 320456.25\r\n"),
        puwg(488_123.5, 320_456.25)
    );
    let grid = Some(Georeference::Eu07 {
        east: 514.0,
        north: 441.0,
    });
    assert_eq!(of("//$g EU07-424 514 441 //Drawinowo\n"), grid);
    assert_eq!(of("//$g UTM34 488 320\n//$g EU07-424 514 441\n"), grid);
    for none in [
        "//$g UTM34 488 320",
        "//$g PUWG1992",
        "node -1 0 none model 0 0 0",
        "//$g PUWG1992 10 20",
    ] {
        assert_eq!(of(none), None, "{none}");
    }
    assert_eq!(of(&format!("{}//$g EU07-424 514 441", "\n".repeat(200))), None);
    assert_eq!(of(&format!("{}//$g EU07-424 514 441", "\n".repeat(199))), grid);
}

#[test]
fn another_place_has_another_key() {
    let of = |east| {
        let place = Georeference::Eu07 { east, north: 441.0 };
        SceneryPlacement::new(Body::FICTIONAL, Some(place)).key()
    };
    assert_eq!(of(514.0), of(514.0));
    assert_ne!(of(514.0), of(514.000_000_1));
    let usual = SceneryPlacement::new(Body::FICTIONAL, None).key();
    assert_ne!(usual, SceneryPlacement::new(ball(), None).key());
}
