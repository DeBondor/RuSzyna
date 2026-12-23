// SPDX-License-Identifier: MPL-2.0
//! Which upscaler is used, and at which size the scene is drawn. The upscalers themselves are kinds of
//! [`Upscaler`](crate::upscale::Upscaler).

use std::marker::PhantomData;

use crate::effects::{Effect, Look, Setup, Work};
use crate::gpu::Gpu;
use crate::settings::{AntiAliasing, Quality, Settings};
#[cfg(test)]
use crate::shaders::Program;
use crate::timers::Times;
use crate::upscale::{PlainScale, TemporalAa, UpscaleInputs, Upscaler};

/// How the picture gets from the size it is drawn at to the size it is shown at.
#[derive(Clone, Debug, PartialEq)]
pub struct UpscalingSettings {}

impl UpscalingSettings {
    /// Those of a level of quality.
    pub fn of(_quality: Quality) -> Self {
        Self {}
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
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
    #[doc(hidden)]
    pub nothing: PhantomData<&'a ()>,
}

/// The upscaler in use.
#[derive(Debug, Default)]
pub(crate) struct Upscaling {
    upscaler: Option<Box<dyn Upscaler>>,
    /// What the upscaler was made for. `None`: the application has put it in, so the settings don't change it.
    made_for: Option<AntiAliasing>,
}

impl Upscaling {
    /// Takes another upscaler in place of the one the settings ask for. `None` goes back to that.
    pub fn replace(&mut self, gpu: &Gpu, settings: &Settings, upscaler: Option<Box<dyn Upscaler>>) {
        self.made_for = None;
        match upscaler {
            Some(_) => self.upscaler = upscaler,
            None => self.make(gpu, settings),
        }
    }

    fn make(&mut self, gpu: &Gpu, settings: &Settings) {
        self.made_for = Some(settings.anti_aliasing);
        self.upscaler = Some(match settings.anti_aliasing {
            AntiAliasing::Temporal => Box::new(TemporalAa::new(gpu)),
            AntiAliasing::None | AntiAliasing::Samples(_) => Box::new(PlainScale::new(gpu)),
        });
    }

    /// Side of the picture the scene is drawn in against the side of the output. `times` are those of a frame some time ago, if they
    /// are measured.
    pub fn scale(&mut self, settings: &Settings, _times: Option<&Times>) -> f32 {
        settings.render_scale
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

    /// Makes the picture of the size of the output.
    pub fn upscale(
        &mut self,
        work: &mut Work<'_, '_>,
        colour: &wgpu::TextureView,
        output: &wgpu::TextureView,
    ) {
        let Some(upscaler) = &mut self.upscaler else {
            return;
        };
        let look: &Look<'_> = work.scene.look;
        let layers = work.layers;
        let inputs = UpscaleInputs {
            colour,
            depth: &layers.depth,
            motion: &layers.motion,
            reactive: &layers.reactive,
            exposure: work.exposure,
            surfaces: layers.normal.as_ref().zip(layers.albedo.as_ref()),
            opaque: work.kept.copy().map(|copy| &copy.whole),
            drawn: look.drawn,
            shown: look.shown,
            jitter: look.jitter,
            back: look.back,
            near: look.camera.near,
            fov: look.camera.fov,
            elapsed: look.elapsed,
            reset: look.cut,
        };
        upscaler.upscale(look.gpu, work.encoder, &inputs, output);
    }
}

impl Effect for Upscaling {
    fn name(&self) -> &'static str {
        "upscaling"
    }

    fn set(&mut self, setup: &Setup<'_>) {
        let own = self.upscaler.is_some() && self.made_for.is_none();
        if !own && self.made_for != Some(setup.settings.anti_aliasing) {
            self.make(setup.gpu, setup.settings);
        }
    }
}

/// The programs of this effect, for the tests which check them all.
#[cfg(test)]
pub(crate) const PROGRAMS: &[Program] = &[];
