// SPDX-License-Identifier: MPL-2.0
//! The effects and the places of the frame they hang into.
//!
//! An effect lives in a folder of its own with its settings (a field of [`Settings`]), its input (a field of [`Frame`]) and one type
//! which implements [`Effect`]. The renderer goes through all effects at each place, in the order of [`Effects::each`]. The crate's
//! README tells which places there are and who owns which files.

pub(crate) mod slots;
mod switches;
#[cfg(test)]
mod tests;

use glam::{Mat4, Vec2, Vec3};

use crate::batches::Batch;
use crate::camera::{Camera, View};
use crate::contact::Contact;
use crate::dust::Dust;
use crate::fireworks::Fireworks;
use crate::frame::Frame;
use crate::gpu::Gpu;
use crate::ground::Ground;
use crate::kept::Kept;
use crate::lamps::Lamps;
use crate::layouts::{EFFECTS, FRAME, Layouts, RAYS};
use crate::lights::{GlowData, LampData};
use crate::nature::Nature;
use crate::particles::Particles;
use crate::picture::Picture;
use crate::pipelines::{Pipelines, Shape, Surfaces};
use crate::rays::Rays;
use crate::renderer::painter::Painter;
use crate::resources::Resources;
use crate::settings::Settings;
use crate::shadows::ShadowMap;
use crate::sky_volume::SkyVolume;
use crate::targets::{COLOUR, Layers, picture};
use crate::timers::Timers;
use crate::uniforms::FrameData;
use crate::upscaling::Upscaling;
use crate::windscreen::Windscreen;

pub(crate) use slots::Slots;
pub(crate) use switches::Switches;

/// What an effect wants of the frame. It goes by the settings alone: a change makes the pipelines of the scene anew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Needs {
    /// The depth of the opaque things is drawn before them, and can be read from [`Effect::before_opaque`] on.
    pub early_depth: bool,
    /// The normals and the roughness of the opaque things.
    pub normals: bool,
    /// Their albedo.
    pub albedo: bool,
    /// The opaque and the transparent things are drawn in two passes, and [`Effect::after_opaque`] is called between them.
    pub between: bool,
    /// The depth of the opaque things can be read while the transparent ones are drawn.
    pub depth: bool,
    /// The pyramid of the depth, of this frame and of the last one.
    pub pyramid: bool,
    /// A copy of the picture before the transparent things.
    pub copy: bool,
    /// Smaller and softer levels of it. Its own size is only among them with `copy`.
    pub copy_levels: bool,
    /// The copy itself as with `copy`, but only while water is seen.
    pub copy_for_water: bool,
    /// The movement and the depth with the transparent things in them, once these are drawn. Else they stay those of the opaque ones
    /// where a pixel has several samples.
    pub all_moves: bool,
    /// How long the card works on a frame: [`Times::whole`](crate::Times::whole).
    pub times: bool,
    /// Functions in the programs of the scene.
    pub switches: Switches,
}

impl Needs {
    /// Of all effects together.
    pub fn and(self, other: Self) -> Self {
        Self {
            early_depth: self.early_depth || other.early_depth,
            normals: self.normals || other.normals,
            albedo: self.albedo || other.albedo,
            between: self.between || other.between,
            depth: self.depth || other.depth,
            pyramid: self.pyramid || other.pyramid,
            copy: self.copy || other.copy,
            copy_levels: self.copy_levels || other.copy_levels,
            copy_for_water: self.copy_for_water || other.copy_for_water,
            all_moves: self.all_moves || other.all_moves,
            times: self.times || other.times,
            switches: self.switches | other.switches,
        }
    }

    /// Whether the scene has to be drawn in two passes.
    pub fn split(&self) -> bool {
        self.between || self.depth || self.pyramid || self.copies()
    }

    /// Whether there is a copy of any kind.
    pub fn copies(&self) -> bool {
        self.copy || self.copy_levels || self.copy_for_water
    }

    /// The most that is written of the surfaces.
    pub fn surfaces(&self) -> Surfaces {
        if self.albedo {
            Surfaces::All
        } else if self.normals {
            Surfaces::Normals
        } else {
            Surfaces::None
        }
    }
}

/// What an effect gets to make its pipelines and pictures with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Setup<'a> {
    pub gpu: &'a Gpu,
    pub settings: &'a Settings,
    pub shape: Shape,
    pub layouts: &'a Layouts,
    /// The shape has changed, or nothing was made yet: pipelines for the passes of the scene have to be made anew.
    pub anew: bool,
}

