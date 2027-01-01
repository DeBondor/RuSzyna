// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/gpuparticles.cpp, rendering/vulkan14/vulkan14particles.cpp
//! The particles on the card: the store, the programs which move, sort and light them, and their drawing.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec3, Vec4, Vec4Swizzles};

use super::arc_settings::ArcSettings;
use super::arcing::ElectricArc;
use super::births::{Air, Budget, STYLES, Sight, Stock, StyleData};
use super::emitters::{Passing, wishes};
use super::puff;
use super::{ParticleSettings, SPARK_LIMIT};
use crate::buffers::Growing;
use crate::effects::{Look, Setup, Work};
use crate::gpu::Gpu;
use crate::layouts::{EXACT, Layouts, OWN, SMOOTH, picture_entry, sampler_entry, uniform_entry};
use crate::pipelines::{Kind, Mix, make, module, per_instance, whole};
use crate::shaders::{Base, Program, wgsl};
use crate::targets::{COLOUR, colour_attachment, picture};

pub(super) const SIMULATE: Program = Program::new("particles", Base::None, &[wgsl!("particles/simulate")]);
pub(super) const LIT: Program = Program::new(
    "light of particles",
    Base::Lit,
    &[wgsl!("particles/air"), wgsl!("particles/lit")],
);
pub(super) const PUFFS: Program = Program {
    effects: &[wgsl!("particles/behind")],
    without: &[wgsl!("particles/nothing_behind")],
    ..Program::new(
        "puffs",
        Base::Lit,
        &[wgsl!("particles/air"), wgsl!("particles/puffs")],
    )
};

/// Trains which push the air.
const TRAINS: usize = 16;
/// Steps of the depth the particles are sorted by.
const BUCKETS: u64 = 2048;
/// Puffs in a row of the pictures of their light.
const ROW: u32 = 256;
/// How long a spark leaves its streak, seconds.
const STREAK: f32 = 0.022;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct TrainData {
    middle: Vec4,
    front: Vec4,
    velocity: Vec4,
}

/// `Step` of `simulate.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct StepData {
    step: Vec4,
    wind: Vec4,
    counts: [u32; 4],
    origin: Vec4,
    planes: [Vec4; 5],
    trains: [TrainData; TRAINS],
    glow: [[f32; 4]; 4],
}

/// What is drawn of a particle: `Shown` of the shaders.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct ShownData {
    place: [f32; 4],
    shape: [f32; 4],
    colour: [f32; 4],
}

const SHOWN: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
const SHOWN_BYTES: u64 = size_of::<ShownData>() as u64;

/// The planes of what is seen, the last one of them looking along the view: `C++ gpu_particles::planes`.
fn planes(clip: &Mat4) -> [Vec4; 5] {
    let rows = clip.transpose();
    [
        rows.w_axis + rows.x_axis,
        rows.w_axis - rows.x_axis,
        rows.w_axis + rows.y_axis,
        rows.w_axis - rows.y_axis,
        rows.w_axis,
    ]
    .map(|plane| plane / plane.xyz().length().max(1e-12))
}

/// What a frame draws.
#[derive(Clone, Copy, Debug, Default)]
struct Now {
    /// Puffs there are at most.
    puffs: u32,
    sparks: bool,
    streaks: u32,
}

/// Smoke, steam, dust, leaves and sparks.
#[derive(Debug)]
pub(super) struct Smoke {
    stock: Stock,
    now: Now,
    /// Room for puffs in the store.
    room: u32,
    births: Growing,
    streaks: Growing,
    step: wgpu::Buffer,
    styles: wgpu::Buffer,
    /// The styles on the card.
    sent: Vec<StyleData>,
    soft: wgpu::Buffer,
    particles: wgpu::Buffer,
    depths: wgpu::Buffer,
    buckets: wgpu::Buffer,
    sorted: wgpu::Buffer,
    shown: wgpu::Buffer,
    draws: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    bear: wgpu::ComputePipeline,
    go: wgpu::ComputePipeline,
    sum: wgpu::ComputePipeline,
    sort: wgpu::ComputePipeline,
    order: wgpu::ComputePipeline,
    lights: [wgpu::TextureView; 2],
    lit: wgpu::RenderPipeline,
    lit_group: wgpu::BindGroup,
    puff_layout: wgpu::BindGroupLayout,
    puff_group: wgpu::BindGroup,
    puff: Option<wgpu::RenderPipeline>,
    spark: Option<wgpu::RenderPipeline>,
}

