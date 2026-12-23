// SPDX-License-Identifier: MPL-2.0
//! Puts a frame together: collects what is seen, sends it to the card, and records the passes one after another.

use glam::{DVec3, Mat4, Vec2, Vec3};
use wgpu::util::DeviceExt;

use crate::avatar::body::Body;
use crate::buffers::Growing;
use crate::camera::{View, jitter};
use crate::collect::{Batch, Collector, Counts, Eye, Way};
use crate::frame::Frame;
use crate::gpu::Gpu;
use crate::ids::TextureId;
use crate::lights::{self, Clusters, Darkness, LampData};
use crate::overlay::{Overlay, OverlayPainter};
use crate::pipelines::{Layouts, Pipelines, Shape};
use crate::post::{BLOOM_SHARE, ExposureRules, Post};
use crate::resources::Resources;
use crate::scenery::{Scenery, WireData};
use crate::settings::{AntiAliasing, Settings};
use crate::shadows::{self, ShadowMap};
use crate::sky::SkyKeeper;
use crate::sky::light::SkyLight;
use crate::skyview::{MAP_LEVELS, SkyPictures};
use crate::targets::{COLOUR, DEPTH, Layers, TEXTURE, picture};
use crate::uniforms::{self, FrameData};
use crate::upscale::{PlainScale, TemporalAa, UpscaleInputs, Upscaler};

/// Where a frame is drawn to.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    /// The picture of the window, or any other.
    pub view: &'a wgpu::TextureView,
    /// Its format. A format without sRGB is taken to be shown as if it had it.
    pub format: wgpu::TextureFormat,
    /// Its width and height.
    pub size: (u32, u32),
}

/// What a frame was made of.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Things, triangles, lamps.
    pub counts: Counts,
    /// Size the scene was drawn at.
    pub drawn: (u32, u32),
    /// Bytes of textures and models sent.
    pub uploaded: u64,
    /// How bright the scene is, by the sky: about 1.25 at noon and 0.1 at night. Below 0.3 or so lamps are lit.
    pub luminance: f32,
}

/// The pictures of the last frame, for effects and tests.
#[derive(Clone, Copy, Debug)]
pub struct Pictures<'a> {
    /// Linear light at the size the scene was drawn at.
    pub colour: &'a wgpu::TextureView,
    /// Depth, 1 at the near plane.
    pub depth: &'a wgpu::TextureView,
    /// Movement.
    pub motion: &'a wgpu::TextureView,
    /// Reactive mask.
    pub reactive: &'a wgpu::TextureView,
    /// Normal and roughness.
    pub normal: Option<&'a wgpu::TextureView>,
    /// Albedo.
    pub albedo: Option<&'a wgpu::TextureView>,
    /// One texel.
    pub exposure: &'a wgpu::TextureView,
}

/// The pictures which go with the sizes.
#[derive(Debug)]
struct Canvases {
    drawn: (u32, u32),
    shown: (u32, u32),
    shape: Shape,
    /// With several samples a pixel, if there are.
    many: Option<Layers>,
    one: Layers,
    /// What the upscaler makes, if it is used.
    scaled: Option<wgpu::TextureView>,
}

/// The maps of the shadows.
#[derive(Debug)]
struct ShadowTexture {
    all: wgpu::TextureView,
    layers: Vec<wgpu::TextureView>,
    size: u32,
}

/// What is remembered of the last frame.
#[derive(Clone, Copy, Debug)]
struct Past {
    position: DVec3,
    steady_clip: Mat4,
}

#[derive(Debug)]
struct Buffers {
    frame: Growing,
    instances: Growing,
    order: Growing,
    lamps: Growing,
    clusters: Growing,
    bones: Growing,
    passes: Growing,
    glows: Growing,
    wires: Growing,
}

/// Bytes between the views of two passes.
const PASS: usize = 256;

