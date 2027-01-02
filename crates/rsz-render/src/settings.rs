// SPDX-License-Identifier: MPL-2.0
//! How much work the renderer may give to the graphics card.

use crate::contact::ContactSettings;
use crate::dust::LineDustSettings;
use crate::ground::GroundSettings;
use crate::lamps::{LampEffectSettings, LookSettings};
use crate::nature::NatureSettings;
use crate::particles::ParticleSettings;
use crate::picture::PictureSettings;
use crate::rays::RaySettings;
use crate::sky_volume::SkyVolumeSettings;
use crate::upscaling::UpscalingSettings;
use crate::windscreen::WindscreenSettings;

/// The levels of quality a player picks from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Quality {
    /// For weak integrated graphics.
    Low,
    /// For good integrated graphics and old cards.
    Medium,
    /// For most cards.
    #[default]
    High,
    /// For strong cards.
    Ultra,
}

/// What takes the stairs off the edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AntiAliasing {
    /// Nothing.
    None,
    /// More samples for each pixel: 2, 4 or 8. As many as the card can, up to this.
    Samples(u32),
    /// The last frames are blended into each frame. Thin wires stay whole, and the scene can be drawn smaller than it is shown.
    Temporal,
}

/// What each part of the renderer may do.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Against the stairs on edges.
    pub anti_aliasing: AntiAliasing,
    /// Side of the picture the scene is drawn in against the side of the output, 0.25 to 1. It may change from frame to frame.
    pub render_scale: f32,
    /// Maps of the shadows of the sun, 0 to 4, each for a further part of the view.
    pub shadow_cascades: u32,
    /// Side of a map of shadows, pixels.
    pub shadow_size: u32,
    /// Distance the shadows end at, metres.
    pub shadow_distance: f32,
    /// Materials with a higher rank than this, 1 to 3, cast no shadow of the sun or a lamp
    /// ([`MaterialDesc::shadow_rank`](crate::material::MaterialDesc::shadow_rank)).
    pub shadow_rank: i32,
    /// The wires near the camera cast shadows of the sun.
    pub wire_shadows: bool,
    /// Headlights and lamps which cast shadows at a time, 0 to 8: the strongest ones near the camera.
    pub lamp_shadows: u32,
    /// The most lamps lit at a time, the rest being the weakest and the farthest.
    pub lamps: usize,
    /// Distance models of the scenery light things around them within, metres.
    pub lamp_distance: f32,
    /// The surroundings of smooth surfaces are the sky, not just its average light.
    pub reflections: bool,
    /// Height maps of materials shift the texture.
    pub parallax: bool,
    /// Clouds are drawn with light and shade and cast shadows.
    pub clouds: bool,
    /// The beams of headlights are seen in fog and rain.
    pub beams: bool,
    /// The edges of shadows are smooth.
    pub soft_shadows: bool,
    /// Bright things glow.
    pub bloom: bool,
    /// The exposure follows the brightness of the picture.
    pub auto_exposure: bool,
    /// Samples along a texture seen at an angle, 1 to 16.
    pub anisotropy: u16,
    /// The scenery is laid on the globe of [`Frame::globe`](crate::Frame::globe), if there is one.
    pub globe: bool,
    /// Distances the levels of detail change at are multiplied by this.
    pub detail_distance: f32,
    /// Models loaded with simplified levels are drawn with the coarsest one at most this many pixels from the full mesh, up to 16. 0 turns it off.
    pub model_simplify: f32,
    /// Things smaller than this many pixels on the screen are left out.
    pub smallest: f32,
    /// Drops and flakes in the air at the strongest rain and snow.
    pub precipitation: u32,
    /// Stars, the brightest first.
    pub stars: u32,
    /// What is seen in drops on the glass and mirrored by wet and smooth things is as sharp as the picture. Otherwise it has half of the
    /// size, which costs the card much less.
    pub sharp_copies: bool,
    /// Bytes of textures and meshes sent to the card in a frame.
    pub upload_bytes: u64,
    /// Seconds a frame may spend on sending them: whatever is left waits for the next one. Something is sent in every frame.
    pub upload_time: f32,
    /// Bytes of textures and meshes kept on the card. What was not seen for the longest goes first.
    pub memory_budget: u64,
    /// The normals, the roughness and the albedo of the opaque scene go to textures of their own. With several samples a pixel they are
    /// those of the nearest one.
    pub surface_targets: bool,
    /// Ambient occlusion, reflections, motion blur.
    pub picture: PictureSettings,
    /// The upscaler.
    pub upscaling: UpscalingSettings,
    /// Clouds, fog and shafts of light in depth.
    pub sky_volume: SkyVolumeSettings,
    /// Smoke, steam, dust, sparks.
    pub particles: ParticleSettings,
    /// Grass, terrain, trees.
    pub nature: NatureSettings,
    /// Snow, puddles, lakes.
    pub ground: GroundSettings,
    /// Glare, shadows of all lamps, dark places.
    pub lamp_effects: LampEffectSettings,
    /// How the eye takes the light.
    pub look: LookSettings,
    /// The glass of a cab.
    pub windscreen: WindscreenSettings,
    /// Small shadows where things touch.
    pub contact: ContactSettings,
    /// Dust and snow on the overhead lines: off at every level of quality.
    pub line_dust: LineDustSettings,
    /// Reflections followed by rays.
    pub rays: RaySettings,
    /// A picture can be made between each two frames, for windows which ask for it ([`Renderer::pair`](crate::Renderer::pair)): off at every
    /// level of quality.
    pub frame_generation: bool,
    /// Those pictures are made by Apple's MetalFX, where the system and the card have it.
    pub metalfx_frames: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

