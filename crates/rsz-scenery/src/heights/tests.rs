// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_height_layer.cpp
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use proptest::prelude::*;
use rsz_core::glam::{DVec3, Vec3};
use rsz_text::FileBytes;

use super::*;
use crate::heightmap::{Tile, TileHoles, TileKey};
use crate::planet::Position;

/// The tests lie at 512 km from the zero: a corner of the tiles of 1024 m, of 2048 m and of 4096 m, and of the squares of a height map.
const ORIGIN: f64 = 512_000.0;

/// The finest tile with this corner, metres from the origin.
fn finest(x: f64, z: f64) -> TileId {
    let place = Position::from_metres(DVec3::new(ORIGIN + x + 1.0, 0.0, ORIGIN + z + 1.0));
    TileId::on_plane(place, FINEST_LEVEL).unwrap()
}

/// The two triangles of a rectangle on the plane y = base + slope x * x + slope z * z.
fn rectangle(material: u32, low: [f64; 2], high: [f64; 2], base: f64, slope: [f64; 2]) -> Surface {
    let corner = |x: f64, z: f64| {
        let height = base + slope[0] * x + slope[1] * z;
        [(x - low[0]) as f32, height as f32, (z - low[1]) as f32]
    };
    let [a, b, c, d] = [
        corner(low[0], low[1]),
        corner(high[0], low[1]),
        corner(high[0], high[1]),
        corner(low[0], high[1]),
    ];
    Surface {
        material,
        origin: DVec3::new(ORIGIN + low[0], 0.0, ORIGIN + low[1]),
        corners: vec![a, b, c, a, c, d],
    }
}

fn slope() -> Surface {
    rectangle(0, [0.0, 0.0], [2048.0, 1024.0], 250.0, [0.013, -0.021])
}

type Tiles = HashMap<TileId, HeightTile>;

fn built(surfaces: &[Surface], terrain: Option<HeightSource<'_>>, materials: &mut Vec<String>) -> Tiles {
    let mut tiles = Tiles::new();
    build(surfaces, terrain, materials, &mut |tile| {
        assert_eq!(tiles.insert(tile.id, tile), None, "each tile comes once");
    });
    tiles
}

fn of_surfaces(surfaces: &[Surface]) -> Tiles {
    built(surfaces, None, &mut vec!["grass".into(), "@water06".into()])
}

fn flat(height: f32) -> HeightTile {
    HeightTile {
        id: finest(0.0, 0.0),
        side: 257,
        spacing: 4.0,
        heights: vec![height; 257 * 257],
        palette: vec![7, 8, 9],
        colour: vec![0; 257 * 257],
        holes: Vec::new(),
        low: height,
        high: height,
    }
}

fn read_back(tile: &HeightTile) -> HeightTile {
    let (bytes, has_holes) = tile.to_bytes();
    HeightTile::from_bytes(tile.id, &bytes, has_holes).expect("it is whole")
}

fn point(x: f64, z: f64) -> DVec2 {
    DVec2::new(ORIGIN + x, ORIGIN + z)
}

fn is(value: f64, expected: f64, most: f64) {
    assert!((value - expected).abs() <= most, "{value} isn't {expected}");
}

#[test]
fn a_slope_comes_back_in_steps_of_5_mm_and_between_the_heights() {
    let tiles = of_surfaces(&[slope()]);
    let first = &tiles[&finest(0.0, 0.0)];
    assert_eq!((first.side, first.spacing, first.holes.len()), (257, 4.0, 0));
    assert_eq!(first.palette, [0]);
    let read = read_back(first);
    for z in (0..257).step_by(16) {
        for x in (0..257).step_by(16) {
            let expected = 250.0 + 0.013 * x as f64 * 4.0 - 0.021 * z as f64 * 4.0;
            is(first.at(x, z).into(), expected, 1e-4);
            is(read.at(x, z).into(), expected, 0.0026);
        }
    }
    let height = first.height(point(517.3, 123.9)).unwrap();
    is(height, 250.0 + 0.013 * 517.3 - 0.021 * 123.9, 2.5e-4);
    assert_eq!(first.height(point(-0.5, 10.0)), None);
    // the heights span 35 m, so they are kept in steps
    assert_eq!(first.to_bytes().0[6], 0);
    assert_eq!((read.low, read.high), (first.low, first.high));
}