/// Draws the frames.
#[derive(Debug)]
pub struct Renderer {
    /// The graphics card.
    pub gpu: Gpu,
    /// Textures, materials, models.
    pub resources: Resources,
    /// What stands still.
    pub scenery: Scenery,
    settings: Settings,
    layouts: Layouts,
    pipelines: Pipelines,
    post: Post,
    painter: OverlayPainter,
    upscaler: Box<dyn Upscaler>,
    /// The application has put it in, so the settings don't change it.
    own_upscaler: bool,
    canvases: Option<Canvases>,
    shadow_texture: ShadowTexture,
    no_shadows: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    sky: SkyPictures,
    keeper: SkyKeeper,
    collector: Collector,
    clusters: Clusters,
    buffers: Buffers,
    body: [wgpu::Buffer; 2],
    past: Option<Past>,
    cloud_drift: DVec3,
    number: u64,
}

fn shadow_texture(gpu: &Gpu, size: u32, layers: u32) -> ShadowTexture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadows"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: layers },
        format: DEPTH,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        ..TEXTURE
    });
    let layer = |index| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_array_layer: index,
            array_layer_count: Some(1),
            ..wgpu::TextureViewDescriptor::default()
        })
    };
    ShadowTexture {
        all: texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..wgpu::TextureViewDescriptor::default()
        }),
        layers: (0..layers).map(layer).collect(),
        size,
    }
}