/// Whether the card can move particles at all: some take fewer buffers in a program.
pub(super) fn can(gpu: &Gpu) -> bool {
    let limits = gpu.device.limits();
    limits.max_storage_buffers_per_shader_stage >= 7
        && limits.max_compute_invocations_per_workgroup >= 256
        && limits.max_compute_workgroup_size_x >= 256
}

fn storage(binding: u32, stages: wgpu::ShaderStages, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn whole_buffer(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn view_entry(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

impl Smoke {
    /// Room for so many puffs, and for the sparks.
    pub fn new(gpu: &Gpu, layouts: &Layouts, room: u32) -> Self {
        let device = &gpu.device;
        let buffer = |label, size: u64, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as U;
        let places = u64::from(room + SPARK_LIMIT);
        let particles = buffer("particles", places * 64, U::STORAGE | U::COPY_DST);
        let depths = buffer("depths of particles", places * 4, U::STORAGE);
        let buckets = buffer("steps of particles", BUCKETS * 4, U::STORAGE | U::COPY_DST);
        let sorted = buffer("order of particles", places * 8, U::STORAGE);
        let shown = buffer("shown particles", places * SHOWN_BYTES, U::STORAGE | U::VERTEX);
        let draws = buffer("draws of particles", 32, U::STORAGE | U::INDIRECT);
        let step = buffer(
            "step of particles",
            size_of::<StepData>() as u64,
            U::UNIFORM | U::COPY_DST,
        );
        let styles = buffer(
            "styles of particles",
            (STYLES * size_of::<StyleData>()) as u64,
            U::UNIFORM | U::COPY_DST,
        );
        let soft = buffer("look of puffs", 16, U::UNIFORM | U::COPY_DST);

        let compute = wgpu::ShaderStages::COMPUTE;
        let uniform = |binding, bytes| wgpu::BindGroupLayoutEntry {
            visibility: compute,
            ..uniform_entry(binding, false, bytes)
        };
        let mut entries = vec![
            uniform(0, size_of::<StepData>()),
            uniform(1, STYLES * size_of::<StyleData>()),
        ];
        entries.extend((2..=8).map(|binding| storage(binding, compute, binding == 3)));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particles"),
            entries: &entries,
        });
        let own = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("particles"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let simulate = module(gpu, &SIMULATE);
        let pipeline = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&own),
                module: &simulate,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };

        let lights = ["light of lamps on particles", "where lamps shine from"]
            .map(|label| picture(device, label, (ROW, room.div_ceil(ROW)), COLOUR, 1));
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let lit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light of particles"),
            entries: &[storage(0, fragment, true), storage(1, fragment, true)],
        });
        let lit = whole(
            device,
            &layouts.scene(gpu, "light of particles", Some(&lit_layout), false),
            &module(gpu, &LIT),
            ("vs_lit", "fs_lit"),
            &[Some(COLOUR.into()), Some(COLOUR.into())],
            &[],
            false,
        );
        let in_corners = |binding| wgpu::BindGroupLayoutEntry {
            visibility: wgpu::ShaderStages::VERTEX,
            ..picture_entry(binding, EXACT)
        };
        let puff_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("puffs"),
            entries: &[
                uniform_entry(0, false, 16),
                picture_entry(1, SMOOTH),
                sampler_entry(2, wgpu::SamplerBindingType::Filtering),
                in_corners(3),
                in_corners(4),
            ],
        });
        let puffs = puff::picture(gpu);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("puffs"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let puff_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("puffs"),
            layout: &puff_layout,
            entries: &[
                whole_buffer(0, &soft),
                view_entry(1, &puffs),
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                view_entry(3, &lights[0]),
                view_entry(4, &lights[1]),
            ],
        });
        let lit_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light of particles"),
            layout: &lit_layout,
            entries: &[whole_buffer(0, &shown), whole_buffer(1, &draws)],
        });
        Self {
            stock: Stock::new(room + SPARK_LIMIT),
            now: Now::default(),
            room,
            births: Growing::new(gpu, "births of particles", U::STORAGE),
            streaks: Growing::new(gpu, "arcs", U::VERTEX),
            bear: pipeline("cs_bear"),
            go: pipeline("cs_move"),
            sum: pipeline("cs_sum"),
            sort: pipeline("cs_sort"),
            order: pipeline("cs_order"),
            puff: None,
            spark: None,
            sent: Vec::new(),
            step,
            styles,
            soft,
            particles,
            depths,
            buckets,
            sorted,
            shown,
            draws,
            layout,
            lights,
            lit,
            lit_group,
            puff_layout,
            puff_group,
        }
    }

    pub fn room(&self) -> u32 {
        self.room
    }

    /// Something is in the air.
    pub fn is_busy(&self) -> bool {
        self.stock.places.living() > 0
    }

    /// Makes the pipelines for the passes of the scene.
    pub fn shape(&mut self, setup: &Setup<'_>) {
        if !setup.anew && self.puff.is_some() {
            return;
        }
        let gpu = setup.gpu;
        let layout = setup.layouts.scene(gpu, "puffs", Some(&self.puff_layout), false);
        let module = module(gpu, &PUFFS);
        let buffers = [per_instance(size_of::<ShownData>(), &SHOWN)];
        let kind = Kind {
            vertex: "vs_puff",
            fragment: "fs_puff",
            buffers: &buffers,
            ..Kind::sprite("puff", &layout, &module, Mix::Over)
        };
        self.puff = Some(make(&gpu.device, setup.shape, &kind));
        let kind = Kind {
            label: "spark",
            vertex: "vs_spark",
            fragment: "fs_spark",
            mix: Mix::Add,
            ..kind
        };
        self.spark = Some(make(&gpu.device, setup.shape, &kind));
    }

    /// The births, the movement and the order of the frame.
    pub fn prepare(&mut self, work: &mut Work<'_, '_>, settings: &ParticleSettings, wind: Vec3) {
        let look = work.scene.look;
        let (gpu, input) = (look.gpu, &look.frame.particles);
        let camera = look.camera.position;
        let mut all = Vec::new();
        wishes(
            input.emitters,
            input.passing,
            (input.arcs, input.arcing),
            camera,
            settings.wake_distance,
            &mut all,
        );
        let sane = |value: f32, otherwise: f32| if value.is_finite() { value } else { otherwise };
        let air = Air {
            wind,
            temperature: sane(input.temperature, 15.0),
            overcast: sane(look.frame.sky.overcast, 0.0).clamp(0.0, 2.0),
        };
        let half = (look.camera.fov * 0.5).tan();
        let sight = Sight {
            camera,
            half,
            aspect: look.camera.aspect_in(look.drawn),
            height: look.drawn.1 as f32,
        };
        let budget = Budget {
            puffs: settings.puffs,
            // the file of an installation can only ask for fewer than usual: the card has no room for more
            sparks: (settings.sparks as f32
                * (input.arcing.sparks_max / ArcSettings::USUAL.sparks_max).clamp(0.0, 1.0))
                as u32,
            layers: settings.layers,
            density: settings.density,
        };
        let dt = look.elapsed.min(0.25);
        self.stock.step(&all, &sight, &air, &budget, dt);
        let places = &self.stock.places;
        self.now = Now {
            puffs: (places.living() - places.sparks()) as u32,
            sparks: places.sparks() > 0,
            streaks: self.draw_arcs(look),
        };
        if self.stock.emptied {
            work.encoder.clear_buffer(&self.particles, 0, None);
        }
        if self.stock.places.top() == 0 {
            return;
        }
        self.send(look, &air, dt);
        self.dispatch(gpu, work.encoder);
    }

    /// The buffers of the frame.
    fn send(&mut self, look: &Look<'_>, air: &Air, dt: f32) {
        let gpu = look.gpu;
        let camera = look.camera.position;
        let origin = (self.stock.origin - camera).as_vec3();
        let trains = trains(look.frame.particles.passing, camera, self.stock.origin);
        let mut data = StepData {
            step: Vec4::new(dt, self.stock.shift.x, self.stock.shift.y, self.stock.shift.z),
            wind: air.wind.extend(look.frame.time.rem_euclid(3600.0) as f32),
            counts: [
                self.stock.places.top() as u32,
                self.stock.births.len() as u32,
                self.room,
                trains.len() as u32,
            ],
            origin: origin.extend(STREAK),
            planes: planes(&look.view.clip),
            trains: [TrainData::default(); TRAINS],
            glow: look.frame.particles.arcing.glow(),
        };
        data.trains[..trains.len()].copy_from_slice(&trains);
        gpu.queue.write_buffer(&self.step, 0, bytemuck::bytes_of(&data));
        if self.sent != self.stock.styles {
            self.sent.clone_from(&self.stock.styles);
            gpu.queue
                .write_buffer(&self.styles, 0, bytemuck::cast_slice(&self.sent));
        }
        let soft = Vec4::new(look.settings.particles.soft, 0.0, 0.0, 0.0);
        gpu.queue.write_buffer(&self.soft, 0, bytemuck::bytes_of(&soft));
        self.births.write(gpu, &self.stock.births);
    }

    fn dispatch(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder) {
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particles"),
            layout: &self.layout,
            entries: &[
                whole_buffer(0, &self.step),
                whole_buffer(1, &self.styles),
                whole_buffer(2, &self.particles),
                whole_buffer(3, &self.births.buffer),
                whole_buffer(4, &self.depths),
                whole_buffer(5, &self.buckets),
                whole_buffer(6, &self.sorted),
                whole_buffer(7, &self.shown),
                whole_buffer(8, &self.draws),
            ],
        });
        encoder.clear_buffer(&self.buckets, 0, None);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("particles"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &group, &[]);
        let groups = |count: usize| (count as u32).div_ceil(64);
        let top = groups(self.stock.places.top());
        for (pipeline, count) in [
            (&self.bear, groups(self.stock.births.len())),
            (&self.go, top),
            (&self.sum, 1),
            (&self.sort, top),
            (&self.order, top),
        ] {
            if count > 0 {
                pass.set_pipeline(pipeline);
                pass.dispatch_workgroups(count, 1, 1);
            }
        }
    }

    /// The light of the lamps and the shade on each puff. The maps of the shadows are there now.
    pub fn light(&self, work: &mut Work<'_, '_>) {
        if self.now.puffs == 0 {
            return;
        }
        let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("light of particles"),
            color_attachments: &[
                colour_attachment(&self.lights[0]),
                colour_attachment(&self.lights[1]),
            ],
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_scissor_rect(
            0,
            0,
            ROW,
            self.now.puffs.div_ceil(ROW).min(self.room.div_ceil(ROW)),
        );
        pass.set_pipeline(&self.lit);
        work.scene.bind(&mut pass);
        pass.set_bind_group(OWN, &self.lit_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// The puffs and the leaves.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(pipeline) = self.puff.as_ref().filter(|_| self.now.puffs > 0) {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(OWN, &self.puff_group, &[]);
            pass.set_vertex_buffer(0, self.shown.slice(..));
            pass.draw_indirect(&self.draws, 0);
        }
    }

    /// What glows. It comes last, for it is added to all the rest.
    pub fn draw_glowing(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(pipeline) = &self.spark else { return };
        if !self.now.sparks && self.now.streaks == 0 {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(OWN, &self.puff_group, &[]);
        if self.now.sparks {
            pass.set_vertex_buffer(0, self.shown.slice(u64::from(self.room) * SHOWN_BYTES..));
            pass.draw_indirect(&self.draws, 16);
        }
        if self.now.streaks > 0 {
            pass.set_vertex_buffer(0, self.streaks.buffer.slice(..));
            pass.draw(0..4, 0..self.now.streaks);
        }
    }

    /// Writes the zigzags and the glow of the arcs. Gives how many instances there are.
    fn draw_arcs(&mut self, look: &Look<'_>) -> u32 {
        let (time, camera) = (look.frame.time, look.camera.position);
        let mut streaks = Vec::new();
        for arc in arcs(look.frame.particles.arcs, camera) {
            arc_streaks(arc, look.frame.particles.arcing, time, camera, &mut streaks);
        }
        self.streaks.write(look.gpu, &streaks);
        streaks.len() as u32
    }
}

