// SPDX-License-Identifier: MPL-2.0
//! What the settings of the player mean for the renderer, the window and the sound.

pub mod wishes;

use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{AntiAliasing, Graphics, Quality, Settings};

use crate::sound::Volumes;
use crate::stage::Reach;

/// The level of quality of the renderer.
pub fn quality(settings: &Settings) -> rsz_render::Quality {
    level_of(settings.graphics.quality)
}

fn level_of(quality: Quality) -> rsz_render::Quality {
    match quality {
        Quality::Low => rsz_render::Quality::Low,
        Quality::Medium => rsz_render::Quality::Medium,
        Quality::High => rsz_render::Quality::High,
        Quality::Ultra => rsz_render::Quality::Ultra,
    }
}

/// The settings of a level as the game uses them: those of the renderer, but with shorter rays of the reflections. In rain everything is wet, and
/// at High they were 1.6 of 8.5 ms of the card at 2560x1440; nobody sees the difference in the ballast.
fn of_level(quality: rsz_render::Quality) -> rsz_render::Settings {
    let mut made = rsz_render::Settings::of(quality);
    let (steps, roughness, range) = match quality {
        rsz_render::Quality::Ultra => (96, 0.45, 1000.0),
        _ => (48, 0.35, 300.0),
    };
    let picture = &mut made.picture;
    if picture.reflection_steps == 0 {
        return made;
    }
    picture.reflection_steps = picture.reflection_steps.min(steps);
    picture.reflection_roughness = picture.reflection_roughness.min(roughness);
    picture.reflection_range = picture.reflection_range.min(range);
    made
}

/// Lays the levels the player chose for single kinds of effects over those of the quality.
fn effects(own: &Graphics, made: &mut rsz_render::Settings) {
    let of = |chosen: Option<Quality>| chosen.map(|quality| of_level(level_of(quality)));
    if let Some(chosen) = of(own.shadows) {
        made.shadow_cascades = chosen.shadow_cascades;
        made.shadow_size = chosen.shadow_size;
        made.soft_shadows = chosen.soft_shadows;
    }
    if let Some(chosen) = of(own.picture) {
        made.picture = chosen.picture;
    }
    if let Some(chosen) = of(own.air) {
        made.sky_volume = chosen.sky_volume;
        // clouds in depth are clouds first
        made.clouds |= made.sky_volume.clouds;
    }
    if let Some(chosen) = of(own.particles) {
        made.particles = chosen.particles;
        made.precipitation = chosen.precipitation;
    }
    if let Some(chosen) = of(own.nature) {
        made.nature = chosen.nature;
    }
    if let Some(chosen) = of(own.snow_and_water) {
        made.ground = chosen.ground;
    }
    if let Some(chosen) = of(own.lamp_light) {
        made.lamp_effects = chosen.lamp_effects;
    }
    if let Some(chosen) = of(own.windscreen) {
        made.windscreen = chosen.windscreen;
    }
}

/// The settings of the renderer: those of the quality, and over them what the player chose by itself.
pub fn of_renderer(settings: &Settings) -> rsz_render::Settings {
    let own = &settings.graphics;
    let mut made = of_level(quality(settings));
    effects(own, &mut made);
    if let Some(aliasing) = own.anti_aliasing {
        made.anti_aliasing = match aliasing {
            AntiAliasing::None => rsz_render::AntiAliasing::None,
            AntiAliasing::Samples2 => rsz_render::AntiAliasing::Samples(2),
            AntiAliasing::Samples4 => rsz_render::AntiAliasing::Samples(4),
            AntiAliasing::Samples8 => rsz_render::AntiAliasing::Samples(8),
            AntiAliasing::Temporal => rsz_render::AntiAliasing::Temporal,
        };
    }
    if let Some(scale) = own.render_scale {
        made.render_scale = scale as f32;
    }
    if let Some(distance) = own.shadow_distance {
        if distance == 0 {
            made.shadow_cascades = 0;
        } else {
            made.shadow_cascades = made.shadow_cascades.max(1);
            made.shadow_distance = distance as f32;
        }
    }
    made.lamp_shadows = own.lamp_shadows.unwrap_or(made.lamp_shadows);
    made.reflections = own.reflections.unwrap_or(made.reflections);
    made.clouds = own.clouds.unwrap_or(made.clouds);
    made.beams = own.beams.unwrap_or(made.beams);
    made.bloom = own.bloom.unwrap_or(made.bloom);
    if let Some(detail) = own.detail_distance {
        made.detail_distance = detail as f32;
    }
    if let Some(samples) = own.anisotropy {
        made.anisotropy = samples.min(16) as u16;
    }
    if let Some(memory) = own.memory {
        made.memory_budget = u64::from(memory) << 20;
    }
    made
}

