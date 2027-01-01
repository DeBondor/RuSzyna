// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/farterrain.cpp, rendering/common/scenewalk.cpp (renderFarTerrain)
//! Draws the ground beyond the near one, up to the horizon: meshes made on the processor, a tile with up to eight materials at a time.
//!
//! The application gives tiles and says which parts of them are seen now. A tile which is in the list of no frame leaves the card; one
//! which is there without a part to draw stays. Nothing is made before the first tile comes.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{DVec2, DVec3, Vec3, Vec4};
use wgpu::util::DeviceExt;

use super::relief::{PERIOD, away, sampler};
use super::shelf::{Kind as ArrayKind, Sheet, Shelf};
use super::tiles::{GroundLayer, MOST_LAYERS};
use crate::buffers::{Growing, filled};
use crate::effects::{Scene, Setup, Work};
use crate::gpu::Gpu;
use crate::layouts::{OWN, SMOOTH, picture_entry, sampler_entry, uniform_entry};
use crate::material::{Features, Role};
use crate::pipelines::{Deep, Kind, Shape, deep, make, module, per_vertex};
use crate::resources::Resources;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::TEXTURE;

pub(super) const FAR: Program = Program::new("far ground", Base::Lit, &[wgsl!("nature/far")]);

/// The most parts of a tile.
pub const MOST_FAR_PARTS: usize = 32;

/// A point of far ground.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct FarPoint {
    /// From [`FarGround::origin`], metres.
    pub position: [f32; 3],
    /// The way up of the ground, 127 for 1; the fourth number has no meaning.
    pub normal: [i8; 4],
}

impl FarPoint {
    const ATTRIBUTES: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4];

    /// With a normal of the length 1.
    pub fn new(position: [f32; 3], normal: [f32; 3]) -> Self {
        let [x, y, z] = normal.map(|along| (along.clamp(-1.0, 1.0) * 127.0).round() as i8);
        Self {
            position,
            normal: [x, y, z, 0],
        }
    }
}

/// A part of a tile which is drawn or left out.
#[derive(Clone, Debug, PartialEq)]
pub struct FarPart {
    /// Its triangles among the [`indices`](FarGround::indices).
    pub indices: Range<u32>,
    /// A ball around it, in the world.
    pub centre: DVec3,
    /// Its radius.
    pub radius: f32,
}

/// What a tile of far ground is made of.
#[derive(Clone, Debug)]
pub struct FarGround {
    /// What the points are counted from, in the world.
    pub origin: DVec3,
    /// The corner (x, z) of the square its materials are painted over, with the lowest coordinates.
    pub corner: DVec2,
    /// The side of it.
    pub side: f64,
    /// The points.
    pub points: Vec<FarPoint>,
    /// Three for each triangle, counterclockwise as seen from the front.
    pub indices: Vec<u32>,
    /// Its parts, [`MOST_FAR_PARTS`] at most.
    pub parts: Vec<FarPart>,
    /// The materials, [`MOST_LAYERS`] at most.
    pub layers: Vec<GroundLayer>,
    /// They are those of a ground of heights and shine as it does; otherwise as on models.
    pub of_heights: bool,
    /// Samples of the paint along the side.
    pub paint_side: usize,
    /// How much of each material there is: the samples of the first one, rows of growing z, then those of the next. Empty for a single one.
    pub weights: Vec<u8>,
}

impl FarGround {
    /// Whether all of it can be drawn: no part may reach out of the points, and the paint has to be whole.
    pub fn is_sound(&self) -> bool {
        let count = self.points.len() as u32;
        let painted = self.paint_side * self.paint_side * self.layers.len();
        self.origin.is_finite()
            && self.corner.is_finite()
            && self.side.is_finite()
            && self.side > 0.0
            && (1..=MOST_LAYERS).contains(&self.layers.len())
            && self.parts.len() <= MOST_FAR_PARTS
            && self.parts.iter().all(|part| {
                part.indices.start <= part.indices.end
                    && part.indices.end as usize <= self.indices.len()
                    && part.centre.is_finite()
            })
            && self.indices.iter().all(|index| *index < count)
            && (self.weights.is_empty() && self.layers.len() == 1
                || self.paint_side >= 2 && self.weights.len() == painted)
    }

