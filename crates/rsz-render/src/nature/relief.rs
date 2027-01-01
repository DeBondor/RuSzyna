// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp, editor/editorTerrainStreamer.cpp,
// rendering/common/terrainmaterials.cpp, rendering/common/fargrass.cpp
//! Draws the ground made of heights. The meshes of the original, made on the processor for each level of detail, are lists of indices
//! here; the shader takes the heights out of a picture.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec3, Vec4};

use super::cache::{Cache, KeptTile, TileViews};
use super::kinds::{GrassKind, Reach, Season};
use super::shelf::{Kind as ArrayKind, Sheet, Shelf};
use super::tiles::{MOST_LAYERS, largest_stride};
use crate::buffers::{Growing, filled};
use crate::camera::Frustum;
use crate::effects::{Scene, Setup, Work};
use crate::gpu::Gpu;
use crate::layouts::{EXACT, OWN, SMOOTH, picture_entry, sampler_entry, uniform_entry};
use crate::material::{Features, Role};
use crate::pipelines::{Deep, Kind, Shape, deep, make, module};
use crate::resources::Resources;
use crate::shaders::{Base, Program, wgsl};

pub(super) const LAND: Program = Program::new(
    "ground",
    Base::Lit,
    &[wgsl!("nature/plants"), wgsl!("nature/ground")],
);

/// `LandTile` in shaders/nature/ground.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct TileData {
    corner: Vec4,
    grid: Vec4,
    sides: Vec4,
    start: Vec4,
    layers: [Vec4; 2 * MOST_LAYERS],
    fields: [Vec4; 4],
    reaches: [Vec4; 4],
}

/// Bytes from the numbers of a square to those of the next.
const SLOT: usize = 512;

/// The textures begin anew after so many metres, as long as a pack of squares is in the files: sizes which divide it are seamless.
pub(super) const PERIOD: f64 = 4000.0;

const LAYERS: &[ArrayKind] = &[
    ArrayKind {
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        smaller: 1,
        sheets: &[Sheet {
            role: Role::Diffuse,
            otherwise: [0.2, 0.2, 0.2, 1.0],
            root: false,
            surface: false,
        }],
    },
    ArrayKind {
        format: wgpu::TextureFormat::Rgba8Unorm,
        smaller: 2,
        sheets: &[Sheet {
            role: Role::Normal,
            otherwise: [0.5, 0.5, 1.0, 1.0],
            root: false,
            surface: false,
        }],
    },
    ArrayKind {
        format: wgpu::TextureFormat::Rgba8Unorm,
        smaller: 4,
        sheets: &[Sheet {
            role: Role::Gloss,
            otherwise: [0.0, 0.0, 0.0, 1.0],
            root: false,
            surface: false,
        }],
    },
];

/// The most materials on the ground of a scenery.
const MOST_MATERIALS: usize = 128;

/// A square to be drawn.
#[derive(Clone, Copy, Debug)]
struct Draw {
    id: u64,
    /// Its place in the buffer of numbers.
    offset: u32,
    /// Cells of its mesh along a side.
    count: usize,
    cut: bool,
    /// A ball around it, from the camera.
    centre: Vec3,
    radius: f32,
    distance: f32,
}

/// The pipelines, by whether holes are cut.
#[derive(Debug)]
struct Pipelines {
    seen: [wgpu::RenderPipeline; 2],
    casts: [wgpu::RenderPipeline; 2],
    early: Option<[wgpu::RenderPipeline; 2]>,
}

/// Draws the ground.
#[derive(Debug)]
pub(super) struct Relief {
    layout: wgpu::BindGroupLayout,
    of_scene: wgpu::PipelineLayout,
    of_casts: wgpu::PipelineLayout,
    shape: Shape,
    pipelines: Option<Pipelines>,
    pub shelf: Option<Shelf>,
    numbers: Growing,
    indices: HashMap<usize, (wgpu::Buffer, u32)>,
    samplers: [wgpu::Sampler; 2],
    anisotropy: u16,
    draws: Vec<Draw>,
    generation: u32,
}

/// How the grass on it is seen from afar.
#[derive(Clone, Copy, Debug)]
pub(super) struct FarGrass<'a> {
    pub kinds: &'a [GrassKind],
    pub season: Season,
    pub reaches: &'a [Reach],
    /// So many times more blades are drawn than the kinds say.
    pub more: f32,
    pub crops: f32,
}