/// How far the scenery is kept.
pub fn reach(settings: &Settings) -> Reach {
    let graphics = &settings.graphics;
    let detail = graphics.detail_distance.unwrap_or(1.0) as f32;
    let mut reach = Reach::of(quality(settings), detail);
    if let Some(level) = graphics.track {
        reach.rails = Reach::of(level_of(level), detail).rails;
    }
    let nature = graphics.nature.map_or_else(
        || of_renderer(settings).nature,
        |level| rsz_render::Settings::of(level_of(level)).nature,
    );
    reach.grass = (graphics.grass_everywhere && nature.grass).then_some(f64::from(nature.grass_reach));
    reach
}

/// The volumes.
pub fn volumes(settings: &Settings) -> Volumes {
    let sound = &settings.sound;
    Volumes {
        enabled: sound.enabled,
        master: sound.master as f32,
        // in the order of the buses
        buses: [
            sound.vehicle,
            sound.environment,
            sound.ambient,
            sound.radio,
            sound.voice,
            sound.interface,
        ]
        .map(|volume| volume as f32),
    }
}

/// Leaves out what may keep the game from starting. The settings the player has stay as they are.
pub fn safe(mut settings: Settings, mode: SafeMode) -> Settings {
    if mode == SafeMode::Off {
        return settings;
    }
    let graphics = &mut settings.graphics;
    *graphics = rsz_launcher_core::settings::Graphics {
        quality: Quality::Low,
        window: graphics.window,
        field_of_view: graphics.field_of_view,
        ..Default::default()
    };
    if mode >= SafeMode::Lowest {
        graphics.render_scale = Some(0.5);
        graphics.window = rsz_launcher_core::settings::WindowMode::Windowed;
        (graphics.width, graphics.height) = (1280, 720);
        graphics.lamp_shadows = Some(0);
        graphics.shadow_distance = Some(0);
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quality_holds_where_nothing_else_is_chosen() {
        let mut settings = Settings::default();
        settings.graphics.quality = Quality::Medium;
        assert_eq!(
            of_renderer(&settings),
            rsz_render::Settings::of(rsz_render::Quality::Medium)
        );
        settings.graphics.bloom = Some(false);
        settings.graphics.shadow_distance = Some(0);
        settings.graphics.anti_aliasing = Some(AntiAliasing::Temporal);
        let made = of_renderer(&settings);
        assert_eq!((made.bloom, made.shadow_cascades), (false, 0));
        assert_eq!(made.anti_aliasing, rsz_render::AntiAliasing::Temporal);
    }

    #[test]
    fn each_kind_of_effects_has_a_level_of_its_own() {
        let mut settings = Settings::default();
        settings.graphics.quality = Quality::Low;
        settings.graphics.air = Some(Quality::Ultra);
        settings.graphics.windscreen = Some(Quality::High);
        settings.graphics.shadows = Some(Quality::Medium);
        let made = of_renderer(&settings);
        let [low, medium, high, ultra] = [
            rsz_render::Quality::Low,
            rsz_render::Quality::Medium,
            rsz_render::Quality::High,
            rsz_render::Quality::Ultra,
        ]
        .map(rsz_render::Settings::of);
        assert_eq!((&made.sky_volume, made.clouds), (&ultra.sky_volume, true));
        assert_eq!(made.windscreen, high.windscreen);
        assert_eq!(
            (made.shadow_size, made.shadow_cascades),
            (medium.shadow_size, medium.shadow_cascades)
        );
        assert_eq!((&made.ground, &made.particles), (&low.ground, &low.particles));
    }

    #[test]
    fn the_safe_mode_does_less() {
        let settings = safe(Settings::default(), SafeMode::Low);
        assert_eq!(settings.graphics.quality, Quality::Low);
        let lowest = safe(Settings::default(), SafeMode::Lowest);
        assert_eq!(of_renderer(&lowest).shadow_cascades, 0);
        assert_eq!(safe(Settings::default(), SafeMode::Off), Settings::default());
    }

    #[test]
    fn a_wider_detail_keeps_more_of_the_scenery() {
        let mut settings = Settings::default();
        let usual = reach(&settings);
        settings.graphics.detail_distance = Some(2.0);
        assert!(reach(&settings).objects > usual.objects);
    }
}
