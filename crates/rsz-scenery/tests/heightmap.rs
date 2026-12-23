// SPDX-License-Identifier: MPL-2.0
//! Reads the terrains of heights of an installation:
//! `cargo test --release -p rsz-scenery --test heightmap -- --ignored --nocapture --test-threads 1`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rayon::prelude::*;
use rsz_core::glam::DVec2;
use rsz_scenery::heightmap::{Heightmap, max_stride};
use rsz_text::Diagnostics;
use rsz_vfs::{Layer, LayerSource, Vfs};

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_installed_terrain() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let layer = Layer::scan(LayerSource::installation(&game)).expect("the installation can be read");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts");
    let names: Vec<String> = files
        .folders_in("terrain")
        .into_iter()
        .flatten()
        .map(|folder| folder.file_name().to_owned())
        .collect();
    for name in names {
        let diagnostics = Diagnostics::default();
        let start = Instant::now();
        let map = Heightmap::open(&files, &files, &files, &name, &diagnostics);
        let opened = start.elapsed().as_secs_f64();
        assert_eq!(diagnostics.list(), [], "{name}");
        let start = Instant::now();
        // the packs are read by one at a time each, whoever asks
        let tiles: Vec<_> = map
            .tiles()
            .par_iter()
            .map(|key| {
                map.read(*key)
                    .unwrap_or_else(|error| panic!("{name} {key:?}: {error}"))
            })
            .collect();
        let read = start.elapsed().as_secs_f64();
        let start = Instant::now();
        let of_stride = |stride: usize| -> usize {
            let meshes = tiles.par_iter().map(|tile| tile.mesh(stride, &|_| None));
            meshes.map(|mesh| mesh.indices.len() / 3).sum()
        };
        let (finest, coarse) = (of_stride(1), of_stride(8));
        let drawn = start.elapsed().as_secs_f64();
        let count = |pick: &dyn Fn(&rsz_scenery::heightmap::Tile) -> bool| {
            tiles.iter().filter(|tile| pick(tile)).count()
        };
        println!(
            "{name}: {} squares of {} packs, opened in {opened:.3} s, read in {read:.2} s; {} painted, {} with holes, {} with grass; {finest} triangles at the finest level, {coarse} at every 8th point, both in {drawn:.2} s",
            tiles.len(),
            files
                .files_in(&format!("terrain/{name}"))
                .into_iter()
                .flatten()
                .count()
                - 1,
            count(&|tile| tile.paint.is_some()),
            count(&|tile| tile.holes.is_some()),
            count(&|tile| tile.grass.is_some()),
        );
        // the weights at a place add up to 255, the materials are in the palette, and the edges are those of the neighbours
        let (mut apart, mut shared, mut wide) = (0.0_f64, 0, 0);
        for tile in &tiles {
            assert!(max_stride(tile.cells) >= 16);
            for layer in &tile.layers {
                assert!(usize::from(*layer) < map.manifest().layers.len());
            }
            if let Some(paint) = &tile.paint {
                let plane = paint.side * paint.side;
                for sample in (0..plane).step_by(97) {
                    let weights = tile.layers.iter().enumerate();
                    let sum: u32 = weights
                        .map(|(slot, _)| u32::from(paint.weights[slot * plane + sample]))
                        .sum();
                    assert_eq!(sum, 255);
                }
            }
            let edge = tile.key.corner() + DVec2::new(250.0, 125.0);
            let (own, other) = (
                tile.height_of_grid(edge),
                map.height(edge + DVec2::new(1e-9, 0.0)),
            );
            if let Some(other) = other {
                shared += 1;
                apart = apart.max((own - other).abs());
                wide += usize::from((own - other).abs() > 0.02);
            }
        }
        println!(
            "  {shared} pairs of neighbours, their heights at the middle of the edge at most {apart:.3} m apart, more than 2 cm in {wide} pairs"
        );
        // somebody walks through it
        let start = Instant::now();
        let first = map.tiles()[map.tiles().len() / 2].corner();
        let steps = 100_000;
        let ground = (0..steps).filter(|step| {
            let point = first + DVec2::new(f64::from(*step) * 0.01, f64::from(step % 100));
            map.height(point).is_some()
        });
        let ground = ground.count();
        println!(
            "  {steps} heights in {:.1} ms, {ground} of them on the ground",
            start.elapsed().as_secs_f64() * 1e3
        );
    }
}
