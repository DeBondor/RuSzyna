// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): editor/editorTerrainStreamer.cpp
//! The folder of a terrain, from which its squares are read as they are needed.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use rsz_core::glam::{DVec2, DVec3};
use rsz_text::{Diagnostics, Files, Location, Severity};

use super::manifest::Manifest;
use super::mesh::Mesh;
use super::pack::{Pack, PackError};
use super::tile::Tile;
use super::{PackKey, TILE, TileKey};
use crate::sources::LargeFiles;
use crate::world::Listing;

/// The folder all of them are in.
const FOLDER: &str = "terrain/";
/// How many squares are kept for those who ask for heights: the ones around a few walkers, about 60 kB each as a rule.
const KEPT: usize = 256;

/// A terrain of heights: its description, and its squares on the disk. Many threads can use it.
pub struct Heightmap {
    name: String,
    manifest: Manifest,
    packs: HashMap<PackKey, Mutex<Pack>>,
    tiles: Vec<TileKey>,
    kept: Mutex<Kept>,
}

/// The squares read last, with those which can't be read.
#[derive(Default)]
struct Kept {
    tiles: HashMap<TileKey, Option<Arc<Tile>>>,
    order: VecDeque<TileKey>,
}

impl Heightmap {
    /// Opens the terrain `terrain/<name>/` a scenery names. What is wrong with its files goes to the diagnostics; a broken
    /// pack is left out. A folder without anything gives a terrain without squares.
    pub fn open(
        files: &dyn Files,
        large: &dyn LargeFiles,
        listing: &dyn Listing,
        name: &str,
        diagnostics: &Diagnostics,
    ) -> Self {
        let folder = format!("{FOLDER}{}/", name.replace('\\', "/").trim_matches('/'));
        let mut names = listing.files(&folder);
        names.sort();
        let mut packs = HashMap::new();
        let mut tiles = Vec::new();
        for file in names {
            let Some(key) = PackKey::from_file_name(&file) else {
                continue;
            };
            let path = format!("{folder}{file}");
            let fault = match Pack::open(large, &path) {
                Ok(pack) if pack.key() == key => {
                    tiles.extend(pack.tiles());
                    packs.insert(key, Mutex::new(pack));
                    continue;
                }
                Ok(_) => "it isn't the pack its name says".to_owned(),
                Err(error) => error.to_string(),
            };
            diagnostics.report(Severity::Error, Location::new(path, 0), fault);
        }
        tiles.sort_unstable();
        if tiles.is_empty() {
            let at = Location::new(folder.as_str(), 0);
            diagnostics.report(
                Severity::Warning,
                at,
                "there is no ground in the folder of the terrain",
            );
        }
        Self {
            name: name.to_owned(),
            manifest: Manifest::read(files, &folder, diagnostics),
            packs,
            tiles,
            kept: Mutex::default(),
        }
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its description.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The squares there are, in order.
    pub fn tiles(&self) -> &[TileKey] {
        &self.tiles
    }

    /// The squares nearer to the point (x, z) than the distance, the nearest first.
    pub fn tiles_near(&self, point: DVec2, distance: f64) -> Vec<TileKey> {
        let away = |key: &TileKey| {
            let corner = key.corner();
            (point.clamp(corner, corner + DVec2::splat(TILE)) - point).length()
        };
        let tiles = self.tiles.iter().map(|key| (away(key), *key));
        let mut near: Vec<_> = tiles.filter(|(away, _)| *away < distance).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter().map(|(_, key)| key).collect()
    }

    /// Reads a square from the disk.
    pub fn read(&self, key: TileKey) -> Result<Tile, PackError> {
        let pack = self.packs.get(&key.pack()).ok_or(PackError::Missing)?;
        pack.lock().unwrap_or_else(PoisonError::into_inner).read(key)
    }

    /// The square, from the disk or from those read last. `None` if there is none, or it is broken.
    pub fn tile(&self, key: TileKey) -> Option<Arc<Tile>> {
        let lock = || self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = lock().tiles.get(&key) {
            return known.clone();
        }
        // without the lock, for the others go on meanwhile
        let tile = self.read(key).ok().map(Arc::new);
        let mut kept = lock();
        if kept.tiles.insert(key, tile.clone()).is_none() {
            kept.order.push_back(key);
        }
        if kept.order.len() > KEPT
            && let Some(oldest) = kept.order.pop_front()
        {
            kept.tiles.remove(&oldest);
        }
        tile
    }

    /// The height of the ground at the point (x, z), as drawn at the finest level. `None` where there is no ground, or a hole.
    pub fn height(&self, point: DVec2) -> Option<f64> {
        self.tile(TileKey::at(point))?.height(point)
    }

    /// The material at the point, for the sound of steps.
    pub fn material(&self, point: DVec2) -> Option<&str> {
        let layer = self.tile(TileKey::at(point))?.layer_at(point);
        let layers = &self.manifest.layers;
        let layer = layers.get(usize::from(layer)).or(layers.first())?;
        Some(&layer.material)
    }

    /// The triangles of the ground in the box (x, z), for walking on: at the finest level, facing up.
    pub fn triangles(&self, low: DVec2, high: DVec2) -> Vec<[DVec3; 3]> {
        let near = |key: &&TileKey| {
            let corner = key.corner();
            corner.cmplt(high).all() && (corner + DVec2::splat(TILE)).cmpgt(low).all()
        };
        let tiles = self.tiles.iter().filter(near).filter_map(|key| self.tile(*key));
        tiles.flat_map(|tile| tile.triangles(low, high)).collect()
    }

    /// The mesh of a square with every `stride`-th point, lit along its edges as its neighbours are. See
    /// [`wanted_stride`](super::wanted_stride).
    pub fn mesh(&self, tile: &Tile, stride: usize) -> Mesh {
        tile.mesh(stride, &|place| {
            let neighbour = self.tile(TileKey::at(place))?;
            Some(neighbour.height_of_grid(place))
        })
    }
}

#[cfg(test)]
mod tests {
    use rsz_text::MemoryFiles;