fn entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    let array = |binding| wgpu::BindGroupLayoutEntry {
        ty: wgpu::BindingType::Texture {
            sample_type: SMOOTH,
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        ..picture_entry(binding, SMOOTH)
    };
    vec![
        uniform_entry(0, true, size_of::<TileData>()),
        wgpu::BindGroupLayoutEntry {
            visibility: wgpu::ShaderStages::VERTEX,
            ..picture_entry(1, EXACT)
        },
        picture_entry(2, SMOOTH),
        array(3),
        picture_entry(4, SMOOTH),
        picture_entry(5, SMOOTH),
        array(6),
        array(7),
        array(8),
        sampler_entry(9, wgpu::SamplerBindingType::Filtering),
        sampler_entry(10, wgpu::SamplerBindingType::Filtering),
    ]
}

/// The triangles of a mesh of `count` by `count` cells: the points row by row along x, then those of the four skirts, which hang at
/// the lowest z, the highest z, the lowest x and the highest x.
fn triangles(count: usize) -> Vec<u32> {
    let row = count as u32 + 1;
    let at = |x: usize, z: usize| z as u32 * row + x as u32;
    let mut indices = Vec::with_capacity(count * count * 6 + count * 24);
    for z in 0..count {
        for x in 0..count {
            let [a, b, c, d] = [at(x, z), at(x + 1, z), at(x, z + 1), at(x + 1, z + 1)];
            indices.extend([a, c, b, d, b, c]);
        }
    }
    for skirt in 0..4_u32 {
        let first = row * row + skirt * row;
        for index in 0..count {
            let edge = |index: usize| match skirt {
                0 => at(index, 0),
                1 => at(index, count),
                2 => at(0, index),
                _ => at(count, index),
            };
            let (a, b) = (edge(index), edge(index + 1));
            let (under_a, under_b) = (first + index as u32, first + index as u32 + 1);
            indices.extend(match skirt {
                0 | 3 => [a, b, under_a, b, under_b, under_a],
                _ => [under_a, b, a, under_a, under_b, b],
            });
        }
    }
    indices
}

/// The stride a square is drawn with. The finest mesh is left at `finest` metres, the next at twice as many, and so on: there the points
/// have just slid to where the coarser mesh has them.
fn stride_at(cells: usize, distance: f32, finest: f32) -> usize {
    let most = largest_stride(cells);
    let mut stride = 1;
    while stride * 2 <= most && (stride * 2) as f32 * finest <= distance {
        stride *= 2;
    }
    stride
}

pub(super) fn sampler(gpu: &Gpu, mode: wgpu::AddressMode, anisotropy: u16) -> wgpu::Sampler {
    gpu.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("ground"),
        address_mode_u: mode,
        address_mode_v: mode,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: anisotropy,
        ..wgpu::SamplerDescriptor::default()
    })
}

