// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/snowdrifts.cpp,
// rendering/vulkan14/vulkan14snow.cpp, and the heights for the snow of rendering/common/skyocclusion.cpp
//! The ground around the camera seen from above: how high it is, what stands over it, which ways are kept clear, and how deep the
//! snow lies once the wind has worked it.
//!
//! The card draws what stands still from above, and works the drifts out of it. This is done anew only when something it is made of
//! has changed, in parts over several frames; until the last part is done the old map is used. Only a cut waits for nothing.

use glam::{DVec3, Mat4, Vec4};

use crate::batches::Way as Drawn;
use crate::buffers::Growing;
use crate::camera::Frustum;
use crate::effects::{Look, Scene, Setup, Work};
use crate::gpu::Gpu;
use crate::layouts::{EXACT, uniform_entry};
use crate::mesh::GpuVertex;
use crate::pipelines::{module, per_instance, per_vertex};
use crate::shaders::{Base, Program, SURFACE, wgsl};
use crate::shadows::{Casts, ShadowMap};
use crate::targets::{DEPTH, TEXTURE, depth_attachment, picture};

use super::{GroundInput, GroundSettings, Snow, WayKind};

pub(super) const ABOVE: Program = Program {
    name: "ground from above",
    own: &[
        wgsl!("surface"),
        wgsl!("moving"),
        wgsl!("ground/water"),
        wgsl!("windscreen/plain"),
        wgsl!("ground/above"),
    ],
    ..SURFACE
};
pub(super) const WAYS: Program = Program::new("ways", Base::None, &[wgsl!("ground/ways")]);
pub(super) const DRIFTS: Program = Program::new("drifts", Base::None, &[wgsl!("ground/drifts")]);

/// The scenery is seen from so far over the camera to as far under it, metres.
const HIGH: f32 = 500.0;
/// Share of the map the camera goes before it is made anew around it.
const MOVED: f64 = 0.07;
/// Parts the drifts are worked out in, one a frame.
const STRIPS: u32 = 4;
/// Seconds from one look at the scenery to the next while things arrive, and when nothing is known to have changed.
const HURRY: f32 = 0.5;
const REST: f32 = 30.0;
/// Changes after which the drifts are worked out again: metres of depth, share drifted, metres a second of the wind.
const DEPTH_STEP: f32 = 0.002;
const DRIFT_STEP: f32 = 0.01;
const WIND_STEP: f32 = 0.25;
/// The most pieces of ways in the map.
const MOST_WAYS: usize = 32_768;

const NUMBERS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
const WAY_SNOW: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// `DriftRules` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Rules {
    size: [u32; 4],
    space: [f32; 4],
    snow: [f32; 4],
    drift: [f32; 4],
}

/// A piece of a way as the card takes it: `Stretch` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Stretch {
    from_half: [f32; 4],
    to_kind: [f32; 4],
    snow: f32,
}

const STRETCH: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32];

/// Where a map lies: the corner with the least `x` and `z`, and the height the heights are counted from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Place(pub DVec3);

/// What the drifts are made of besides the scenery.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Key {
    depth: f32,
    drift: f32,
    wind: glam::Vec2,
}

impl Key {
    fn of(snow: &Snow) -> Self {
        Self {
            depth: snow.depth,
            drift: snow.drift,
            wind: snow.drift_wind,
        }
    }

    fn differs(&self, other: &Self) -> bool {
        (self.depth - other.depth).abs() > DEPTH_STEP
            || (self.depth > 0.0) != (other.depth > 0.0)
            || (self.drift - other.drift).abs() > DRIFT_STEP
            || self.wind.distance(other.wind) > WIND_STEP
    }
}

/// How far the next map is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Rest,
    /// This strip of the drifts is next.
    Drift(u32),
    /// This strip is smoothed next.
    Settle(u32),
}

#[derive(Debug)]
struct Cells {
    view: wgpu::TextureView,
    written: wgpu::BindGroup,
}

#[derive(Debug)]
struct Made {
    side: u32,
    texel: f32,
    top: wgpu::TextureView,
    ceiling: wgpu::TextureView,
    way: wgpu::TextureView,
    way_snow: wgpu::TextureView,
    rules: wgpu::Buffer,
    from_above: [wgpu::RenderPipeline; 2],
    ways: wgpu::RenderPipeline,
    ways_group: wgpu::BindGroup,
    ways_rules: wgpu::Buffer,
    stretches: Growing,
    kernels: [wgpu::ComputePipeline; 3],
    gathering: wgpu::BindGroup,
    drifting: wgpu::BindGroup,
    /// The map which is read, and the one being made.
    cells: [Cells; 2],
}