impl Renderer {
    /// A renderer with nothing in it. The pipelines are made here, which can take a second.
    pub fn new(gpu: &Gpu, settings: Settings) -> Self {
        let settings = settings.checked();
        let device = &gpu.device;
        let layouts = Layouts::new(device);
        let resources = Resources::new(gpu);
        let shape = shape_of(gpu, &settings);
        let body = Body::person();
        let of_body = |label, contents, usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage })
        };
        let growing = |label, usage| Growing::new(gpu, label, usage);
        let (storage, vertex) = (wgpu::BufferUsages::STORAGE, wgpu::BufferUsages::VERTEX);
        Self {
            pipelines: Pipelines::new(gpu, &layouts, &resources.layout, shape),
            layouts,
            resources,
            scenery: Scenery::default(),
            post: Post::new(gpu),
            painter: OverlayPainter::new(gpu),
            upscaler: upscaler_of(gpu, &settings),
            own_upscaler: false,
            canvases: None,
            shadow_texture: shadow_texture(gpu, 16, 1),
            no_shadows: shadow_texture(gpu, 1, 1).all,
            shadow_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("shadows"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..wgpu::SamplerDescriptor::default()
            }),
            sky: SkyPictures::new(gpu),
            keeper: SkyKeeper::default(),
            collector: Collector::new(body.indices.len() as u32),
            clusters: Clusters::default(),
            buffers: Buffers {
                frame: growing("frame", wgpu::BufferUsages::UNIFORM),
                instances: growing("instances", storage),
                order: growing("order", storage),
                lamps: growing("lamps", storage),
                clusters: growing("clusters", storage),
                bones: growing("bones", storage),
                passes: growing("passes", wgpu::BufferUsages::UNIFORM),
                glows: growing("glows", vertex),
                wires: growing("wires", vertex),
            },
            body: [
                of_body("person", bytemuck::cast_slice(&body.vertices), vertex),
                of_body("person", bytemuck::cast_slice(&body.indices), wgpu::BufferUsages::INDEX),
            ],
            past: None,
            cloud_drift: DVec3::ZERO,
            number: 0,
            settings,
            gpu: gpu.clone(),
        }
    }

    /// The settings in use.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Other settings from the next frame on. A change of the anti-aliasing makes the pipelines anew, the rest costs nothing.
    pub fn set_settings(&mut self, settings: Settings) {
        let settings = settings.checked();
        if settings.anti_aliasing != self.settings.anti_aliasing && !self.own_upscaler {
            self.upscaler = upscaler_of(&self.gpu, &settings);
        }
        let shape = shape_of(&self.gpu, &settings);
        if shape != self.pipelines.shape {
            self.pipelines = Pipelines::new(&self.gpu, &self.layouts, &self.resources.layout, shape);
        }
        self.settings = settings;
    }

    /// Takes another upscaler in place of the one the settings ask for. `None` goes back to that.
    pub fn set_upscaler(&mut self, upscaler: Option<Box<dyn Upscaler>>) {
        self.own_upscaler = upscaler.is_some();
        self.upscaler = upscaler.unwrap_or_else(|| upscaler_of(&self.gpu, &self.settings));
    }

    /// The pictures of the last frame.
    pub fn pictures(&self) -> Option<Pictures<'_>> {
        self.canvases.as_ref().map(|canvases| Pictures {
            colour: &canvases.one.colour,
            depth: &canvases.one.depth,
            motion: &canvases.one.motion,
            reactive: &canvases.one.reactive,
            normal: canvases.one.normal.as_ref(),
            albedo: canvases.one.albedo.as_ref(),
            exposure: &self.post.exposure,
        })
    }

    /// Draws into a canvas made with [`Resources::canvas`]. It keeps what was in it, unless the overlay has a background.
    pub fn draw_canvas(&mut self, canvas: TextureId, overlay: &Overlay) {
        let Some(texture) = self.resources.textures.canvas_of(canvas) else { return };
        let view = texture
            .create_view(&wgpu::TextureViewDescriptor { mip_level_count: Some(1), ..wgpu::TextureViewDescriptor::default() });
        let (format, size) = (texture.format(), (texture.width(), texture.height()));
        let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.painter.draw(&self.gpu, &mut encoder, &self.resources, overlay, &view, format, size, true);
        self.gpu.queue.submit([encoder.finish()]);
        self.resources.textures.stale.push(canvas);
    }

    /// Draws a frame and hands it to the card.
    pub fn render(&mut self, frame: &Frame<'_>, target: &Target<'_>) -> Stats {
        self.number += 1;
        let settings = self.settings.clone();
        let shown = (target.size.0.max(1), target.size.1.max(1));
        let scaled = |side: u32| ((side as f32 * settings.render_scale).round() as u32).max(1);
        let drawn = (scaled(shown.0), scaled(shown.1));
        self.size_canvases(drawn, shown);
        let uploaded = self.resources.begin(&settings);
        self.scenery.settle(&self.resources);

        // the view
        let camera = frame.camera.checked();
        let past = self.past.filter(|_| !frame.cut);
        let steps = self.upscaler.jitter_length(drawn, shown);
        let offset = if steps == 0 { Vec2::ZERO } else { jitter(self.number, steps) };
        let (width, height) = (drawn.0 as f32, drawn.1 as f32);
        let aspect = width / height;
        // the jitter is in pixels with y down
        let view = View::new(&camera, aspect, offset * Vec2::new(2.0 / width, -2.0 / height));
        let moved = past.map_or(Vec3::ZERO, |past| (camera.position - past.position).as_vec3());
        let last_clip = past.map_or(view.steady_clip, |past| past.steady_clip);
        self.past = Some(Past { position: camera.position, steady_clip: view.steady_clip });
        if past.is_none() {
            self.collector.forget();
        }

        // the sky
        let elapsed = if frame.elapsed.is_finite() { frame.elapsed.clamp(0.0, 1.0) } else { 0.0 };
        let bodies = frame.sky.bodies();
        let clear = self.keeper.update(&frame.sky, &bodies, past.is_none());
        let light = SkyLight::new(&clear, &bodies, frame.sky.overcast);
        self.sky.update(&self.gpu, &clear, &light, self.keeper.generation());
        let share = |value: f32| if value.is_finite() { value.clamp(0.0, 1.0) } else { 1.0 };
        let (sun_share, sky_share) = (share(frame.shade.sun), share(frame.shade.sky));
        let wind = if frame.weather.wind.is_finite() { frame.weather.wind.clamp_length_max(40.0) } else { Vec2::ZERO };
        self.cloud_drift -= DVec3::new(f64::from(wind.x) * 1.5 + 4.0, 0.0, f64::from(wind.y) * 1.5 + 2.0) * f64::from(elapsed);

        // the maps of the shadows
        let bright = light.key_colour.max_element() * sun_share > 0.004;
        let sun_maps =
            if bright { shadows::cascades(&camera, aspect, light.key_direction, &settings) } else { Vec::new() };
        let mut lamps: Vec<LampData> = Vec::new();
        let mut casting: Vec<(f32, usize)> = Vec::new();
        for lamp in frame.lamps {
            if let Some(data) = LampData::of(lamp, &camera) {
                if lamp.shadows && data.is_cone() {
                    casting.push((data.weight(), lamps.len()));
                }
                lamps.push(data);
            }
        }
        casting.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut maps = sun_maps.clone();
        for &(_, index) in casting.iter().take(settings.lamp_shadows as usize) {
            let lamp = &mut lamps[index];
            let map =
                shadows::of_lamp(lamp.place(), lamp.direction(), lamp.cone[0], lamp.range().min(300.0), settings.shadow_size);
            if let Some(map) = map {
                lamp.cone[2] = (maps.len() - sun_maps.len()) as f32;
                maps.push(map);
            }
        }
        self.size_shadows(maps.len() as u32, settings.shadow_size);

        // what is seen
        let zoom = (camera.fov * 0.5).tan() / 22.5_f32.to_radians().tan();
        let darkness = Darkness { luminance: light.luminance, overcast: frame.sky.overcast };
        let eye = Eye {
            camera,
            last: past.map(|past| past.position),
            view: view.view,
            frustum: view.frustum(),
            nearness: zoom.min(1.0) / settings.detail_distance,
            smallest: settings.smallest * (camera.fov * 0.5).tan() / height,
            darkness,
            lamp_distance: settings.lamp_distance,
            shadows: &maps,
        };
        self.collect(frame, &eye, lamps, &settings, &view, aspect);

        // what the shaders know about the frame
        let mut data: FrameData = bytemuck::Zeroable::zeroed();
        data.look(&view, &last_clip, moved, drawn);
        data.weather(frame, camera.position, self.cloud_drift, 18.0);
        data.sky(&light, &clear, &bodies, frame.sky.overcast);
        data.shadows(&sun_maps, &maps[sun_maps.len()..], settings.shadow_size);
        let bias = if steps > 0 { (width / shown.0 as f32).log2() } else { 0.0 };
        data.time = glam::Vec4::new(frame.time.rem_euclid(4096.0) as f32, elapsed, (self.number % 4096) as f32, bias);
        data.shade = glam::Vec4::new(sun_share, sky_share, 1.0, if settings.bloom { BLOOM_SHARE } else { 0.0 });
        let beams = self.collector.lamps.iter().take_while(|lamp| lamp.has_beam()).count().min(8);
        let hazy = data.fog.x + data.fog.z > 0.0008 || data.weather.x + data.weather.y > 0.05;
        let beams = if settings.beams && hazy { beams } else { 0 };
        data.clouds.w = beams as f32;
        let (slice_scale, slice_offset) = lights::slices();
        let [columns, rows, _] = lights::CLUSTERS;
        data.clusters = glam::Vec4::new(columns as f32 / width, rows as f32 / height, slice_scale, slice_offset);
        data.misc.x = camera.near;
        data.misc.w = MAP_LEVELS as f32;
        for (on, flag) in [
            (settings.reflections, uniforms::FLAG_REFLECTIONS),
            (settings.parallax, uniforms::FLAG_PARALLAX),
            (settings.clouds, uniforms::FLAG_CLOUDS),
            (settings.auto_exposure, uniforms::FLAG_AUTO_EXPOSURE),
            (settings.soft_shadows, uniforms::FLAG_SOFT_SHADOWS),
        ] {
            data.flags[0] |= if on { flag } else { 0 };
        }
        let sections = self.send(frame, &data, &maps, &eye);

        // the passes
        let exposure = ExposureRules {
            elapsed,
            correction: if frame.exposure.is_finite() { frame.exposure } else { 0.0 },
            // under a roof the eye opens wider
            range: (-1.0, 0.5 + 1.5 * (1.0 - sky_share)),
            at_once: past.is_none(),
            fixed: (!settings.auto_exposure).then(|| fixed_exposure(&light, sun_share, sky_share)),
        };
        let rainy = frame.weather.rain.max(frame.weather.snow);
        let drops = if rainy > 0.0 { (settings.precipitation as f32 * rainy.clamp(0.0, 1.0)) as u32 } else { 0 };
        let stars = if data.sky_more.z > 0.0 { self.sky.star_count.min(settings.stars) } else { 0 };
        let mut encoder =
            self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        let stale = std::mem::take(&mut self.resources.textures.stale);
        for canvas in stale {
            if let Some(texture) = self.resources.textures.canvas_of(canvas) {
                self.post.mips(&self.gpu, &mut encoder, texture);
            }
        }
        let first = self.frame_group(&self.no_shadows, &self.sky.no_map);
        if settings.reflections && (past.is_none() || self.number.is_multiple_of(8)) {
            self.draw_sky_map(&mut encoder, &first);
        }
        self.draw_shadows(&mut encoder, &first, maps.len());
        let group = self.frame_group(&self.shadow_texture.all, &self.sky.map);
        self.draw_scene(&mut encoder, &group, &sections, stars, drops);
        self.finish(&mut encoder, &group, target, &settings, frame, exposure, beams > 0, UpscaleRest {
            shown,
            jitter: offset,
            back: back(&view, &last_clip, moved),
            near: camera.near,
            fov: camera.fov,
            elapsed,
            reset: past.is_none(),
        });
        self.gpu.queue.submit([encoder.finish()]);
        let mut counts = self.collector.counts;
        counts.lamps = self.collector.lamps.len() as u32;
        Stats { counts, drawn, uploaded, luminance: light.luminance }
    }

    fn size_canvases(&mut self, drawn: (u32, u32), shown: (u32, u32)) {
        let shape = self.pipelines.shape;
        let scaled = drawn != shown || self.upscaler.always();
        let fits = self.canvases.as_ref().is_some_and(|canvases| {
            canvases.drawn == drawn
                && canvases.shown == shown
                && canvases.shape == shape
                && canvases.scaled.is_some() == scaled
        });
        if !fits {
            let device = &self.gpu.device;
            self.canvases = Some(Canvases {
                drawn,
                shown,
                shape,
                many: (shape.samples > 1).then(|| Layers::new(device, drawn, shape.samples, false)),
                one: Layers::new(device, drawn, 1, shape.surfaces),
                scaled: scaled.then(|| picture(device, "scaled", shown, COLOUR, 1)),
            });
        }
    }

    fn size_shadows(&mut self, layers: u32, size: u32) {
        let now = &self.shadow_texture;
        if layers > 0 && (now.size != size || (now.layers.len() as u32) < layers) {
            // the old maps go first: they are the largest things of the renderer
            self.shadow_texture = shadow_texture(&self.gpu, 16, 1);
            self.shadow_texture = shadow_texture(&self.gpu, size, layers);
        }
    }

    fn collect(
        &mut self,
        frame: &Frame<'_>,
        eye: &Eye<'_>,
        mut lamps: Vec<LampData>,
        settings: &Settings,
        view: &View,
        aspect: f32,
    ) {
        let (collector, resources) = (&mut self.collector, &mut self.resources);
        collector.begin(eye.shadows.len());
        for section in self.scenery.sections() {
            let centre = (section.origin - eye.camera.position).as_vec3();
            let radius = section.ball();
            let distance = (centre.length() - radius).max(0.0);
            let near = distance * eye.nearness;
            let lit = distance < eye.lamp_distance;
            let seen = lit
                || eye.frustum.sees(centre, radius)
                || eye.shadows.iter().any(|map| map.volume.sees(centre, radius));
            if near * near <= section.farthest && seen {
                for instance in &section.instances {
                    collector.add_still(eye, resources, instance);
                }
            }
        }
        for instance in frame.instances {
            collector.add(eye, resources, instance);
        }
        let (number, plain) = (resources.frame(), resources.plain);
        resources.see_material(plain, 0.0);
        for avatar in frame.avatars {
            collector.person(eye, number, plain, avatar);
        }
        collector.end(resources);
        lamps.append(&mut collector.lamps);
        lights::choose(&mut lamps, settings.lamps);
        collector.lamps = lamps;
        let half = (eye.camera.fov * 0.5).tan();
        self.clusters.fill(&collector.lamps, &view.view, [half * aspect, half]);
    }

    /// Writes the buffers. Returns the wires to draw: which buffer, how many, and the place of their offset.
    fn send(&mut self, frame: &Frame<'_>, data: &FrameData, maps: &[ShadowMap], eye: &Eye<'_>) -> Vec<Wires> {
        let gpu = &self.gpu;
        let mut passes: Vec<[u8; PASS]> = Vec::new();
        let mut pass = |bytes: &[u8]| {
            let mut slot = [0; PASS];
            slot[..bytes.len()].copy_from_slice(bytes);
            passes.push(slot);
            (passes.len() - 1) as u32
        };
        for map in maps {
            pass(bytemuck::bytes_of(&map.clip));
        }
        let mut wires = Vec::new();
        for section in self.scenery.sections() {
            let centre = (section.origin - eye.camera.position).as_vec3();
            if let Some(buffer) = &section.wires
                && eye.frustum.sees(centre, section.ball())
            {
                let offset = pass(bytemuck::bytes_of(&centre.extend(0.0)));
                wires.push(Wires { buffer: buffer.clone(), count: section.wire_count, offset });
            }
        }
        let moving: Vec<_> = frame.wires.iter().filter_map(|wire| WireData::new(wire, eye.camera.position)).collect();
        if !moving.is_empty() {
            self.buffers.wires.write(gpu, &moving);
            let offset = pass(bytemuck::bytes_of(&[0.0_f32; 4]));
            wires.push(Wires { buffer: self.buffers.wires.buffer.clone(), count: moving.len() as u32, offset });
        }
        let buffers = &mut self.buffers;
        buffers.frame.write(gpu, std::slice::from_ref(data));
        buffers.instances.write(gpu, &self.collector.records);
        buffers.order.write(gpu, &self.collector.order);
        buffers.lamps.write(gpu, &self.collector.lamps);
        buffers.clusters.write(gpu, &self.clusters.data);
        buffers.bones.write(gpu, &self.collector.bones);
        buffers.passes.write(gpu, &passes);
        buffers.glows.write(gpu, &self.collector.glows);
        wires
    }

    fn frame_group(&self, shadows: &wgpu::TextureView, sky_map: &wgpu::TextureView) -> wgpu::BindGroup {
        fn buffer(binding: u32, growing: &Growing) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: growing.buffer.as_entire_binding() }
        }
        let view = |binding, view| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) };
        let sampler =
            |binding, sampler| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::Sampler(sampler) };
        self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &self.layouts.frame,
            entries: &[
                buffer(0, &self.buffers.frame),
                buffer(1, &self.buffers.instances),
                buffer(2, &self.buffers.lamps),
                buffer(3, &self.buffers.clusters),
                view(4, shadows),
                sampler(5, &self.shadow_sampler),
                view(6, sky_map),
                sampler(7, &self.sky.sampler),
                buffer(8, &self.buffers.bones),
                view(9, &self.post.exposure),
                view(10, &self.sky.noise),
                sampler(11, &self.sky.noise_sampler),
                view(12, &self.sky.table_view),
                buffer(13, &self.buffers.order),
            ],
        })
    }

    fn pass_group(&self) -> wgpu::BindGroup {
        self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pass"),
            layout: &self.layouts.pass,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &self.buffers.passes.buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(64),
                }),
            }],
        })
    }

    fn draw_sky_map(&self, encoder: &mut wgpu::CommandEncoder, group: &wgpu::BindGroup) {
        let levels = &self.sky.map_levels;
        if let Some(first) = levels.first() {
            crate::upscale::fill(encoder, &self.pipelines.sky_map, group, first, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
        }
        self.post.soften(&self.gpu, encoder, levels);
    }

    fn draw_shadows(&self, encoder: &mut wgpu::CommandEncoder, group: &wgpu::BindGroup, count: usize) {
        let passes = self.pass_group();
        for (index, layer) in self.shadow_texture.layers.iter().enumerate().take(count) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadows"),
                depth_stencil_attachment: Some(depth_attachment(layer, 1.0)),
                ..wgpu::RenderPassDescriptor::default()
            });
            pass.set_bind_group(0, group, &[]);
            pass.set_bind_group(2, &passes, &[(index * PASS) as u32]);
            if let Some(batches) = self.collector.casters.get(index) {
                self.draw_batches(&mut pass, batches, |way, _| self.pipelines.casting(way));
            }
        }
    }

    fn draw_batches<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'_>,
        batches: &[Batch],
        pipeline: impl Fn(Way, bool) -> &'a wgpu::RenderPipeline,
    ) {
        let (mut last_way, mut last_material, mut last_model) = (None, None, None);
        for batch in batches {
            if last_way != Some((batch.way, batch.two_sided)) {
                last_way = Some((batch.way, batch.two_sided));
                pass.set_pipeline(pipeline(batch.way, batch.two_sided));
            }
            if last_material != Some(batch.material) {
                let slot = self.resources.materials.get(batch.material.index());
                let Some(group) = slot.and_then(|slot| slot.group.as_ref()) else { continue };
                last_material = Some(batch.material);
                pass.set_bind_group(1, group, &[]);
            }
            if last_model != Some(batch.model) {
                let buffers = if batch.way == Way::Person {
                    Some((&self.body[0], &self.body[1]))
                } else {
                    let slot = self.resources.models.get(batch.model as usize);
                    slot.and_then(|slot| slot.buffers()).map(|buffers| (&buffers.vertices, &buffers.indices))
                };
                let Some((vertices, indices)) = buffers else { continue };
                last_model = Some(batch.model);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            }
            let indices = batch.first_index..batch.first_index + batch.index_count;
            pass.draw_indexed(indices, 0, batch.first..batch.first + batch.count);
        }
    }

    fn draw_scene(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        group: &wgpu::BindGroup,
        wires: &[Wires],
        stars: u32,
        drops: u32,
    ) {
        let Some(canvases) = &self.canvases else { return };
        let layers = canvases.many.as_ref().unwrap_or(&canvases.one);
        let mut targets =
            vec![colour_attachment(&layers.colour), colour_attachment(&layers.motion), colour_attachment(&layers.reactive)];
        if let (Some(normal), Some(albedo)) = (&layers.normal, &layers.albedo) {
            targets.extend([colour_attachment(normal), colour_attachment(albedo)]);
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &targets,
            depth_stencil_attachment: Some(depth_attachment(&layers.depth, 0.0)),
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_bind_group(0, group, &[]);
        self.draw_batches(&mut pass, &self.collector.opaque, |way, sides| self.pipelines.of(way, sides));
        pass.set_pipeline(&self.pipelines.sky);
        pass.draw(0..3, 0..1);
        if stars > 0 {
            pass.set_pipeline(&self.pipelines.star);
            pass.set_vertex_buffer(0, self.sky.stars.slice(..));
            pass.draw(0..4, 0..stars);
        }
        if !wires.is_empty() {
            let passes = self.pass_group();
            pass.set_pipeline(&self.pipelines.wire);
            for section in wires {
                pass.set_bind_group(1, &passes, &[section.offset * PASS as u32]);
                pass.set_vertex_buffer(0, section.buffer.slice(..));
                pass.draw(0..4, 0..section.count);
            }
        }
        self.draw_batches(&mut pass, &self.collector.blended, |way, sides| self.pipelines.of(way, sides));
        if !self.collector.glows.is_empty() {
            pass.set_pipeline(&self.pipelines.glow);
            pass.set_vertex_buffer(0, self.buffers.glows.buffer.slice(..));
            pass.draw(0..4, 0..self.collector.glows.len() as u32);
        }
        if drops > 0 {
            pass.set_pipeline(&self.pipelines.drop);
            pass.draw(0..4, 0..drops);
        }
    }

    #[allow(clippy::too_many_arguments, reason = "the end of `render`, on its own for its length")]
    fn finish(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        group: &wgpu::BindGroup,
        target: &Target<'_>,
        settings: &Settings,
        frame: &Frame<'_>,
        exposure: ExposureRules,
        beams: bool,
        rest: UpscaleRest,
    ) {
        let Some(canvases) = &self.canvases else { return };
        if let Some(many) = &canvases.many {
            self.post.resolve(&self.gpu, encoder, many, &canvases.one);
        }
        let one = &canvases.one;
        if beams {
            let depth = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("depth"),
                layout: &self.layouts.depth,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&one.depth),
                }],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("beams"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &one.colour,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..wgpu::RenderPassDescriptor::default()
            });
            pass.set_pipeline(&self.pipelines.beam);
            pass.set_bind_group(0, group, &[]);
            pass.set_bind_group(1, &depth, &[]);
            pass.draw(0..3, 0..1);
        }
        let source = match &canvases.scaled {
            Some(scaled) => {
                let inputs = UpscaleInputs {
                    colour: &one.colour,
                    depth: &one.depth,
                    motion: &one.motion,
                    reactive: &one.reactive,
                    exposure: &self.post.exposure,
                    surfaces: one.normal.as_ref().zip(one.albedo.as_ref()),
                    drawn: canvases.drawn,
                    shown: rest.shown,
                    jitter: rest.jitter,
                    back: rest.back,
                    near: rest.near,
                    fov: rest.fov,
                    elapsed: rest.elapsed,
                    reset: rest.reset,
                };
                self.upscaler.upscale(&self.gpu, encoder, &inputs, scaled);
                scaled
            }
            None => &one.colour,
        };
        self.post.expose(&self.gpu, encoder, source, rest.shown, exposure);
        if settings.bloom {
            self.post.glow(&self.gpu, encoder, source, rest.shown);
        }
        let output = (target.view, target.format);
        self.post.tone(&self.gpu, encoder, source, output, settings.bloom, self.number);
        if let Some(overlay) = frame.overlay.filter(|overlay| !overlay.is_empty()) {
            self.painter.draw(
                &self.gpu,
                encoder,
                &self.resources,
                overlay,
                target.view,
                target.format,
                target.size,
                false,
            );
        }
    }
}