/// How the frame is looked at. It is known before anything else.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Look<'a> {
    pub gpu: &'a Gpu,
    pub settings: &'a Settings,
    pub frame: &'a Frame<'a>,
    /// With numbers a picture can be made with.
    pub camera: Camera,
    pub view: View,
    /// How far the picture is moved for this frame, in pixels of the drawn size, `y` down.
    pub jitter: Vec2,
    /// The clip space of the last frame, without the jitter, for places from the camera of that time.
    pub last_clip: Mat4,
    /// How far the camera went since.
    pub moved: Vec3,
    /// From the clip space of this frame to that of the last one, for what stands still, both without the jitter.
    pub back: Mat4,
    /// Size the scene is drawn at.
    pub drawn: (u32, u32),
    /// Size of the output.
    pub shown: (u32, u32),
    /// Frames counted from 1.
    pub number: u64,
    /// Seconds since the last frame, 0 to 1, by which the world goes on: 0 for all pictures of a frame but the first, and while it stands.
    pub elapsed: f32,
    /// Seconds since the last picture from here: for what blends pictures.
    pub pace: f32,
    /// Seconds the world went on since the last picture from here: 0 while it stands.
    pub went: f32,
    /// It is the first picture of its frame.
    pub first: bool,
    /// The picture has nothing to do with the last one.
    pub cut: bool,
    /// The world has nothing to do with that of the last frame.
    pub world_cut: bool,
    /// Another number when something in the scenery arrived or went.
    pub still: u64,
    /// Which pipelines the passes take.
    #[allow(dead_code, reason = "for the effects to come")]
    pub shape: Shape,
}

impl Look<'_> {
    /// Seconds since the last frame by the clock on the wall, for what goes on in the picture while the world stands. 0 for all pictures of a
    /// frame but the first.
    pub fn clock(&self) -> f32 {
        if self.first { self.pace } else { 0.0 }
    }

    /// Whether something which changes slowly may stay as it was in the last frame: however fast the frames are, it is made anew some sixty
    /// times a second. `turn`: a number of its own, so that not everything falls on the same frames.
    pub fn spares(&self, turn: u64) -> bool {
        // the other pictures of a frame have no time of their own
        self.clock() > 0.0 && !self.cut && !(self.number + turn).is_multiple_of(self.frames_between(1))
    }

    /// Frames until something comes again which does so after `interval` frames of a sixtieth of a second. Of faster ones there are more, for
    /// nobody sees it any better the more often it comes.
    pub fn frames_between(&self, interval: u32) -> u64 {
        const SIXTIETH: f32 = 1.0 / 60.0;
        let faster = (SIXTIETH / self.pace.max(1e-3)).max(1.0);
        (interval as f32 * faster).round() as u64
    }
}

/// Everything about the frame that no longer changes while its passes are recorded, and what is bound for all of them.
#[derive(Clone, Debug)]
pub(crate) struct Scene<'a> {
    pub look: &'a Look<'a>,
    /// What the shaders know about the frame.
    pub data: &'a FrameData,
    /// Draws lists of things.
    pub painter: Painter<'a>,
    /// Views asked for in [`Effect::views`] begin with this number.
    #[allow(dead_code, reason = "for the shadows of all lamps, which are to come")]
    pub first_view: usize,
    /// The group [`FRAME`]. Until the maps of the shadows are drawn it holds nothing in their place.
    pub group: wgpu::BindGroup,
    /// The group [`EFFECTS`]. Outside of the passes of the scene, and in those of the shadows and the early depth, it holds the buffers of the
    /// effects but not their pictures, which may just be drawn.
    pub effects: wgpu::BindGroup,
    /// The group [`RAYS`], on a device with rays. Until the opaque things are drawn there is nothing in it.
    pub rays: Option<wgpu::BindGroup>,
}

#[allow(dead_code, reason = "each is there for an effect to come")]
impl<'a> Scene<'a> {
    pub fn gpu(&self) -> &'a Gpu {
        self.look.gpu
    }

    /// Binds the groups [`FRAME`], [`EFFECTS`] and [`RAYS`] for a program with the base `Air` or `Lit`.
    pub fn bind(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(FRAME, &self.group, &[]);
        pass.set_bind_group(EFFECTS, &self.effects, &[]);
        self.bind_rays(pass);
    }

    /// Binds the group [`RAYS`] for such a program, if the device has one. Who binds the group `VIEW` after [`Scene::bind`] does this before the
    /// next program without that.
    pub fn bind_rays(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(rays) = &self.rays {
            pass.set_bind_group(RAYS, rays, &[]);
        }
    }

    /// The lamps lit, in the order of the shaders: first those with beams, then the strongest.
    pub fn lamps(&self) -> &'a [LampData] {
        &self.painter.lists.lamps
    }

    /// Points of light.
    pub fn glows(&self) -> &'a [GlowData] {
        &self.painter.lists.glows
    }

    /// Textures, materials and models.
    pub fn resources(&self) -> &'a Resources {
        self.painter.resources
    }

    /// The pipelines of models.
    pub fn pipelines(&self) -> &'a Pipelines {
        self.painter.pipelines
    }

    /// Everything opaque that is seen.
    pub fn opaque(&self) -> &'a [Batch] {
        &self.painter.lists.opaque
    }
}

