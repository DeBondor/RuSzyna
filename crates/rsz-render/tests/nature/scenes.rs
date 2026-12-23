// SPDX-License-Identifier: MPL-2.0
//! Land made in code: hills with three materials painted over them, a track, meadows and a field.

use std::sync::Arc;

use glam::{DVec2, DVec3, Vec2, Vec3};
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::mesh::MeshVertex;
use rsz_render::nature::{GrassKind, Ground, GroundLayer, GroundTile, Plant, Strip};
use rsz_render::*;

use crate::common::*;

/// The side of a square, metres.
pub const SIDE: f64 = 250.0;

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut state = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ seed;
    state = (state ^ state >> 15).wrapping_mul(0x2c1b_3c6d);
    state = (state ^ state >> 12).wrapping_mul(0x297a_2d39);
    (state >> 8) as f32 / 16_777_216.0
}

/// Smooth noise, 0 to 1, which repeats after `period` cells.
pub fn noise(x: f64, y: f64, period: i32, seed: u32) -> f32 {
    let (cx, cy) = (x.floor(), y.floor());
    let ease = |t: f64| (t * t * (3.0 - 2.0 * t)) as f32;
    let (tx, ty) = (ease(x - cx), ease(y - cy));
    let at = |dx: i32, dy: i32| {
        hash(
            (cx as i32 + dx).rem_euclid(period),
            (cy as i32 + dy).rem_euclid(period),
            seed,
        )
    };
    let row = |dy: i32| at(0, dy) * (1.0 - tx) + at(1, dy) * tx;
    row(0) * (1.0 - ty) + row(1) * ty
}

fn rough(x: f64, y: f64, period: i32, seed: u32) -> f32 {
    noise(x, y, period, seed) * 0.5
        + noise(x * 2.0, y * 2.0, period * 2, seed + 1) * 0.3
        + noise(x * 5.0, y * 5.0, period * 5, seed + 2) * 0.2
}

/// Ground of two colours mixed by noise.
fn soil(low: [f32; 3], high: [f32; 3], seed: u32, grain: f64) -> PreparedTexture {
    const TEXELS: u32 = 256;
    let texels = (0..TEXELS * TEXELS)
        .flat_map(|index| {
            let (x, y) = (f64::from(index % TEXELS), f64::from(index / TEXELS));
            let mix = rough(x * grain, y * grain, (256.0 * grain) as i32, seed);
            let own = 0.9 + 0.2 * hash(x as i32, y as i32, seed + 9);
            let channel =
                |at: usize| ((low[at] + (high[at] - low[at]) * mix) * own * 255.0).clamp(0.0, 255.0) as u8;
            [channel(0), channel(1), channel(2), 255]
        })
        .collect();
    PreparedTexture::of_rgba(TEXELS, TEXELS, texels).expect("a texture")
}

/// Bumps of the same noise as normals.
fn bumps(seed: u32, grain: f64, strength: f32) -> PreparedTexture {
    const TEXELS: u32 = 256;
    let height = |x: f64, y: f64| rough(x * grain, y * grain, (256.0 * grain) as i32, seed);
    let texels = (0..TEXELS * TEXELS)
        .flat_map(|index| {
            let (x, y) = (f64::from(index % TEXELS), f64::from(index / TEXELS));
            let slope = Vec2::new(
                height(x + 1.0, y) - height(x - 1.0, y),
                height(x, y + 1.0) - height(x, y - 1.0),
            ) * strength;
            let normal = Vec3::new(-slope.x, -slope.y, 1.0).normalize();
            let byte = |value: f32| ((value * 0.5 + 0.5) * 255.0) as u8;
            [byte(normal.x), byte(normal.y), 128, 20]
        })
        .collect();
    PreparedTexture::of_rgba(TEXELS, TEXELS, texels).expect("a texture")
}

