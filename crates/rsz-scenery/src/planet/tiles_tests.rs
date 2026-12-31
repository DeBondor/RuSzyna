// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_world_geometry.cpp
use std::collections::HashSet;
use std::f64::consts::PI;

use proptest::prelude::*;

use super::*;
use crate::planet::Geodetic;

const DEGREE: f64 = PI / 180.0;
const EARTH: Body = Body::EARTH;
const LEVEL: u8 = SURROUNDINGS_LEVEL;

fn tile(face: u8, level: u8, i: u32, j: u32) -> TileId {
    TileId::from_cell(FaceCell { face, i, j }, level).unwrap()
}

fn all(level: u8) -> impl Iterator<Item = TileId> {
    let side = 1_u32 << level;
    (0..CUBE_FACES)
        .flat_map(move |face| (0..side).flat_map(move |i| (0..side).map(move |j| tile(face, level, i, j))))
}

fn share_edge(a: TileId, b: TileId) -> bool {
    a.neighbours().contains(&Some(b))
}

fn on_plane(x: f64, z: f64) -> Position {
    Position::from_metres(DVec3::new(x, 0.0, z))
}

#[test]
fn a_tile_gives_back_its_face_its_level_and_its_numbers() {
    for level in [0, 1, 7, 13, 30] {
        let side = 1_u64 << level;
        for face in 0..=PLANE_FACE {
            for i in [0, side / 3, side - 1] {
                let j = (side - 1) - i / 2;
                let cell = FaceCell {
                    face,
                    i: i as u32,
                    j: j as u32,
                };
                let tile = TileId::from_cell(cell, level).unwrap();
                assert_eq!((tile.face(), tile.level(), tile.cell()), (face, level, cell));
                assert_eq!(TileId::from_raw(tile.raw()), Some(tile));
                assert_eq!(tile.is_of_plane(), face == PLANE_FACE);
            }
        }
    }
    let none = |face, level, i| TileId::from_cell(FaceCell { face, i, j: 0 }, level).is_none();
    assert!(none(7, 3, 0) && none(0, 3, 8) && none(0, 31, 0));
    // no 1 at all, a face there isn't, the 1 in an odd place
    for raw in [0, 7 << 61 | 1, 2] {
        assert_eq!(TileId::from_raw(raw), None);
    }
}

/// S2 gives its cells these numbers: `S2CellId(S2LatLng::FromDegrees(0, 0))` at level 30, and the faces themselves.
#[test]
fn the_numbers_are_those_of_s2() {
    assert_eq!(TileId::at(DVec3::X, 30).unwrap().raw(), 0x1000_0000_0000_0001);
    for face in 0..CUBE_FACES {
        assert_eq!(tile(face, 0, 0, 0).raw(), u64::from(face) << 61 | 1 << 60);
    }
}

#[test]
fn parents_and_children() {
    let tile = tile(2, 13, 4100, 777);
    assert_eq!(tile.parent().unwrap().level(), 12);
    let thrice = tile.parent().and_then(TileId::parent).and_then(TileId::parent);
    assert_eq!(tile.parent_at(10), thrice);
    assert_eq!((tile.parent_at(13), tile.parent_at(14)), (Some(tile), None));
    for child in tile.children().unwrap() {
        assert_eq!((child.level(), child.parent()), (14, Some(tile)));
    }
    let above = tile.parent_at(10).unwrap().cell();
    assert_eq!((above.i, above.j), (4100 >> 3, 777 >> 3));
    assert_eq!(TileId::at(DVec3::X, 30).unwrap().children(), None);
    assert_eq!(TileId::at(DVec3::X, 0).unwrap().parent(), None);
}

#[test]
fn the_corners_of_a_tile_are_around_its_middle() {
    for tile in all(4) {
        let centre = tile.centre_direction().unwrap();
        assert_eq!(TileId::at(centre, 4), Some(tile));
        for corner in tile.corner_directions().unwrap() {
            let towards = (centre + 0.999 * (corner - centre)).normalize();
            assert_eq!(TileId::at(towards, 4), Some(tile));
        }
    }
    for direction in [
        DVec3::new(1.0, 0.2, 0.3),
        DVec3::new(-0.3, 0.1, -1.0),
        DVec3::new(0.6, 0.6, 0.53),
    ] {
        let tile = TileId::at(direction, LEVEL).unwrap();
        let centre = tile.centre_direction().unwrap();
        assert_eq!(TileId::at(centre, LEVEL), Some(tile));
        let apart = centre.angle_between(direction);
        assert!(apart < 1.5 * 1223.0 / 6_371_000.0, "{apart}");
    }
}