    use super::super::pack::tests::write;
    use super::*;
    use crate::world::FileState;

    struct Folder(Vec<&'static str>);

    impl Listing for Folder {
        fn folders(&self, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn files(&self, folder: &str) -> Vec<String> {
            assert_eq!(folder, "terrain/hill/");
            self.0.iter().map(ToString::to_string).collect()
        }
        fn state(&self, _: &str) -> Option<FileState> {
            None
        }
    }

    #[test]
    fn a_folder_gives_its_squares_as_they_are_asked_for() {
        let (west, east) = (TileKey { x: -1, z: 0 }, TileKey { x: 0, z: 0 });
        let mut files = MemoryFiles::default();
        let mut slope = Tile::flat(east, 5.0, 3.0);
        slope.layers = vec![1];
        for (index, height) in slope.heights.iter_mut().enumerate() {
            *height = 3.0 + (index % 51) as f32;
        }
        files.insert("terrain/hill/0_0.tch", write(east.pack(), &[slope], true));
        files.insert(
            "terrain/hill/-1_0.tch",
            write(west.pack(), &[Tile::flat(west, 2.0, 1.0)], false),
        );
        files.insert("terrain/hill/5_5.tch", write(east.pack(), &[], false));
        files.insert("terrain/hill/6_6.tch", "nothing");
        files.insert("terrain/hill/terrain.yaml", "layers: [grass, sand]");
        let listing = Folder(vec!["6_6.tch", "0_0.tch", "-1_0.tch", "5_5.tch", "terrain.yaml"]);
        let diagnostics = Diagnostics::default();
        let map = Heightmap::open(&files, &files, &listing, "hill", &diagnostics);
        assert_eq!(map.tiles(), [west, east]);
        let faults: Vec<_> = diagnostics.list().iter().map(ToString::to_string).collect();
        assert_eq!(
            faults,
            [
                "terrain/hill/5_5.tch: error: it isn't the pack its name says",
                "terrain/hill/6_6.tch: error: it isn't a pack of terrain"
            ]
        );
        assert_eq!(map.height(DVec2::new(-10.0, 10.0)), Some(1.0));
        assert_eq!(map.height(DVec2::new(52.5, 10.0)), Some(13.5));
        assert_eq!(map.height(DVec2::new(10.0, -10.0)), None);
        assert_eq!(map.material(DVec2::new(10.0, 10.0)), Some("sand"));
        assert_eq!(map.material(DVec2::new(-10.0, 10.0)), Some("grass"));
        assert_eq!(map.tiles_near(DVec2::new(100.0, 10.0), 50.0), [east]);
        assert_eq!(map.tiles_near(DVec2::new(100.0, 10.0), 150.0), [east, west]);
        // both squares along the border between them: two cells of 5 m and five of 2 m
        let triangles = map.triangles(DVec2::new(-1.0, 0.0), DVec2::new(1.0, 10.0));
        assert_eq!(triangles.len(), 2 * 2 + 5 * 2);
        // the light at the border knows the other square
        let tile = map.tile(east).unwrap();
        let mesh = map.mesh(&tile, 1);
        let alone = tile.mesh(1, &|_| None);
        assert_ne!(mesh.vertices[51].normal, alone.vertices[51].normal);
        assert_eq!(mesh.vertices[52].normal, alone.vertices[52].normal);
        assert_eq!(mesh.indices, alone.indices);
    }
}