/// The map of the ground.
#[derive(Debug, Default)]
pub(super) struct GroundMap {
    made: Option<Made>,
    /// Which of the cells is read.
    front: usize,
    /// Where the map which is read lies.
    place: Option<Place>,
    /// Where the one being made will lie.
    next: Place,
    key: Key,
    step: Step,
    /// The number of the view from above in this frame.
    view: Option<usize>,
    at_once: bool,
    version: u64,
    way_snow: u64,
    since: f32,
    /// [`Look::still`] when the scenery was last looked at.
    held: u64,
}

impl GroundMap {
    pub fn set(&mut self, setup: &Setup<'_>, settings: &GroundSettings) {
        if !settings.cover || !setup.gpu.takes_effects() {
            *self = Self::default();
            return;
        }
        let same = |made: &Made| made.side == settings.map_size && made.texel == settings.map_texel;
        if setup.anew || !self.made.as_ref().is_some_and(same) {
            *self = Self {
                made: Some(Made::new(setup, settings.map_size, settings.map_texel)),
                ..Self::default()
            };
        }
    }

    /// The cells to read, and where they lie.
    pub fn cells(&self) -> Option<(&wgpu::TextureView, Place)> {
        let (made, place) = (self.made.as_ref()?, self.place?);
        Some((&made.cells[self.front].view, place))
    }

    /// Nothing is asked of the map: the next one is made from the beginning.
    pub fn rest(&mut self) {
        self.place = None;
        self.step = Step::Rest;
        self.view = None;
    }

    /// The same frame is seen from another place: the map is that of the first one.
    pub fn again(&mut self) {
        self.view = None;
        self.at_once = false;
    }

    /// Asks for a view from above when the map has to be made anew.
    pub fn views(&mut self, look: &Look<'_>, input: &GroundInput<'_>, views: &mut Vec<ShadowMap>) {
        self.view = None;
        self.at_once = false;
        let Some(made) = &self.made else { return };
        self.since += look.clock();
        let size = f64::from(made.texel) * f64::from(made.side);
        let camera = look.camera.position;
        let middle = |place: Place| place.0 + DVec3::new(size * 0.5, 0.0, size * 0.5);
        let away = self.place.map(|place| {
            let way = (camera - middle(place)).abs();
            (way.x.max(way.z) / size).max(way.y / f64::from(HIGH) * 0.5)
        });
        // so far that hardly anything of the old map is of use
        let lost = away.is_none_or(|away| away > 0.25);
        if !lost && !look.cut && self.step != Step::Rest {
            return;
        }
        let arrived = self.held != look.still && self.since > HURRY;
        let wanted = lost
            || look.cut
            || away.is_some_and(|away| away > MOVED)
            || self.version != input.version
            || arrived
            || self.since > REST;
        if !wanted {
            return;
        }
        self.at_once = lost || look.cut;
        self.held = look.still;
        self.version = input.version;
        self.since = 0.0;
        let texel = f64::from(made.texel);
        let corner = |along: f64| ((along - size * 0.5) / texel).floor() * texel;
        self.next = Place(DVec3::new(corner(camera.x), camera.y.floor(), corner(camera.z)));
        let to_corner = (self.next.0 - camera).as_vec3();
        let scale = 2.0 / size as f32;
        let deep = 1.0 / (2.0 * HIGH);
        // x to the right and z down in the picture, so a row of texels is one along x
        let rows = [
            [scale, 0.0, 0.0, -1.0 - to_corner.x * scale],
            [0.0, 0.0, -scale, 1.0 + to_corner.z * scale],
            [0.0, -deep, 0.0, 0.5 + to_corner.y * deep],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let clip = Mat4::from_cols_array_2d(&rows).transpose();
        self.view = Some(views.len());
        views.push(ShadowMap {
            clip,
            lookup: clip,
            volume: Frustum::of(&clip),
            texel: made.texel,
            least: made.texel * crate::shadows::LEAST,
            far: f32::INFINITY,
            casts: Casts::Above,
        });
    }

    /// Goes on with the next map.
    pub fn work(&mut self, work: &mut Work<'_, '_>, snow: &Snow, input: &GroundInput<'_>) {
        let Some(made) = &mut self.made else { return };
        let gpu = work.scene.gpu();
        if let Some(view) = self.view.take() {
            self.key = Key::of(snow);
            self.way_snow = input.way_snow_version;
            made.look_down(work, view);
            made.lay_ways(work, self.next, input);
            made.write(gpu, &self.key, 0);
            made.run(work, 0, made.side);
            self.step = Step::Drift(0);
            if !self.at_once {
                return;
            }
        } else if self.step == Step::Rest {
            let Some(place) = self.place else { return };
            let now = Key::of(snow);
            let cleared = self.way_snow != input.way_snow_version;
            if !cleared && !self.key.differs(&now) {
                return;
            }
            self.key = now;
            self.next = place;
            self.step = Step::Drift(0);
            if cleared {
                // the pictures from above are still those of this place
                self.way_snow = input.way_snow_version;
                made.lay_ways(work, place, input);
                made.write(gpu, &self.key, 0);
                made.run(work, 0, made.side);
                return;
            }
        }
        let rows = made.side.div_ceil(STRIPS * 8) * 8;
        if self.at_once {
            made.write(gpu, &self.key, 0);
            made.run(work, 1, made.side);
            made.run(work, 2 + 2 * (1 - self.front), made.side);
            self.done();
            return;
        }
        match self.step {
            Step::Rest => {}
            Step::Drift(strip) => {
                made.write(gpu, &self.key, strip * rows);
                made.run(work, 1, rows);
                self.step = if strip + 1 < STRIPS {
                    Step::Drift(strip + 1)
                } else {
                    Step::Settle(0)
                };
            }
            Step::Settle(strip) => {
                made.write(gpu, &self.key, strip * rows);
                made.run(work, 2 + 2 * (1 - self.front), rows);
                if strip + 1 < STRIPS {
                    self.step = Step::Settle(strip + 1);
                } else {
                    self.done();
                }
            }
        }
    }

    fn done(&mut self) {
        self.front = 1 - self.front;
        self.place = Some(self.next);
        self.step = Step::Rest;
    }
}

fn texture(gpu: &Gpu, label: &str, side: u32, layers: u32, format: wgpu::TextureFormat) -> wgpu::TextureView {
    let whole = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: layers,
        },
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        ..TEXTURE
    });
    whole.create_view(&wgpu::TextureViewDescriptor {
        dimension: (layers > 1).then_some(wgpu::TextureViewDimension::D2Array),
        ..wgpu::TextureViewDescriptor::default()
    })
}

