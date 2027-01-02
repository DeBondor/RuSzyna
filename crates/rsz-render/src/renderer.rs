// SPDX-License-Identifier: MPL-2.0
//! Puts a frame together: collects what is seen, sends it to the card, and records the passes one after another.

mod ahead;
mod apart;
mod canvases;
mod data;
mod finishing;
mod gather;
mod making;
pub(crate) mod painter;
mod pair;
mod passes;
mod range;
mod unseen;
mod views;

use glam::{DVec3, Mat4, Vec2, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::avatar::body::Body;
use crate::between::{Moment, PLAIN};
use crate::buffers::Growing;
use crate::camera::{View, jitter};
use crate::collect::{Collector, Counts, Eye};
use crate::effects::slots::Binder;
use crate::effects::{Effects, Look, Needs, Scene, Setup};
use crate::eyes::Eyes;
use crate::frame::Frame;
use crate::globe::curve;
use crate::gpu::Gpu;
use crate::ids::TextureId;
use crate::kept::Kept;
use crate::kinds::Kinds;
use crate::lamps::Rgba;
use crate::lamps::pictures::LightPictures;
use crate::laps::Laps;
use crate::layouts::Layouts;
use crate::lights::{self, Clusters, Darkness, InCab};
use crate::overlay::{Overlay, OverlayPainter};
use crate::pipelines::{Calm, Pipelines, Shape, Surfaces};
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
use finishing::Finisher;
use gather::{Buffers, Maps, ShadowsOf};
use painter::Painter;
use pair::Pairs;
use passes::{Recorder, WORTH_HALVING};
use range::{Range, Took};
pub use views::{ExtraView, ViewTarget};
use views::{KEPT, SharedMaps, ViewState};

/// The brightness of the picture is looked at so often, seconds: at most 70 times. An eye is slower than that.
const EYE_BEAT: f32 = 1.0 / 70.0;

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
    /// Share of the distances things are drawn to: less than 1 when frames take too long
    /// ([`UpscalingSettings::frame_time`](crate::upscaling::UpscalingSettings::frame_time)).
    pub range: f32,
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
    kinds: Kinds,
    resolve: Option<Resolve>,
    post: Post,
    painter: OverlayPainter,
    eyes: Eyes,
    timers: Timers,
    /// The application wants the times of the passes.
    measuring: bool,
    canvases: Option<Canvases>,
    kept: Kept,
    shadow_texture: ShadowTexture,
    no_shadows: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    sky: SkyPictures,
    light_pictures: LightPictures,
    keeper: SkyKeeper,
    collector: Collector,
    clusters: Clusters,
    buffers: Buffers,
    body: [wgpu::Buffer; 2],
    /// The frames the card may still have to draw, the oldest first.
    given: std::collections::VecDeque<wgpu::SubmissionIndex>,
    finisher: Finisher,
    pairs: Pairs,
    /// Batches from which the scene is drawn in two passes.
    halves_from: usize,
    /// Seconds since the brightness of the picture was looked at.
    since_exposed: f32,
    past: Option<Past>,
    cloud_drift: DVec3,
    number: u64,
    /// The pictures after the first one of a frame, by their numbers.
    views: std::collections::HashMap<u64, ViewState>,
    shared: SharedMaps,
    range: Range,
    /// Milliseconds the last frame took here.
    worked: f32,
    laps: Laps,
    /// What was made without a crash, and what is left out because of one.
    made: std::collections::HashSet<String>,
    left_out: Vec<&'static str>,
}

/// Which picture of a frame is drawn.
#[derive(Clone, Copy, Debug)]
struct Turn {
    first: bool,
    last: bool,
    /// It reads the maps of the shadows of the first one.
    shares: bool,
    /// The maps of the shadows have to lie all around.
    around: bool,
    scale: f32,
    range: f32,
    own_exposure: bool,
}

impl Renderer {
    /// A renderer with nothing in it. The pipelines are made here, which can take a second.
    pub fn new(gpu: &Gpu, settings: Settings) -> Self {
        Self::with(gpu, settings, Effects::default())
    }