    /// The paint as the card takes it: one or two pictures of four materials each.
    fn paint(&self) -> (u32, u32, Vec<u8>) {
        if self.weights.is_empty() {
            return (1, 1, vec![255, 0, 0, 0]);
        }
        let plane = self.paint_side * self.paint_side;
        let pictures = self.layers.len().div_ceil(4);
        let mut texels = vec![0; plane * pictures * 4];
        for (number, samples) in self.weights.chunks_exact(plane).enumerate() {
            let picture = &mut texels[number / 4 * plane * 4..];
            for (texel, sample) in picture.iter_mut().skip(number % 4).step_by(4).zip(samples) {
                *texel = *sample;
            }
        }
        (self.paint_side as u32, pictures as u32, texels)
    }
}

/// A tile of far ground.
#[derive(Clone, Debug)]
pub struct FarTile {
    /// The same in all frames, and no other's.
    pub id: u64,
    /// Another number whenever `ground` is another one: only then is it sent to the card again.
    pub version: u32,
    /// What it is like.
    pub ground: Arc<FarGround>,
    /// Which of its parts are drawn, a bit for each.
    pub shown: u32,
    /// Which of these lie under near ground: everything else hides them, and they are seen only where that has a gap.
    pub under: u32,
}

/// `FarGround` in shaders/nature/far.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct Numbers {
    stretch: Vec4,
    start: Vec4,
    layers: [Vec4; MOST_LAYERS],
    more: [Vec4; MOST_LAYERS],
    colours: [Vec4; MOST_LAYERS],
}

const fn sheet(role: Role, otherwise: [f32; 4]) -> Sheet {
    Sheet {
        role,
        otherwise,
        root: false,
        surface: false,
    }
}

const ARRAYS: &[ArrayKind] = &[
    ArrayKind {
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        smaller: 1,
        sheets: &[sheet(Role::Diffuse, [0.2, 0.2, 0.2, 1.0])],
    },
    ArrayKind {
        format: wgpu::TextureFormat::Rgba8Unorm,
        smaller: 4,
        sheets: &[sheet(Role::Normal, [0.5, 0.5, 1.0, 1.0])],
    },
    ArrayKind {
        format: wgpu::TextureFormat::Rgba8Unorm,
        smaller: 4,
        sheets: &[sheet(Role::Gloss, [0.0, 0.0, 0.0, 1.0])],
    },
];

/// What lies under near ground goes so many times farther into the depth. A coarse mesh is metres off the near one, and seen along the ground from
/// afar that is a good part of the way.
const UNDER: f32 = 0.7;

/// Texels along the side of the pictures. From the end of the near ground a pixel covers metres of it.
const PICTURE_SIDE: u32 = 256;
/// The most materials of the ground of a scenery.
const MOST_MATERIALS: usize = 256;

/// A tile on the card.
#[derive(Debug)]
struct Kept {
    version: u32,
    ground: Arc<FarGround>,
    points: wgpu::Buffer,
    indices: wgpu::Buffer,
    paint: wgpu::TextureView,
    /// With the generation it was made in.
    group: Option<((u32, u32), wgpu::BindGroup)>,
    shown: u32,
    under: u32,
    seen: u64,
}

/// A tile to be drawn.
#[derive(Clone, Copy, Debug)]
struct Draw {
    id: u64,
    /// Its place from the camera.
    place: Vec3,
    distance: f32,
}

#[derive(Debug)]
struct Pipelines {
    seen: wgpu::RenderPipeline,
    early: Option<wgpu::RenderPipeline>,
}

/// Draws far ground.
#[derive(Debug)]
pub(super) struct Far {
    layout: wgpu::BindGroupLayout,
    of_scene: wgpu::PipelineLayout,
    shape: Shape,
    anisotropy: u16,
    pipelines: Option<Pipelines>,
    shelf: Option<Shelf>,
    samplers: Option<[wgpu::Sampler; 2]>,
    places: Option<Growing>,
    tiles: HashMap<u64, Kept>,
    draws: Vec<Draw>,
    generation: u32,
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
        uniform_entry(0, false, size_of::<Numbers>()),
        wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size_of::<Vec4>() as u64),
            },
            count: None,
        },
        array(2),
        array(3),
        array(4),
        array(5),
        sampler_entry(6, wgpu::SamplerBindingType::Filtering),
        sampler_entry(7, wgpu::SamplerBindingType::Filtering),
    ]
}

