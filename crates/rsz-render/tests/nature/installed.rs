// SPDX-License-Identifier: MPL-2.0
//! The terrains of heights of the installation in `RSZ_MASZYNA_DIR`, and its old ground.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use glam::{DVec2, DVec3};
use rsz_render::frame::Fog;
use rsz_render::nature::*;
use rsz_render::*;
use rsz_scenery::heightmap::{Heightmap, TILE, Tile};
use rsz_text::Diagnostics;
use rsz_vfs::{Layer, LayerSource, Vfs};

use crate::common::*;
use crate::installation::Loader;

fn ground_of(map: &Heightmap, tile: &Tile, layers: &[GroundLayer]) -> Result<Ground, BadGround> {
    let (corner, step) = (tile.key.corner(), tile.spacing());
    let beyond = |x: i64, z: i64| map.height(corner + DVec2::new(x as f64, z as f64) * step);
    let mut ground = Ground::new(TILE, tile.cells, &tile.heights, &beyond)?;
    let layers: Vec<GroundLayer> = tile
        .layers
        .iter()
        .filter_map(|&number| layers.get(usize::from(number)).copied())
        .collect();
    ground = match &tile.paint {
        Some(paint) => ground.painted(layers, paint.side, &paint.weights)?,
        None => ground.covered(layers[0]),
    };
    if let Some(holes) = &tile.holes {
        ground = ground.cut(holes.side, &holes.mask)?;
    }
    if let Some(grass) = &tile.grass {
        ground = ground.grown(grass.kinds.clone(), grass.side, &grass.density)?;
    }
    Ok(ground)
}

/// The kinds of a terrain as the renderer takes them.
fn kind_of(kind: &rsz_scenery::heightmap::GrassKind) -> GrassKind {
    use rsz_scenery::heightmap::Plant as P;
    GrassKind {
        base: kind.base.into(),
        tip: kind.tip.into(),
        dry: kind.dry.into(),
        height: kind.height,
        variation: kind.variation,
        width: kind.width,
        density: kind.density,
        bend: kind.bend,
        seasonal: kind.seasonal,
        plant: match kind.plant {
            P::Blade => Plant::Blade,
            P::Cereal => Plant::Cereal,
            P::Awned => Plant::Awned,
            P::Panicle => Plant::Panicle,
            P::Rape => Plant::Rape,
            P::Stubble => Plant::Stubble,
            P::Straw => Plant::Straw,
        },
        head: kind.head.into(),
        head_length: kind.head_length,
        head_width: kind.head_width,
        head_droop: kind.head_droop,
        awns: kind.awns,
        translucency: kind.translucency,
        sheen: kind.sheen,
        reach: kind.reach,
        ground: None,
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn installed_terrains_are_drawn() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        println!("RSZ_MASZYNA_DIR isn't set, nothing is checked");
        return;
    };
    let Some(mut stage) = Stage::new((1280, 720), Settings::of(Quality::High)) else {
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
    let mut loader = Loader::new(&game);
    for name in names {
        let map = Heightmap::open(&files, &files, &files, &name, &Diagnostics::default());
        let start = Instant::now();
        let layers: Vec<GroundLayer> = map
            .manifest()
            .layers
            .iter()
            .map(|layer| GroundLayer {
                material: loader
                    .material(&mut stage.renderer.resources, "textures/", &layer.material)
                    .unwrap_or_else(|| stage.colour([110, 110, 110, 255])),
                size: layer.size.unwrap_or(8.0),
                rotation: layer.rotation,
            })
            .collect();
        // around the square nearest to the middle of all: that of a line with curves can lie far beside it
        let keys = map.tiles();
        let mean = keys.iter().map(|key| key.corner()).sum::<DVec2>() / keys.len().max(1) as f64;
        let away = |corner: DVec2| corner.distance_squared(mean);
        let middle = keys
            .iter()
            .map(|key| key.corner())
            .min_by(|a, b| away(*a).total_cmp(&away(*b)))
            .unwrap_or_else(|| panic!("{name} has no squares"));
        let near = map.tiles_near(middle, 2000.0);
        let (mut tiles, mut grown, mut bytes) = (Vec::new(), 0, 0);
        for key in &near {
            let tile = map.read(*key).expect("a sound square");
            let ground =
                ground_of(&map, &tile, &layers).unwrap_or_else(|error| panic!("{name} {key:?}: {error}"));
            grown += usize::from(tile.grass.is_some());
            bytes += tile.heights.len() * 4;
            tiles.push(GroundTile {
                id: (key.x as u32 as u64) << 32 | u64::from(key.z as u32),
                version: 1,
                corner: key.corner(),
                size: TILE,
                ground: Arc::new(ground),
            });
        }
        let made = start.elapsed();
        let kinds: Vec<GrassKind> = map.manifest().grass.iter().map(kind_of).collect();
        // a place with a square of ground under it, and with grass if there is any
        let first = near
            .iter()
            .find(|key| map.tile(**key).is_some_and(|tile| tile.grass.is_some()))
            .or(near.first())
            .expect("a terrain has squares");
        let stand = first.corner() + TILE * 0.5;
        let height = map.height(stand).unwrap_or(0.0);
        for (view, up, ahead) in [("standing", 1.7, 20.0), ("from above", 90.0, 260.0)] {
            let place = DVec3::new(stand.x, height + up, stand.y);
            let frame = Frame {
                camera: Camera::looking_at(place, place + DVec3::new(ahead * 0.5, -up * 0.8, ahead)),
                sky: noon(),
                fog: Fog {
                    visibility: 12_000.0,
                    level: height,
                    ..Fog::default()
                },
                nature: NatureInput {
                    tiles: &tiles,
                    kinds: &kinds,
                    ..NatureInput::default()
                },
                ..Frame::default()
            };
            stage.draw(&Frame { cut: true, ..frame });
            for _ in 0..12 {
                loader.serve(&mut stage.renderer.resources);
                stage.draw(&frame);
            }
            let bare = Frame {
                nature: NatureInput::default(),
                ..frame
            };
            let picture = stage.read();
            picture.save(&format!("installed {name} {view}"));
            let nothing = stage.shoot(&bare);
            let changed = picture.changed(&nothing, 8);
            assert!(changed > 1280 * 720 / 3, "{name} {view}: {changed} pixels");
        }
        println!(
            "{name}: {} of {} squares within 2 km, {grown} with grass of {} kinds, {} materials; made in {made:.2?}, {:.1} MB of heights",
            tiles.len(),
            keys.len(),
            kinds.len(),
            layers.len(),
            bytes as f64 / 1e6,
        );
    }
    println!("without a file: {:?}", loader.missing);
}