    pub(crate) fn with(gpu: &Gpu, settings: Settings, mut effects: Effects) -> Self {
        let device = &gpu.device;
        let resources = Resources::new(gpu);
        let layouts = Layouts::new(gpu, &resources.layout, &resources.white);
        let mut made = std::collections::HashSet::new();
        let making::Made {
            settings,
            needs,
            pipelines,
            left_out,
            ..
        } = making::make(gpu, &layouts, &mut effects, None, settings.checked(), &mut made);
        let shape = pipelines.shape;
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
        let mut renderer = Self {
            kinds: Kinds::new(gpu, &pipelines.models),
            pipelines,
            resolve: resolve_for(gpu, shape),
            binder: Binder::new(gpu, &layouts.effects),
            effects,
            needs,
            layouts,
            resources,
            scenery: Scenery::default(),
            post: Post::new(gpu),
            painter: OverlayPainter::new(gpu),
            eyes: Eyes::default(),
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
            light_pictures: LightPictures::new(gpu, None, None),
            keeper: SkyKeeper::default(),
            collector: Collector::new(body.indices.len() as u32),
            clusters: Clusters::default(),
            buffers: Buffers::new(gpu),
            body: [
                of_body(bytemuck::cast_slice(&body.vertices), wgpu::BufferUsages::VERTEX),
                of_body(bytemuck::cast_slice(&body.indices), wgpu::BufferUsages::INDEX),
            ],
            given: Default::default(),
            finisher: Finisher::new(),
            pairs: Pairs::default(),
            halves_from: WORTH_HALVING,
            since_exposed: 0.0,
            past: None,
            cloud_drift: DVec3::ZERO,
            number: 0,
            views: std::collections::HashMap::new(),
            shared: SharedMaps::default(),
            range: Range::default(),
            worked: 0.0,
            laps: Laps::default(),
            made,
            left_out,
            settings,
            gpu: gpu.clone(),
        };
        let settings = renderer.settings.clone();
        renderer.set_pairs(&settings);
        renderer
    }

    /// The settings in use.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The face of the moon (`textures/fx/moon`: in the middle of the picture, a sixth of its side in radius) and the light of the headlights
    /// (`textures/fx/headlights`: red is the left lamp, green the one high up, blue the right one). One which isn't given, or is broken, is
    /// made of a formula. To be called seldom: both are made anew.
    pub fn set_light_pictures(&mut self, moon: Option<Rgba<'_>>, headlights: Option<Rgba<'_>>) {
        self.light_pictures = LightPictures::new(&self.gpu, moon, headlights);
    }

    /// Other settings from the next frame on. A change of the anti-aliasing, or an effect which is switched on or off, makes the
    /// pipelines anew; the rest costs nothing.
    pub fn set_settings(&mut self, settings: Settings) {
        self.settle();
        let old = self.pipelines.clone();
        let making::Made {
            settings,
            needs,
            pipelines,
            left_out,
            anew,
        } = making::make(
            &self.gpu,
            &self.layouts,
            &mut self.effects,
            Some(old),
            settings.checked(),
            &mut self.made,
        );
        (self.needs, self.pipelines, self.left_out) = (needs, pipelines, left_out);
        if self.effects.windscreen.is_crashed() && !self.left_out.contains(&"windscreen") {
            self.left_out.push("windscreen");
        }
        let shape = self.pipelines.shape;
        if anew {
            self.resolve = resolve_for(&self.gpu, shape);
            self.kinds = Kinds::new(&self.gpu, &self.pipelines.models);
        }
        for state in self.views.values_mut() {
            state.set(&Setup {
                gpu: &self.gpu,
                settings: &settings,
                shape,
                layouts: &self.layouts,
                anew,
            });
        }
        self.timers.switch(&self.gpu, detail(self.measuring, &self.needs));
        self.set_pairs(&settings);
        self.settings = settings;
    }

    /// The effects which are left out because the driver crashed while it made them the last time ([`GpuOptions::guard`]).
    ///
    /// [`GpuOptions::guard`]: crate::GpuOptions::guard
    pub fn left_out(&self) -> &[&'static str] {
        &self.left_out
    }

    /// Whether programs are being made for what was seen in the last frames. Until they are there the one for all kinds of things draws, more
    /// slowly.
    pub fn is_preparing(&mut self) -> bool {
        self.kinds.is_busy()
    }

    /// Tries every effect again, including any the driver crashed on before ([`Renderer::left_out`]).
    /// The caller has to clear the guard's memory of past crashes first.
    pub fn retry_effects(&mut self, settings: Settings) {
        self.made.clear();
        self.effects.windscreen.retry();
        self.set_settings(settings);
    }