#[test]
fn neighbours_share_the_heights_of_their_edge() {
    let tiles = of_surfaces(&[slope()]);
    let tile = |x| &tiles[&finest(x, 0.0)];
    let (left, right, beyond) = (tile(0.0), tile(1024.0), tile(2048.0));
    for z in 0..257 {
        assert_eq!(left.at(256, z), right.at(0, z));
        // the tile beyond the end has nothing but that edge
        assert!(!beyond.is_hole_at(0, z) && beyond.is_hole_at(1, z));
        assert_eq!(beyond.at(0, z), right.at(256, z));
    }
}

#[test]
fn the_highest_of_several_surfaces_counts_and_where_there_is_none_is_a_hole() {
    let ground = rectangle(0, [0.0, 0.0], [512.0, 1024.0], 100.0, [0.0; 2]);
    let water = rectangle(1, [100.0, 100.0], [200.0, 200.0], 102.0, [0.0; 2]);
    // in whichever order they come
    for surfaces in [[ground.clone(), water.clone()], [water, ground]] {
        let read = read_back(&of_surfaces(&surfaces)[&finest(0.0, 0.0)]);
        assert_eq!(read.palette, [0, 1]);
        let at = |x, z| {
            (
                read.at(x, z),
                read.palette[usize::from(read.colour[read.index(x, z)])],
            )
        };
        assert_eq!(at(10, 10), (100.0, 0));
        assert_eq!(at(37, 37), (102.0, 1));
        assert_eq!(at(25, 25), (102.0, 1), "on the edge of the water");
        assert!(!read.is_hole_at(128, 10) && read.is_hole_at(129, 10));
        assert!(read.height(point(500.0, 40.0)).is_some());
        assert_eq!(read.height(point(514.0, 40.0)), None);
        assert_eq!((read.low, read.high), (100.0, 102.0));
    }
}

#[test]
fn a_tile_with_mountains_keeps_its_heights_as_they_are() {
    let steep = rectangle(0, [0.0, 0.0], [1024.0, 1024.0], 10.0, [0.4, 0.0]);
    let tiles = of_surfaces(&[steep]);
    let tile = &tiles[&finest(0.0, 0.0)];
    assert_eq!(tile.to_bytes().0[6], 1);
    assert_eq!(read_back(tile).heights, tile.heights);
}

#[test]
fn each_level_is_half_as_fine_as_the_one_below() {
    let tiles = of_surfaces(&[rectangle(0, [0.0, 0.0], [2048.0, 2048.0], 250.0, [0.013, -0.021])]);
    let count = |level| tiles.keys().filter(|tile| tile.level() == level).count();
    // the 2 x 2 tiles of the slope and the 12 around them its edges reach; above, those they lie in
    assert_eq!([13, 12, 11, 10, 9, 8, 7].map(count), [16, 9, 4, 1, 1, 1, 1]);
    let last = finest(1024.0, 1024.0);
    let (fine, coarse) = (&tiles[&last], &tiles[&last.parent_at(12).unwrap()]);
    assert_eq!((coarse.side, coarse.spacing), (257, 8.0));
    for z in (0..=128).step_by(8) {
        for x in (0..=128).step_by(8) {
            assert_eq!(coarse.at(128 + x, 128 + z), fine.at(2 * x, 2 * z));
        }
    }
    let top = &tiles[&finest(0.0, 0.0).parent_at(7).unwrap()];
    assert!(top.spacing == 256.0 && !top.holes.is_empty());
    let height = top.height(point(1024.0, 1024.0)).unwrap();
    is(height, 250.0 + 0.013 * 1024.0 - 0.021 * 1024.0, 2.5e-4);
}

fn source<'a>(squares: &'a [TileKey], read: &'a ReadTile<'a>, layers: &'a [String]) -> HeightSource<'a> {
    HeightSource {
        squares,
        read,
        layers,
    }
}