#[test]
fn every_tile_has_four_neighbours_which_have_it_back() {
    for level in [0, 1, 4] {
        for tile in all(level) {
            let neighbours: HashSet<_> = tile.neighbours().into_iter().flatten().collect();
            assert_eq!(neighbours.len(), 4);
            for neighbour in neighbours {
                assert!(neighbour.level() == level && neighbour != tile);
                assert!(share_edge(neighbour, tile));
            }
        }
    }
    let across = tile(0, 5, 31, 10).neighbours()[1].unwrap();
    assert_ne!(across.face(), 0);
}

#[test]
fn the_order_runs_through_neighbours_over_all_faces() {
    for level in [1, 3, 5] {
        let first = TileId::from_raw(1 << (2 * (MOST_LEVEL - level))).unwrap();
        let count = 6 << (2 * level);
        let (mut seen, mut now) = (HashSet::from([first]), first);
        for _ in 1..count {
            assert!(share_edge(now, now.next()));
            now = now.next();
            assert!(seen.insert(now));
        }
        assert_eq!(now.next(), first);
    }
}

#[test]
fn a_direction_on_an_edge_goes_to_the_later_axis() {
    let face = |x, y, z| TileId::at(DVec3::new(x, y, z), 0).unwrap().face();
    assert_eq!(face(1.0, 1.0, 0.5), 1);
    assert_eq!(face(1.0, 1.0, 1.0), 2);
    assert_eq!(face(-1.0, 0.5, -1.0), 5);
    assert_eq!(face(1.0, 0.5, 0.5), 0);
    // of nothing there is a tile, or none, but no crash
    let _ = TileId::at(DVec3::NAN, 13);
}

#[test]
fn the_tiles_of_the_plane_have_their_edges_every_1024_m() {
    let at = |x, z| TileId::on_plane(on_plane(x, z), LEVEL);
    let origin = at(0.0, 0.0).unwrap();
    assert!(origin.is_of_plane() && origin.level() == LEVEL);
    let numbers = |tile: Option<TileId>| tile.map(|tile| (tile.cell().i, tile.cell().j));
    assert_eq!(numbers(Some(origin)), Some((4096, 4096)));
    assert_eq!(origin.plane_centre(), Some(on_plane(512.0, 512.0)));
    assert_eq!(at(1_023.999_999, 0.0), Some(origin));
    assert_eq!(numbers(at(1024.0, 0.0)), Some((4097, 4096)));
    assert_eq!(numbers(at(-0.000_001, 0.0)), Some((4095, 4096)));
    assert_eq!(at(-131_072.0, 250_000.0).unwrap().cell().i, 4096 - 128);
    let region = TileId::on_plane(on_plane(8_191.999_999, 8_191.999_999), LOGIC_LEVEL).unwrap();
    assert_eq!(Some(region), origin.parent_at(LOGIC_LEVEL));
    assert_eq!(region.plane_centre(), Some(on_plane(4096.0, 4096.0)));
    let high = Position {
        x: 0,
        y: 2_000_000_000,
        z: 0,
    };
    assert_eq!(TileId::on_plane(high, LEVEL), Some(origin));
    assert_eq!(at(-4_194_304.0, 0.0).unwrap().cell().i, 0);
    assert_eq!(at(4_194_304.0, 0.0), None);
    assert_eq!(at(0.0, -4_194_304.000_001), None);
    for tile in [
        tile(PLANE_FACE, 13, 0, 8191),
        tile(PLANE_FACE, 28, 12345, 99),
        tile(PLANE_FACE, 2, 3, 1),
    ] {
        assert_eq!(
            TileId::on_plane(tile.plane_centre().unwrap(), tile.level()),
            Some(tile)
        );
    }
}