/// The picture so far, in the format of the colour, and a second one to make the next step in.
#[derive(Debug)]
pub(crate) struct Steps<'a> {
    now: &'a mut wgpu::TextureView,
    spare: &'a mut Option<wgpu::TextureView>,
    size: (u32, u32),
    stepped: bool,
}

#[allow(dead_code, reason = "there for the effects to come")]
impl<'a> Steps<'a> {
    pub fn new(
        now: &'a mut wgpu::TextureView,
        spare: &'a mut Option<wgpu::TextureView>,
        size: (u32, u32),
    ) -> Self {
        Self {
            now,
            spare,
            size,
            stepped: false,
        }
    }

    /// The picture as it is.
    pub fn now(&self) -> &wgpu::TextureView {
        self.now
    }

    /// The picture as it was in the first place and a target in the second: what is drawn there is the picture from now on.
    pub fn step(&mut self, gpu: &Gpu) -> (&wgpu::TextureView, &wgpu::TextureView) {
        self.stepped = true;
        let next = self
            .spare
            .take()
            .unwrap_or_else(|| picture(&gpu.device, "next step", self.size, COLOUR, 1));
        let before = std::mem::replace(self.now, next);
        (self.spare.insert(before), self.now)
    }

    /// The end of the steps: the second picture goes if nobody used it.
    pub fn end(self) {
        if !self.stepped {
            *self.spare = None;
        }
    }
}

/// What the passes outside of the scene are recorded with.
pub(crate) struct Work<'w, 'a> {
    pub scene: &'w Scene<'a>,
    pub encoder: &'w mut wgpu::CommandEncoder,
    /// Each place of an effect is measured under its name. For passes of their own names use this.
    #[allow(dead_code, reason = "for the effects to come")]
    pub timers: &'w Timers,
    /// The pictures of the scene with one sample a pixel: depth, movement, reactive mask, and what else was asked for. They hold
    /// this frame from [`Effect::after_opaque`] on, the depth from [`Effect::before_opaque`] on if it is drawn early.
    pub layers: &'w Layers,
    /// The depth, the pyramids and the copy that were asked for.
    pub kept: &'w Kept,
    /// One texel: what the last picture was multiplied by before the tone mapping.
    pub exposure: &'w wgpu::TextureView,
}

/// A group of passes and functions of shaders with a purpose of its own.
///
/// Everything is optional. The order in a frame is that of the functions here.
#[allow(
    unused_variables,
    reason = "the names of the arguments tell what they are, also where nothing is done with them"
)]
pub(crate) trait Effect: std::fmt::Debug + Send {
    /// For the times of the passes.
    fn name(&self) -> &'static str;

