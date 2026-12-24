// SPDX-License-Identifier: MPL-2.0
//! Puts a frame together: collects what is seen, sends it to the card, and records the passes one after another.

mod canvases;
mod gather;
pub(crate) mod painter;
mod passes;

use glam::{DVec3, Mat4, Vec2, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::avatar::body::Body;
use crate::buffers::Growing;
use crate::camera::{View, jitter};
use crate::collect::{Collector, Counts, Eye};
use crate::effects::slots::Binder;
use crate::effects::{Effects, Look, Needs, Scene, Setup};
use crate::frame::Frame;
use crate::gpu::Gpu;
use crate::ids::TextureId;
use crate::kept::Kept;
use crate::layouts::Layouts;
use crate::lights::{self, Clusters, Darkness};
use crate::overlay::{Overlay, OverlayPainter};
use crate::pipelines::{Pipelines, Shape, Surfaces};
use crate::post::{BLOOM_SHARE, ExposureRules, Post};
use crate::resolve::Resolve;
use crate::resources::Resources;
use crate::scenery::Scenery;
use crate::settings::{AntiAliasing, Settings};
use crate::sky::SkyKeeper;
use crate::sky::bodies::Bodies;
use crate::sky::light::{SkyLight, fixed_exposure};
use crate::skyview::{MAP_LEVELS, SkyPictures};
use crate::targets::{ShadowTexture, shadow_texture};
use crate::timers::{Detail, Timers, Times};
use crate::uniforms::{self, FrameData};
use crate::upscale::Upscaler;

use canvases::Canvases;
use gather::{Buffers, Maps};
use painter::Painter;
use passes::Recorder;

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
    /// The colour before the transparent things, if an effect needs it.
    pub before_transparent: Option<&'a wgpu::TextureView>,
    /// The depth before the transparent things, if an effect needs it.
    pub depth_before_transparent: Option<&'a wgpu::TextureView>,
    /// The pyramid of the depth, if an effect needs it: red is the farthest depth of a square of pixels, green the nearest. Its
    /// first level has half of the size of the depth.
    pub pyramid: Option<&'a wgpu::TextureView>,
    /// That of the frame before, if this frame goes on from it.
    pub last_pyramid: Option<&'a wgpu::TextureView>,
}

/// What is remembered of the last frame.
#[derive(Clone, Copy, Debug)]
struct Past {
    position: DVec3,
    steady_clip: Mat4,
}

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
    effects: Effects,
    needs: Needs,
    layouts: Layouts,
    binder: Binder,
    pipelines: Pipelines,
    resolve: Option<Resolve>,
    post: Post,
    painter: OverlayPainter,
    timers: Timers,
    /// The application wants the times of the passes.
    measuring: bool,
    canvases: Option<Canvases>,
    kept: Kept,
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

impl Renderer {
    /// A renderer with nothing in it. The pipelines are made here, which can take a second.
    pub fn new(gpu: &Gpu, settings: Settings) -> Self {
        Self::with(gpu, settings, Effects::default())
    }

