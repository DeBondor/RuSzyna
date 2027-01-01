// SPDX-License-Identifier: MPL-2.0
//! What flies through the air: smoke, steam, dust, leaves, sparks and arcs, rain and snow.
//!
//! The application tells in [`ParticleInput`] where something comes from ([`Emitter`], with the description of the content or one of
//! those in [`EmitterTemplate`]), which trains go by ([`Passing`]) and where arcs burn ([`ElectricArc`], which [`Arcing`] finds). All of it
//! has to share a fixed number of particles, so a scenery with a thousand chimneys costs no more than one with ten. Rain and snow
//! follow the [`Weather`](crate::frame::Weather). The README of the folder tells the rest.

mod arc_settings;
mod arcing;
mod births;
mod card;
mod emitters;
mod falling;
mod places;
mod puff;
mod template;

pub use arc_settings::{ARC_FILE, ArcSettings, USUAL_ARCS};
pub use arcing::{Arcing, ElectricArc, Strip, Struck, WireWeather, flicker};
pub use emitters::{Emitter, Passing};
pub use template::{Change, EmitterTemplate, Shape};

use glam::Vec3;

use crate::effects::{Effect, Look, Needs, Scene, Setup, Work};
use crate::frame::{Frame, Lamp};
use crate::gpu::Gpu;
use crate::settings::{Quality, Settings};
use crate::shaders::Program;
use crate::shadows::ShadowMap;

use card::Smoke;
use falling::Falling;

/// The most sparks any settings may ask for.
const SPARK_LIMIT: u32 = 4096;

/// How much flies through the air. Drops and flakes go by [`Settings::precipitation`] too.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleSettings {
    /// Puffs of smoke, steam and dust, and leaves, at a time, whatever the scenery asks for. 0: no smoke, no sparks and no arcs.
    pub puffs: u32,
    /// Sparks at a time, up to 4096.
    pub sparks: u32,
    /// How many times all puffs together may cover the picture. Where more is asked for there are fewer and denser ones.
    pub layers: f32,
    /// How many puffs a source has against its description, 0.1 to 4. More of them are paler, so the smoke is as dense but smoother.
    pub density: f32,
    /// A puff fades before the things behind it over this share of the half of its size, 0 to 4. 0: it is cut by them.
    pub soft: f32,
    /// Trains whirl up snow, leaves and dust up to this distance, metres; the clouds are seen three times as far.
    pub wake_distance: f32,
    /// Side of the picture from above which tells what the rain falls on, pixels. 0: it falls through roofs, unless the application says
    /// where it is dry.
    pub cover: u32,
    /// Splashes at a time in the strongest rain.
    pub splashes: u32,
    /// Drops and flakes for each one of [`Settings::precipitation`], 0 to 8: the three boxes they fall in hold more than the one before.
    pub drops: f32,
}

impl ParticleSettings {
    /// Those of a level of quality.
    pub fn of(quality: Quality) -> Self {
        match quality {
            Quality::Low => Self {
                puffs: 1000,
                sparks: 128,
                layers: 2.0,
                density: 0.5,
                soft: 0.0,
                wake_distance: 60.0,
                cover: 0,
                splashes: 0,
                drops: 2.0,
            },
            Quality::Medium => Self {
                puffs: 4000,
                sparks: 500,
                layers: 6.0,
                density: 1.0,
                soft: 1.0,
                wake_distance: 110.0,
                cover: 512,
                splashes: 600,
                drops: 2.5,
            },
            Quality::High => Self {
                puffs: 12_000,
                sparks: 1500,
                layers: 14.0,
                density: 1.0,
                soft: 1.0,
                wake_distance: 150.0,
                cover: 1024,
                splashes: 2000,
                drops: 3.0,
            },
            Quality::Ultra => Self {
                puffs: 32_000,
                sparks: 3000,
                layers: 30.0,
                density: 2.0,
                soft: 1.0,
                wake_distance: 200.0,
                cover: 1024,
                splashes: 5000,
                drops: 3.3,
            },
        }
    }