/// Wires of a section.
struct Wires {
    buffer: wgpu::Buffer,
    count: u32,
    offset: u32,
}

/// What the upscaler gets besides the pictures.
struct UpscaleRest {
    shown: (u32, u32),
    jitter: Vec2,
    back: Mat4,
    near: f32,
    fov: f32,
    elapsed: f32,
    reset: bool,
}

/// From the clip space of this frame to that of the last one, for what stands still.
fn back(view: &View, last_clip: &Mat4, moved: Vec3) -> Mat4 {
    *last_clip * Mat4::from_translation(moved) * view.steady_clip.inverse()
}

fn shape_of(gpu: &Gpu, settings: &Settings) -> Shape {
    let samples = match settings.anti_aliasing {
        AntiAliasing::Samples(wanted) if !settings.surface_targets => gpu.samples(wanted),
        _ => 1,
    };
    Shape { samples, surfaces: settings.surface_targets }
}

fn upscaler_of(gpu: &Gpu, settings: &Settings) -> Box<dyn Upscaler> {
    match settings.anti_aliasing {
        AntiAliasing::Temporal => Box::new(TemporalAa::new(gpu)),
        _ => Box::new(PlainScale::new(gpu)),
    }
}

/// The exposure when it doesn't follow the picture: from the light which falls on level ground.
fn fixed_exposure(light: &SkyLight, sun: f32, sky: f32) -> f32 {
    let luminance = |colour: Vec3| colour.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    let ground = luminance(light.ambient) * 0.65 * sky + luminance(light.key_colour) * sun * light.key_direction.y.max(0.0);
    // the land gives back about a quarter, with the sky the picture is about as bright as a half of that light
    (0.3 / (0.45 * ground).max(1e-4)).clamp(0.5, 1.5)
}

fn colour_attachment(view: &wgpu::TextureView) -> Option<wgpu::RenderPassColorAttachment<'_>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Store,
        },
    })
}

fn depth_attachment(view: &wgpu::TextureView, far: f32) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(far), store: wgpu::StoreOp::Store }),
        stencil_ops: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    #[test]
    fn the_way_back_finds_where_a_point_was() {
        let old = Camera::looking_at(DVec3::new(10_000.0, 2.0, 0.0), DVec3::new(10_010.0, 1.0, 5.0));
        let new = Camera::looking_at(DVec3::new(10_000.5, 2.1, 0.2), DVec3::new(10_010.0, 1.0, 6.0));
        let views = [&old, &new].map(|camera| View::new(camera, 1.5, Vec2::ZERO));
        let point = DVec3::new(10_020.0, 3.0, 8.0);
        let clips = [(&old, &views[0]), (&new, &views[1])]
            .map(|(camera, view)| view.steady_clip * (point - camera.position).as_vec3().extend(1.0));
        let moved = (new.position - old.position).as_vec3();
        let found = back(&views[1], &views[0].steady_clip, moved) * (clips[1] / clips[1].w);
        assert!((found / found.w - clips[0] / clips[0].w).abs().max_element() < 1e-4);
    }
}
