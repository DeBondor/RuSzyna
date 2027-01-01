// SPDX-License-Identifier: MPL-2.0
use std::io::Cursor;

use rsz_text::{Diagnostics, FileBytes, MemoryFiles};

use super::cache::Maps;
use super::*;
use crate::CELL;
use crate::heightmap::{Heightmap, Tile, TileKey, write_pack};
use crate::heights::{Surface, write_heights};
use crate::world::{FileState, Listing};

/// The ground of the tests begins at a corner of the coarsest tiles.
const CORNER: f64 = 65_536.0;

/// A square of ground of so many metres, 100 m high, with a hill of 40 m in every other kilometre along x, as a file of heights.
fn heights(side: f64) -> HeightsFile {
    let count = (side / CELL) as usize;
    let mut surfaces = Vec::new();
    for column in 0..count {
        let top = if column % 2 == 0 { 140.0 } else { 100.0 };
        let (wide, long) = (CELL as f32, side as f32);
        let half = wide / 2.0;
        let mut corners = Vec::new();
        for [x0, y0, x1, y1] in [[0.0, 100.0, half, top], [half, top, wide, 100.0]] {
            corners.extend([[x0, y0, 0.0], [x1, y1, 0.0], [x1, y1, long]]);
            corners.extend([[x0, y0, 0.0], [x1, y1, long], [x0, y0, long]]);
        }
        surfaces.push(Surface {
            material: (column % 3) as u32,
            origin: DVec3::new(CORNER + column as f64 * CELL, 0.0, CORNER),
            corners,
        });
    }
    let mut file = Cursor::new(Vec::new());
    let materials = ["grass", "sand", ""].map(str::to_owned).to_vec();
    write_heights(&mut file, &surfaces, None, materials).unwrap();
    HeightsFile::open(Box::new(FileBytes::new(file.into_inner()))).unwrap()
}

fn far(side: f64) -> FarTerrain {
    FarTerrain::new(Arc::new(heights(side)))
}

fn at(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(CORNER + x, y, CORNER + z)
}

const ALL: &dyn Fn(DVec3, f64) -> bool = &|_, _| true;

/// Walks and makes until nothing more is wanted. Gives the last walk and how many tiles were made.
fn settle(far: &mut FarTerrain, camera: DVec3, near: &DrawnSections) -> (Walk, usize) {
    let mut made = 0;
    for _ in 0..100 {
        let walk = far.walk(camera, near, ALL);
        let tasks = far.plan(&walk, 64);
        if tasks.is_empty() {
            return (walk, made);
        }
        for task in tasks {
            assert!(far.take(&task.run(&|_| true)));
            made += 1;
        }
    }
    panic!("it never settles");
}

fn bounds(far: &FarTerrain, piece: &PieceId) -> PieceBounds {
    far.made(piece.tile).expect("only what is made is drawn").pieces[piece.number]
}

/// How many of the pieces drawn lie over a point.
fn over(far: &FarTerrain, walk: &Walk, point: DVec2) -> usize {
    let is_over = |piece: &&PieceId| {
        let PieceBounds { low, high, .. } = bounds(far, piece);
        point.cmpge(low).all() && point.cmplt(high).all()
    };
    walk.pieces.iter().filter(is_over).count()
}

#[test]
fn every_place_is_drawn_once_and_the_near_ground_left_out() {
    let mut far = far(20_000.0);
    let camera = at(5_300.0, 150.0, 5_300.0);
    // the squares within 2 km are drawn from near, but for one which isn't read yet
    let mut near = DrawnSections::around(camera, 2_000.0);
    let own = (camera.x / CELL).floor() as i32;
    for x in own - 2..=own + 2 {
        for z in own - 2..=own + 2 {
            if (x, z) != (own + 1, own) {
                near.mark_square((x, z));
            }
        }
    }
    let (walk, _) = settle(&mut far, camera, &near);
    let mut left_out = 0;
    for x in (0..20_000).step_by(170) {
        for z in (0..20_000).step_by(170) {
            let point = DVec2::new(CORNER + f64::from(x) + 3.0, CORNER + f64::from(z) + 3.0);
            let is_near = near.covers(point, point + DVec2::ONE);
            left_out += usize::from(is_near);
            assert_eq!(over(&far, &walk, point), usize::from(!is_near), "{x} {z}");
        }
    }
    assert!(left_out > 500);
}

