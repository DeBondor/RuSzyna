// SPDX-License-Identifier: MPL-2.0
//! What flies through the air: smoke, steam, dust, sparks, rain and snow.
//!
//! There are rain and snow in a box around the camera. The rest is not there yet.

use std::marker::PhantomData;

use crate::effects::{Effect, Look, Scene, Setup};
use crate::frame::Weather;
use crate::pipelines::{Kind, Mix, make, module};
use crate::settings::{Quality, Settings};
use crate::shaders::{Base, Program, wgsl};

/// How much flies through the air.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleSettings {}

impl ParticleSettings {
    /// Those of a level of quality.
    pub fn of(_quality: Quality) -> Self {
        Self {}
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        self
    }
}

impl Default for ParticleSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct ParticleInput<'a> {
    #[doc(hidden)]
    pub nothing: PhantomData<&'a ()>,
}

const RAIN: Program = Program::new("rain", Base::Lit, &[wgsl!("particles/rain")]);

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Particles {
    drop: Option<wgpu::RenderPipeline>,
}

/// Drops and flakes in the air.
fn drops(settings: &Settings, weather: &Weather<'_>) -> u32 {
    let falling = weather.rain.max(weather.snow);
    if falling > 0.0 {
        (settings.precipitation as f32 * falling.clamp(0.0, 1.0)) as u32
    } else {
        0
    }
}

impl Effect for Particles {
    fn name(&self) -> &'static str {
        "particles"
    }

    fn set(&mut self, setup: &Setup<'_>) {
        if setup.anew || self.drop.is_none() {
            let (gpu, layouts) = (setup.gpu, setup.layouts);
            let layout = layouts.scene(gpu, "rain", None, false);
            let module = module(gpu, &RAIN);
            let kind = Kind {
                vertex: "vs_drop",
                fragment: "fs_drop",
                ..Kind::sprite("drop", &layout, &module, Mix::Over)
            };
            self.drop = Some(make(&gpu.device, setup.shape, &kind));
        }
    }

    fn on(&self, look: &Look<'_>) -> bool {
        drops(look.settings, &look.frame.weather) > 0
    }

    fn transparent(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(pipeline) = &self.drop {
            let look = scene.look;
            pass.set_pipeline(pipeline);
            pass.draw(0..4, 0..drops(look.settings, &look.frame.weather));
        }
    }
}

/// The programs of this effect, for the tests which check them all.
#[cfg(test)]
pub(crate) const PROGRAMS: &[Program] = &[RAIN];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rains_as_the_weather_says() {
        let settings = Settings {
            precipitation: 1000,
            ..Settings::default()
        };
        let falling = |rain, snow| {
            let weather = Weather {
                rain,
                snow,
                ..Weather::default()
            };
            drops(&settings, &weather)
        };
        assert_eq!(falling(0.0, 0.0), 0);
        assert_eq!(falling(0.5, 0.2), 500);
        assert_eq!(falling(0.0, 7.0), 1000);
        assert_eq!(falling(f32::NAN, 0.0), 0);
    }
}