/// The arcs near enough to be seen as more than a point.
fn arcs(arcs: &[ElectricArc], camera: DVec3) -> impl Iterator<Item = &ElectricArc> {
    arcs.iter()
        .filter(move |arc| arc.is_sound() && (arc.position - camera).length() < 3000.0)
        .take(64)
}

/// Five short zigzags from the contact, others with each flicker, and the glow around them.
fn arc_streaks(
    arc: &ElectricArc,
    settings: &ArcSettings,
    time: f64,
    camera: DVec3,
    streaks: &mut Vec<ShownData>,
) {
    let centre = (arc.position - camera).as_vec3();
    let bright = arc.brightness(time, settings);
    let mut dice = rsz_core::Rng::named(arc.id ^ (time * 30.0) as u64, "arc");
    let mut draw = || dice.range(-1.0, 1.0) as f32;
    // brighter than white, so that the glow of the picture takes it further
    let core = settings
        .core_color
        .truncate()
        .max(Vec3::ZERO)
        .powf(2.2)
        .min(Vec3::splat(1000.0));
    let core =
        core * (settings.core_color.w / ArcSettings::USUAL.core_color.w).clamp(0.0, 1.2) * (0.4 + bright);
    let reach = (settings.arc_core_size[0] + settings.arc_core_size[1] * bright).clamp(0.0, 10.0);
    for _ in 0..5 {
        let mut point = centre;
        for _ in 0..4 {
            let step = Vec3::new(draw(), draw(), draw()) * (reach * 0.5);
            streaks.push(ShownData {
                place: (point + step).extend(0.012 + 0.02 * bright).to_array(),
                shape: (-step).extend(0.0).to_array(),
                colour: core.extend(1.0).to_array(),
            });
            point += step;
        }
    }
    streaks.push(ShownData {
        place: centre.extend(0.6 + 0.9 * bright).to_array(),
        shape: [0.0, 0.0, 0.0, 1.0],
        colour: (arc.colour(time, settings) * 7.0 * bright).extend(1.0).to_array(),
    });
}