impl Relief {
    pub fn new(setup: &Setup<'_>) -> Self {
        let gpu = setup.gpu;
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("ground"),
                entries: &entries(),
            });
        Self {
            of_scene: setup.layouts.scene(gpu, "ground", Some(&layout), false),
            of_casts: setup
                .layouts
                .scene(gpu, "shadow of the ground", Some(&layout), true),
            layout,
            shape: setup.shape,
            pipelines: None,
            shelf: None,
            numbers: Growing::new(gpu, "ground", wgpu::BufferUsages::UNIFORM),
            indices: HashMap::new(),
            samplers: [
                sampler(gpu, wgpu::AddressMode::ClampToEdge, 1),
                sampler(gpu, wgpu::AddressMode::Repeat, setup.settings.anisotropy),
            ],
            anisotropy: setup.settings.anisotropy,
            draws: Vec::new(),
            generation: 0,
        }
    }

    /// Other settings, or another shape of the passes.
    pub fn set(&mut self, setup: &Setup<'_>) {
        if self.shape != setup.shape {
            self.shape = setup.shape;
            self.pipelines = None;
        }
        if self.anisotropy != setup.settings.anisotropy {
            self.anisotropy = setup.settings.anisotropy;
            self.samplers[1] = sampler(setup.gpu, wgpu::AddressMode::Repeat, self.anisotropy);
            self.generation += 1;
        }
        let side = setup.settings.nature.layer_side;
        if self.shelf.as_ref().is_some_and(|shelf| shelf.side() != side) {
            self.shelf = None;
            // the arrays of the next one are others
            self.generation += 1;
        }
    }

    fn make_pipelines(&self, gpu: &Gpu) -> Pipelines {
        let program = module(gpu, &LAND);
        let names = ["fs_ground", "fs_cut"].map(|name| self.shape.entry(name));
        let seen = |cut: usize| {
            make(
                &gpu.device,
                self.shape,
                &Kind {
                    vertex: "vs_ground",
                    fragment: &names[cut],
                    ..Kind::opaque("ground", &self.of_scene, &program)
                },
            )
        };
        let only_deep = |cut: usize, shadows: bool| {
            let (vertex, fragment) = if shadows {
                ("vs_ground_cast", "fs_ground_cast")
            } else {
                ("vs_ground", "fs_ground_depth")
            };
            deep(
                &gpu.device,
                &Deep {
                    label: "depth of the ground",
                    lines: false,
                    layout: if shadows { &self.of_casts } else { &self.of_scene },
                    module: &program,
                    vertex,
                    fragment: (cut == 1).then_some(fragment),
                    buffers: &[],
                    samples: if shadows { 1 } else { self.shape.samples },
                    cull: !shadows,
                    shadows,
                    switches: self.shape.switches,
                },
            )
        };
        Pipelines {
            seen: [0, 1].map(seen),
            casts: [0, 1].map(|cut| only_deep(cut, true)),
            early: self
                .shape
                .early_depth
                .then(|| [0, 1].map(|cut| only_deep(cut, false))),
        }
    }

    /// Works out what is drawn of the squares, and copies the textures of their materials.
    pub fn prepare(&mut self, work: &mut Work<'_, '_>, cache: &mut Cache, grass: &FarGrass<'_>) {
        self.draws.clear();
        let look = work.scene.look;
        let gpu = look.gpu;
        if !cache.tiles.values().any(|tile| !tile.layers.is_empty()) {
            return;
        }
        if self.pipelines.is_none() {
            self.pipelines = Some(self.make_pipelines(gpu));
        }
        let settings = &look.settings.nature;
        let shelf = self
            .shelf
            .get_or_insert_with(|| Shelf::new(gpu, LAYERS, settings.layer_side, MOST_MATERIALS));
        let camera = look.camera.position;
        let resources = work.scene.resources();
        let mut numbers: Vec<[u8; SLOT]> = Vec::new();
        for (&id, tile) in &cache.tiles {
            if tile.layers.is_empty() {
                continue;
            }
            let spacing = (tile.size / tile.cells as f64) as f32;
            let finest = spacing * settings.terrain_detail;
            let distance = tile.distance(camera, 0.0);
            let stride = stride_at(tile.cells, distance, finest);
            let level = stride.ilog2() as usize;
            let skirt = tile.skirts.get(level).copied().unwrap_or(1.0);
            let count = tile.cells.div_ceil(stride);
            self.indices.entry(count).or_insert_with(|| {
                let indices = triangles(count);
                let contents = bytemuck::cast_slice(&indices);
                let buffer = filled(gpu, "ground", wgpu::BufferUsages::INDEX, contents);
                (buffer, indices.len() as u32)
            });
            let low = tile.place(camera);
            let half = tile.size as f32 * 0.5;
            let rise = (tile.high - tile.low + skirt) * 0.5;
            let mut data = TileData {
                corner: low,
                grid: Vec4::new(tile.cells as f32, stride as f32, count as f32, skirt),
                sides: Vec4::new(
                    tile.sides[0] as f32,
                    tile.sides[1] as f32,
                    tile.sides[2] as f32,
                    0.0,
                ),
                start: Vec4::new(
                    tile.corner.x.rem_euclid(PERIOD) as f32,
                    tile.corner.y.rem_euclid(PERIOD) as f32,
                    finest,
                    largest_stride(tile.cells).ilog2() as f32,
                ),
                ..TileData::default()
            };
            lay(&mut data, tile, shelf, gpu, resources);
            if settings.far_grass {
                fields(&mut data, tile, grass);
            }
            let mut slot = [0; SLOT];
            slot[..size_of::<TileData>()].copy_from_slice(bytemuck::bytes_of(&data));
            self.draws.push(Draw {
                id,
                offset: (numbers.len() * SLOT) as u32,
                count,
                cut: tile.has_holes,
                centre: Vec3::new(low.x + half, low.y + tile.low - skirt + rise, low.z + half),
                radius: Vec3::new(half, rise, half).length(),
                distance,
            });
            numbers.push(slot);
        }
        // the nearest first: what is behind them need not be shaded
        self.draws
            .sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)));
        let room = self.numbers.buffer.size();
        self.numbers.write(gpu, &numbers);
        if self.numbers.buffer.size() != room {
            // it is another buffer now
            self.generation += 1;
        }
        let arrays = shelf.generation;
        shelf.update(gpu, work.encoder, resources, look.cut);
        let generation = (arrays, self.generation);
        for tile in cache.tiles.values_mut() {
            let is_old = tile
                .ground_group
                .as_ref()
                .is_none_or(|(made, _)| *made != generation);
            if is_old && !tile.layers.is_empty() {
                let group = group(
                    gpu,
                    &self.layout,
                    &self.numbers.buffer,
                    &tile.views,
                    shelf,
                    &self.samplers,
                );
                tile.ground_group = Some((generation, group));
            }
        }
    }

    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        cache: &Cache,
        pipelines: &[wgpu::RenderPipeline; 2],
        is_seen: impl Fn(&Draw) -> bool,
    ) {
        let mut last = None;
        let mut mesh = None;
        for draw in self.draws.iter().filter(|draw| is_seen(draw)) {
            let group = cache
                .tiles
                .get(&draw.id)
                .and_then(|tile| tile.ground_group.as_ref());
            let (Some((_, group)), Some((indices, length))) = (group, self.indices.get(&draw.count)) else {
                continue;
            };
            if last != Some(draw.cut) {
                last = Some(draw.cut);
                pass.set_pipeline(&pipelines[usize::from(draw.cut)]);
            }
            if mesh != Some(draw.count) {
                mesh = Some(draw.count);
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            }
            pass.set_bind_group(OWN, group, &[draw.offset]);
            pass.draw_indexed(0..*length, 0, 0..1);
        }
    }

    /// Draws what is seen of it.
    pub fn opaque(&self, scene: &Scene<'_>, cache: &Cache, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(pipelines) = &self.pipelines {
            let frustum = scene.look.view.frustum();
            self.draw(pass, cache, &pipelines.seen, |draw| {
                frustum.sees(draw.centre, draw.radius)
            });
        }
    }

    /// The same into the early depth.
    pub fn depth(&self, scene: &Scene<'_>, cache: &Cache, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(early) = self
            .pipelines
            .as_ref()
            .and_then(|pipelines| pipelines.early.as_ref())
        {
            let frustum = scene.look.view.frustum();
            self.draw(pass, cache, early, |draw| frustum.sees(draw.centre, draw.radius));
        }
    }

    /// Draws it into a map of the shadows of the sun.
    pub fn cast(&self, scene: &Scene<'_>, view: usize, cache: &Cache, pass: &mut wgpu::RenderPass<'_>) {
        let data = scene.data;
        let (Some(pipelines), Some(lookup)) = (&self.pipelines, data.cascades.get(view)) else {
            return;
        };
        let frustum = volume(lookup);
        self.draw(pass, cache, &pipelines.casts, |draw| {
            frustum.sees(draw.centre, draw.radius)
        });
    }
}