type ReadTile<'a> = dyn Fn(TileKey) -> Option<Arc<Tile>> + Sync + 'a;

#[test]
fn a_height_map_comes_before_the_triangles_with_a_height_every_2_m() {
    // the square from 250 to 500 m
    let key = TileKey { x: 2049, z: 2049 };
    let mut square = Tile::flat(key, 2.0, 7.0);
    square.layers = vec![1];
    let layers = ["grass".to_owned(), "farm06".to_owned()];
    // the triangles lie over it
    let over = rectangle(0, [0.0, 0.0], [1024.0, 1024.0], 9.0, [0.0; 2]);
    let with = |square: Tile| {
        let square = Arc::new(square);
        let read = move |asked| (asked == key).then(|| Arc::clone(&square));
        let mut materials = vec!["ground02".to_owned()];
        let tiles = built(
            std::slice::from_ref(&over),
            Some(source(&[key], &read, &layers)),
            &mut materials,
        );
        assert_eq!(materials, ["ground02", "grass", "farm06"]);
        read_back(&tiles[&finest(0.0, 0.0)])
    };
    let read = with(square.clone());
    assert_eq!((read.side, read.spacing, read.holes.len()), (513, 2.0, 0));
    let at = |read: &HeightTile, x, z| {
        (
            read.at(x, z),
            read.palette[usize::from(read.colour[read.index(x, z)])],
        )
    };
    assert_eq!(at(&read, 200, 200), (7.0, 2));
    assert_eq!(at(&read, 125, 250), (7.0, 2));
    assert_eq!(at(&read, 124, 250), (9.0, 0));
    // where it is cut out the triangles show
    square.holes = Some(TileHoles {
        side: 2,
        mask: vec![255; 4],
    });
    assert_eq!(at(&with(square), 200, 200), (9.0, 0));
    // a tile of triangles alone has a height every 4 m
    assert_eq!(of_surfaces(&[over])[&finest(0.0, 0.0)].side, 257);
}

