// SPDX-License-Identifier: MPL-2.0
//! What the light of lamps does: glare, shadows of all lamps, dark tunnels and halls, light which goes from wall to wall in a cab, the
//! torch, and the lamps of old sceneries.
//!
//! The parts are [`glare`], [`shadows`], [`darkness`] and [`cab`]. The surfaces ask `shaders/lamps/surface.wgsl` for the last three, each behind
//! its own switch. The README of the folder tells how they work together.

mod cab;
mod darkness;
mod glare;
pub(crate) mod kernel;
mod look;
pub(crate) mod pictures;
mod placed;
pub mod rules;
mod shadows;
#[cfg(test)]
mod tests;
mod torch;

use glam::{DMat4, DVec3, Vec3, Vec4};

use crate::effects::slots::{Slot, Uniform, uniform_buffer};
use crate::effects::{Effect, Look, Needs, Scene, Setup, Slots, Switches, Work};
use crate::gpu::Gpu;
use crate::lights::LampData;
use crate::settings::{Quality, Settings};
use crate::shaders::Program;
use crate::shadows::ShadowMap;

use cab::CabLight;
use darkness::Darkness;
pub use darkness::{DarkPlaces, LightLevel, LightMeter};
pub(crate) use glare::Glare;
pub use look::LookSettings;
pub use pictures::Rgba;
use placed::Cab;
pub use rules::LampRules;
use shadows::{LampShadows, PLACES, PlaceData};

/// What the light of lamps does.
#[derive(Clone, Debug, PartialEq)]
pub struct LampEffectSettings {
    /// Lamps with maps of shadows of their own at a time, 0 to 16: all but the headlights [`Settings::lamp_shadows`] is for.
    pub shadow_maps: u32,
    /// Side of each of the six maps of a lamp, pixels.
    pub shadow_size: u32,
    /// Lamps farther than this from the camera cast no shadows, metres.
    pub shadow_distance: f32,
    /// The most of these maps drawn in a frame.
    pub shadow_faces: u32,
    /// Frames from one look at what moves around a lamp to the next.
    pub shadow_interval: u32,
    /// Lookups for a soft edge, 0 to 8; 0 is a hard one.
    pub shadow_samples: u32,
    /// The glare of a lamp gets weaker by how much of the lamp is hidden, and not pixel by pixel.
    pub glare_fade: bool,
    /// Tunnels, bridges and halls keep the light of the sky out.
    pub dark_places: DarkPlaces,
    /// Side of the picture the light in the cab is gathered in, pixels; 0: it does not go from wall to wall.
    pub cab_light: u32,
    /// Frames from one such picture to the next.
    pub cab_light_interval: u32,
}

impl LampEffectSettings {
    /// Those of a level of quality.
    pub fn of(quality: Quality) -> Self {
        let high = Self {
            shadow_maps: 8,
            shadow_size: 512,
            shadow_distance: 100.0,
            shadow_faces: 12,
            shadow_interval: 2,
            shadow_samples: 4,
            glare_fade: true,
            dark_places: DarkPlaces::Far,
            cab_light: 128,
            cab_light_interval: 4,
        };
        match quality {
            Quality::Low => Self {
                shadow_maps: 0,
                shadow_size: 256,
                shadow_distance: 50.0,
                shadow_faces: 6,
                shadow_interval: 4,
                shadow_samples: 0,
                glare_fade: false,
                dark_places: DarkPlaces::Off,
                cab_light: 0,
                cab_light_interval: 8,
            },
            Quality::Medium => Self {
                shadow_maps: 4,
                shadow_size: 256,
                shadow_distance: 60.0,
                shadow_faces: 6,
                shadow_interval: 4,
                shadow_samples: 0,
                dark_places: DarkPlaces::Near,
                cab_light: 64,
                cab_light_interval: 8,
                ..high
            },
            Quality::High => high,
            Quality::Ultra => Self {
                shadow_maps: 16,
                shadow_distance: 150.0,
                shadow_faces: 24,
                shadow_interval: 1,
                shadow_samples: 8,
                dark_places: DarkPlaces::Fine,
                cab_light: 256,
                cab_light_interval: 2,
                ..high
            },
        }
    }