const MB: u64 = 1 << 20;

impl Settings {
    /// The settings of a level of quality.
    pub fn of(quality: Quality) -> Self {
        let high = Self {
            anti_aliasing: AntiAliasing::Samples(4),
            render_scale: 1.0,
            shadow_cascades: 4,
            shadow_size: 2048,
            shadow_distance: 600.0,
            shadow_rank: 3,
            wire_shadows: true,
            lamp_shadows: 2,
            lamps: 512,
            lamp_distance: 400.0,
            reflections: true,
            parallax: true,
            clouds: true,
            beams: true,
            soft_shadows: true,
            bloom: true,
            auto_exposure: true,
            anisotropy: 8,
            globe: false,
            detail_distance: 1.0,
            model_simplify: 0.0,
            smallest: 1.0,
            precipitation: 16_000,
            stars: 9_000,
            sharp_copies: false,
            upload_bytes: 24 * MB,
            upload_time: 0.002,
            memory_budget: 3072 * MB,
            surface_targets: false,
            picture: PictureSettings::of(quality),
            upscaling: UpscalingSettings::of(quality),
            sky_volume: SkyVolumeSettings::of(quality),
            particles: ParticleSettings::of(quality),
            nature: NatureSettings::of(quality),
            ground: GroundSettings::of(quality),
            lamp_effects: LampEffectSettings::of(quality),
            look: LookSettings::default(),
            windscreen: WindscreenSettings::of(quality),
            contact: ContactSettings::of(quality),
            line_dust: LineDustSettings::default(),
            rays: RaySettings::nothing(),
            frame_generation: false,
            metalfx_frames: false,
        };
        match quality {
            Quality::Low => Self {
                anti_aliasing: AntiAliasing::None,
                render_scale: 0.8,
                shadow_cascades: 1,
                shadow_size: 1024,
                shadow_distance: 120.0,
                lamp_shadows: 0,
                lamps: 64,
                lamp_distance: 100.0,
                reflections: false,
                parallax: false,
                clouds: false,
                beams: false,
                soft_shadows: false,
                bloom: false,
                auto_exposure: false,
                anisotropy: 1,
                detail_distance: 0.6,
                smallest: 3.0,
                precipitation: 3_000,
                stars: 1_500,
                upload_bytes: 6 * MB,
                memory_budget: 768 * MB,
                ..high
            },
            Quality::Medium => Self {
                anti_aliasing: AntiAliasing::Samples(2),
                shadow_cascades: 3,
                shadow_size: 1536,
                shadow_distance: 300.0,
                lamp_shadows: 1,
                lamps: 256,
                lamp_distance: 250.0,
                parallax: false,
                anisotropy: 4,
                detail_distance: 0.8,
                smallest: 2.0,
                precipitation: 8_000,
                stars: 4_000,
                upload_bytes: 12 * MB,
                memory_budget: 1536 * MB,
                ..high
            },
            Quality::High => high,
            Quality::Ultra => Self {
                shadow_size: 4096,
                shadow_distance: 1200.0,
                lamp_shadows: 8,
                lamps: 1024,
                lamp_distance: 800.0,
                anisotropy: 16,
                detail_distance: 1.5,
                smallest: 0.5,
                precipitation: 30_000,
                sharp_copies: true,
                upload_bytes: 48 * MB,
                memory_budget: 6144 * MB,
                ..high
            },
        }
    }