#[test]
fn the_plane_ends_at_its_edges() {
    let side = 1_u32 << 4;
    for i in 0..side {
        for j in 0..side {
            let tile = tile(PLANE_FACE, 4, i, j);
            let edges = [i == 0, j == 0, i + 1 == side, j + 1 == side];
            let beyond = tile.neighbours().iter().filter(|other| other.is_none()).count();
            assert_eq!(beyond, edges.iter().filter(|is| **is).count());
            for other in tile.neighbours().into_iter().flatten() {
                assert!(other.is_of_plane() && share_edge(other, tile));
            }
        }
    }
    let size = 1_u64 << (2 * (MOST_LEVEL - 4));
    let first = TileId::from_raw(u64::from(PLANE_FACE) << 61 | size).unwrap();
    let mut now = first;
    for _ in 1..side * side {
        assert!(share_edge(now, now.next()));
        now = now.next();
    }
    assert_eq!(now.next(), first);
    let last_of_cube = TileId::from_raw((u64::from(PLANE_FACE) << 61) - size).unwrap();
    assert_eq!((last_of_cube.face(), last_of_cube.next().face()), (5, 0));
    // a tile of the plane has no direction, one of the cube no place on the plane
    assert_eq!(
        (first.centre_direction(), first.corner_directions()),
        (None, None)
    );
    assert_eq!(last_of_cube.plane_centre(), None);
}

#[test]
fn the_frame_of_a_tile_has_the_vertical_and_the_north() {
    let warsaw = EARTH.to_cartesian(Geodetic {
        latitude: 52.2297 * DEGREE,
        longitude: 21.0122 * DEGREE,
        height: 0.0,
    });
    let tile = TileId::at(warsaw, LEVEL).unwrap();
    let frame = TileFrame::new(&EARTH, tile, 100.0).unwrap();
    let anchor = frame.anchor.to_metres();
    let geo = EARTH.to_geodetic(anchor);
    assert!((geo.height - 100.0).abs() < 1e-6);
    let axes = DMat3::from_quat(frame.orientation);
    let vertical = DVec3::new(
        geo.latitude.cos() * geo.longitude.cos(),
        geo.latitude.cos() * geo.longitude.sin(),
        geo.latitude.sin(),
    );
    assert!((axes.y_axis - vertical).length() < 1e-12);
    assert!((EARTH.up(anchor) - vertical).length() < 1e-7);
    assert!(axes.z_axis.z > 0.0);
    let east = DVec3::Z.cross(anchor).normalize();
    assert!(axes.x_axis.dot(east) < -0.999_999_999);
    let local = DVec3::new(-500.0, 30.0, 0.0);
    let there_and_back = frame.to_local(frame.to_position(local));
    assert!((there_and_back - local).length() < 1e-6);
    // the plane of the tile leaves the ellipsoid by 7.85 cm in a kilometre
    let away = frame.to_position(DVec3::new(0.0, -100.0, 1000.0));
    let height = EARTH.to_geodetic(away.to_metres()).height;
    assert!((height / 0.0785 - 1.0).abs() < 0.02, "{height}");
    for pole in [DVec3::Z, DVec3::NEG_Z] {
        let polar = TileFrame::new(&EARTH, TileId::at(pole, 0).unwrap(), 0.0).unwrap();
        assert!((polar.orientation.length() - 1.0).abs() < 1e-12);
    }
}

#[test]
fn the_frames_of_the_plane_are_not_turned() {
    let tile = TileId::on_plane(on_plane(-1500.25, 700.5), LEVEL).unwrap();
    let frame = TileFrame::new(&Body::PLANE, tile, 212.5).unwrap();
    let anchor = Position::from_metres(DVec3::new(-1536.0, 212.5, 512.0));
    assert_eq!((frame.anchor, frame.orientation), (anchor, DQuat::IDENTITY));
    let point = Position::from_metres(DVec3::new(-1500.25, 230.0, 700.5));
    assert_eq!(frame.to_local(point), (point - anchor).to_metres());
    assert_eq!(frame.to_position(frame.to_local(point)), point);
    let of_cube = TileId::at(DVec3::X, 13).unwrap();
    assert_eq!(TileFrame::new(&Body::PLANE, of_cube, 0.0), None);
    assert_eq!(TileFrame::new(&EARTH, tile, 0.0), None);
}