/// What may cast shadows into a map, from the matrix it is read with.
pub(super) fn volume(lookup: &Mat4) -> Frustum {
    let from_texture = Mat4::from_cols(
        Vec4::new(2.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -2.0, 0.0, 0.0),
        Vec4::Z,
        Vec4::new(-1.0, 1.0, 0.0, 1.0),
    );
    Frustum::of(&(from_texture * *lookup))
}

/// The materials of a square.
fn lay(data: &mut TileData, tile: &KeptTile, shelf: &mut Shelf, gpu: &Gpu, resources: &Resources) {
    for (index, layer) in tile.layers.iter().enumerate().take(MOST_LAYERS) {
        let Some(desc) = resources
            .materials
            .get(layer.material.index())
            .map(|slot| &slot.desc)
        else {
            continue;
        };
        let has = |feature| desc.features.has(feature);
        let place = shelf.place(gpu, layer.material);
        let size = if layer.size.is_finite() && layer.size > 0.01 {
            layer.size
        } else {
            8.0
        };
        let third = if has(Features::PBR) {
            2.0
        } else if has(Features::GLOSS) {
            1.0
        } else {
            0.0
        };
        let normals = if has(Features::NORMAL) { 1.0 } else { 0.0 };
        data.layers[index] = Vec4::new(place as f32, 1.0 / size, normals, third);
        let turn = if layer.rotation.is_finite() {
            layer.rotation.to_radians()
        } else {
            0.0
        };
        // The exponent of the old highlight, as a roughness. No ground is smooth of which nobody says so: the sky would shine on turf
        // seen at a low angle
        let roughness = (2.0 / (desc.glossiness.abs().min(1e6) + 2.0))
            .sqrt()
            .sqrt()
            .max(0.95);
        data.layers[MOST_LAYERS + index] = Vec4::new(
            desc.reflection.clamp(0.0, 1.0),
            turn.cos(),
            turn.sin(),
            if roughness.is_finite() { roughness } else { 0.7 },
        );
    }
}