#[test]
fn a_tile_which_is_not_whole_is_refused() {
    let half = rectangle(0, [0.0, 0.0], [512.0, 1024.0], 100.0, [0.01, 0.0]);
    let tiles = of_surfaces(&[half]);
    let id = finest(0.0, 0.0);
    let (bytes, has_holes) = tiles[&id].to_bytes();
    assert!(has_holes);
    let read = |bytes: &[u8]| HeightTile::from_bytes(id, bytes, true);
    assert!(read(&bytes).is_some());
    assert_eq!(read(&bytes[..bytes.len() - 1]), None);
    assert_eq!(read(&[&bytes[..], &[0]].concat()), None);
    // without holes their bytes are too many
    assert_eq!(HeightTile::from_bytes(id, &bytes, false), None);
    // a material which isn't in the palette of one, right behind the heights and the palette
    let mut other = bytes.clone();
    other[2 + 4 + 1 + 4 + 2 * 257 * 257 + 2 + 4] = 1;
    assert_eq!(read(&other), None);
    let mut no_number = bytes.clone();
    let end = no_number.len();
    no_number[end - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(read(&no_number), None);
}

#[test]
fn only_files_of_terrain_have_ground() {
    for name in [
        "scenery/l107/teren/lup_ter.scm",
        "Scenery/NMT/NMT100_Podkarpackie_TER.TXTF",
        "a.btf",
    ] {
        assert!(is_terrain_file(name), "{name}");
    }
    for name in [
        "scenery/l107/teren/lup.scm",
        "scenery/templates/grass.inc",
        "scenery/l107/l107_teren.sbt",
        "",
        "żółć",
    ] {
        assert!(!is_terrain_file(name), "{name}");
    }
}

fn written(surfaces: &[Surface], terrain: Option<HeightSource<'_>>) -> (Vec<u8>, Summary) {
    let mut file = Cursor::new(Vec::new());
    let materials = ["a", "b", "c"].map(str::to_owned).to_vec();
    let summary = write_heights(&mut file, surfaces, terrain, materials).unwrap();
    (file.into_inner(), summary)
}

#[test]
fn a_file_has_all_levels_and_is_read_tile_by_tile() {
    let (bytes, summary) = written(
        &[rectangle(0, [0.0, 0.0], [1024.0, 1024.0], 100.0, [0.01, 0.0])],
        None,
    );
    let tiles: Vec<u32> = summary.levels.iter().map(|level| level.tiles).collect();
    // the tile and the eight whose edges and corners it reaches
    assert_eq!((tiles.len(), tiles[0], tiles[6]), (7, 9, 1));
    assert_eq!(summary.with_holes, 8);
    is(
        summary.area,
        (257.0 * 257.0 + 4.0 * 257.0 + 4.0) * 16.0 / 1e6,
        1e-9,
    );
    let size = bytes.len();
    let file = HeightsFile::open(Box::new(FileBytes::new(bytes))).unwrap();
    assert_eq!((file.summary(), file.size()), (&summary, size as u64));
    assert_eq!(file.materials(), ["a", "b", "c"]);
    assert_eq!(file.tiles().count(), tiles.iter().sum::<u32>() as usize);
    let id = finest(0.0, 0.0).parent_at(10).unwrap();
    let tile = file.read(id).unwrap();
    assert_eq!(tile.spacing, 32.0);
    assert_eq!(file.range(id), Some((tile.low, tile.high)));
    let nowhere = finest(100_000.0, 0.0);
    assert!(file.range(nowhere).is_none() && file.read(nowhere).is_err());
}

#[test]
fn a_damaged_file_is_told_from_a_whole_one() {
    let (bytes, _) = written(&[rectangle(0, [0.0, 0.0], [900.0, 900.0], 1.0, [0.0; 2])], None);
    let open = |bytes: Vec<u8>| HeightsFile::open(Box::new(FileBytes::new(bytes)));
    let whole = |file: &HeightsFile| file.tiles().all(|tile| file.read(tile).is_ok());
    assert!(whole(&open(bytes.clone()).unwrap()));
    assert!(open(Vec::new()).is_err() && open(bytes[..100].to_vec()).is_err());
    for at in (0..bytes.len()).step_by(bytes.len() / 200) {
        let mut damaged = bytes.clone();
        damaged[at] ^= 0x10;
        assert!(!open(damaged).is_ok_and(|file| whole(&file)), "the byte {at}");
    }
}

fn on_threads<T: Send>(threads: usize, work: impl FnOnce() -> T + Send) -> T {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build();
    pool.unwrap().install(work)
}

#[test]
fn the_file_is_the_same_on_any_number_of_threads() {
    // rectangles of other heights and slopes over 12 x 12 km, some apart
    let mut surfaces = Vec::new();
    for row in 0..6_u32 {
        for column in 0..6_u32 {
            if (row + column) % 5 == 4 {
                continue;
            }
            let (r, c) = (f64::from(row), f64::from(column));
            let (x, z) = (c * 2048.0, r * 2048.0);
            surfaces.push(rectangle(
                surfaces.len() as u32 % 3,
                [x + 100.0, z + 50.0],
                [x + 1900.0, z + 2000.0],
                100.0 + r * 7.0,
                [0.002 * c, -0.003 * r],
            ));
        }
    }
    let one = on_threads(1, || written(&surfaces, None));
    assert!(one.1.levels[0].tiles > 100);
    assert!(one == on_threads(5, || written(&surfaces, None)));
}

#[test]
fn a_height_map_makes_the_same_file_on_any_number_of_threads() {
    // a square in each of most of 14 x 14 finest tiles
    let mut squares = HashMap::new();
    for row in 0..14_u16 {
        for column in 0..14_u16 {
            if (row * 14 + column) % 7 == 3 {
                continue;
            }
            let place = DVec2::new(column.into(), row.into()) * 1024.0 + DVec2::splat(300.0);
            let spacing = if row % 2 == 0 { 2.0 } else { 5.0 };
            let height = 100.0 + f32::from(row * 14 + column);
            let mut square = Tile::flat(TileKey::at(place), spacing, height);
            square.layers = vec![column % 2];
            squares.insert(square.key, Arc::new(square));
        }
    }
    let mut keys: Vec<TileKey> = squares.keys().copied().collect();
    keys.sort_unstable();
    let read = |key| squares.get(&key).cloned();
    let layers = ["grass".to_owned(), "farm06".to_owned()];
    let terrain = || Some(source(&keys, &read, &layers));
    let one = on_threads(1, || written(&[], terrain()));
    assert_eq!(one.1.levels[0].tiles as usize, keys.len());
    assert!(one == on_threads(5, || written(&[], terrain())));
}

#[test]
fn a_tile_is_split_at_the_lines_of_the_squares() {
    // its corner lies on a line; the next one, 1000 m on, is the 250th height
    let tile = flat(100.0);
    let pieces = tile.pieces(1000.0);
    let corners: Vec<_> = pieces.iter().map(|piece| (piece.low, piece.high)).collect();
    assert_eq!(
        corners,
        [
            ([0, 0], [250, 250]),
            ([250, 0], [256, 250]),
            ([0, 250], [250, 256]),
            ([250, 250], [256, 256])
        ]
    );
    assert_eq!(
        tile.bounds(pieces[1]),
        (point(1000.0, 0.0), point(1024.0, 1000.0))
    );
    // a line between the heights splits nothing
    assert_eq!(tile.pieces(1002.0).len(), 1);
    assert_eq!(tile.pieces(0.0), [tile.whole()]);
}

const PIECE: Piece = Piece {
    low: [0, 0],
    high: [16, 8],
};

#[test]
fn a_mesh_has_a_grid_and_four_skirts_and_leaves_holes_out() {
    let mut tile = flat(100.0);
    let origin = DVec3::new(ORIGIN + 512.0, 50.0, ORIGIN + 512.0);
    let mesh = tile.mesh(2, PIECE, 1.5, origin, point(-1000.0, -1000.0));
    // 8 x 4 cells of 8 m
    assert_eq!(mesh.vertices.len(), 45 + 28);
    assert_eq!(mesh.indices.len(), (8 * 4 + 2 * 8 + 2 * 4) * 6);
    let corner = mesh.vertices[0];
    assert_eq!(corner.position, [-512.0, 50.0, -512.0]);
    assert_eq!(corner.normal, [0.0, 1.0, 0.0]);
    assert_eq!(corner.uv, [1000.0, -1000.0]);
    let last = mesh.vertices[44];
    assert_eq!(last.position, [-512.0 + 64.0, 50.0, -512.0 + 32.0]);
    assert_eq!(last.uv, [1064.0, -1032.0]);
    assert_eq!(mesh.vertices[45].position, [-512.0, 48.5, -512.0]);
    assert_eq!(mesh.low, DVec3::new(ORIGIN, 98.5, ORIGIN));
    assert_eq!(mesh.high, DVec3::new(ORIGIN + 64.0, 100.0, ORIGIN + 32.0));
    assert!(
        mesh.indices
            .iter()
            .all(|index| (*index as usize) < mesh.vertices.len())
    );
    // the ground faces up, each skirt away from the piece
    let middle = Vec3::new(-480.0, 50.0, -496.0);
    for (number, triangle) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let [a, b, c] = triangle.map(|index| Vec3::from(mesh.vertices[index as usize].position));
        let faces = (b - a).cross(c - a);
        let away = (a + b + c) / 3.0 - middle;
        assert!(if number < 64 {
            faces.y > 0.0
        } else {
            faces.dot(away) > 0.0
        });
    }
    // a hole at the third height drawn along the lowest z: two cells go, and the skirts beside them
    tile.holes = vec![0; tile.heights.len()];
    tile.holes[4] = HOLE;
    let mesh = tile.mesh(2, PIECE, 1.5, origin, point(0.0, 0.0));
    assert_eq!(mesh.vertices.len(), 45 + 28);
    assert_eq!(mesh.indices.len(), (8 * 4 - 2 + 2 * 8 - 2 + 2 * 4) * 6);
    // a piece which begins between the heights of the stride is drawn from its corner
    tile.holes.clear();
    let piece = Piece {
        low: [250, 0],
        high: [256, 8],
    };
    let mesh = tile.mesh(4, piece, 1.5, origin, point(0.0, 0.0));
    assert_eq!(mesh.vertices.len(), 9 + 12);
    let x = |index: usize| mesh.vertices[index].position[0];
    assert_eq!([x(0), x(1), x(2)], [488.0, 504.0, 512.0]);
    assert_eq!(mesh.vertices[8].position[2], -512.0 + 32.0);
    assert_eq!(mesh.indices.len(), (2 * 2 + 4 * 2) * 6);
    // nothing but holes
    tile.holes = vec![HOLE; tile.heights.len()];
    assert!(
        tile.mesh(2, PIECE, 1.5, origin, point(0.0, 0.0))
            .indices
            .is_empty()
    );
}