    /// The settings without one of the effects, by the name the renderer gives it.
    pub(crate) fn without(mut self, effect: &str) -> Self {
        match effect {
            "picture" => self.picture = PictureSettings::nothing(),
            "ground" => self.ground = GroundSettings::nothing(),
            "nature" => {
                self.nature.grass = false;
                self.nature.sway = false;
                self.nature.track_passing = false;
            }
            "lamps" => self.lamp_effects = LampEffectSettings::nothing(),
            "sky volume" => self.sky_volume = SkyVolumeSettings::nothing(),
            "particles" => self.particles = ParticleSettings::nothing(),
            "windscreen" => self.windscreen = WindscreenSettings::nothing(),
            "upscaling" => {
                if self.anti_aliasing == AntiAliasing::Temporal {
                    self.anti_aliasing = AntiAliasing::Samples(4);
                }
                self.upscaling.frame_time = None;
            }
            "contact shadows" => self.contact = ContactSettings::nothing(),
            "line dust" => self.line_dust = LineDustSettings::default(),
            "ray tracing" => self.rays = RaySettings::nothing(),
            _ => {}
        }
        self
    }

    /// What the settings say of an effect, to see whether it has changed.
    pub(crate) fn of_effect(&self, effect: &str) -> String {
        match effect {
            "picture" => format!("{:?}", self.picture),
            "ground" => format!("{:?}", self.ground),
            "nature" => format!("{:?}", self.nature),
            "lamps" => format!("{:?}", self.lamp_effects),
            "sky volume" => format!("{:?} {} {}", self.sky_volume, self.clouds, self.beams),
            "particles" => format!("{:?} {}", self.particles, self.precipitation),
            "windscreen" => format!("{:?}", self.windscreen),
            "upscaling" => format!("{:?} {:?}", self.upscaling, self.anti_aliasing),
            "contact shadows" => format!("{:?}", self.contact),
            "line dust" => format!("{:?}", self.line_dust),
            "ray tracing" => format!("{:?}", self.rays),
            _ => String::new(),
        }
    }

    /// The same settings with each number in the range the renderer takes.
    pub(crate) fn checked(mut self) -> Self {
        let finite = |value: f32, otherwise: f32| if value.is_finite() { value } else { otherwise };
        self.render_scale = finite(self.render_scale, 1.0).clamp(0.25, 1.0);
        self.shadow_cascades = self.shadow_cascades.min(4);
        self.shadow_size = self.shadow_size.clamp(256, 8192);
        self.shadow_distance = finite(self.shadow_distance, 300.0).clamp(10.0, 10_000.0);
        self.shadow_rank = self.shadow_rank.clamp(1, 3);
        self.lamp_shadows = self.lamp_shadows.min(8);
        self.lamps = self.lamps.min(4096);
        self.anisotropy = self.anisotropy.clamp(1, 16);
        self.detail_distance = finite(self.detail_distance, 1.0).clamp(0.05, 20.0);
        self.model_simplify =
            finite(self.model_simplify, 0.0).clamp(0.0, rsz_model::simplify::MAX_PIXEL_ERROR);
        self.smallest = finite(self.smallest, 1.0).clamp(0.0, 100.0);
        self.precipitation = self.precipitation.min(200_000);
        self.upload_bytes = self.upload_bytes.max(256 << 10);
        self.upload_time = if self.upload_time.is_nan() {
            0.0
        } else {
            self.upload_time.max(0.0)
        };
        self.picture = self.picture.checked();
        self.upscaling = self.upscaling.checked();
        self.sky_volume = self.sky_volume.checked();
        self.particles = self.particles.checked();
        self.nature = self.nature.checked();
        self.ground = self.ground.checked();
        self.lamp_effects = self.lamp_effects.checked();
        self.look = self.look.checked();
        self.windscreen = self.windscreen.checked();
        self.contact = self.contact.checked();
        self.rays = self.rays.checked();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn higher_levels_do_not_do_less() {
        let levels = [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra].map(Settings::of);
        for pair in levels.windows(2) {
            assert!(pair[0].shadow_size <= pair[1].shadow_size);
            assert!(pair[0].shadow_distance <= pair[1].shadow_distance);
            assert!(pair[0].lamps <= pair[1].lamps);
            assert!(pair[0].detail_distance <= pair[1].detail_distance);
            assert!(pair[0].memory_budget <= pair[1].memory_budget);
        }
        for level in levels {
            assert_eq!(level.clone().checked(), level, "the levels are in range");
        }
    }

    #[test]
    fn nonsense_is_brought_into_range() {
        let settings = Settings {
            render_scale: f32::NAN,
            shadow_size: 1 << 30,
            anisotropy: 0,
            ..Settings::default()
        };
        let checked = settings.checked();
        assert_eq!(
            (checked.render_scale, checked.shadow_size, checked.anisotropy),
            (1.0, 8192, 1)
        );
    }
}