    /// What it needs with these settings; nothing when they switch it off.
    fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        Needs::default()
    }

    /// The renderer was made or its settings were changed. This may come every frame, so only what differs is made anew, and what
    /// is switched off is thrown away.
    fn set(&mut self, setup: &Setup<'_>) {}

    /// Whether it does anything in this frame. If not, none of the places below is visited, except [`Effect::views`].
    fn on(&self, look: &Look<'_>) -> bool {
        false
    }

    /// Asks for lists of what casts shadows into further maps, at most 48 of all effects together. Each is drawn by the effect itself
    /// with [`Painter::casters`], the first one under the number [`Scene::first_view`] and so on. `lamps` are those of
    /// [`Frame::lamps`]: the lamps of the models are not known yet.
    fn views(&mut self, look: &Look<'_>, lamps: &[LampData], views: &mut Vec<ShadowMap>) {}

    /// In the place of [`Effect::views`] for the other pictures of a frame ([`Renderer::render_views`](crate::Renderer::render_views)):
    /// they have no lists of their own, and [`Look::elapsed`] is 0 in them. What an effect remembers of its lists has to be forgotten.
    fn again(&mut self, look: &Look<'_>, lamps: &[LampData]) {}

    /// Before anything is drawn: buffers are filled, and what depends on nothing drawn in this frame is worked out. The maps of the
    /// shadows are not there yet.
    fn prepare(&mut self, work: &mut Work<'_, '_>) {}

    /// In the pass of a map of the shadows of the sun or a lamp: `view` is its number. The group
    /// [`VIEW`](crate::layouts::VIEW) is bound to its view.
    fn cast(&self, scene: &Scene<'_>, view: usize, pass: &mut wgpu::RenderPass<'_>) {}

    /// In the pass of the early depth.
    fn depth(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {}

    /// After the maps of the shadows and the early depth, if it is drawn, and before the opaque things.
    fn before_opaque(&mut self, work: &mut Work<'_, '_>) {}

    /// What the shaders of the scene get. It is asked for before anything is drawn and again before each pass of the scene, so a
    /// buffer has to be there with all of its bytes since [`Effect::set`]; what is in it may be written in [`Effect::prepare`].
    /// Zeros in the buffer of an effect mean that it does nothing, and there are zeros when it is not on.
    fn bind<'a>(&'a self, slots: &mut Slots<'a>) {}

    /// In the pass of the opaque things, after the models and before the sky. The groups [`FRAME`] and
    /// [`EFFECTS`] are bound and must stay.
    fn opaque(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {}

    /// Between the opaque and the transparent things, if somebody asked for [`Needs::between`] or for something made there. The
    /// picture can be read but not changed: with several samples a pixel it is not the one which is drawn on. To change it, draw
    /// over it in [`Effect::over_opaque`]. The depth is there, the colour if a copy of it was asked for, the normals and the albedo if they
    /// were; the movement and the reactive mask only come after the transparent things ([`Effect::before_upscaler`]).
    fn after_opaque(&mut self, work: &mut Work<'_, '_>) {}

    /// First in the pass of the transparent things: for what is laid over all opaque ones.
    fn over_opaque(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {}

    /// In the pass of the transparent things, after the wires and the models.
    fn transparent(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {}

    /// The scene is whole, with one sample a pixel. [`Steps`] holds the picture.
    fn before_upscaler(&mut self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>) {}

    /// The picture has the size of the output and is not yet exposed.
    fn after_upscaler(&mut self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>) {}
}

/// All effects.
#[derive(Debug, Default)]
pub(crate) struct Effects {
    pub picture: Picture,
    pub ground: Ground,
    pub nature: Nature,
    pub lamps: Lamps,
    pub sky_volume: SkyVolume,
    pub particles: Particles,
    pub windscreen: Windscreen,
    pub upscaling: Upscaling,
    pub contact: Contact,
    pub dust: Dust,
    pub rays: Rays,
    pub fireworks: Fireworks,
    /// Of a test, the last in line.
    #[cfg(test)]
    pub probe: Option<Box<dyn Effect>>,
}

impl Effects {
    /// Throws an effect away with all it has made.
    pub fn drop_effect(&mut self, name: &str) {
        match name {
            "picture" => self.picture = Picture::default(),
            "ground" => self.ground = Ground::default(),
            "nature" => self.nature = Nature::default(),
            "lamps" => self.lamps = Lamps::default(),
            "sky volume" => self.sky_volume = SkyVolume::default(),
            "particles" => self.particles = Particles::default(),
            "windscreen" => self.windscreen = Windscreen::default(),
            "line dust" => self.dust = Dust::default(),
            "ray tracing" => self.rays = Rays::default(),
            "fireworks" => self.fireworks = Fireworks::default(),
            _ => {}
        }
    }

    /// All of them in the order they are visited in at each place.
    pub fn each(&self) -> impl Iterator<Item = &dyn Effect> {
        let all: [&dyn Effect; 12] = [
            &self.picture,
            &self.ground,
            &self.nature,
            &self.lamps,
            &self.sky_volume,
            &self.particles,
            &self.windscreen,
            &self.upscaling,
            &self.contact,
            &self.dust,
            &self.rays,
            &self.fireworks,
        ];
        let all = all.into_iter();
        #[cfg(test)]
        let all = all.chain(self.probe.as_deref());
        all
    }

    /// The same to change them.
    pub fn each_mut(&mut self) -> impl Iterator<Item = &mut dyn Effect> {
        let all: [&mut dyn Effect; 12] = [
            &mut self.picture,
            &mut self.ground,
            &mut self.nature,
            &mut self.lamps,
            &mut self.sky_volume,
            &mut self.particles,
            &mut self.windscreen,
            &mut self.upscaling,
            &mut self.contact,
            &mut self.dust,
            &mut self.rays,
            &mut self.fireworks,
        ];
        let all = all.into_iter();
        #[cfg(test)]
        let all = all.chain(self.probe.as_mut().map(|probe| &mut **probe as &mut dyn Effect));
        all
    }

    /// What all of them need together. Cards which take too few textures get no functions in the programs of the scene.
    pub fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        let all = self
            .each()
            .map(|effect| effect.needs(gpu, settings))
            .fold(Needs::default(), Needs::and);
        let globe = if settings.globe {
            Switches::GLOBE
        } else {
            Switches::NONE
        };
        Needs {
            switches: if gpu.takes_effects() {
                all.switches | globe
            } else {
                globe
            },
            all_moves: all.all_moves || settings.frame_generation,
            times: all.times || settings.frame_generation,
            ..all
        }
    }
}