/// Turf, earth, gravel.
pub fn materials(stage: &mut Stage) -> [MaterialId; 3] {
    let kinds = [
        ("turf", [0.17, 0.22, 0.09], [0.36, 0.42, 0.17], 11, 0.125),
        ("earth", [0.24, 0.17, 0.11], [0.47, 0.36, 0.25], 23, 0.0625),
        ("gravel", [0.25, 0.24, 0.23], [0.62, 0.60, 0.57], 37, 0.25),
    ];
    kinds.map(|(name, low, high, seed, grain)| {
        let resources = &mut stage.renderer.resources;
        let colour = resources.texture(name, Role::Diffuse);
        resources.supply_texture(colour, soil(low, high, seed, grain));
        let normal = resources.texture(&format!("{name}_n"), Role::Normal);
        resources.supply_texture(normal, bumps(seed, grain, 3.0));
        resources.material(
            MaterialDesc {
                features: Features::NORMAL,
                reflection: 0.3,
                glossiness: 12.0,
                ..MaterialDesc::default()
            }
            .with(Role::Diffuse, colour)
            .with(Role::Normal, normal),
        )
    })
}

/// The height of the land: level along the track at `x` = 0, hills beyond.
pub fn height(place: DVec2) -> f64 {
    let hills = f64::from(noise(place.x / 180.0, place.y / 180.0, 4096, 5)) * 34.0
        + f64::from(noise(place.x / 47.0, place.y / 47.0, 4096, 6)) * 6.0
        - 14.0;
    let away = ((place.x.abs() - 8.0) / 70.0).clamp(0.0, 1.0);
    hills * away * away * (3.0 - 2.0 * away)
}

/// The kinds which grow here.
pub fn kinds() -> Vec<GrassKind> {
    let meadow = GrassKind::default();
    let wheat = GrassKind {
        base: Vec3::new(0.40, 0.36, 0.16),
        tip: Vec3::new(0.76, 0.64, 0.34),
        dry: Vec3::new(0.80, 0.68, 0.40),
        height: 0.85,
        variation: 0.12,
        width: 0.008,
        density: 260.0,
        bend: 0.12,
        seasonal: 0.0,
        plant: Plant::Awned,
        head: Vec3::new(0.82, 0.68, 0.36),
        head_length: 0.09,
        head_width: 0.018,
        head_droop: 0.35,
        awns: 0.07,
        translucency: 0.5,
        sheen: 0.5,
        reach: Some(130.0),
        ..meadow.clone()
    };
    let tall = GrassKind {
        base: Vec3::new(0.18, 0.27, 0.07),
        tip: Vec3::new(0.60, 0.66, 0.30),
        height: 0.6,
        variation: 0.35,
        width: 0.02,
        density: 40.0,
        bend: 0.45,
        ..meadow.clone()
    };
    vec![meadow, tall, wheat]
}

/// How a square of the land is made.
#[derive(Clone, Copy)]
pub struct Making {
    pub cells: usize,
    pub grass: bool,
    pub layers: [MaterialId; 3],
}