impl Kept {
    fn new(gpu: &Gpu, tile: &FarTile) -> Self {
        let ground = &tile.ground;
        let (side, layers, texels) = ground.paint();
        let paint = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("paint of far ground"),
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: layers,
                },
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                ..TEXTURE
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &texels,
        );
        let buffer = |usage, contents: &[u8]| filled(gpu, "far ground", usage, contents);
        Self {
            version: tile.version,
            points: buffer(wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&ground.points)),
            indices: buffer(wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&ground.indices)),
            paint: paint.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..wgpu::TextureViewDescriptor::default()
            }),
            group: None,
            shown: 0,
            under: 0,
            seen: 0,
            ground: Arc::clone(ground),
        }
    }
}

/// What a tile is like, for the card.
fn numbers(ground: &FarGround, shelf: &mut Shelf, gpu: &Gpu, resources: &Resources) -> Numbers {
    let corner = ground.corner - DVec2::new(ground.origin.x, ground.origin.z);
    let start = ground.corner.rem_euclid(DVec2::splat(PERIOD));
    let mut data = Numbers {
        stretch: Vec4::new(
            corner.x as f32,
            corner.y as f32,
            (1.0 / ground.side) as f32,
            ground.paint_side.saturating_sub(1) as f32,
        ),
        start: Vec4::new(
            start.x as f32,
            start.y as f32,
            f32::from(u8::from(ground.of_heights)),
            0.0,
        ),
        ..Numbers::default()
    };
    for (index, layer) in ground.layers.iter().enumerate().take(MOST_LAYERS) {
        let Some(slot) = resources.materials.get(layer.material.index()) else {
            continue;
        };
        let desc = &slot.desc;
        let size = if layer.size.is_finite() && layer.size > 0.01 {
            layer.size
        } else {
            8.0
        };
        let sane = |value: f32, otherwise: f32| if value.is_finite() { value } else { otherwise };
        let turn = sane(layer.rotation, 0.0).to_radians();
        let exponent = sane(desc.glossiness.abs(), 10.0).min(1e6);
        // as on the ground of heights: nothing of it is smooth of which nobody says so
        let rough = if ground.of_heights {
            (2.0 / (exponent + 2.0)).sqrt().sqrt().max(0.95)
        } else {
            sane(desc.special.x, 1.0)
        };
        let place = shelf.place(gpu, layer.material);
        let features = (desc.features.0 & 0xff_ffff) as f32;
        data.layers[index] = Vec4::new(place as f32, 1.0 / size, features, exponent);
        data.more[index] = Vec4::new(desc.reflection.clamp(0.0, 1.0), turn.cos(), turn.sin(), rough);
        // the ground of heights takes its colours from the pictures alone
        let tint = slot.colour.as_ref().filter(|_| !ground.of_heights);
        let colour = tint.map_or(Vec3::ONE, |tint| tint.with(desc.diffuse));
        let highlight = if ground.of_heights || desc.features.has(Features::PBR) {
            1.0
        } else {
            desc.specular.unwrap_or(1.0)
        };
        data.colours[index] = colour.extend(highlight);
    }
    data
}

