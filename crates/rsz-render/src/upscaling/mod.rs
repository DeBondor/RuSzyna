// SPDX-License-Identifier: MPL-2.0
//! Which upscaler is used, and at which size the scene is drawn. The upscalers themselves are kinds of
//! [`Upscaler`](crate::upscale::Upscaler).

pub(crate) mod compute;
#[cfg(feature = "dlss")]
pub mod dlss;
pub(crate) mod finish;
mod fsr;
#[cfg(target_os = "macos")]
mod metalfx;
mod resolution;

use crate::effects::{Effect, Look, Needs, Setup, Work};
use crate::gpu::Gpu;
use crate::settings::{AntiAliasing, Quality, Settings};
use crate::shaders::Program;
use crate::timers::Times;
use crate::upscale::{PlainScale, TemporalAa, UpscaleInputs, Upscaler};

pub use fsr::Fsr;
use resolution::Resolution;

/// How the last frames are put together when [`Settings::anti_aliasing`] is [`AntiAliasing::Temporal`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Method {
    /// Our own temporal anti-aliasing: the cheapest.
    Blend,
    /// The upscaler of AMD's FSR 3.1, on any card.
    #[default]
    Fsr,
    /// DLSS, and at the full size DLAA, on GeForce RTX cards. Where it can't be had [`Method::Fsr`] takes its place:
    /// [`Method::available`] tells.
    Dlss,
    /// The temporal scaler of Apple's MetalFX, on a Mac with macOS 13 or newer. Elsewhere [`Method::Fsr`] takes its place.
    MetalFx,
}

impl Method {
    /// Whether this card, driver and build have it. [`Method::Dlss`] needs the feature `dlss` of the crate and
    /// [`GpuOptions::dlss`](crate::GpuOptions::dlss).
    pub fn available(self, gpu: &Gpu) -> bool {
        match self {
            Self::Blend => true,
            Self::Fsr => Fsr::fits(gpu),
            Self::Dlss => {
                #[cfg(feature = "dlss")]
                let there = gpu.dlss.is_some();
                #[cfg(not(feature = "dlss"))]
                let there = false;
                there
            }
            Self::MetalFx => {
                #[cfg(target_os = "macos")]
                let there = metalfx::is_there(gpu);
                #[cfg(not(target_os = "macos"))]
                let there = false;
                there
            }
        }
    }

    /// What is used in its place on this card.
    fn at_hand(self, gpu: &Gpu) -> Self {
        [self, Self::Fsr]
            .into_iter()
            .find(|method| method.available(gpu))
            .unwrap_or(Self::Blend)
    }
}

/// How the picture gets from the size it is drawn at to the size it is shown at.
#[derive(Clone, Debug, PartialEq)]
pub struct UpscalingSettings {
    /// The way of the temporal anti-aliasing. Another kind of [`AntiAliasing`] only stretches the picture.
    pub method: Method,
    /// How much the edges are set off after the temporal anti-aliasing: 0 not at all, 1 the most.
    pub sharpness: f32,
    /// Milliseconds the card may work on a frame. The scene is drawn as large as fits into them, up to
    /// [`Settings::render_scale`]: 16 or less for 60 frames a second. `None`: always at that scale. A card without a clock stays there too.
    pub frame_time: Option<f32>,
    /// The scene doesn't get smaller than this for it, 0.25 to 1.
    pub least_scale: f32,
    /// When a frame takes longer than that all the same, or because the processor is slow, things are drawn less far, down to this share of
    /// the distances, 0.25 to 1. 1: they never are.
    pub least_range: f32,
}

impl UpscalingSettings {
    /// Those of a level of quality. The size follows the load in none of them, for only the player knows how many frames he wants.
    pub fn of(quality: Quality) -> Self {
        let (method, sharpness, least_scale) = match quality {
            Quality::Low => (Method::Blend, 0.3, 0.5),
            Quality::Medium => (Method::Fsr, 0.3, 0.5),
            Quality::High => (Method::Fsr, 0.3, 0.59),
            Quality::Ultra => (Method::Fsr, 0.3, 0.67),
        };
        Self {
            method,
            sharpness,
            frame_time: None,
            least_scale,
            least_range: 0.5,
        }
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(mut self) -> Self {
        let finite = |value: f32, otherwise: f32| if value.is_finite() { value } else { otherwise };
        self.sharpness = finite(self.sharpness, 0.0).clamp(0.0, 1.0);
        self.frame_time = self
            .frame_time
            .filter(|time| time.is_finite() && *time > 0.0)
            .map(|time| time.clamp(0.1, 1000.0));
        self.least_scale = finite(self.least_scale, 0.5).clamp(0.25, 1.0);
        self.least_range = finite(self.least_range, 0.5).clamp(0.25, 1.0);
        self
    }
}

impl Default for UpscalingSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct UpscalingInput<'a> {
    /// Milliseconds the application itself worked on the last frame, without the renderer and without waiting: with
    /// [`UpscalingSettings::frame_time`] the range of drawing goes by it too.
    pub work: f32,
    #[doc(hidden)]
    pub nothing: std::marker::PhantomData<&'a ()>,
}

