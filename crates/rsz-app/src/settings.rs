// SPDX-License-Identifier: MPL-2.0
//! What the settings of the player mean for the renderer, the window and the sound.

pub mod fine;
pub mod rays;
pub mod wishes;

use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{
    AirKind, AntiAliasing, FrameGeneration, Graphics, LaidModels, LineDust, Quality, Settings, TreeSeason,
    Upscaling,
};
use rsz_render::sky::Aerosol;
use rsz_render::upscaling::Method;
use rsz_sim::planet::PlanetSettings;
use rsz_track::Buckling;
use rsz_trees::TreeOptions;

use crate::content::Making;
use crate::session::rules;
use crate::sound::Volumes;
use crate::stage::Reach;
use crate::stage::sky::Air;

/// The share of the time of a frame the card may work, so that some is left for the rest.
const SHARE: f64 = 0.9;

/// The milliseconds the card may take for so many frames a second.
pub(crate) fn frame_time(frames: f64) -> f32 {
    (1000.0 / frames * SHARE) as f32
}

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
    made.globe = own.globe;
    fine::over(&own.fine, &mut made);
    if let Some(aliasing) = own.anti_aliasing {
        made.anti_aliasing = match aliasing {
            AntiAliasing::None => rsz_render::AntiAliasing::None,
            AntiAliasing::Samples2 => rsz_render::AntiAliasing::Samples(2),
            AntiAliasing::Samples4 => rsz_render::AntiAliasing::Samples(4),
            AntiAliasing::Samples8 => rsz_render::AntiAliasing::Samples(8),
            AntiAliasing::Temporal => rsz_render::AntiAliasing::Temporal,
        };
    }
    if let Some(upscaling) = own.upscaling {
        made.upscaling.method = match upscaling {
            Upscaling::Blend => Method::Blend,
            Upscaling::Fsr => Method::Fsr,
            Upscaling::Dlss => Method::Dlss,
            Upscaling::MetalFx => Method::MetalFx,
        };
        // it needs the last frames, unless the player wants another way against the stairs
        if own.anti_aliasing.is_none() {
            made.anti_aliasing = rsz_render::AntiAliasing::Temporal;
        }
    }
    if let Some(sharpness) = own.sharpness {
        made.upscaling.sharpness = sharpness as f32;
    }
    if own.dynamic_fps > 0 {
        made.upscaling.frame_time = Some(frame_time(own.dynamic_fps.into()));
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
    made.rays.on = own.ray_tracing;
    made.frame_generation = own.frame_generation != FrameGeneration::Off;
    made.metalfx_frames = own.frame_generation == FrameGeneration::MetalFx;
    made.clouds = own.clouds.unwrap_or(made.clouds);
    made.beams = own.beams.unwrap_or(made.beams);
    made.bloom = own.bloom.unwrap_or(made.bloom);
    if let Some(detail) = own.detail_distance {
        made.detail_distance = detail as f32;
    }
    made.model_simplify = own.model_simplify as f32;
    if let Some(samples) = own.anisotropy {
        made.anisotropy = samples.min(16) as u16;
    }
    if let Some(memory) = own.memory {
        made.memory_budget = u64::from(memory) << 20;
    }
    made.wire_shadows = own.wire_shadows;
    made.line_dust = rsz_render::dust::LineDustSettings {
        on: own.line_dust != LineDust::Off,
        snow: own.line_dust == LineDust::DustAndSnow,
    };
    made.nature.tree_shadow_levels = own.tree_simple_shadows;
    made.nature.tree_level_fade = own.tree_fade;
    made
}

/// The same with no more textures and models than the card has room for: the pictures it draws into, and other programs, need the rest.
/// What the player has chosen themselves holds. `card`: bytes of its memory, if it tells.
pub fn within_card(
    mut made: rsz_render::Settings,
    settings: &Settings,
    card: Option<u64>,
) -> rsz_render::Settings {
    if settings.graphics.memory.is_none()
        && let Some(card) = card
    {
        made.memory_budget = made.memory_budget.min(card / 3 * 2);
    }
    made
}

/// What is to be loaded, with what the player has chosen for it. It counts from the next loading.
pub fn loading(wish: crate::content::Wish, settings: &Settings) -> crate::content::Wish {
    crate::content::Wish {
        no_winter: !settings.graphics.winter_textures,
        planet: PlanetSettings {
            enabled: settings.graphics.globe,
            ..PlanetSettings::default()
        },
        regions: rsz_sim::regions::Settings {
            on: settings.general.regions,
            release: settings.general.regions_release,
            ..Default::default()
        },
        making: making(&settings.graphics),
        buckling: wish.buckling.or(Some(buckling(&settings.realism.fine))),
        ..wish
    }
}