    /// Without any smoke, sparks or splashes; rain and snow fall through roofs.
    pub fn nothing() -> Self {
        Self {
            puffs: 0,
            sparks: 0,
            soft: 0.0,
            cover: 0,
            splashes: 0,
            ..Self::of(Quality::Low)
        }
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(mut self) -> Self {
        let sane = |value: f32, low: f32, high: f32| {
            if value.is_nan() {
                low
            } else {
                value.clamp(low, high)
            }
        };
        self.puffs = self.puffs.min(131_072);
        self.sparks = self.sparks.min(SPARK_LIMIT);
        self.layers = sane(self.layers, 0.1, 1000.0);
        self.density = sane(self.density, 0.1, 4.0);
        self.soft = sane(self.soft, 0.0, 4.0);
        self.wake_distance = sane(self.wake_distance, 0.0, 1000.0);
        self.cover = self.cover.min(4096);
        self.splashes = self.splashes.min(50_000);
        self.drops = sane(self.drops, 0.0, 8.0);
        self
    }
}

impl Default for ParticleSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug)]
pub struct ParticleInput<'a> {
    /// All sources which give something, wherever they are.
    pub emitters: &'a [Emitter<'a>],
    /// Vehicles near the camera, moving or not.
    pub passing: &'a [Passing],
    /// Arcs which burn now. They light what is around by themselves.
    pub arcs: &'a [ElectricArc],
    /// How they look.
    pub arcing: &'a ArcSettings,
    /// Of the air, degrees Celsius: smoke rises less in the cold.
    pub temperature: f32,
}

impl Default for ParticleInput<'_> {
    fn default() -> Self {
        Self {
            emitters: &[],
            passing: &[],
            arcs: &[],
            arcing: &USUAL_ARCS,
            temperature: 15.0,
        }
    }
}

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Particles {
    smoke: Option<Smoke>,
    falling: Option<Falling>,
}

impl Particles {
    /// The light of the arcs, for the list of the lamps of the frame.
    pub fn lamps(&self, frame: &Frame<'_>) -> Vec<Lamp> {
        if self.smoke.is_none() {
            return Vec::new();
        }
        let arcs = frame.particles.arcs.iter().filter(|arc| arc.is_sound());
        arcs.take(64)
            .map(|arc| arc.lamp(frame.time, frame.particles.arcing))
            .collect()
    }
}

impl Effect for Particles {
    fn name(&self) -> &'static str {
        "particles"
    }

    fn needs(&self, _: &Gpu, settings: &Settings) -> Needs {
        let particles = &settings.particles;
        Needs {
            depth: particles.soft > 0.0 && particles.puffs > 0,
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        let (gpu, settings) = (setup.gpu, setup.settings);
        let puffs = settings.particles.puffs;
        if puffs == 0 || !card::can(gpu) {
            self.smoke = None;
        } else {
            if self.smoke.as_ref().is_none_or(|smoke| smoke.room() != puffs) {
                self.smoke = Some(Smoke::new(gpu, setup.layouts, puffs));
            }
            if let Some(smoke) = &mut self.smoke {
                smoke.shape(setup);
            }
        }
        if settings.precipitation == 0 {
            self.falling = None;
        } else {
            self.falling.get_or_insert_with(|| Falling::new(gpu)).shape(setup);
        }
    }

    fn on(&self, look: &Look<'_>) -> bool {
        let smoke = self.smoke.as_ref();
        smoke.is_some_and(|smoke| smoke.is_busy() || card::is_asked(look))
            || (self.falling.is_some() && falling::strength(look) > 0.0)
    }

    fn views(&mut self, look: &Look<'_>, _: &[crate::lights::LampData], views: &mut Vec<ShadowMap>) {
        if let Some(falling) = &mut self.falling {
            falling.view(look, views);
        }
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        let look = work.scene.look;
        let settings = &look.settings.particles;
        if let Some(smoke) = &mut self.smoke {
            let wind = falling::sound(look.frame.weather.wind);
            smoke.prepare(work, settings, Vec3::new(wind.x, 0.0, wind.y));
        }
        if let Some(falling) = &mut self.falling
            && falling::strength(look) > 0.0
        {
            falling.prepare(work, settings);
        }
    }

    fn before_opaque(&mut self, work: &mut Work<'_, '_>) {
        if let Some(smoke) = &self.smoke {
            smoke.light(work);
        }
    }

    fn transparent(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(smoke) = &self.smoke {
            smoke.draw(pass);
        }
        if let Some(falling) = &self.falling {
            falling.draw(scene.look, pass);
        }
        if let Some(smoke) = &self.smoke {
            smoke.draw_glowing(pass);
        }
    }
}

/// The programs of this effect.
pub(crate) const PROGRAMS: &[Program] = &[card::SIMULATE, card::LIT, card::PUFFS, falling::RAIN];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn higher_levels_have_more_in_the_air() {
        let levels = [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra].map(ParticleSettings::of);
        for pair in levels.windows(2) {
            assert!(pair[0].puffs < pair[1].puffs && pair[0].sparks < pair[1].sparks);
            assert!(pair[0].layers < pair[1].layers && pair[0].splashes < pair[1].splashes);
        }
        for level in levels {
            assert_eq!(level.clone().checked(), level);
        }
        let nonsense = ParticleSettings {
            layers: f32::NAN,
            sparks: u32::MAX,
            ..ParticleSettings::default()
        };
        let checked = nonsense.checked();
        assert_eq!((checked.layers, checked.sparks), (0.1, SPARK_LIMIT));
    }
}