    /// None of the effects. Lamps are seen as points of light all the same.
    pub fn nothing() -> Self {
        Self::of(Quality::Low)
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        let distance = if self.shadow_distance.is_finite() {
            self.shadow_distance.clamp(1.0, 1000.0)
        } else {
            Self::of(Quality::default()).shadow_distance
        };
        Self {
            shadow_maps: self.shadow_maps.min(PLACES as u32),
            shadow_size: self.shadow_size.clamp(64, 2048),
            shadow_distance: distance,
            shadow_faces: self.shadow_faces.clamp(6, 36),
            shadow_interval: self.shadow_interval.clamp(1, 60),
            shadow_samples: self.shadow_samples.min(8),
            cab_light: if self.cab_light == 0 {
                0
            } else {
                self.cab_light.clamp(32, 512).next_power_of_two()
            },
            cab_light_interval: self.cab_light_interval.clamp(1, 60),
            ..self
        }
    }
}

impl Default for LampEffectSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// Where the cab is the camera is in, or any other place inside of something which moves as a whole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CabSpace {
    /// From the frame of the model of the cab to the world.
    pub transform: DMat4,
    /// The lowest corner of the cab in that frame, metres: the box of its walls.
    pub low: Vec3,
    /// The highest corner.
    pub high: Vec3,
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct LampEffectInput<'a> {
    /// The cab whose lamps light it from wall to wall and cast shadows in it: the one the player sits in. Its things are those of
    /// [`Surrounding::Inside`](crate::frame::Surrounding::Inside) in the box.
    pub cab: Option<CabSpace>,
    /// How bright it is around the vehicle whose detailed cab the player sits in: the brightness of the scene
    /// ([`Stats::luminance`](crate::Stats::luminance)) times the share of the light which gets there. `None` outside of such a cab.
    pub daylight: Option<f32>,
    /// Another number whenever something in the [`Scenery`](crate::Scenery) was added, taken away or shown. Without that the shadows and
    /// the dark places find it out by themselves within some seconds.
    pub still_version: u64,
    /// Places whose light the application wants to know.
    pub meter: Option<&'a LightMeter>,
}

/// `LampsData` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct LampsData {
    places: [PlaceData; PLACES],
    numbers: [u8; NUMBERS],
    softness: Vec4,
    dark: [Vec4; 2],
    cab_rows: [[f32; 4]; 3],
    cab_half: Vec4,
    cab_more: Vec4,
    cab_lamps: [u32; CAB_LAMPS],
    /// Written by the card.
    cab_light: [Vec4; 9],
}

/// Lamps the shaders can find a place for.
const NUMBERS: usize = 4096;
/// Lamps the light in a cab is gathered from.
const CAB_LAMPS: usize = 16;
/// A thing remembers 64 maps it casts shadows into. Some are left to the effects which come after.
const VIEWS: usize = 60;

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Lamps {
    pub glare: Glare,
    shadows: LampShadows,
    darkness: Darkness,
    cab: CabLight,
    data: Option<wgpu::Buffer>,
    /// Towards the sun or the moon, in the last frame.
    sun: Vec3,
    /// What a test looks at.
    #[cfg(test)]
    watch: Option<std::sync::Arc<tests::Watch>>,
}

impl Lamps {
    /// Whether the shadows of a lamp of the frame are drawn here, so that the renderer draws none for it: all but those with beams.
    pub fn shades(&self, look: &Look<'_>, lamp: &LampData) -> bool {
        look.settings.lamp_effects.shadow_maps > 0
            && self.shadows.maps().is_some()
            && lamp.direction_kind[3] < 1.5
    }

    /// The pictures of the dark places with their numbers, once [`Effect::prepare`] is done.
    pub fn dark(&self, camera: DVec3) -> Option<crate::sky_volume::Dark> {
        Some(crate::sky_volume::Dark {
            maps: self.darkness.maps()?.clone(),
            numbers: self.darkness.numbers(camera),
        })
    }
}