#[test]
fn it_is_coarser_the_farther_it_is() {
    let mut far = far(40_000.0);
    let camera = at(100.0, 110.0, 100.0);
    let (walk, _) = settle(&mut far, camera, &DrawnSections::default());
    let mut levels = std::collections::BTreeSet::new();
    for piece in &walk.pieces {
        let level = piece.tile.level();
        levels.insert(level);
        let distance = far.distance(piece.tile, camera).unwrap();
        assert!(level == FINEST_LEVEL || distance >= SPLIT * side_of(level));
        let parent = piece.tile.parent().unwrap();
        assert!(far.distance(parent, camera).unwrap() < SPLIT * side_of(level - 1));
        let made = far.made(piece.tile).unwrap();
        assert_eq!(
            made.stride,
            draw_stride(made.cells, made.spacing, distance, DETAIL)
        );
    }
    assert!(levels.len() >= 4, "{levels:?}");
}

#[test]
fn a_tile_stands_in_until_its_quarters_are_made() {
    let mut far = far(20_000.0);
    let none = DrawnSections::default();
    let (above, _) = settle(&mut far, at(10_000.0, 300_000.0, 10_000.0), &none);
    let root = above.pieces[0].tile;
    assert_eq!((above.pieces.len(), root.level()), (1, COARSEST_LEVEL));
    // the camera comes down: the coarse tile is drawn, and its quarters are asked for, the nearest first
    let camera = at(30_000.0, 100.0, 30_000.0);
    let walk = far.walk(camera, &none, ALL);
    assert_eq!(walk.pieces, above.pieces);
    let tasks = far.plan(&walk, 64);
    assert!(tasks.iter().any(|task| task.tile().parent() == Some(root)));
    let distances: Vec<f64> = tasks
        .iter()
        .map(|task| far.distance(task.tile(), camera).unwrap())
        .collect();
    assert!(distances.is_sorted(), "{distances:?}");
    // nobody asks twice for what is being made
    let again = far.walk(camera, &none, ALL);
    assert!(far.plan(&again, 64).is_empty());
    // one which won't be made after all is asked for again
    let given_up = tasks[0].tile();
    far.give_up(given_up);
    let asked: Vec<TileId> = far.plan(&again, 64).iter().map(FarTask::tile).collect();
    assert_eq!(asked, [given_up]);
    for task in &tasks {
        far.take(&task.run(&|_| true));
    }
    let (walk, _) = settle(&mut far, camera, &none);
    assert!(!walk.pieces.iter().any(|piece| piece.tile == root));
}

#[test]
fn the_quarters_stand_in_until_their_tile_is_made() {
    let mut far = far(20_000.0);
    let (none, camera) = (DrawnSections::default(), at(10_000.0, 150.0, 10_000.0));
    // nobody makes a tile with near ground in it: there are its quarters from the beginning
    let mut near = DrawnSections::around(camera, 2_000.0);
    near.mark_square(((camera.x / CELL).floor() as i32, (camera.z / CELL).floor() as i32));
    settle(&mut far, camera, &near);
    // the camera goes up so far that only the coarsest tiles are wanted, which nobody has made
    let above = at(10_000.0, 300_000.0, 10_000.0);
    let walk = far.walk(above, &none, ALL);
    assert!(
        walk.pieces
            .iter()
            .all(|piece| piece.tile.level() > COARSEST_LEVEL)
    );
    let wanted: Vec<TileId> = walk.requests.iter().map(|request| request.tile).collect();
    assert!(wanted.iter().all(|tile| tile.level() == COARSEST_LEVEL));
    // the land touches the edges of its neighbours too, which are made and have nothing to draw
    let around_camera = |tile: &TileId| {
        let low = corner_of(*tile);
        let high = low + DVec2::splat(side_of(tile.level()));
        let place = DVec2::new(camera.x, camera.z);
        place.cmpge(low).all() && place.cmplt(high).all()
    };
    assert!(
        wanted
            .iter()
            .any(|tile| around_camera(tile) && far.made(*tile).is_none())
    );
    for x in (0..20_000).step_by(700) {
        for z in (0..20_000).step_by(700) {
            let point = DVec2::new(CORNER + f64::from(x) + 3.0, CORNER + f64::from(z) + 3.0);
            let count = over(&far, &walk, point);
            // what was near ground may be missing
            let is_near = near.covers(point, point + DVec2::ONE);
            assert!(count == 1 || is_near && count == 0, "{x} {z}: {count}");
        }
    }
    let (walk, _) = settle(&mut far, above, &none);
    assert!(!walk.pieces.is_empty());
    assert!(walk.pieces.iter().all(|piece| wanted.contains(&piece.tile)));
}