/// The colours of the fields of grass on a square.
fn fields(data: &mut TileData, tile: &KeptTile, grass: &FarGrass<'_>) {
    if tile.patches.is_empty() {
        return;
    }
    for (slot, &number) in tile.kinds.iter().enumerate().take(4) {
        let number = usize::from(number);
        let (Some(kind), Some(reach)) = (grass.kinds.get(number), grass.reaches.get(number)) else {
            continue;
        };
        // where the ground gives the colour it has it already
        if !kind.is_drawn(grass.crops) || kind.ground.is_some() {
            continue;
        }
        data.fields[slot] = kind.far_colour(grass.season).extend(reach.thins.max(0.1));
        let power = 1.5 * (1.0 - reach.widens);
        data.reaches[slot] = Vec4::new(reach.fades, reach.ends, kind.leaves(grass.more), power);
    }
}

fn group(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    numbers: &wgpu::Buffer,
    views: &TileViews,
    shelf: &Shelf,
    samplers: &[wgpu::Sampler; 2],
) -> wgpu::BindGroup {
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 0,
        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: numbers,
            offset: 0,
            size: wgpu::BufferSize::new(size_of::<TileData>() as u64),
        }),
    }];
    let pictures = [
        &views.heights,
        &views.normals,
        &views.weights,
        &views.holes,
        &views.density,
    ];
    let pictures = pictures.into_iter().chain(&shelf.views).zip(1..);
    entries.extend(pictures.map(|(view, binding)| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }));
    entries.extend(
        samplers
            .iter()
            .zip(9..)
            .map(|(sampler, binding)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::Sampler(sampler),
            }),
    );
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ground"),
        layout,
        entries: &entries,
    })
}

/// From the camera to the nearest point of a square given by the application, seen from above.
pub(super) fn away(corner: glam::DVec2, size: f64, camera: DVec3) -> f32 {
    let place = glam::DVec2::new(camera.x, camera.z);
    let nearest = place.max(corner).min(corner + size.max(0.0));
    nearest.distance(place) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mesh_covers_its_square_and_faces_up() {
        for count in [1, 2, 5, 32] {
            let indices = triangles(count);
            assert_eq!(indices.len(), count * count * 6 + count * 24);
            let row = count as u32 + 1;
            assert_eq!(indices.iter().max(), Some(&(row * row + 4 * row - 1)));
            let place = |index: u32| Vec3::new((index % row) as f32, 0.0, (index / row) as f32);
            let area: f32 = indices[..count * count * 6]
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&[a, b, c]| (place(b) - place(a)).cross(place(c) - place(a)).y * 0.5)
                .sum();
            assert_eq!(area, (count * count) as f32);
        }
    }

    #[test]
    fn the_mesh_gets_coarser_where_the_points_have_slid_together() {
        // cells of 2 m: the finest mesh up to 480 m, as in the original
        assert_eq!(
            [0.0, 479.0, 480.0, 1000.0, 1e9].map(|distance| stride_at(125, distance, 240.0)),
            [1, 1, 2, 4, 32]
        );
        assert_eq!(stride_at(3, 1e9, 1.0), 1);
    }

    #[test]
    fn the_volume_of_a_map_is_found_again() {
        let camera = crate::Camera::default();
        let settings = crate::Settings::default();
        let map = crate::shadows::cascades(&camera, 1.5, Vec3::new(0.3, 0.8, 0.1), &settings, false)[1];
        let found = volume(&map.lookup);
        for place in [
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, -20.0),
            Vec3::new(200.0, 0.0, 0.0),
            Vec3::Y * 90.0,
        ] {
            assert_eq!(found.sees(place, 0.5), map.volume.sees(place, 0.5), "{place}");
        }
    }

    #[test]
    fn the_numbers_of_a_square_fit_and_are_those_of_the_shader() {
        assert!(size_of::<TileData>() <= SLOT);
        let found = super::super::tests::struct_size(&LAND, "LandTile");
        assert_eq!(found, size_of::<TileData>());
    }
}