#[test]
fn the_light_goes_by_the_slope() {
    let mut tile = flat(0.0);
    for (index, height) in tile.heights.iter_mut().enumerate() {
        *height = (index % 257) as f32 * 0.5;
    }
    let origin = DVec3::new(ORIGIN, 0.0, ORIGIN);
    let mesh = tile.mesh(2, tile.whole(), 1.0, origin, point(0.0, 0.0));
    let expected = Vec3::new(-0.125, 1.0, 0.0).normalize();
    for vertex in [0, 64, 128] {
        let normal = Vec3::from(mesh.vertices[vertex].normal);
        assert!((normal - expected).length() < 1e-5);
    }
}

#[test]
fn the_skirts_hang_below_the_edge_of_a_coarser_neighbour() {
    let mut tile = flat(100.0);
    let whole = tile.whole();
    let depth = |tile: &HeightTile, stride, piece| f64::from(tile.skirt_depth(stride, piece));
    is(depth(&tile, 1, whole), 0.5 + 0.05 * 4.0, 1e-6);
    is(depth(&tile, 2, whole), 0.5 + 0.05 * 8.0, 1e-6);
    // a height at the edge of the highest x 0.3 m up, between those of a grid four times as coarse
    tile.heights[2 * 257 + 256] = 100.3;
    is(depth(&tile, 1, whole), 0.5 + 2.0 * 0.3 + 0.2, 1e-5);
    let inner = Piece {
        low: [0; 2],
        high: [128; 2],
    };
    is(depth(&tile, 1, inner), 0.5 + 0.2, 1e-6);
    tile.holes = vec![0; tile.heights.len()];
    tile.holes[2 * 257 + 256] = HOLE;
    is(depth(&tile, 1, whole), 0.5 + 0.2, 1e-6);
}