impl Made {
    fn new(setup: &Setup<'_>, side: u32, texel: f32) -> Self {
        let gpu = setup.gpu;
        let device = &gpu.device;
        let uniform = |label, bytes| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let rules = uniform("drifts", size_of::<Rules>() as u64);
        let ways_rules = uniform("ways", 16);
        let deep = |label| picture(device, label, (side, side), DEPTH, 1);
        let (top, ceiling, way) = (deep("tops"), deep("ceilings"), deep("ways"));
        let way_snow = picture(device, "snow on ways", (side, side), WAY_SNOW, 1);
        let tops = texture(gpu, "heights", side, 1, NUMBERS);
        let drifted = texture(gpu, "drifted", side, 1, NUMBERS);

        // the kernels: each has a layout of its own, for a picture is written by one and read by the next
        let entry = |binding: u32| {
            let ty = |sample_type| wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            };
            let write = |view_dimension| wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: NUMBERS,
                view_dimension,
            };
            wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: match binding {
                    0 => uniform_entry(0, false, size_of::<Rules>()).ty,
                    1..=3 => ty(wgpu::TextureSampleType::Depth),
                    4..=6 => ty(EXACT),
                    7 => write(wgpu::TextureViewDimension::D2),
                    _ => write(wgpu::TextureViewDimension::D2Array),
                },
                count: None,
            }
        };
        let shader = module(gpu, &DRIFTS);
        let kernel = |name: &str, bindings: &[u32]| {
            let entries: Vec<_> = bindings.iter().map(|binding| entry(*binding)).collect();
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(name),
                entries: &entries,
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(name),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                })),
                module: &shader,
                entry_point: Some(name),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            });
            (layout, pipeline)
        };
        let group = |layout: &wgpu::BindGroupLayout, views: &[(u32, &wgpu::TextureView)]| {
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 0,
                resource: rules.as_entire_binding(),
            }];
            entries.extend(views.iter().map(|&(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            }));
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("drifts"),
                layout,
                entries: &entries,
            })
        };
        let gather = kernel("gather", &[0, 1, 2, 3, 4, 7]);
        let drift = kernel("drift", &[0, 5, 7]);
        let settle = kernel("settle", &[0, 5, 6, 8]);
        let gathering = group(
            &gather.0,
            &[(1, &top), (2, &ceiling), (3, &way), (4, &way_snow), (7, &tops)],
        );
        let drifting = group(&drift.0, &[(5, &tops), (7, &drifted)]);
        let cells = [0, 1].map(|_| {
            let view = texture(gpu, "ground", side, 2, NUMBERS);
            Cells {
                written: group(&settle.0, &[(5, &tops), (6, &drifted), (8, &view)]),
                view,
            }
        });

        let (ways, ways_group) = ways_pipeline(gpu, &ways_rules);
        Self {
            side,
            texel,
            from_above: from_above(setup),
            top,
            ceiling,
            way,
            way_snow,
            rules,
            ways,
            ways_group,
            ways_rules,
            stretches: Growing::new(gpu, "ways", wgpu::BufferUsages::VERTEX),
            kernels: [gather.1, drift.1, settle.1],
            gathering,
            drifting,
            cells,
        }
    }

    /// Height of the depth 0 of the pictures from above, over the base of the map.
    fn highest(&self) -> f32 {
        HIGH
    }

    fn write(&self, gpu: &Gpu, key: &Key, first_row: u32) {
        let blew = key.wind.length();
        let way = key.wind.normalize_or_zero();
        let rules = Rules {
            size: [self.side, first_row, 0, 0],
            space: [self.highest(), 2.0 * HIGH, self.texel, 0.0],
            snow: [key.depth, 0.0, 0.0, 0.0],
            drift: [way.x, way.y, key.drift, blew],
        };
        gpu.queue.write_buffer(&self.rules, 0, bytemuck::bytes_of(&rules));
    }

    /// Runs a kernel over so many rows: 0 gathers, 1 drifts, 2 and 4 smooth into the first or the second cells.
    fn run(&self, work: &mut Work<'_, '_>, what: usize, rows: u32) {
        let (kernel, group) = match what {
            0 => (&self.kernels[0], &self.gathering),
            1 => (&self.kernels[1], &self.drifting),
            2 => (&self.kernels[2], &self.cells[0].written),
            _ => (&self.kernels[2], &self.cells[1].written),
        };
        let mut pass = work.encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("drifts"),
            timestamp_writes: None,
        });
        pass.set_pipeline(kernel);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(self.side.div_ceil(8), rows.div_ceil(8), 1);
    }

    /// The scenery from above: its tops, and the lowest of what faces down.
    fn look_down(&self, work: &mut Work<'_, '_>, view: usize) {
        let scene: &Scene<'_> = work.scene;
        for (target, pipeline) in [&self.top, &self.ceiling].into_iter().zip(&self.from_above) {
            let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("from above"),
                depth_stencil_attachment: Some(depth_attachment(target, 1.0)),
                ..wgpu::RenderPassDescriptor::default()
            });
            scene.bind(&mut pass);
            let painter = &scene.painter;
            if let Some(list) = painter.lists.casters.get(view) {
                painter.view(&mut pass, view as u32);
                // snow falls through trees and fences
                painter.batches(&mut pass, list, |batch| {
                    (batch.way == Drawn::Solid).then_some(pipeline.into())
                });
            }
        }
    }

    /// Tracks and roads, by the height each keeps the snow under.
    fn lay_ways(&mut self, work: &mut Work<'_, '_>, place: Place, input: &GroundInput<'_>) {
        let gpu = work.scene.gpu();
        let size = self.texel * self.side as f32;
        let stretches: Vec<Stretch> = input
            .ways
            .iter()
            .filter_map(|way| {
                let (from, to) = ((way.from - place.0).as_vec3(), (way.to - place.0).as_vec3());
                let half = way.half_width.clamp(0.0, 50.0);
                let reach = half + 4.0;
                let near = |a: f32, b: f32| a.min(b) < size + reach && a.max(b) > -reach;
                let there = from.is_finite()
                    && to.is_finite()
                    && half.is_finite()
                    && near(from.x, to.x)
                    && near(from.z, to.z);
                there.then(|| Stretch {
                    from_half: from.extend(half).to_array(),
                    to_kind: to
                        .extend(match way.kind {
                            WayKind::Rails => 1.0,
                            WayKind::Road => 2.0,
                        })
                        .to_array(),
                    snow: way
                        .snow
                        .filter(|snow| snow.is_finite())
                        .map_or(-1.0, |snow| snow.clamp(0.0, 9.0)),
                })
            })
            .take(MOST_WAYS)
            .collect();
        self.stretches.write(gpu, &stretches);
        let rules = [size, self.highest(), 2.0 * HIGH, self.texel];
        gpu.queue
            .write_buffer(&self.ways_rules, 0, bytemuck::bytes_of(&rules));
        let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ways"),
            color_attachments: &[crate::targets::colour_attachment(&self.way_snow)],
            depth_stencil_attachment: Some(depth_attachment(&self.way, 0.0)),
            ..wgpu::RenderPassDescriptor::default()
        });
        if !stretches.is_empty() {
            pass.set_pipeline(&self.ways);
            pass.set_bind_group(0, &self.ways_group, &[]);
            pass.set_vertex_buffer(0, self.stretches.buffer.slice(..));
            pass.draw(0..4, 0..stretches.len() as u32);
        }
    }
}