/// What an upscaler is made for. The last part: the size will change all the time, for a way to which it makes a difference.
type Wish = (AntiAliasing, Method, bool);

fn wish(settings: &Settings) -> Wish {
    let method = match settings.anti_aliasing {
        AntiAliasing::Temporal => settings.upscaling.method,
        // it makes no difference there
        AntiAliasing::None | AntiAliasing::Samples(_) => Method::Blend,
    };
    let follows = method == Method::MetalFx && settings.upscaling.frame_time.is_some();
    (settings.anti_aliasing, method, follows)
}

/// The upscaler in use.
#[derive(Debug, Default)]
pub(crate) struct Upscaling {
    upscaler: Option<Box<dyn Upscaler>>,
    /// What the upscaler was made for. `None`: the application has put it in, so the settings don't change it.
    made_for: Option<Wish>,
    resolution: Resolution,
    /// It is for a mirror or another picture beside the first one.
    beside: bool,
}

impl Upscaling {
    /// It is for a picture beside the first one from now on. MetalFX serves the first one only: each scaler takes a share of something of the
    /// system nobody tells the limits of.
    pub fn be_beside(&mut self) {
        self.beside = true;
    }

    fn wish(&self, settings: &Settings) -> Wish {
        let (anti_aliasing, method, follows) = wish(settings);
        match method {
            Method::MetalFx if self.beside => (anti_aliasing, Method::Fsr, false),
            _ => (anti_aliasing, method, follows),
        }
    }

    /// Takes another upscaler in place of the one the settings ask for. `None` goes back to that.
    pub fn replace(&mut self, gpu: &Gpu, settings: &Settings, upscaler: Option<Box<dyn Upscaler>>) {
        self.made_for = None;
        match upscaler {
            Some(_) => self.upscaler = upscaler,
            None => self.make(gpu, settings),
        }
    }

    fn make(&mut self, gpu: &Gpu, settings: &Settings) {
        let wish = self.wish(settings);
        self.made_for = Some(wish);
        // the pictures of the old one go first
        self.upscaler = None;
        self.upscaler = Some(match settings.anti_aliasing {
            AntiAliasing::Temporal => temporal(gpu, settings, wish.1),
            AntiAliasing::None | AntiAliasing::Samples(_) => Box::new(PlainScale::new(gpu)),
        });
    }

    /// Side of the picture the scene is drawn in against the side of the output. `times` are those of a frame some time ago, if they
    /// are measured. It is asked once for each frame.
    pub fn scale(&mut self, settings: &Settings, times: Option<&Times>) -> f32 {
        let most = settings.render_scale;
        let limits = (settings.upscaling.least_scale, most);
        let times = times.map(|times| (times.frame, times.whole));
        let scale = match settings.upscaling.frame_time {
            Some(wanted) => self.resolution.next(wanted, limits, times),
            None => {
                self.resolution.pass();
                most
            }
        };
        self.upscaler
            .as_ref()
            .map_or(scale, |upscaler| upscaler.fitting(scale))
    }

    /// The nearest scale the upscaler can work with.
    pub fn fitting(&self, scale: f32) -> f32 {
        self.upscaler
            .as_ref()
            .map_or(scale, |upscaler| upscaler.fitting(scale))
    }

    /// How many offsets the frames are moved by before they come again.
    pub fn jitter_length(&self, drawn: (u32, u32), shown: (u32, u32)) -> u32 {
        self.upscaler
            .as_ref()
            .map_or(0, |upscaler| upscaler.jitter_length(drawn, shown))
    }

    /// Whether the picture goes through the upscaler.
    pub fn works(&self, drawn: (u32, u32), shown: (u32, u32)) -> bool {
        drawn != shown || self.upscaler.as_ref().is_some_and(|upscaler| upscaler.always())
    }