#[test]
fn the_stride_grows_with_the_distance() {
    let stride = |distance| draw_stride(256, 4.0, distance, 120.0);
    // 120 m away for each metre of spacing: 8 m from 960 m on
    assert_eq!([100.0, 959.0, 960.0, 1920.0, 1e7].map(stride), [1, 1, 2, 4, 128]);
}

#[test]
fn the_paint_has_the_most_frequent_material_first() {
    let mut tile = flat(100.0);
    // every 128th height is drawn, 3 x 3 of them
    let at = |x: usize, z: usize| z * 257 + x;
    tile.colour[at(128, 0)] = 2;
    tile.colour[at(256, 0)] = 2;
    tile.colour[at(0, 128)] = 1;
    tile.colour[at(1, 1)] = 1; // not drawn
    let paint = tile.paint(128, &|_| true, 8);
    assert_eq!((paint.side, &paint.entries[..]), (3, &[0, 2, 1][..]));
    assert_eq!(paint.weights.len(), 3 * 9);
    let weight = |slot: usize, sample: usize| paint.weights[slot * 9 + sample];
    assert_eq!([weight(1, 1), weight(1, 2), weight(0, 1)], [255, 255, 0]);
    assert_eq!([weight(2, 3), weight(0, 0)], [255, 255]);
    for sample in 0..9 {
        let sum: u32 = (0..3).map(|slot| u32::from(weight(slot, sample))).sum();
        assert_eq!(sum, 255);
    }
    // the first can't be drawn, and there is room for one
    let paint = tile.paint(128, &|entry| entry != 0, 1);
    assert_eq!((&paint.entries[..], paint.weights.len()), (&[2][..], 0));
    // with room for two the third is painted as the first
    let paint = tile.paint(128, &|_| true, 2);
    assert_eq!((&paint.entries[..], paint.weights[3]), (&[0, 2][..], 255));
    assert!(tile.paint(128, &|_| false, 8).entries.is_empty());
}