impl Far {
    pub fn new(setup: &Setup<'_>) -> Self {
        let layout = setup
            .gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("far ground"),
                entries: &entries(),
            });
        Self {
            of_scene: setup.layouts.scene(setup.gpu, "far ground", Some(&layout), false),
            layout,
            shape: setup.shape,
            anisotropy: setup.settings.anisotropy,
            pipelines: None,
            shelf: None,
            samplers: None,
            places: None,
            tiles: HashMap::new(),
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
            self.samplers = None;
            self.generation += 1;
        }
    }

    /// Whether there is anything on the card.
    pub fn is_there(&self) -> bool {
        !self.tiles.is_empty()
    }

    fn make_pipelines(&self, gpu: &Gpu) -> Pipelines {
        let program = module(gpu, &FAR);
        let fragment = self.shape.entry("fs_far");
        let buffers = [per_vertex(size_of::<FarPoint>(), &FarPoint::ATTRIBUTES)];
        Pipelines {
            seen: make(
                &gpu.device,
                self.shape,
                &Kind {
                    vertex: "vs_far",
                    fragment: &fragment,
                    buffers: &buffers,
                    ..Kind::opaque("far ground", &self.of_scene, &program)
                },
            ),
            early: self.shape.early_depth.then(|| {
                deep(
                    &gpu.device,
                    &Deep {
                        label: "depth of far ground",
                        layout: &self.of_scene,
                        module: &program,
                        vertex: "vs_far",
                        fragment: None,
                        buffers: &buffers,
                        samples: self.shape.samples,
                        cull: true,
                        lines: false,
                        shadows: false,
                        switches: self.shape.switches,
                    },
                )
            }),
        }
    }

    /// Takes the tiles of the frame and sends those to the card which are new.
    pub fn prepare(&mut self, work: &mut Work<'_, '_>, tiles: &[FarTile]) {
        self.draws.clear();
        let look = work.scene.look;
        let (gpu, camera) = (look.gpu, look.camera.position);
        for tile in tiles {
            let is_old = self
                .tiles
                .get(&tile.id)
                .is_none_or(|kept| kept.version != tile.version);
            if is_old && tile.ground.is_sound() {
                self.tiles.insert(tile.id, Kept::new(gpu, tile));
            }
            let Some(kept) = self.tiles.get_mut(&tile.id) else {
                continue;
            };
            (kept.shown, kept.under, kept.seen) = (tile.shown, tile.under, look.number);
            if tile.shown != 0 {
                self.draws.push(Draw {
                    id: tile.id,
                    place: (kept.ground.origin - camera).as_vec3(),
                    distance: away(kept.ground.corner, kept.ground.side, camera),
                });
            }
        }
        self.tiles.retain(|_, kept| kept.seen == look.number);
        if self.tiles.is_empty() {
            self.shelf = None;
            return;
        }
        if self.pipelines.is_none() {
            self.pipelines = Some(self.make_pipelines(gpu));
        }
        // the nearest first: what is behind them need not be shaded
        self.draws
            .sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)));
        // each tile as it is, and as what lies under near ground
        let both = |draw: &Draw| [1.0, UNDER].map(|depth| draw.place.extend(depth));
        let places: Vec<Vec4> = self.draws.iter().flat_map(both).collect();
        let buffer = self
            .places
            .get_or_insert_with(|| Growing::new(gpu, "places of far ground", wgpu::BufferUsages::STORAGE));
        let room = buffer.buffer.size();
        buffer.write(gpu, &places);
        if buffer.buffer.size() != room {
            // it is another buffer now
            self.generation += 1;
        }
        let anisotropy = self.anisotropy;
        let samplers = self.samplers.get_or_insert_with(|| {
            [
                sampler(gpu, wgpu::AddressMode::ClampToEdge, 1),
                sampler(gpu, wgpu::AddressMode::Repeat, anisotropy),
            ]
        });
        let resources = work.scene.resources();
        let shelf = self.shelf.get_or_insert_with(|| {
            // the arrays of this one are others
            self.generation += 1;
            Shelf::new(gpu, ARRAYS, PICTURE_SIDE, MOST_MATERIALS)
        });
        // each new material may make the arrays anew, so all of them get their places first
        for kept in self.tiles.values().filter(|kept| kept.group.is_none()) {
            for layer in &kept.ground.layers {
                shelf.place(gpu, layer.material);
            }
        }
        let now = (self.generation, shelf.generation);
        for kept in self.tiles.values_mut() {
            if kept.group.as_ref().is_some_and(|(made, _)| *made == now) {
                continue;
            }
            let data = numbers(&kept.ground, shelf, gpu, resources);
            let data = filled(
                gpu,
                "far ground",
                wgpu::BufferUsages::UNIFORM,
                bytemuck::bytes_of(&data),
            );
            let pictures = [&kept.paint].into_iter().chain(&shelf.views).zip(2..);
            let mut entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: data.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: buffer.buffer.as_entire_binding(),
                },
            ];
            entries.extend(pictures.map(|(view, binding)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            }));
            entries.extend(
                samplers
                    .iter()
                    .zip(6..)
                    .map(|(sampler, binding)| wgpu::BindGroupEntry {
                        binding,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    }),
            );
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("far ground"),
                layout: &self.layout,
                entries: &entries,
            });
            kept.group = Some((now, group));
        }
        shelf.update(gpu, work.encoder, resources, look.cut);
    }

    fn draw(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline) {
        let (frustum, camera) = (scene.look.view.frustum(), scene.look.camera.position);
        let mut is_bound = false;
        for (number, draw) in (0..).step_by(2).zip(&self.draws) {
            let Some(kept) = self.tiles.get(&draw.id) else {
                continue;
            };
            let Some((_, group)) = &kept.group else { continue };
            let mut is_set = false;
            for (bit, part) in kept.ground.parts.iter().enumerate() {
                let is_seen =
                    kept.shown >> bit & 1 != 0 && frustum.sees((part.centre - camera).as_vec3(), part.radius);
                if !is_seen {
                    continue;
                }
                if !is_bound {
                    is_bound = true;
                    pass.set_pipeline(pipeline);
                }
                if !is_set {
                    is_set = true;
                    pass.set_bind_group(OWN, group, &[]);
                    pass.set_vertex_buffer(0, kept.points.slice(..));
                    pass.set_index_buffer(kept.indices.slice(..), wgpu::IndexFormat::Uint32);
                }
                let number = number + (kept.under >> bit & 1);
                pass.draw_indexed(part.indices.clone(), 0, number..number + 1);
            }
        }
    }

    /// Draws what is seen of it.
    pub fn opaque(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(pipelines) = self.pipelines.as_ref().filter(|_| !self.draws.is_empty()) {
            self.draw(scene, pass, &pipelines.seen);
        }
    }

    /// The same into the early depth.
    pub fn depth(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        let early = self.pipelines.as_ref().and_then(|own| own.early.as_ref());
        if let Some(early) = early.filter(|_| !self.draws.is_empty()) {
            self.draw(scene, pass, early);
        }
    }
}