    /// Takes another upscaler in place of the one the settings ask for. `None` goes back to that.
    pub fn set_upscaler(&mut self, upscaler: Option<Box<dyn Upscaler>>) {
        self.effects
            .upscaling
            .replace(&self.gpu, &self.settings, upscaler);
    }

    /// Measures from now on how long the card works on each pass, or stops it. Returns whether the card can. It costs a little.
    pub fn measure(&mut self, on: bool) -> bool {
        if self.measuring != on {
            self.settle();
        }
        self.measuring = on;
        self.timers.switch(&self.gpu, detail(on, &self.needs)) && on
    }

    /// The times of the last frame which are known: they come some frames later.
    pub fn times(&self) -> Option<&Times> {
        self.timers.times()
    }

    /// How long the processor worked on each part of the last frame. The first one, [`Renderer::WAITING`], is no work: the card had not done
    /// the frames before.
    pub fn laps(&self) -> &Laps {
        &self.laps
    }

    /// The name of the time the processor waited for the card in [`Renderer::laps`].
    pub const WAITING: &'static str = "waiting";

    /// The pictures of the last frame.
    pub fn pictures(&self) -> Option<Pictures<'_>> {
        let [pyramid, last_pyramid] = self.kept.pyramids();
        let canvases = self.canvases.as_ref()?;
        Some(Pictures {
            colour: &canvases.one.colour,
            depth: &canvases.one.depth,
            motion: &canvases.one.motion,
            reactive: canvases.one.reactive.as_ref()?,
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
        // the painter writes over what the last picture was painted from
        self.settle();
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
            None,
        );
        self.hand_in(encoder);
        self.resources.textures.stale.push(canvas);
    }

    /// Draws a frame and hands it to the card.
    pub fn render(&mut self, frame: &Frame<'_>, target: &Target<'_>) -> Stats {
        self.render_views(frame, target, &[])
    }