/// The trains nearest to the camera, as the card takes them.
fn trains(passing: &[Passing], camera: DVec3, origin: DVec3) -> Vec<TrainData> {
    let mut near: Vec<(f64, &Passing)> = passing
        .iter()
        .filter(|vehicle| vehicle.is_sound() && vehicle.speed.abs() > 1.0)
        .map(|vehicle| ((vehicle.middle - camera).length(), vehicle))
        .filter(|(distance, _)| *distance < 400.0)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.iter()
        .take(TRAINS)
        .map(|(_, vehicle)| {
            let half = (vehicle.size * 0.5).clamp(Vec3::splat(0.2), Vec3::new(100.0, 5.0, 5.0));
            let front = vehicle.front.normalize();
            // the axis across is taken level
            let front = Vec3::new(front.x, 0.0, front.z).normalize_or(Vec3::Z);
            let middle = (vehicle.middle - origin).as_vec3() + Vec3::Y * half.z;
            TrainData {
                middle: middle.extend(half.x),
                front: front.extend(half.y),
                velocity: (front * vehicle.speed.clamp(-150.0, 150.0)).extend(half.z),
            }
        })
        .collect()
}

/// Whether a scene has anything for the smoke to do.
pub(super) fn is_asked(look: &Look<'_>) -> bool {
    let input = &look.frame.particles;
    !input.emitters.is_empty() || !input.passing.is_empty() || !input.arcs.is_empty()
}