/// Which tracks buckle, by the finer rules. It is settled when the tracks are laid, so it isn't among the rules of a drive.
fn buckling(fine: &str) -> Buckling {
    let found = rsz_launcher_core::settings::fine::pairs(fine).filter(|(key, _)| *key == rules::BUCKLING);
    match found.last().and_then(|(_, words)| words.first().copied()) {
        Some("off") => Buckling::Off,
        Some("auto") => Buckling::Automatic,
        _ => Buckling::Scenery,
    }
}

fn making(own: &Graphics) -> Making {
    Making {
        rail_joints: own.rail_joints,
        fidelity: fine::splines(&own.fine).unwrap_or(1.0),
        texture_size: own.texture_size,
        far_supports: own.far_supports,
        model_simplify: own.model_simplify > 0.0,
        pole_numbers: own.pole_numbers,
        line_parts: own.line_parts,
        screen_frames: fine::screens(&own.fine),
    }
}

/// The number all chance follows from, if the player has set one.
pub fn seed(settings: &Settings) -> Option<u64> {
    let word = settings.general.random_seed.trim();
    (!word.is_empty()).then(|| rsz_launcher_core::play::seed_of(word))
}

/// What the player chose for themselves in a running world.
pub fn own(settings: &Settings) -> crate::world::Own {
    crate::world::Own {
        brake_keys: [settings.interface.brake_speed, settings.interface.brake_step],
        physics_log: settings.general.physics_log,
        clock_of_now: settings.general.live_weather_clock,
        odometer_days: settings.general.odometer_days.try_into().unwrap_or(i32::MAX),
    }
}

/// How the generated trees of a scenery are made. It counts from the next loading.
pub fn trees(settings: &Settings) -> TreeOptions {
    let own = &settings.graphics;
    TreeOptions {
        share: own.tree_leaves as f32,
        season: match own.tree_season {
            TreeSeason::Auto => None,
            TreeSeason::Spring => Some(rsz_trees::Season::Spring),
            TreeSeason::Summer => Some(rsz_trees::Season::Summer),
            TreeSeason::Autumn => Some(rsz_trees::Season::Autumn),
            TreeSeason::Winter => Some(rsz_trees::Season::Winter),
        },
        detailed: own.tree_detail,
        wind: own.tree_wind,
        translucency: own.tree_translucency,
        classic: own.trees_for_flat,
        classic_models: own.trees_for_models,
        shadow_lod: own.tree_simple_shadows,
        lod_fade: own.tree_fade,
    }
}