#[test]
fn a_task_is_given_no_more_often_than_asked_and_the_views_of_a_picture_share_them() {
    let mut far = far(20_000.0);
    let none = DrawnSections::default();
    let mut walk = far.walk(at(0.0, 100.0, 0.0), &none, ALL);
    assert_eq!(far.plan(&walk, 3).len(), 3);
    let other = far.walk(at(19_000.0, 100.0, 19_000.0), &none, ALL);
    walk.join(&other);
    let tiles: Vec<TileId> = far.plan(&walk, 1000).iter().map(FarTask::tile).collect();
    let mut single = tiles.clone();
    single.sort_unstable();
    single.dedup();
    assert_eq!(single.len(), tiles.len());
    assert!(
        other
            .requests
            .iter()
            .all(|request| far.tiles[&request.tile].is_made_now)
    );
}

#[test]
fn what_is_out_of_sight_is_not_drawn_but_stays_wanted() {
    let mut far = far(10_000.0);
    let none = DrawnSections::default();
    let camera = at(5_000.0, 120.0, 5_000.0);
    let (all, _) = settle(&mut far, camera, &none);
    let ahead = far.walk(camera, &none, &|centre, radius| centre.z + radius > camera.z);
    assert!(!ahead.pieces.is_empty() && ahead.pieces.len() < all.pieces.len());
    assert_eq!(ahead.requests, all.requests);
}

#[test]
fn the_stride_stays_at_its_border() {
    let mut far = far(3_000.0);
    let none = DrawnSections::default();
    // 960 m from a tile a stride of 2 begins, for its spacing is 4 m
    let camera = |distance: f64| at(-distance, 100.0, 500.0);
    settle(&mut far, camera(950.0), &none);
    let first = finest_at(0.0, 0.0);
    let stride = |far: &FarTerrain| far.made(first).unwrap().stride;
    assert_eq!(stride(&far), 1);
    settle(&mut far, camera(1_000.0), &none);
    assert_eq!(stride(&far), 1);
    settle(&mut far, camera(1_200.0), &none);
    assert_eq!(stride(&far), 2);
    settle(&mut far, camera(950.0), &none);
    assert_eq!(stride(&far), 2);
    settle(&mut far, camera(800.0), &none);
    assert_eq!(stride(&far), 1);
}

fn finest_at(x: f64, z: f64) -> TileId {
    let place = crate::planet::Position::from_metres(at(x + 1.0, 0.0, z + 1.0));
    TileId::on_plane(place, FINEST_LEVEL).unwrap()
}

#[test]
fn tiles_nobody_asks_for_are_let_go_after_a_while() {
    let mut far = far(3_000.0);
    let none = DrawnSections::default();
    let (_, made) = settle(&mut far, at(0.0, 100.0, 0.0), &none);
    let nothing = Walk::default();
    for _ in 0..KEPT_PICTURES {
        far.plan(&nothing, 0);
    }
    assert_eq!(far.let_go(), []);
    far.plan(&nothing, 0);
    assert_eq!(far.let_go().len(), made);
    assert!(far.tiles.is_empty());
    // what comes too late is nobody's
    let task = FarTask::new(Arc::clone(far.heights()), finest_at(0.0, 0.0), 0.0);
    assert!(!far.take(&task.run(&|_| true)));
}