#[test]
fn only_what_is_drawn_from_near_is_left_out() {
    // 3 x 3 squares: the middle row is drawn, and the corner with the lowest coordinates
    let mut near = DrawnSections::new(DVec2::splat(-1500.0), 3, 1000.0);
    assert_eq!(
        (near.low(), near.high()),
        (DVec2::splat(-1500.0), DVec2::splat(1500.0))
    );
    for x in [-1000.0, 0.0, 1000.0] {
        near.mark(DVec2::new(x, 0.0));
    }
    near.mark(DVec2::splat(-1000.0));
    // points outside mark nothing
    near.mark(DVec2::splat(2000.0));
    near.mark(DVec2::new(-2000.0, 0.0));
    near.mark(DVec2::NAN);
    let covers = |low: [f64; 2], high: [f64; 2]| near.covers(low.into(), high.into());
    assert!(covers([-500.0, -500.0], [500.0, 500.0]));
    assert!(covers([-1500.0, -1500.0], [-500.0, -500.0]));
    assert!(!covers([500.0, 500.0], [1500.0, 1500.0]));
    assert!(!covers([500.0, -1500.0], [1500.0, -500.0]));
    // over several squares all of them have to be drawn
    assert!(covers([-1500.0, -500.0], [1500.0, 500.0]));
    assert!(!covers([-1500.0, -1500.0], [1500.0, 500.0]));
    assert!(covers([-1500.0, -1500.0], [-500.0, 500.0]));
    // reaching out of them
    assert!(!covers([-1500.0, -500.0], [2500.0, 500.0]));
    assert!(!covers([-3000.0, -500.0], [-2000.0, 500.0]));
    let none = DrawnSections::new(DVec2::splat(-1500.0), 3, 1000.0);
    assert!(!none.covers(DVec2::splat(-500.0), DVec2::splat(500.0)));
    assert!(!DrawnSections::default().covers(DVec2::ZERO, DVec2::ONE));
}

#[test]
fn the_squares_around_a_place_are_those_of_the_ground() {
    let mut near = DrawnSections::around(DVec3::new(-10.0, 5.0, 2300.0), 2500.0);
    assert_eq!(near.low(), DVec2::new(-4000.0, -1000.0));
    assert_eq!(near.high(), DVec2::new(3000.0, 6000.0));
    near.mark_square((-1, 2));
    assert!(near.covers(DVec2::new(-1000.0, 2000.0), DVec2::new(0.0, 3000.0)));
    assert!(!near.covers(DVec2::new(-1000.0, 2000.0), DVec2::new(1.0, 3000.0)));
    assert!(near.crosses(DVec2::ZERO, DVec2::ONE));
    assert!(!near.crosses(DVec2::splat(6000.0), DVec2::splat(7000.0)));
}

proptest! {
    #[test]
    fn garbage_is_no_tile(bytes in prop::collection::vec(any::<u8>(), 0..200), has_holes: bool) {
        if let Some(tile) = HeightTile::from_bytes(finest(0.0, 0.0), &bytes, has_holes) {
            let mesh = tile.mesh(1, tile.whole(), 1.0, DVec3::ZERO, DVec2::ZERO);
            prop_assert!(mesh.vertices.len() >= 4);
        }
        prop_assert!(HeightsFile::open(Box::new(FileBytes::new(bytes))).is_err());
    }
}