#[test]
fn a_frame_is_written_and_read_back_to_the_bit() {
    let tile = TileId::at(DVec3::new(0.3, -0.8, 0.5), LEVEL).unwrap();
    let frame = TileFrame::new(&EARTH, tile, 1234.5).unwrap();
    let bytes = frame.to_bytes();
    assert_eq!(TileFrame::from_bytes(&bytes), Some(frame));
    let mut without_a_tile = bytes;
    without_a_tile[..8].fill(0);
    assert_eq!(TileFrame::from_bytes(&without_a_tile), None);
    assert_eq!(TileFrame::from_bytes(&bytes[..40]), None);
    let stretched = TileFrame {
        orientation: frame.orientation * 2.0,
        ..frame
    };
    assert_eq!(TileFrame::from_bytes(&stretched.to_bytes()), None);
    // of the plane neither a turned one nor one outside of its tile
    let flat = TileId::on_plane(on_plane(0.0, 0.0), LEVEL).unwrap();
    let flat = TileFrame::new(&Body::PLANE, flat, 12.0).unwrap();
    assert_eq!(TileFrame::from_bytes(&flat.to_bytes()), Some(flat));
    let turned = TileFrame {
        orientation: DQuat::from_xyzw(0.0, 1.0, 0.0, 0.0),
        ..flat
    };
    assert_eq!(TileFrame::from_bytes(&turned.to_bytes()), None);
    let mut moved = flat;
    moved.anchor.x += 2000 * 1_000_000;
    assert_eq!(TileFrame::from_bytes(&moved.to_bytes()), None);
}

/// The squares of a kilometre a curved scenery could be drawn by.
#[test]
fn a_tile_of_level_14_fits_in_a_square_of_a_kilometre() {
    let last = (1_u32 << 14) - 1;
    let mut widest = 0.0_f64;
    for face in 0..CUBE_FACES {
        for (i, j) in [(0, 0), (last, 0), (last / 2, last / 2), (100, 5000), (last, last)] {
            let tile = tile(face, 14, i, j);
            let middle = EARTH.surface_along(tile.centre_direction().unwrap());
            assert_eq!(TileId::at(middle, 14), Some(tile));
            let frame = EARTH.local_frame(middle);
            for corner in tile.corner_directions().unwrap() {
                let local = frame * (EARTH.surface_along(corner) - middle);
                widest = widest.max(local.x.abs()).max(local.z.abs());
                assert!(local.y.abs() < 0.1);
            }
        }
    }
    assert!(widest < 500.0 && widest > 250.0, "{widest}");
}

#[test]
fn a_track_around_the_equator_closes_to_the_micrometre() {
    const SEGMENTS: usize = 72_000;
    let node = |k: usize| {
        let longitude = ((k % SEGMENTS) as f64 * 360.0 / SEGMENTS as f64 - 180.0) * DEGREE;
        Position::from_metres(EARTH.to_cartesian(Geodetic {
            longitude,
            ..Geodetic::default()
        }))
    };
    // the equator is an edge of tiles itself, so the tile is taken a metre to the north
    let tile_at = |place: Position| TileId::at(place.to_metres() + DVec3::Z, LEVEL).unwrap();
    let (mut sum, mut length) = (Position::default(), 0.0);
    let first = tile_at(node(0));
    let (mut before, mut tiles) = (first, HashSet::from([first]));
    for k in 0..SEGMENTS {
        let to = node(k + 1);
        let step = to - node(k);
        sum = sum + step;
        length += step.to_metres().length();
        let geo = EARTH.to_geodetic(to.to_metres());
        assert!(geo.height.abs() < 1e-6 && geo.latitude.abs() < 1e-12);
        let tile = tile_at(to);
        if tile != before {
            assert!(share_edge(before, tile));
            tiles.insert(tile);
        }
        before = tile;
    }
    assert_eq!((sum, before), (Position::default(), first));
    // the chords are 1.3 cm shorter than the circle
    let short = 2.0 * PI * EARTH.semi_axes().0 - length;
    assert!(short > 0.0 && short < 0.02, "{short}");
    assert_eq!(tiles.len(), 4 * 8192);
}

proptest! {
    #[test]
    fn garbage_is_no_frame_or_one_which_works(bytes in prop::collection::vec(any::<u8>(), 0..80), raw in any::<u64>()) {
        if let Some(frame) = TileFrame::from_bytes(&bytes) {
            prop_assert!(frame.tile.level() <= MOST_LEVEL);
        }
        if let Some(tile) = TileId::from_raw(raw) {
            prop_assert_eq!(TileId::from_cell(tile.cell(), tile.level()), Some(tile));
            prop_assert_eq!(TileId::from_raw(tile.next().raw()), Some(tile.next()));
            tile.neighbours();
            tile.children();
        }
    }
}