    /// Draws a frame, and the same world from other places too: mirrors, side windows, the second eye. [`Stats`] tells of the first
    /// picture, [`Renderer::times`] of all together.
    pub fn render_views(
        &mut self,
        frame: &Frame<'_>,
        target: &Target<'_>,
        others: &[ExtraView<'_>],
    ) -> Stats {
        self.laps.begin();
        let begun = std::time::Instant::now();
        self.settle();
        let settled = begun.elapsed();
        self.laps.lap("the last frame");
        self.wait_for_card();
        self.laps.lap(Self::WAITING);
        let begun = std::time::Instant::now();
        self.number += 1;
        self.timers.begin(self.number);
        self.binder.begin();
        let first = frame.camera.checked();
        let mut others: Vec<ExtraView<'_>> = others
            .iter()
            .map(|view| ExtraView {
                camera: view.camera.checked(),
                ..*view
            })
            .collect();
        // those with shadows of their own draw over the maps the rest reads
        others.sort_by_key(|view| !view.shares(&first));
        let turn = Turn {
            first: true,
            last: others.is_empty(),
            shares: false,
            around: others
                .iter()
                .any(|view| view.shares(&first) && view.looks_elsewhere(&first)),
            scale: self
                .effects
                .upscaling
                .scale(&self.settings, self.timers.times())
                .clamp(0.1, 1.0),
            range: self.follow(frame),
            own_exposure: true,
        };
        self.resources.ray_bytes = self.effects.rays.bytes();
        let uploaded = self.resources.begin(&self.settings);
        self.resources.weights.send(&self.gpu);
        self.scenery.settle(&self.resources);
        self.laps.lap("resources");
        let whole = std::cell::Cell::new(None);
        let stats = self.draw_view(frame, target, turn, &whole);
        for (index, view) in others.iter().enumerate() {
            let turn = Turn {
                first: false,
                last: index + 1 == others.len(),
                shares: view.shares(&first),
                around: false,
                scale: self
                    .effects
                    .upscaling
                    .fitting(turn.scale * sound_share(view.scale))
                    .clamp(0.1, 1.0),
                range: turn.range * sound_share(view.range),
                own_exposure: view.own_exposure,
            };
            // a second eye has the size of the first one, but not its glow
            self.post.of_view = match view.target {
                ViewTarget::Picture(other) if other.size == target.size => Some(view.id),
                _ => None,
            };
            self.draw_other(frame, view, turn, &whole);
        }
        self.post.of_view = None;
        if !self.finisher.overlaps() {
            self.timers.sent(&self.gpu.queue);
        }
        let number = self.number;
        self.views.retain(|_, state| state.seen + KEPT > number);
        self.worked = (settled + begun.elapsed()).as_secs_f32() * 1000.0;
        Stats { uploaded, ..stats }
    }

    /// The share of the distances things are drawn to, by the time of the last frames.
    fn follow(&mut self, frame: &Frame<'_>) -> f32 {
        let upscaling = &self.settings.upscaling;
        let work = frame.upscaling.work;
        let took = Took {
            elapsed: sound_time(frame.elapsed),
            processor: self.worked + if work.is_finite() { work } else { 0.0 },
            card: self.timers.times().map(|times| times.whole),
            smallest: self.canvases.as_ref().is_none_or(|canvases| {
                canvases.share() <= upscaling.least_scale.min(self.settings.render_scale) + 0.02
            }),
        };
        self.range.next(upscaling.frame_time, upscaling.least_range, took)
    }

    /// Draws a picture after the first one.
    fn draw_other(
        &mut self,
        frame: &Frame<'_>,
        view: &ExtraView<'_>,
        turn: Turn,
        whole: &std::cell::Cell<Option<crate::timers::Mark>>,
    ) {
        let canvas;
        let target = match view.target {
            ViewTarget::Picture(target) => target,
            ViewTarget::Canvas(id) => {
                let Some(texture) = self.resources.textures.canvas_of(id) else {
                    if let (true, Some(mark)) = (turn.last, whole.take()) {
                        self.end_frame(mark);
                    }
                    return;
                };
                canvas = texture.create_view(&wgpu::TextureViewDescriptor {
                    mip_level_count: Some(1),
                    ..wgpu::TextureViewDescriptor::default()
                });
                let (format, size) = (texture.format(), (texture.width(), texture.height()));
                self.resources.textures.stale.push(id);
                Target {
                    view: &canvas,
                    format,
                    size,
                }
            }
        };
        let mut state = self.views.remove(&view.id).unwrap_or_else(|| {
            let mut state = ViewState::default();
            state.set(&Setup {
                gpu: &self.gpu,
                settings: &self.settings,
                shape: self.pipelines.shape,
                layouts: &self.layouts,
                anew: true,
            });
            state
        });
        state.seen = self.number;
        if view.own_exposure && state.sight.is_none() {
            state.sight = Some(crate::post::Sight::new(&self.gpu));
        }
        self.swap(&mut state, view.own_exposure);
        let seen = Frame {
            camera: view.camera,
            overlay: view.overlay,
            cut: view.cut,
            eye: view.eye,
            ground: crate::ground::GroundInput {
                // each mark is made once
                marks: &[],
                ..frame.ground
            },
            ..*frame
        };
        self.draw_view(&seen, &target, turn, whole);
        self.swap(&mut state, view.own_exposure);
        self.views.insert(view.id, state);
    }

    /// Changes what belongs to a picture for that of another one.
    fn swap(&mut self, state: &mut ViewState, exposure: bool) {
        std::mem::swap(&mut self.canvases, &mut state.canvases);
        std::mem::swap(&mut self.kept, &mut state.kept);
        std::mem::swap(&mut self.past, &mut state.past);
        state.swap(&mut self.effects);
        if let Some(sight) = state.sight.as_mut().filter(|_| exposure) {
            self.post.swap(sight);
        }
    }

    /// Ends the time of a frame whose last picture was not drawn.
    fn end_frame(&mut self, mark: crate::timers::Mark) {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.timers.stop(&mut encoder, mark);
        self.hand_in(encoder);
    }

    /// The effect of the rays, for its tests.
    #[cfg(test)]
    pub(crate) fn rays(&self) -> &crate::rays::Rays {
        &self.effects.rays
    }

    fn draw_view(
        &mut self,
        frame: &Frame<'_>,
        target: &Target<'_>,
        turn: Turn,
        time: &std::cell::Cell<Option<crate::timers::Mark>>,
    ) -> Stats {
        if !turn.first {
            // the pictures of a frame are drawn from the same buffers
            self.join();
        }
        let gpu = self.gpu.clone();
        let settings = self.settings.clone();
        let shape = self.pipelines.shape;
        let shown = (target.size.0.max(1), target.size.1.max(1));
        let scaled = |side: u32| ((side as f32 * turn.scale).round() as u32).max(1);
        let drawn = (scaled(shown.0), scaled(shown.1));
        self.size_canvases(drawn, shown);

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
        let view = View {
            curve: curve(frame.globe.filter(|_| settings.globe), camera.position.y),
            ..View::new(&camera, aspect, offset * Vec2::new(2.0 / width, -2.0 / height))
        };
        let moved = past.map_or(Vec3::ZERO, |past| (camera.position - past.position).as_vec3());
        let last_clip = past.map_or(view.steady_clip, |past| past.steady_clip);
        self.past = Some(Past {
            position: camera.position,
            steady_clip: view.steady_clip,
        });
        if past.is_none() {
            if turn.first {
                self.collector.forget();
            }
            self.kept.forget();
        }
        let holdings = self.resources.holdings();
        let pace = sound_time(frame.elapsed);
        let went = if frame.stands { 0.0 } else { pace };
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
            elapsed: if turn.first { went } else { 0.0 },
            pace,
            went,
            first: turn.first,
            cut: past.is_none(),
            world_cut: turn.first && past.is_none(),
            // sizes and counts which only come together again when nothing has changed
            still: (self.scenery.changes << 40)
                ^ holdings.model_bytes.rotate_left(20)
                ^ holdings.texture_bytes,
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
        let shadows_of = if turn.shares {
            ShadowsOf::Others(&self.shared)
        } else {
            ShadowsOf::Own {
                keep: &mut self.shared,
                around: turn.around,
                again: !turn.first,
                room: if self.shadow_texture.size == settings.shadow_size {
                    self.shadow_texture.layers.len()
                } else {
                    0
                },
            }
        };
        let (maps, lamps) = gather::maps(&look, &light, sun_share, &mut self.effects, shadows_of);
        self.size_shadows(maps.own() as u32, settings.shadow_size);
        self.laps.lap("sky and maps");
        let zoom = (camera.fov * 0.5).tan() / 22.5_f32.to_radians().tan();
        let eye = Eye {
            camera,
            last: past.map(|past| past.position),
            view: view.view,
            clip: view.clip,
            frustum: view.frustum(),
            nearness: zoom.min(1.0) / (settings.detail_distance * turn.range.max(0.01)),
            simplify_angle: if settings.model_simplify > 0.0 {
                2.0 * (camera.fov * 0.5).tan() / height * settings.model_simplify
            } else {
                0.0
            },
            smallest: settings.smallest * (camera.fov * 0.5).tan() / height,
            darkness: Darkness {
                luminance: light.luminance,
                overcast: frame.sky.overcast,
                visibility: frame.fog.visibility,
                cab: None,
            },
            cab: InCab::of(&frame.lamp_effects, camera.position),
            lamp_distance: settings.lamp_distance,
            shadows: &maps.all,
            occluders: self.effects.picture.occluders(),
            tree_shadow_levels: settings.nature.tree_shadow_levels,
            shadow_rank: settings.shadow_rank,
            tree_level_fade: settings.nature.tree_level_fade,
            rays: self.effects.rays.reach(&look),
        };
        self.collector.lays_depth = self.needs.early_depth;
        gather::collect(
            &mut self.collector,
            &mut self.resources,
            &self.scenery,
            frame,
            &eye,
            lamps,
            &settings,
            view.curve,
            turn.first,
            &mut self.laps,
        );
        let half = (camera.fov * 0.5).tan();
        self.clusters.fill(
            &self.collector.lamps,
            &view.view,
            [half * aspect, half],
            view.ahead,
        );

        self.laps.lap("lamps");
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

        self.kinds.begin(Calm {
            unlit: self.collector.lamps.is_empty(),
            ..self.effects.ground.calm(&look)
        });
        self.laps.lap("sending");

        // the passes
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        if turn.first {
            time.set(Some(self.timers.start_frame(&mut encoder)));
        }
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
        let reacts = canvases.many.as_ref().unwrap_or(&canvases.one).reactive.is_some();
        let hidden = self
            .eyes
            .hide(&gpu, frame.eye.hidden, (shape.samples, reacts), target.format);
        let mut recorder = Recorder {
            on: self.effects.each().map(|effect| effect.on(&look)).collect(),
            scene: Scene {
                look: &look,
                data: &data,
                painter: Painter {
                    pipelines: &self.pipelines,
                    kinds: &self.kinds,
                    resources: &self.resources,
                    lists: &self.collector,
                    body: &self.body,
                    passes: &passes,
                },
                first_view: maps.own(),
                group: early_group,
                effects: self.binder.nothing(),
                rays: self.layouts.rays.as_ref().map(|rays| rays.nothing.clone()),
            },
            encoder,
            parts: self.finisher.begin(),
            timers: &self.timers,
            needs: self.needs,
            halves_from: self.halves_from,
            effects: &mut self.effects,
            binder: &self.binder,
            kept: &mut self.kept,
            canvases,
            post: &mut self.post,
            resolve: self.resolve.as_ref(),
            hidden,
        };
        // one for all pictures
        let map = turn.first && settings.reflections && (look.cut || look.number.is_multiple_of(8));
        recorder.prepare(&self.sky, map);
        recorder.shadows(&self.shadow_texture, &maps.all[..maps.own()], maps.of_sun, &wires);
        recorder.cut();
        recorder.scene.group = group;
        let stars = if data.sky_more.z > 0.0 {
            self.sky.star_count.min(settings.stars)
        } else {
            0
        };
        recorder.draw(&wires, (&self.sky.stars, stars));
        // the other pictures of a frame come seldom enough
        self.since_exposed += look.pace;
        let waits = turn.first && !look.cut && self.since_exposed < EYE_BEAT;
        let since = if turn.first { self.since_exposed } else { look.pace };
        if turn.first && !waits {
            self.since_exposed = 0.0;
        }
        let exposure = ExposureRules {
            elapsed: since,
            correction: settings.look.correction(frame.sky.overcast)
                + if frame.exposure.is_finite() {
                    frame.exposure
                } else {
                    0.0
                },
            range: settings.look.range(frame.lamp_effects.daylight),
            at_once: look.cut,
            fixed: (!settings.auto_exposure).then(|| fixed_exposure(&light, sun_share, sky_share)),
        };
        let exposure = (turn.own_exposure && !waits).then_some(exposure);
        let pair = turn.first.then(|| self.pairs.begin(target.view)).flatten();
        if let (Some(wanted), Some(between)) = (pair, &mut self.pairs.between) {
            let clean = Target {
                view: &between.next(&gpu, shown),
                format: PLAIN,
                size: shown,
            };
            recorder.finish(&clean, exposure, settings.bloom);
            let layers = &recorder.canvases.one;
            let (depth, motion) = (layers.depth.clone(), layers.motion.clone());
            let moment = Moment {
                drawn,
                shown,
                depth: &depth,
                motion: &motion,
                near: camera.near,
                half: Vec2::new(half * aspect, half),
                cut: look.cut,
                jitter: look.jitter,
                elapsed: look.pace,
                timers: &self.timers,
            };
            let mark = recorder.timers.start(&mut recorder.encoder, "between");
            if let Some(apart) = between.apart(&gpu, &moment, wanted) {
                recorder.cut();
                recorder.parts.give(apart);
            }
            self.pairs.made = between.take(&gpu, &mut recorder.encoder, &moment, wanted);
            recorder.timers.stop(&mut recorder.encoder, mark);
            if let Some(made) = between.pages().made().filter(|_| self.pairs.made) {
                recorder.interface(
                    &mut self.painter,
                    &Target {
                        view: &made,
                        ..*target
                    },
                );
            }
        } else {
            recorder.finish(target, exposure, settings.bloom);
            recorder.eye(&mut self.eyes, target);
        }
        recorder.interface(&mut self.painter, target);
        let windscreen_crashed = recorder.effects.windscreen.is_crashed();
        let (mut encoder, parts) = (recorder.encoder, recorder.parts);
        self.kinds.end();
        if windscreen_crashed && !self.left_out.contains(&"windscreen") {
            self.left_out.push("windscreen");
        }
        if let (true, Some(mark)) = (turn.last, time.take()) {
            self.timers.stop(&mut encoder, mark);
        }
        self.laps.lap("recording");
        let given = self.finisher.finish(&gpu.queue, parts, encoder, turn.last);
        self.given.extend(given);
        self.laps.lap("giving to the card");
        let mut counts = self.collector.counts;
        counts.lamps = self.collector.lamps.len() as u32;
        Stats {
            counts,
            drawn,
            uploaded: 0,
            luminance: light.luminance,
            range: turn.range,
        }
    }
}

/// Seconds one can reckon with, 0 to 1.
fn sound_time(seconds: f32) -> f32 {
    if seconds.is_finite() {
        seconds.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn sound_share(share: f32) -> f32 {
    if share.is_finite() {
        share.clamp(0.01, 1.0)
    } else {
        1.0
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