/// The pipelines which draw things from above: their tops, and what faces down.
fn from_above(setup: &Setup<'_>) -> [wgpu::RenderPipeline; 2] {
    let (gpu, device) = (setup.gpu, &setup.gpu.device);
    let layout = setup
        .layouts
        .scene(gpu, "from above", Some(&setup.layouts.material), true);
    let shader = module(gpu, &ABOVE);
    let constants = setup.shape.switches.constants();
    let options = wgpu::PipelineCompilationOptions {
        constants: &constants,
        ..wgpu::PipelineCompilationOptions::default()
    };
    [
        ("vs_ground_top", None),
        ("vs_ground_ceiling", Some("fs_ground_ceiling")),
    ]
    .map(|(vertex, fragment)| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("from above"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some(vertex),
                compilation_options: options.clone(),
                buffers: &[per_vertex(size_of::<GpuVertex>(), &GpuVertex::ATTRIBUTES)],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: fragment.map(|entry| wgpu::FragmentState {
                module: &shader,
                entry_point: Some(entry),
                compilation_options: options.clone(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        })
    })
}

fn ways_pipeline(gpu: &Gpu, rules: &wgpu::Buffer) -> (wgpu::RenderPipeline, wgpu::BindGroup) {
    let device = &gpu.device;
    let shader = module(gpu, &WAYS);
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ways"),
        entries: &[uniform_entry(0, false, 16)],
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ways"),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: rules.as_entire_binding(),
        }],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ways"),
        layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ways"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_way"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[per_instance(size_of::<Stretch>(), &STRETCH)],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            // the depth counts down from the top: the lowest height is the largest
            depth_compare: Some(wgpu::CompareFunction::Greater),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_way"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(WAY_SNOW.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    (pipeline, group)
}