/// The square with the corner at a whole number of sides.
pub fn square(x: i32, z: i32, making: &Making) -> GroundTile {
    let corner = DVec2::new(f64::from(x), f64::from(z)) * SIDE;
    let (cells, side) = (making.cells, making.cells + 1);
    let step = SIDE / cells as f64;
    let at = |x: i64, z: i64| corner + DVec2::new(x as f64, z as f64) * step;
    let heights: Vec<f32> = (0..side * side)
        .map(|index| height(at((index % side) as i64, (index / side) as i64)) as f32)
        .collect();
    const SAMPLES: usize = 126;
    let mut weights = vec![0_u8; 3 * SAMPLES * SAMPLES];
    let mut density = vec![0_u8; 3 * SAMPLES * SAMPLES];
    for index in 0..SAMPLES * SAMPLES {
        let place = corner
            + DVec2::new((index % SAMPLES) as f64, (index / SAMPLES) as f64) * (SIDE / (SAMPLES - 1) as f64);
        let patches = noise(place.x / 22.0, place.y / 22.0, 4096, 77);
        let near = place.x.abs();
        let gravel = ((3.4 - near) / 2.0).clamp(0.0, 1.0) as f32;
        let earth = (((patches - 0.68) * 8.0).clamp(0.0, 1.0) * (1.0 - gravel)).max(0.0);
        let turf = 1.0 - gravel - earth;
        // a field of wheat on one side of the track
        let field = place.x < -14.0 && place.x > -120.0 && (place.y - 40.0).abs() < 60.0;
        let tall = ((noise(place.x / 9.0, place.y / 9.0, 4096, 99) - 0.6) * 5.0).clamp(0.0, 1.0);
        let byte = |share: f32| (share * 255.0) as u8;
        let plane = SAMPLES * SAMPLES;
        weights[index] = byte(turf);
        weights[plane + index] = byte(earth);
        weights[2 * plane + index] = byte(gravel);
        let grown = if near < 4.5 { 0.0 } else { turf };
        density[index] = if field { 0 } else { byte(grown * (1.0 - tall)) };
        density[plane + index] = if field { 0 } else { byte(grown * tall) };
        density[2 * plane + index] = if field { 255 } else { 0 };
    }
    let layer = |number: usize, size: f32| GroundLayer {
        material: making.layers[number],
        size,
        rotation: number as f32 * 30.0,
    };
    let mut ground = Ground::new(SIDE, cells, &heights, &|x, z| Some(height(at(x, z))))
        .and_then(|ground| {
            ground.painted(
                vec![layer(0, 5.0), layer(1, 8.0), layer(2, 4.0)],
                SAMPLES,
                &weights,
            )
        })
        .expect("sound ground");
    if making.grass {
        ground = ground
            .grown(vec![0, 1, 2], SAMPLES, &density)
            .expect("sound grass");
        ground.keep_away(corner, SIDE, &[track()]);
    }
    GroundTile {
        id: ((x + 1000) * 2000 + z + 1000) as u64,
        version: 1,
        corner,
        size: SIDE,
        ground: Arc::new(ground),
    }
}

/// The track along `z`.
pub fn track() -> Strip {
    Strip {
        from: DVec3::new(0.0, 0.0, -2000.0),
        to: DVec3::new(0.0, 0.0, 2000.0),
        half_width: 3.2,
    }
}

/// Squares around the origin.
pub fn land(reach: i32, making: &Making) -> Vec<GroundTile> {
    (-reach..reach)
        .flat_map(|z| (-reach..reach).map(move |x| (x, z)))
        .map(|(x, z)| square(x, z, making))
        .collect()
}

/// A box, for sleepers and rails and what goes on them.
pub fn block(low: Vec3, high: Vec3) -> (Vec<MeshVertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let (centre, half) = ((low + high) * 0.5, (high - low) * 0.5);
    for (normal, side) in [
        (Vec3::X, Vec3::NEG_Z),
        (Vec3::NEG_X, Vec3::Z),
        (Vec3::Z, Vec3::X),
        (Vec3::NEG_Z, Vec3::NEG_X),
        (Vec3::Y, Vec3::X),
        (Vec3::NEG_Y, Vec3::X),
    ] {
        let up = normal.cross(side);
        let base = vertices.len() as u32;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            vertices.push(MeshVertex {
                position: centre + (normal + side * x + up * y) * half,
                normal,
                uv: Vec2::new(x, y),
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| base + corner));
    }
    (vertices, indices)
}

/// Rails on sleepers along `z`, 200 m of them.
pub fn rails(stage: &mut Stage) -> ModelId {
    let wood = stage.colour([70, 56, 44, 255]);
    let steel = stage.colour([120, 105, 95, 255]);
    let mut model = PreparedModel::default();
    let mut sleepers = (Vec::new(), Vec::new());
    for number in 0..320 {
        let z = number as f32 * 0.625 - 100.0;
        let (vertices, indices) = block(Vec3::new(-1.25, 0.02, z), Vec3::new(1.25, 0.18, z + 0.24));
        let base = sleepers.0.len() as u32;
        sleepers.0.extend(vertices);
        sleepers.1.extend(indices.iter().map(|index| index + base));
    }
    model.add_mesh(&sleepers.0, &sleepers.1, wood);
    for side in [-0.75_f32, 0.75] {
        let (vertices, indices) = block(
            Vec3::new(side - 0.035, 0.18, -100.0),
            Vec3::new(side + 0.035, 0.33, 100.0),
        );
        model.add_mesh(&vertices, &indices, steel);
    }
    stage.supply("rails", model)
}