impl Effect for Lamps {
    fn name(&self) -> &'static str {
        "lamps"
    }

    fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        let settings = &settings.lamp_effects;
        let mut switches = Switches::NONE;
        if gpu.takes_effects() {
            for (on, switch) in [
                (settings.shadow_maps > 0, Switches::LAMP_SHADOWS),
                (settings.dark_places != DarkPlaces::Off, Switches::DARKNESS),
                (settings.cab_light > 0, Switches::CAB_LIGHT),
            ] {
                if on {
                    switches = switches | switch;
                }
            }
        }
        Needs {
            // the depth of the opaque things tells how much of a lamp is seen
            between: settings.glare_fade,
            switches,
            ..Needs::default()
        }
    }

    fn set(&mut self, setup: &Setup<'_>) {
        self.glare.set(setup);
        let settings = &setup.settings.lamp_effects;
        if setup.gpu.takes_effects() {
            self.shadows.set(setup.gpu, settings);
        }
        self.darkness.set(setup);
        self.cab.set(setup);
        let any = self.shadows.maps().is_some() || self.darkness.maps().is_some() || settings.cab_light > 0;
        if !any {
            self.data = None;
        } else if self.data.is_none() {
            self.data = Some(uniform_buffer::<LampsData>(setup.gpu, "lamps"));
        }
    }

    fn on(&self, _: &Look<'_>) -> bool {
        true
    }

    fn views(&mut self, look: &Look<'_>, lamps: &[LampData], views: &mut Vec<ShadowMap>) {
        if self.data.is_none() {
            return;
        }
        let cab = look.frame.lamp_effects.cab.as_ref().and_then(Cab::of);
        let room = |views: &Vec<ShadowMap>| VIEWS.saturating_sub(views.len());
        let most = room(views);
        self.cab.views(look, cab.as_ref(), most, views);
        let most = room(views);
        self.darkness.views(look, self.sun, most, views);
        let most = room(views);
        self.shadows.views(look, lamps, cab, most, views);
    }

    fn again(&mut self, _: &Look<'_>, lamps: &[LampData]) {
        self.cab.rest();
        self.darkness.rest();
        self.shadows.again(lamps);
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        let scene = work.scene;
        self.glare.prepare(scene);
        self.sun = scene.data.key_direction.truncate();
        let Some(buffer) = &self.data else { return };
        let look = scene.look;
        let camera = look.camera.position;
        #[cfg(test)]
        if let Some(watch) = &self.watch {
            self.sun = watch.sun;
            watch.look(self.darkness.results(), self.shadows.drawn);
        }
        if self.shadows.maps().is_some() {
            let mark = work.timers.start(work.encoder, "shadows of lamps");
            self.shadows.draw(work);
            work.timers.stop(work.encoder, mark);
        }
        if self.darkness.maps().is_some() {
            let mark = work.timers.start(work.encoder, "dark places");
            self.darkness.work(work);
            work.timers.stop(work.encoder, mark);
        }

        let mut data: LampsData = bytemuck::Zeroable::zeroed();
        self.shadows
            .assign(look, scene.lamps(), &mut data.places, &mut data.numbers);
        let samples = look.settings.lamp_effects.shadow_samples;
        data.softness = Vec4::new(if samples > 4 { 2.0 } else { 1.0 }, samples as f32, 0.0, 0.0);
        data.dark = self.darkness.numbers(camera);
        if let (Some(cab), Some(levels)) = (self.shadows.cab(), self.cab.levels()) {
            data.cab_rows = CabLight::rows(cab, camera);
            data.cab_half = cab.half().extend(1.0);
            let mut count = 0;
            let within = |lamp: &LampData| cab.holds_world(camera + lamp.place().as_dvec3(), 0.05);
            let inside = scene.lamps().iter().enumerate().filter(|(_, lamp)| within(lamp));
            for (entry, (number, _)) in data.cab_lamps.iter_mut().zip(inside) {
                *entry = number as u32;
                count += 1;
            }
            data.cab_more = Vec4::new(levels as f32 - 1.0, 1.0, count as f32, 0.0);
        }
        // the light of the cab stays as the card left it
        let bytes = &bytemuck::bytes_of(&data)[..std::mem::offset_of!(LampsData, cab_light)];
        look.gpu.queue.write_buffer(buffer, 0, bytes);
    }

    fn before_opaque(&mut self, work: &mut Work<'_, '_>) {
        let Some(buffer) = &self.data else { return };
        let mark = work.timers.start(work.encoder, "cab light");
        self.cab.draw(
            work,
            (buffer, self.shadows.maps(), self.darkness.maps()),
            std::mem::offset_of!(LampsData, cab_light) as u64,
        );
        work.timers.stop(work.encoder, mark);
    }

    fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        if let Some(buffer) = &self.data {
            slots.uniform(Uniform::Lamps, buffer);
        }
        for (slot, picture) in [
            (Slot::LampShadows, self.shadows.maps()),
            (Slot::DarkMaps, self.darkness.maps()),
            (Slot::CabMap, self.cab.picture()),
        ] {
            if let Some(picture) = picture {
                slots.picture(slot, picture);
            }
        }
    }

    fn after_opaque(&mut self, work: &mut Work<'_, '_>) {
        self.glare.count(work);
    }

    fn transparent(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        self.glare.draw(scene, pass);
    }
}

/// The programs of this effect.
pub(crate) const PROGRAMS: &[Program] = &[
    glare::GLOW,
    glare::GLARE,
    darkness::ABOVE,
    darkness::DARK,
    cab::PROBE,
    cab::PROBE_LIGHT,
    cab::SMALLER,
];