#[test]
fn a_tile_has_its_pieces_its_paint_and_the_materials_which_can_be_drawn() {
    let far = far(3_000.0);
    let first = finest_at(0.0, 0.0);
    let task = FarTask::new(Arc::clone(far.heights()), first, 0.0);
    let made = task.run(&|_| true);
    assert_eq!((made.stride, made.cells, made.spacing), (1, 256, 4.0));
    assert!(made.fault.is_none());
    // CORNER is 536 m into a square of a kilometre, so a line of them crosses the tile both ways, 464 m in
    assert_eq!(made.pieces.len(), 4);
    let low = DVec2::splat(CORNER);
    assert_eq!((made.pieces[0].low, made.pieces[0].high), (low, low + 464.0));
    assert_eq!(made.pieces[3].high, low + 1024.0);
    for piece in &made.pieces {
        assert!((piece.centre().y - 119.0).abs() < 2.0, "{}", piece.centre());
        assert!(piece.radius() < 800.0);
    }
    // four pieces of 116 or 140 cells a side, with a skirt along each of their edges
    assert_eq!(made.triangles(), (256 * 256 + 4 * 512) * 2);
    assert!(made.bytes() > made.triangles() * 12);
    assert_eq!(made.materials, ["grass", "sand"]);
    assert_eq!((made.paint_side, made.weights.len()), (257, 2 * 257 * 257));
    // the first point of the ground is sand's at the edge the kilometres share, or that of the grass
    let sand = made
        .weights
        .iter()
        .skip(257 * 257)
        .filter(|weight| **weight == 255);
    assert!((6 * 257..=7 * 257).contains(&sand.count()));
    let only = task.run(&|name| name == "sand");
    assert_eq!((only.materials.len(), only.weights.len()), (1, 0));
    let nothing = task.run(&|_| false);
    assert!(nothing.materials.is_empty() && nothing.pieces.is_empty());
}

#[test]
fn a_broken_tile_is_not_asked_for_again_and_its_meshes_are_let_go() {
    let mut far = far(3_000.0);
    let none = DrawnSections::default();
    let camera = at(0.0, 100.0, 0.0);
    settle(&mut far, camera, &none);
    let first = finest_at(0.0, 0.0);
    let task = FarTask::new(Arc::clone(far.heights()), first, 0.0);
    let mut broken = task.run(&|_| true);
    broken.fault = Some(crate::cache::CacheError::Damaged("a tile of it"));
    assert!(!far.take(&broken));
    let walk = far.walk(camera, &none, ALL);
    assert!(!walk.pieces.iter().any(|piece| piece.tile == first));
    assert!(far.plan(&walk, 64).is_empty());
    for _ in 0..=KEPT_PICTURES {
        far.plan(&Walk::default(), 0);
    }
    assert!(far.let_go().contains(&first));
}

struct Folder;

impl Listing for Folder {
    fn folders(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn files(&self, _: &str) -> Vec<String> {
        vec!["0_0.tch".into(), "terrain.yaml".into()]
    }
    fn state(&self, _: &str) -> Option<FileState> {
        None
    }
}

#[test]
fn several_terrains_of_heights_are_one_and_the_first_comes_first() {
    let (both, second) = (TileKey { x: 0, z: 0 }, TileKey { x: 1, z: 0 });
    let square = |key, height, layer| {
        let mut square = Tile::flat(key, 5.0, height);
        square.layers = vec![layer];
        square
    };
    let mut files = MemoryFiles::default();
    files.insert(
        "terrain/a/0_0.tch",
        write_pack(both.pack(), &[square(both, 1.0, 1)], false),
    );
    files.insert("terrain/a/terrain.yaml", "layers: [grass, sand]");
    // a layer the terrain doesn't have is its first
    let tiles = [square(both, 2.0, 0), square(second, 3.0, 7)];
    files.insert("terrain/b/0_0.tch", write_pack(both.pack(), &tiles, false));
    files.insert("terrain/b/terrain.yaml", "layers: [rock]");
    let faults = Diagnostics::default();
    let open = |name: &str| Heightmap::open(&files, &files, &Folder, name, &faults);
    let maps = Maps::new(vec![open("a"), open("b")]);
    assert_eq!(faults.list(), []);
    assert_eq!(maps.squares, [both, second]);
    assert_eq!(maps.layers, ["grass", "sand", "rock"]);
    let read = |key| {
        let tile = maps.read(key).unwrap();
        (tile.heights[0], tile.layers.clone())
    };
    assert_eq!(read(both), (1.0, vec![1]));
    assert_eq!(read(second), (3.0, vec![2]));
    assert!(maps.read(TileKey { x: 2, z: 0 }).is_none());
}