/// A tree of crossed pictures of leaves with a trunk, 9 m high.
pub fn tree(stage: &mut Stage, sway: Option<nature::Sway>) -> ModelId {
    const TEXELS: u32 = 128;
    let texels: Vec<u8> = (0..TEXELS * TEXELS)
        .flat_map(|index| {
            let (x, y) = (index % TEXELS, index / TEXELS);
            let place = Vec2::new(x as f32, y as f32) / TEXELS as f32 * 2.0 - 1.0;
            let leaves =
                noise(f64::from(x) / 6.0, f64::from(y) / 6.0, 4096, 3) + 0.55 - place.length() * 0.75;
            let light = 0.7 + 0.6 * noise(f64::from(x) / 3.0, f64::from(y) / 3.0, 4096, 4);
            let own = |value: f32| (value * light).min(255.0) as u8;
            [
                own(58.0),
                own(92.0),
                own(34.0),
                if leaves > 0.45 { 255 } else { 0 },
            ]
        })
        .collect();
    let resources = &mut stage.renderer.resources;
    let texture = resources.texture("crown", Role::Diffuse);
    resources.supply_texture(
        texture,
        PreparedTexture::of_rgba(TEXELS, TEXELS, texels).expect("a texture"),
    );
    let bark = resources.texture("bark", Role::Diffuse);
    resources.supply_texture(bark, PreparedTexture::plain([84, 66, 50, 255]));
    let mut leaves = MaterialDesc {
        features: Features::LEAVES | Features::MATTE | Features::TWO_SIDED,
        opacity: Some(0.5),
        ..MaterialDesc::of_texture(texture)
    };
    let mut trunk = MaterialDesc::of_texture(bark);
    if let Some(sway) = sway {
        leaves = leaves.swaying(&sway);
        trunk = trunk.swaying(&nature::Sway { flutter: 0.0, ..sway });
    }
    let (leaves, trunk) = (resources.material(leaves), resources.material(trunk));
    let mut model = PreparedModel::default();
    let wood = block(Vec3::new(-0.13, -0.2, -0.13), Vec3::new(0.13, 4.0, 0.13));
    // cut across, so that it can bend
    let mut rings = (Vec::new(), Vec::new());
    for ring in 0..8 {
        let (low, high) = (ring as f32 * 0.5, ring as f32 * 0.5 + 0.5);
        let base = rings.0.len() as u32;
        rings.0.extend(wood.0.iter().map(|corner| MeshVertex {
            position: Vec3::new(
                corner.position.x,
                if corner.position.y > 1.0 { high } else { low },
                corner.position.z,
            ),
            ..*corner
        }));
        rings.1.extend(wood.1.iter().map(|index| index + base));
    }
    model.add_mesh(&rings.0, &rings.1, trunk);
    for turn in 0..4 {
        let angle = turn as f32 * std::f32::consts::FRAC_PI_4;
        let across = Vec3::new(angle.cos(), 0.0, angle.sin());
        let corner = |x: f32, y: f32| MeshVertex {
            position: across * (x * 3.2) + Vec3::Y * (5.6 + y * 3.4),
            normal: Vec3::Y,
            uv: Vec2::new(x, y) * 0.5 + 0.5,
        };
        let grid: Vec<MeshVertex> = (0..25)
            .map(|index| corner((index % 5) as f32 * 0.5 - 1.0, (index / 5) as f32 * 0.5 - 1.0))
            .collect();
        let cells = (0..16_u32).map(|cell| cell / 4 * 5 + cell % 4);
        let indices: Vec<u32> = cells
            .flat_map(|first| [first, first + 1, first + 6, first, first + 6, first + 5])
            .collect();
        model.add_mesh(&grid, &indices, leaves);
    }
    stage.supply(
        if sway.is_some() {
            "swaying tree"
        } else {
            "still tree"
        },
        model,
    )
}