/// What the shaders need to find a place in the map: `origin` and `map` of `GroundData`.
pub(super) fn numbers(place: Option<Place>, camera: DVec3, settings: &GroundSettings) -> [Vec4; 2] {
    let Some(Place(corner)) = place else {
        return [Vec4::ZERO, Vec4::new(1.0, 1.0, 0.0, 1.0)];
    };
    let size = settings.map_texel * settings.map_size as f32;
    // the camera may be this far from the middle before the map follows it
    let reach = size * (0.5 - MOVED as f32 - 0.02);
    [
        (camera - corner).as_vec3().extend(1.0),
        Vec4::new(settings.map_size as f32, settings.map_texel, reach, reach * 0.2),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn small_changes_of_the_snow_do_not_make_new_drifts() {
        let key = Key {
            depth: 0.1,
            drift: 0.5,
            wind: Vec2::new(0.0, 6.0),
        };
        assert!(!key.differs(&Key { depth: 0.1015, ..key }));
        assert!(key.differs(&Key { depth: 0.103, ..key }));
        assert!(key.differs(&Key { drift: 0.52, ..key }));
        assert!(key.differs(&Key {
            wind: Vec2::new(0.4, 6.0),
            ..key
        }));
        let bare = Key { depth: 0.0, ..key };
        assert!(
            bare.differs(&Key { depth: 0.001, ..key }),
            "the first snow is seen at once"
        );
    }

    #[test]
    fn the_map_reaches_around_the_camera_wherever_it_stands_in_it() {
        let settings = GroundSettings::default();
        let size = settings.map_texel * settings.map_size as f32;
        let [_, map] = numbers(Some(Place(DVec3::ZERO)), DVec3::ONE, &settings);
        assert!(map.z + MOVED as f32 * size < size * 0.5);
        assert_eq!(numbers(None, DVec3::ONE, &settings)[0].w, 0.0);
    }
}