    pub(crate) fn with(gpu: &Gpu, settings: Settings, mut effects: Effects) -> Self {
        let settings = settings.checked();
        let device = &gpu.device;
        let resources = Resources::new(gpu);
        let layouts = Layouts::new(gpu, &resources.layout);
        let needs = effects.needs(gpu, &settings);
        let shape = shape_of(gpu, &settings, &needs);
        for effect in effects.each_mut() {
            effect.set(&Setup {
                gpu,
                settings: &settings,
                shape,
                layouts: &layouts,
                anew: true,
            });
        }
        let body = Body::person();
        let of_body = |contents, usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("person"),
                contents,
                usage,
            })
        };
        let mut timers = Timers::default();
        timers.switch(gpu, detail(false, &needs));
        Self {
            pipelines: Pipelines::new(gpu, &layouts, shape),
            resolve: resolve_for(gpu, shape),
            binder: Binder::new(gpu, &layouts.effects),
            effects,
            needs,
            layouts,
            resources,
            scenery: Scenery::default(),
            post: Post::new(gpu),
            painter: OverlayPainter::new(gpu),
            timers,
            measuring: false,
            canvases: None,
            kept: Kept::default(),
            shadow_texture: shadow_texture(device, 16, 1),
            no_shadows: shadow_texture(device, 1, 1).all,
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
            buffers: Buffers::new(gpu),
            body: [
                of_body(bytemuck::cast_slice(&body.vertices), wgpu::BufferUsages::VERTEX),
                of_body(bytemuck::cast_slice(&body.indices), wgpu::BufferUsages::INDEX),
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

    /// Other settings from the next frame on. A change of the anti-aliasing, or an effect which is switched on or off, makes the
    /// pipelines anew; the rest costs nothing.
    pub fn set_settings(&mut self, settings: Settings) {
        let settings = settings.checked();
        self.needs = self.effects.needs(&self.gpu, &settings);
        let shape = shape_of(&self.gpu, &settings, &self.needs);
        let anew = shape != self.pipelines.shape;
        if anew {
            self.pipelines = Pipelines::new(&self.gpu, &self.layouts, shape);
            self.resolve = resolve_for(&self.gpu, shape);
        }
        for effect in self.effects.each_mut() {
            effect.set(&Setup {
                gpu: &self.gpu,
                settings: &settings,
                shape,
                layouts: &self.layouts,
                anew,
            });
        }
        self.timers.switch(&self.gpu, detail(self.measuring, &self.needs));
        self.settings = settings;
    }

    /// Takes another upscaler in place of the one the settings ask for. `None` goes back to that.
    pub fn set_upscaler(&mut self, upscaler: Option<Box<dyn Upscaler>>) {
        self.effects
            .upscaling
            .replace(&self.gpu, &self.settings, upscaler);
    }

    /// Measures from now on how long the card works on each pass, or stops it. Returns whether the card can. It costs a little.
    pub fn measure(&mut self, on: bool) -> bool {
        self.measuring = on;
        self.timers.switch(&self.gpu, detail(on, &self.needs)) && on
    }

    /// The times of the last frame which are known: they come some frames later.
    pub fn times(&self) -> Option<&Times> {
        self.timers.times()
    }

    /// The pictures of the last frame.
    pub fn pictures(&self) -> Option<Pictures<'_>> {
        let [pyramid, last_pyramid] = self.kept.pyramids();
        self.canvases.as_ref().map(|canvases| Pictures {
            colour: &canvases.one.colour,
            depth: &canvases.one.depth,
            motion: &canvases.one.motion,
            reactive: &canvases.one.reactive,
            normal: canvases.one.normal.as_ref(),
            albedo: canvases.one.albedo.as_ref(),
            exposure: &self.post.exposure,
            before_transparent: self.kept.copy().map(|copy| &copy.whole),
            depth_before_transparent: self.kept.depth(),
            pyramid: pyramid.map(|pyramid| &pyramid.whole),
            last_pyramid: last_pyramid.map(|pyramid| &pyramid.whole),
        })
    }

    /// Draws into a canvas made with [`Resources::canvas`]. It keeps what was in it, unless the overlay has a background.
    pub fn draw_canvas(&mut self, canvas: TextureId, overlay: &Overlay) {
        let Some(texture) = self.resources.textures.canvas_of(canvas) else {
            return;
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            mip_level_count: Some(1),
            ..wgpu::TextureViewDescriptor::default()
        });
        let (format, size) = (texture.format(), (texture.width(), texture.height()));
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.painter.draw(
            &self.gpu,
            &mut encoder,
            &self.resources,
            overlay,
            &view,
            format,
            size,
            true,
        );
        self.gpu.queue.submit([encoder.finish()]);
        self.resources.textures.stale.push(canvas);
    }

    /// Draws a frame and hands it to the card.
    pub fn render(&mut self, frame: &Frame<'_>, target: &Target<'_>) -> Stats {
        self.number += 1;
        self.timers.begin(self.number);
        let gpu = self.gpu.clone();
        let settings = self.settings.clone();
        let shape = self.pipelines.shape;
        let shown = (target.size.0.max(1), target.size.1.max(1));
        let scale = self
            .effects
            .upscaling
            .scale(&settings, self.timers.times())
            .clamp(0.1, 1.0);
        let scaled = |side: u32| ((side as f32 * scale).round() as u32).max(1);
        let drawn = (scaled(shown.0), scaled(shown.1));
        self.size_canvases(drawn, shown);
        let uploaded = self.resources.begin(&settings);
        self.resources.weights.send(&gpu);
        self.scenery.settle(&self.resources);

        // the view
        let camera = frame.camera.checked();
        let past = self.past.filter(|_| !frame.cut);
        let steps = self.effects.upscaling.jitter_length(drawn, shown);
        let offset = if steps == 0 {
            Vec2::ZERO
        } else {
            jitter(self.number, steps)
        };
        let (width, height) = (drawn.0 as f32, drawn.1 as f32);
        let aspect = camera.aspect_in(drawn);
        // the jitter is in pixels with y down
        let view = View::new(&camera, aspect, offset * Vec2::new(2.0 / width, -2.0 / height));
        let moved = past.map_or(Vec3::ZERO, |past| (camera.position - past.position).as_vec3());
        let last_clip = past.map_or(view.steady_clip, |past| past.steady_clip);
        self.past = Some(Past {
            position: camera.position,
            steady_clip: view.steady_clip,
        });
        if past.is_none() {
            self.collector.forget();
            self.kept.forget();
        }
        let look = Look {
            gpu: &gpu,
            settings: &settings,
            frame,
            camera,
            jitter: offset,
            last_clip,
            moved,
            back: back(&view, &last_clip, moved),
            view,
            drawn,
            shown,
            number: self.number,
            elapsed: if frame.elapsed.is_finite() {
                frame.elapsed.clamp(0.0, 1.0)
            } else {
                0.0
            },
            cut: past.is_none(),
            shape,
        };

        // the sky
        let bodies = frame.sky.bodies();
        let clear = self.keeper.update(&frame.sky, &bodies, look.cut);
        let light = SkyLight::new(&clear, &bodies, frame.sky.overcast);
        self.sky.update(&gpu, &clear, &light, self.keeper.generation());
        let share = |value: f32| {
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        let (sun_share, sky_share) = (share(frame.shade.sun), share(frame.shade.sky));

        // the maps of the shadows and what is seen
        let (maps, lamps) = gather::maps(&look, &light, sun_share, &mut self.effects);
        self.size_shadows(maps.own() as u32, settings.shadow_size);
        let zoom = (camera.fov * 0.5).tan() / 22.5_f32.to_radians().tan();
        let eye = Eye {
            camera,
            last: past.map(|past| past.position),
            view: view.view,
            frustum: view.frustum(),
            nearness: zoom.min(1.0) / settings.detail_distance,
            smallest: settings.smallest * (camera.fov * 0.5).tan() / height,
            darkness: Darkness {
                luminance: light.luminance,
                overcast: frame.sky.overcast,
            },
            lamp_distance: settings.lamp_distance,
            shadows: &maps.all,
            occluders: self.effects.picture.occluders(),
        };
        gather::collect(
            &mut self.collector,
            &mut self.resources,
            &self.scenery,
            frame,
            &eye,
            lamps,
            &settings,
        );
        let half = (camera.fov * 0.5).tan();
        self.clusters.fill(
            &self.collector.lamps,
            &view.view,
            [half * aspect, half],
            view.ahead,
        );

        let mut data = self.numbers(&look, &light, &clear, &bodies, &maps);
        data.shade.x = sun_share;
        data.shade.y = sky_share;
        let wires = self.buffers.send(
            &look,
            &data,
            &maps.all,
            &self.scenery,
            &self.collector,
            &self.clusters,
        );

        // the passes
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        let whole = self.timers.start_frame(&mut encoder);
        let stale = std::mem::take(&mut self.resources.textures.stale);
        for canvas in stale {
            if let Some(texture) = self.resources.textures.canvas_of(canvas) {
                self.post.mips(&gpu, &mut encoder, texture);
            }
        }
        let early_group = self.frame_group(&self.no_shadows, &self.sky.no_map);
        let group = self.frame_group(&self.shadow_texture.all, &self.sky.map);
        let passes = self.buffers.pass_group(&gpu, &self.layouts.pass);
        let Some(canvases) = &mut self.canvases else {
            return Stats::default();
        };
        let mut recorder = Recorder {
            on: self.effects.each().map(|effect| effect.on(&look)).collect(),
            scene: Scene {
                look: &look,
                data: &data,
                painter: Painter {
                    pipelines: &self.pipelines,
                    resources: &self.resources,
                    lists: &self.collector,
                    body: &self.body,
                    passes: &passes,
                },
                first_view: maps.own(),
                group: early_group,
                effects: self.binder.nothing(),
            },
            encoder,
            timers: &self.timers,
            needs: self.needs,
            effects: &mut self.effects,
            binder: &self.binder,
            kept: &mut self.kept,
            canvases,
            post: &mut self.post,
            resolve: self.resolve.as_ref(),
        };
        let map = settings.reflections && (look.cut || look.number.is_multiple_of(8));
        recorder.prepare(&self.sky, map);
        recorder.shadows(&self.shadow_texture, maps.own());
        recorder.scene.group = group;
        let stars = if data.sky_more.z > 0.0 {
            self.sky.star_count.min(settings.stars)
        } else {
            0
        };
        recorder.draw(&wires, (&self.sky.stars, stars));
        let exposure = ExposureRules {
            elapsed: look.elapsed,
            correction: if frame.exposure.is_finite() {
                frame.exposure
            } else {
                0.0
            },
            // under a roof the eye opens wider
            range: (-1.0, 0.5 + 1.5 * (1.0 - sky_share)),
            at_once: look.cut,
            fixed: (!settings.auto_exposure).then(|| fixed_exposure(&light, sun_share, sky_share)),
        };
        recorder.finish(target, exposure, settings.bloom);
        recorder.interface(&mut self.painter, target);
        let mut encoder = recorder.encoder;
        self.timers.stop(&mut encoder, whole);
        gpu.queue.submit([encoder.finish()]);
        self.timers.sent();
        let mut counts = self.collector.counts;
        counts.lamps = self.collector.lamps.len() as u32;
        Stats {
            counts,
            drawn,
            uploaded,
            luminance: light.luminance,
        }
    }

    /// What the shaders know about the frame, but for the shares of the light which gets under a roof.
    fn numbers(
        &mut self,
        look: &Look<'_>,
        light: &SkyLight,
        clear: &crate::sky::atmosphere::ClearSky,
        bodies: &Bodies,
        maps: &Maps,
    ) -> FrameData {
        let (frame, settings) = (look.frame, look.settings);
        let wind = if frame.weather.wind.is_finite() {
            frame.weather.wind.clamp_length_max(40.0)
        } else {
            Vec2::ZERO
        };
        self.cloud_drift -= DVec3::new(f64::from(wind.x) * 1.5 + 4.0, 0.0, f64::from(wind.y) * 1.5 + 2.0)
            * f64::from(look.elapsed);

        let mut data: FrameData = bytemuck::Zeroable::zeroed();
        data.look(&look.view, &look.last_clip, look.moved, look.drawn);
        data.weather(frame, look.camera.position, self.cloud_drift, 18.0);
        data.sky(light, clear, bodies, frame.sky.overcast);
        data.shadows(maps.sun(), maps.lamps(), settings.shadow_size);
        let (width, height) = (look.drawn.0 as f32, look.drawn.1 as f32);
        let bias = if self.effects.upscaling.jitter_length(look.drawn, look.shown) > 0 {
            (width / look.shown.0 as f32).log2()
        } else {
            0.0
        };
        data.time = Vec4::new(
            frame.time.rem_euclid(4096.0) as f32,
            look.elapsed,
            (look.number % 4096) as f32,
            bias,
        );
        data.shade.z = 1.0;
        data.shade.w = if settings.bloom { BLOOM_SHARE } else { 0.0 };
        data.clouds.w = crate::sky_volume::beams(settings, &data, &self.collector.lamps) as f32;
        let (slice_scale, slice_offset) = lights::slices();
        let [columns, rows, _] = lights::CLUSTERS;
        data.clusters = Vec4::new(
            columns as f32 / width,
            rows as f32 / height,
            slice_scale,
            slice_offset,
        );
        // frames which are blended look at other places of the ways each time
        let phase = if self.effects.upscaling.jitter_length(look.drawn, look.shown) > 0 {
            (look.number % 64) as f32 * 0.618_034 % 1.0
        } else {
            0.0
        };
        data.contact = crate::contact::numbers(look.gpu, &settings.contact, phase);
        data.screen_white = self.effects.picture.colours_back();
        data.misc.x = look.camera.near;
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
        data
    }

    fn size_canvases(&mut self, drawn: (u32, u32), shown: (u32, u32)) {
        let shape = self.pipelines.shape;
        let scaled = self.effects.upscaling.works(drawn, shown);
        let fits = |canvases: &Canvases| canvases.fit(drawn, shown, shape, scaled);
        if !self.canvases.as_ref().is_some_and(fits) {
            // the old ones go first
            self.canvases = None;
            self.canvases = Some(Canvases::new(&self.gpu, drawn, shown, shape, scaled));
        }
        self.kept.size(&self.gpu, drawn, &self.needs);
    }

    fn size_shadows(&mut self, layers: u32, size: u32) {
        let now = &self.shadow_texture;
        if layers > 0 && (now.size != size || (now.layers.len() as u32) < layers) {
            // the old maps go first: they are the largest things of the renderer
            self.shadow_texture = shadow_texture(&self.gpu.device, 16, 1);
            self.shadow_texture = shadow_texture(&self.gpu.device, size, layers);
        }
    }

    fn frame_group(&self, shadows: &wgpu::TextureView, sky_map: &wgpu::TextureView) -> wgpu::BindGroup {
        fn buffer(binding: u32, growing: &Growing) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry {
                binding,
                resource: growing.buffer.as_entire_binding(),
            }
        }
        let view = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let sampler = |binding, sampler| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::Sampler(sampler),
        };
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
                wgpu::BindGroupEntry {
                    binding: 14,
                    resource: self.resources.weights.buffer().as_entire_binding(),
                },
            ],
        })
    }
}

/// From the clip space of this frame to that of the last one, for what stands still.
fn back(view: &View, last_clip: &Mat4, moved: Vec3) -> Mat4 {
    *last_clip * Mat4::from_translation(moved) * view.steady_clip.inverse()
}

fn shape_of(gpu: &Gpu, settings: &Settings, needs: &Needs) -> Shape {
    Shape {
        samples: match settings.anti_aliasing {
            AntiAliasing::Samples(wanted) => gpu.samples(wanted),
            AntiAliasing::None | AntiAliasing::Temporal => 1,
        },
        surfaces: if settings.surface_targets {
            Surfaces::All
        } else {
            needs.surfaces()
        },
        split: needs.split(),
        early_depth: needs.early_depth,
        switches: needs.switches,
    }
}

fn detail(measuring: bool, needs: &Needs) -> Detail {
    if measuring {
        Detail::Passes
    } else if needs.times {
        Detail::Frame
    } else {
        Detail::Nothing
    }
}

fn resolve_for(gpu: &Gpu, shape: Shape) -> Option<Resolve> {
    (shape.samples > 1).then(|| Resolve::new(gpu, shape.surfaces))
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