/// How far the scenery is kept.
pub fn reach(settings: &Settings) -> Reach {
    let graphics = &settings.graphics;
    let detail = graphics.detail_distance.unwrap_or(1.0) as f32;
    let mut reach = Reach::of(quality(settings), detail);
    if let Some(level) = graphics.track {
        reach.rails = Reach::of(level_of(level), detail).rails;
    }
    if let Some(chosen) = graphics.laid_models {
        let level = match chosen {
            LaidModels::Off => None,
            LaidModels::Low => Some(rsz_render::Quality::Low),
            LaidModels::Medium => Some(rsz_render::Quality::Medium),
            LaidModels::High => Some(rsz_render::Quality::High),
            LaidModels::Ultra => Some(rsz_render::Quality::Ultra),
        };
        // how far the tracks are seen goes by the quality of all
        let far = reach.tracks;
        let own = level.and_then(|level| Reach::of(level, detail).laid);
        reach.laid = own.map(|own| crate::stage::line::laid::Reach { far, ..own });
    }
    let nature = graphics.nature.map_or_else(
        || of_renderer(settings).nature,
        |level| rsz_render::Settings::of(level_of(level)).nature,
    );
    reach.grass = (graphics.grass_everywhere && nature.grass).then_some(f64::from(nature.grass_reach));
    reach.far = graphics.far_terrain;
    reach.animals = fine::animals(&graphics.fine, quality(settings));
    reach.air = Air {
        altitude: graphics.altitude as f32,
        kind: match graphics.air_kind {
            AirKind::Auto => None,
            AirKind::Continental => Some(Aerosol::Continental),
            AirKind::Rural => Some(Aerosol::Rural),
            AirKind::Urban => Some(Aerosol::Urban),
            AirKind::Maritime => Some(Aerosol::Maritime),
            AirKind::Desert => Some(Aerosol::Desert),
            AirKind::Polar => Some(Aerosol::Polar),
        },
    };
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

/// The settings with those over them which hold for one run alone.
pub fn lend(mut settings: Settings, lent: &[(String, serde_json::Value)]) -> Settings {
    for (id, value) in lent {
        if let Err(failure) = settings.set(id, value) {
            tracing::warn!("{failure}");
        }
    }
    settings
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
    fn each_way_to_make_pictures_between_makes_them() {
        let mut settings = Settings::default();
        for (way, wanted) in [
            (FrameGeneration::Off, (false, false)),
            (FrameGeneration::X2, (true, false)),
            (FrameGeneration::MetalFx, (true, true)),
        ] {
            settings.graphics.frame_generation = way;
            let made = of_renderer(&settings);
            assert_eq!((made.frame_generation, made.metalfx_frames), wanted, "{way:?}");
        }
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
    fn no_more_is_kept_than_the_card_has_room_for_unless_the_player_wants_it() {
        const GB: u64 = 1 << 30;
        let mut settings = Settings::default();
        settings.graphics.quality = Quality::Ultra;
        let kept =
            |settings: &Settings, card| within_card(of_renderer(settings), settings, card).memory_budget;
        assert_eq!(kept(&settings, None), 6 * GB, "the card doesn't tell");
        assert_eq!(kept(&settings, Some(24 * GB)), 6 * GB);
        let small = kept(&settings, Some(4 * GB));
        assert!((5 * GB / 2..3 * GB).contains(&small), "{small}");
        settings.graphics.memory = Some(3584);
        assert_eq!(kept(&settings, Some(4 * GB)), 3584 << 20);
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

    /// What is chosen for the making of a scenery gets as far as the loaders of the simulation and of the models.
    #[test]
    fn what_is_chosen_for_the_loading_reaches_the_loaders() {
        let load = |own: crate::content::Wish, settings: &Settings| loading(own, settings);
        let mut settings = Settings::default();
        let usual = load(crate::content::Wish::default(), &settings);
        assert_eq!(usual.making, Making::default(), "nothing is chosen");
        assert_eq!(usual.of_simulation().buckling, Buckling::Scenery);

        for (id, value) in [
            ("graphics.rail_joints", serde_json::json!(false)),
            ("graphics.far_supports", serde_json::json!(true)),
            ("graphics.model_simplify", serde_json::json!(2.0)),
            ("graphics.pole_numbers", serde_json::json!(false)),
            ("graphics.line_parts", serde_json::json!(false)),
            ("graphics.texture_size", serde_json::json!(512)),
            (
                "graphics.fine",
                serde_json::json!("splinefidelity 2; screens.cabframes 7"),
            ),
            ("realism.fine", serde_json::json!("physics.trackbuckling auto")),
        ] {
            settings.set(id, &value).unwrap();
        }
        let chosen = load(crate::content::Wish::default(), &settings);
        let making = chosen.making;
        assert_eq!(
            (making.fidelity, making.texture_size, making.pole_numbers),
            (2.0, 512, false)
        );
        assert!(!making.line_parts);
        assert_eq!(making.screen_frames[0], Some(7));
        assert!(making.of_scenery().far_supports);
        assert!(making.of_scenery().simplify);
        assert_eq!(of_renderer(&settings).model_simplify, 2.0);
        let simulated = chosen.of_simulation();
        assert!(!simulated.rail_joints);
        assert_eq!(simulated.buckling, Buckling::Automatic);
        assert_eq!((simulated.regions.on, simulated.regions.release), (false, true));
        settings.general.regions = true;
        settings.general.regions_release = false;
        let regions = load(crate::content::Wish::default(), &settings)
            .of_simulation()
            .regions;
        assert_eq!((regions.on, regions.release), (true, false));

        // who visits somebody, and who goes on with a saved drive, has the tracks of that one
        let told = crate::content::Wish {
            buckling: Some(Buckling::Off),
            ..Default::default()
        };
        assert_eq!(load(told, &settings).of_simulation().buckling, Buckling::Off);
    }

    #[test]
    fn what_holds_in_a_running_world_is_handed_on() {
        let mut settings = Settings::default();
        assert_eq!(seed(&settings), None, "a new one each time");
        let lent = [
            ("general.random_seed".to_owned(), serde_json::json!("77")),
            ("general.odometer_days".to_owned(), serde_json::json!(30)),
            ("general.physics_log".to_owned(), serde_json::json!("trains")),
            ("interface.brake_speed".to_owned(), serde_json::json!(2.0)),
            ("interface.brake_step".to_owned(), serde_json::json!(0.5)),
            ("graphics.altitude".to_owned(), serde_json::json!(900)),
            ("graphics.air_kind".to_owned(), serde_json::json!("polar")),
            ("nothing.at.all".to_owned(), serde_json::json!(1)),
        ];
        settings = lend(settings, &lent);
        assert_eq!(seed(&settings), Some(77));
        let own = own(&settings);
        assert_eq!((own.brake_keys, own.odometer_days), ([2.0, 0.5], 30));
        assert_eq!(own.physics_log, rsz_launcher_core::settings::PhysicsLog::Trains);
        let air = reach(&settings).air;
        assert_eq!((air.altitude, air.kind), (900.0, Some(Aerosol::Polar)));
        assert_eq!(
            reach(&Settings::default()).air,
            Air::default(),
            "the air of before without a choice"
        );
    }

    /// All that the settings become: the renderer, the reach, the volumes, the mixer and the rules of a drive.
    fn all_of(settings: &Settings) -> String {
        format!(
            "{:?}{:?}{:?}{:?}{:?}{:?}{:?}{:?}",
            of_renderer(settings),
            trees(settings),
            loading(crate::content::Wish::default(), settings),
            reach(settings),
            volumes(settings),
            crate::sound::Mixing::of(settings),
            crate::sound::Details::of(settings, rsz_launcher_core::text::Language::Polish),
            crate::session::rules::of(&settings.realism)
        )
    }

    #[test]
    fn every_setting_the_player_is_shown_changes_something() {
        use rsz_launcher_core::settings::{SettingKind, sections};
        // read where they are used: by the window, the loop, the interface, the maker of the world and the launcher
        const ELSEWHERE: &[&str] = &[
            "graphics.window",
            "graphics.width",
            "graphics.height",
            "graphics.vsync",
            "graphics.max_fps",
            "graphics.low_latency",
            "graphics.field_of_view",
            "graphics.headset",
            "graphics.headset_height",
            "graphics.monitor",
            "graphics.fireworks",
            "graphics.extra_monitors",
            "graphics.monitor_angle",
            "graphics.extra_views",
            "graphics.screen_windows",
            "graphics.screen_views",
            "graphics.panel_windows",
            "sound.captions",
            "sound.in_background",
            "sound.microphone",
        ];
        let mut idle = Vec::new();
        for section in sections(&Settings::default()) {
            if !["graphics", "sound", "realism"].contains(&section.id.as_str()) {
                continue;
            }
            for setting in section.settings {
                let values: Vec<serde_json::Value> = match &setting.kind {
                    SettingKind::Switch => vec![true.into(), false.into()],
                    SettingKind::Number { least, most, .. } => vec![(*least).into(), (*most).into()],
                    SettingKind::Text { .. } => match setting.id.as_str() {
                        "graphics.fine" => vec!["".into(), "gfx.grass no".into()],
                        "realism.fine" => vec!["".into(), "physics.snow yes".into()],
                        // their own entries have tests where they are read
                        "graphics.extra_views" | "graphics.screen_views" => vec!["".into()],
                        _ => vec!["".into(), "another".into()],
                    },
                    SettingKind::Choice { choices } => {
                        choices.iter().map(|choice| choice.value.clone().into()).collect()
                    }
                };
                let mut seen = std::collections::HashSet::new();
                for value in values {
                    let mut settings = Settings::default();
                    settings
                        .set(&setting.id, &value)
                        .expect("it takes its own values");
                    seen.insert(all_of(&settings));
                }
                if seen.len() < 2 && !ELSEWHERE.contains(&setting.id.as_str()) {
                    idle.push(setting.id);
                }
            }
        }
        assert!(idle.is_empty(), "nobody reads {idle:?}");
    }

    #[test]
    fn enlarging_needs_the_last_frames_unless_the_player_wants_otherwise() {
        let mut settings = Settings::default();
        settings.graphics.quality = Quality::Low;
        settings.graphics.upscaling = Some(Upscaling::Fsr);
        settings.graphics.dynamic_fps = 60;
        let made = of_renderer(&settings);
        assert_eq!(made.anti_aliasing, rsz_render::AntiAliasing::Temporal);
        assert_eq!(made.upscaling.method, Method::Fsr);
        assert!((made.upscaling.frame_time.unwrap_or_default() - 15.0).abs() < 0.01);
        settings.graphics.anti_aliasing = Some(AntiAliasing::None);
        assert_eq!(
            of_renderer(&settings).anti_aliasing,
            rsz_render::AntiAliasing::None
        );
        // off among the wishes is off
        settings.graphics.anti_aliasing = None;
        let mut wishes = wishes::Wishes::default();
        assert!(wishes.set("lens.upscaler", &"off".into()));
        let made = wishes.over(&settings, of_renderer(&settings));
        assert_eq!(
            made.anti_aliasing,
            rsz_render::Settings::of(rsz_render::Quality::Low).anti_aliasing
        );
    }
}