/// Asks for the textures of what is drawn.
pub(super) fn see(tiles: &[FarTile], camera: DVec3, resources: &mut Resources) {
    for tile in tiles.iter().filter(|tile| tile.shown != 0) {
        let distance = away(tile.ground.corner, tile.ground.side, camera);
        for layer in &tile.ground.layers {
            resources.see_material(layer.material, distance);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::MaterialId;

    fn square(layers: usize) -> FarGround {
        let layer = GroundLayer {
            material: MaterialId(0),
            size: 8.0,
            rotation: 0.0,
        };
        FarGround {
            origin: DVec3::new(500.0, 10.0, 500.0),
            corner: DVec2::ZERO,
            side: 1000.0,
            points: vec![FarPoint::default(); 4],
            indices: vec![0, 1, 2, 2, 1, 3],
            parts: vec![FarPart {
                indices: 0..6,
                centre: DVec3::ZERO,
                radius: 1.0,
            }],
            layers: vec![layer; layers],
            of_heights: false,
            paint_side: 2,
            weights: if layers == 1 {
                Vec::new()
            } else {
                (0..4 * layers).map(|sample| sample as u8).collect()
            },
        }
    }

    #[test]
    fn the_numbers_of_a_tile_are_those_of_the_shader() {
        let found = super::super::tests::struct_size(&FAR, "FarGround");
        assert_eq!(found, size_of::<Numbers>());
        assert_eq!(size_of::<FarPoint>(), 16);
    }

    #[test]
    fn four_materials_share_a_picture() {
        assert_eq!(square(1).paint(), (1, 1, vec![255, 0, 0, 0]));
        let (side, pictures, texels) = square(5).paint();
        assert_eq!((side, pictures, texels.len()), (2, 2, 32));
        assert_eq!(texels[..8], [0, 4, 8, 12, 1, 5, 9, 13]);
        assert_eq!(texels[16..24], [16, 0, 0, 0, 17, 0, 0, 0]);
    }

    #[test]
    fn a_tile_which_would_reach_out_of_its_buffers_is_known() {
        assert!(square(1).is_sound() && square(8).is_sound());
        assert!(!square(0).is_sound() && !square(9).is_sound());
        let bad = |change: fn(&mut FarGround)| {
            let mut ground = square(3);
            change(&mut ground);
            !ground.is_sound()
        };
        assert!(bad(|ground| ground.indices[0] = 4));
        assert!(bad(|ground| ground.parts[0].indices = 0..7));
        assert!(bad(|ground| {
            ground.weights.pop();
        }));
        assert!(bad(|ground| ground.weights.clear()));
        assert!(bad(|ground| ground.side = 0.0));
        assert!(bad(|ground| ground.origin.x = f64::NAN));
    }

    #[test]
    fn a_normal_keeps_its_way() {
        let point = FarPoint::new([0.0; 3], [0.6, 0.8, 0.0]);
        assert_eq!(point.normal, [76, 102, 0, 0]);
    }
}