    fn inputs<'w>(work: &Work<'w, '_>, colour: &'w wgpu::TextureView) -> Option<UpscaleInputs<'w>> {
        let look: &Look<'_> = work.scene.look;
        let layers = work.layers;
        Some(UpscaleInputs {
            colour,
            depth: &layers.depth,
            motion: &layers.motion,
            reactive: layers.reactive.as_ref()?,
            exposure: work.exposure,
            surfaces: layers.normal.as_ref().zip(layers.albedo.as_ref()),
            opaque: work.kept.copy().map(|copy| &copy.whole),
            drawn: look.drawn,
            shown: look.shown,
            jitter: look.jitter,
            back: look.back,
            near: look.camera.near,
            fov: look.camera.fov,
            elapsed: look.pace,
            reset: look.cut,
        })
    }

    /// What goes into a list of commands of its own, after all which is recorded now and before [`Upscaling::upscale`].
    pub fn apart(&mut self, work: &Work<'_, '_>, colour: &wgpu::TextureView) -> Option<wgpu::CommandEncoder> {
        let inputs = Self::inputs(work, colour)?;
        self.upscaler.as_mut()?.apart(work.scene.look.gpu, &inputs)
    }

    /// Makes the picture of the size of the output.
    pub fn upscale(
        &mut self,
        work: &mut Work<'_, '_>,
        colour: &wgpu::TextureView,
        output: &wgpu::TextureView,
    ) {
        let inputs = Self::inputs(work, colour);
        if let (Some(upscaler), Some(inputs)) = (&mut self.upscaler, inputs) {
            upscaler.upscale(work.scene.look.gpu, work.encoder, &inputs, output);
        }
    }
}

/// The upscaler of a method, or the one that takes its place.
fn temporal(gpu: &Gpu, settings: &Settings, method: Method) -> Box<dyn Upscaler> {
    let sharpness = settings.upscaling.sharpness;
    match method.at_hand(gpu) {
        Method::Blend => Box::new(TemporalAa::sharpened(gpu, sharpness)),
        #[cfg(feature = "dlss")]
        Method::Dlss => match dlss::Dlss::new(gpu, sharpness) {
            Some(upscaler) => Box::new(upscaler),
            None => temporal(gpu, settings, Method::Fsr),
        },
        #[cfg(target_os = "macos")]
        Method::MetalFx => {
            match metalfx::MetalFx::new(gpu, sharpness, settings.upscaling.frame_time.is_some()) {
                Some(upscaler) => Box::new(upscaler),
                None => temporal(gpu, settings, Method::Fsr),
            }
        }
        _ => Box::new(Fsr::new(gpu, sharpness)),
    }
}

impl Effect for Upscaling {
    fn name(&self) -> &'static str {
        "upscaling"
    }

    fn needs(&self, _: &Gpu, settings: &Settings) -> Needs {
        Needs {
            times: settings.upscaling.frame_time.is_some(),
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        let own = self.upscaler.is_some() && self.made_for.is_none();
        if !own && self.made_for != Some(self.wish(setup.settings)) {
            self.make(setup.gpu, setup.settings);
        }
        if let Some(upscaler) = &mut self.upscaler {
            upscaler.set_sharpness(setup.gpu, setup.settings.upscaling.sharpness);
        }
    }
}

/// The programs of this effect.
pub(crate) const PROGRAMS: &[Program] = &[
    fsr::PREPARE,
    fsr::CHANGE,
    fsr::REACT,
    fsr::FLICKER,
    fsr::GATHER,
    finish::SHARPEN,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_beside_the_first_one_leaves_metalfx_to_it() {
        let mut settings = Settings {
            anti_aliasing: AntiAliasing::Temporal,
            ..Settings::default()
        };
        let (first, mut beside) = (Upscaling::default(), Upscaling::default());
        beside.be_beside();
        let ways = |settings: &Settings| (first.wish(settings).1, beside.wish(settings).1);
        for method in [Method::Blend, Method::Fsr, Method::Dlss] {
            settings.upscaling.method = method;
            assert_eq!(ways(&settings), (method, method));
        }
        settings.upscaling.method = Method::MetalFx;
        assert_eq!(ways(&settings), (Method::MetalFx, Method::Fsr));
        // made anew where the size begins to follow the load, which makes a difference to none of the others
        let still = first.wish(&settings);
        settings.upscaling.frame_time = Some(16.0);
        assert!(first.wish(&settings) != still && !beside.wish(&settings).2);
    }

    #[test]
    fn what_a_system_lacks_is_fsr_there() {
        // a machine without a card can't tell
        let Ok(gpu) = Gpu::headless(&crate::GpuOptions::default()) else {
            return;
        };
        let apple = gpu.adapter.get_info().backend == wgpu::Backend::Metal;
        assert!(apple || !Method::MetalFx.available(&gpu));
        if !Method::MetalFx.available(&gpu) && Method::Fsr.available(&gpu) {
            assert_eq!(Method::MetalFx.at_hand(&gpu), Method::Fsr);
        }
    }
}
