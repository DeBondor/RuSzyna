// SPDX-License-Identifier: MPL-2.0
//! Each setting of the original with what it becomes here.

use std::fs;

use rsz_input::InputConfig;
use serde_json::{Value as Json, json};

use super::*;

/// The settings and the keys of the words to the player after an import of these lines.
fn taken(lines: &str) -> (Settings, Vec<(String, String)>) {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("eu07.ini"), lines).unwrap();
    let (mut settings, mut input) = (Settings::default(), InputConfig::default());
    let imported = import(folder.path(), &mut settings, &mut input).unwrap();
    let said = imported.notices.into_iter().map(|notice| {
        let text = format!("{:?}", notice.message);
        (notice.message.key.to_string(), text)
    });
    (settings, said.collect())
}

/// Lines of an `eu07.ini`, and a setting which then has this value and not its usual one.
fn table() -> Vec<(&'static str, &'static str, Json)> {
    vec![
        ("lang EN", "general.language", json!("en")),
        ("python.enabled no", "general.scripts", json!(false)),
        (
            "weather.live.interval 120",
            "general.live_weather_interval",
            json!(120),
        ),
        (
            "weather.live.locktime no",
            "general.live_weather_clock",
            json!(false),
        ),
        ("randomseed Zima", "general.random_seed", json!("Zima")),
        ("odometer.expiry 30", "general.odometer_days", json!(30)),
        ("physicslog yes", "general.physics_log", json!("all")),
        ("physicslog.trains yes", "general.physics_log", json!("trains")),
        ("blackbox no", "general.recordings", json!(false)),
        ("autosave 7", "general.autosave_minutes", json!(7)),
        ("shakefactor 0.5 0.5 0.5", "general.cab_shake", json!(0.5)),
        ("world.regions yes", "general.regions", json!(true)),
        (
            "world.regions.release no",
            "general.regions_release",
            json!(false),
        ),
        ("remotetimetable.port 8080", "general.phone_port", json!(8080)),
        ("fullscreen no", "graphics.window", json!("windowed")),
        ("fullscreen no\nwidth 800", "graphics.width", json!(800)),
        ("fullscreen no\nheight 600", "graphics.height", json!(600)),
        ("vsync no", "graphics.vsync", json!(false)),
        ("vr.enabled yes", "graphics.headset", json!(true)),
        (
            "extraviewport A:1920,0 0 0 1 1 -1 -1 3 -1 -1 1 1 -1 0 0 0",
            "graphics.extra_monitors",
            json!(true),
        ),
        // each line is one more
        (
            "extraviewport MAIN 0 0 1 -1 -1 -1 1 -1 -1 -1 1 -1 0 0 0\nextraviewport A:1920,0 800 600 0.5 1 -1 -1 3 -1 -1 1 1 -1 0 0 0",
            "graphics.extra_views",
            json!(
                "MAIN 0 0 1 -1 -1 -1 1 -1 -1 -1 1 -1 0 0 0; A:1920,0 800 600 0.5 1 -1 -1 3 -1 -1 1 1 -1 0 0 0"
            ),
        ),
        (
            "python.displaywindows yes",
            "graphics.screen_windows",
            json!(true),
        ),
        (
            "python.viewport pfd window 640 480 0 0 1 1\npython.viewport mfd B:0,0 800 600 0.5 0 2 1",
            "graphics.screen_views",
            json!("pfd window 640 480 0 0 1 1; mfd B:0,0 800 600 0.5 0 2 1"),
        ),
        ("ui.viewports yes", "graphics.panel_windows", json!(true)),
        ("fpslimit 90", "graphics.max_fps", json!(90)),
        ("gfx.framegeneration x2", "graphics.frame_generation", json!("x2")),
        ("gfx.framegeneration x4", "graphics.frame_generation", json!("x2")),
        ("gfx.reflex on", "graphics.low_latency", json!(true)),
        ("gfx.reflex boost", "graphics.low_latency", json!(true)),
        ("targetfps 50", "graphics.dynamic_fps", json!(50)),
        ("fieldofview 60", "graphics.field_of_view", json!(60.0)),
        ("multisampling 1", "graphics.anti_aliasing", json!("samples2")),
        (
            "gfx.antialiasing taa",
            "graphics.anti_aliasing",
            json!("temporal"),
        ),
        (
            "gfx.antialiasing msaax8",
            "graphics.anti_aliasing",
            json!("samples8"),
        ),
        ("gfx.antialiasing fsr", "graphics.upscaling", json!("fsr")),
        ("gfx.antialiasing dlss", "graphics.upscaling", json!("dlss")),
        ("gfx.buffer.percent 50", "graphics.render_scale", json!(0.5)),
        ("anisotropicfiltering 4", "graphics.anisotropy", json!(4)),
        ("maxtexturesize 1024", "graphics.texture_size", json!(1024)),
        ("basedrawrange 5000", "graphics.detail_distance", json!(2.0)),
        ("shadowtune 4096 0 600 0", "graphics.shadow_distance", json!(600)),
        ("shadowtune 4096 0 600 0", "graphics.shadows", json!("ultra")),
        ("shadows no", "graphics.shadow_distance", json!(0)),
        ("gfx.shadowmap.enabled no", "graphics.shadow_distance", json!(0)),
        (
            "gfx.lights.shadows.headlights 3",
            "graphics.lamp_shadows",
            json!(3),
        ),
        ("gfx.postfx.bloom no", "graphics.bloom", json!(false)),
        ("gfx.clouds no", "graphics.clouds", json!(false)),
        ("gfx.clouds high", "graphics.clouds", json!(true)),
        ("gfx.envmap.enabled no", "graphics.reflections", json!(false)),
        ("gfx.raytracing yes", "graphics.ray_tracing", json!(true)),
        (
            "gfx.raytracing.range 900",
            "graphics.fine",
            json!("gfx.raytracing.range 900"),
        ),
        (
            "gfx.catenary.pole_numbers no",
            "graphics.pole_numbers",
            json!(false),
        ),
        ("gfx.railjoints no", "graphics.rail_joints", json!(false)),
        (
            "gfx.catenary.far_supports yes",
            "graphics.far_supports",
            json!(true),
        ),
        ("gfx.models.simplify 1.5", "graphics.model_simplify", json!(1.5)),
        ("gfx.models.simplify 40", "graphics.model_simplify", json!(16.0)),
        (
            "gfx.catenary.snow yes",
            "graphics.line_dust",
            json!("dust_and_snow"),
        ),
        ("gfx.atmosphere.altitude 1200", "graphics.altitude", json!(1200)),
        (
            "gfx.atmosphere.aerosol Urban",
            "graphics.air_kind",
            json!("urban"),
        ),
        ("gfx.terrain.far yes", "graphics.far_terrain", json!(true)),
        ("world.planet yes", "graphics.globe", json!(true)),
        (
            "seasons.wintertextures no",
            "graphics.winter_textures",
            json!(false),
        ),
        ("fireworks no", "graphics.fireworks", json!(false)),
        ("treegenx.classic yes", "graphics.trees_for_flat", json!(true)),
        (
            "treegenx.classicmodels yes",
            "graphics.trees_for_models",
            json!(true),
        ),
        ("treegenx.season summer", "graphics.tree_season", json!("summer")),
        ("treegenx.share 0.5", "graphics.tree_leaves", json!(0.5)),
        ("gfx.ssr high", "graphics.fine", json!("gfx.ssr high")),
        (
            "gfx.grass.light yes",
            "graphics.fine",
            json!("gfx.grass.light yes"),
        ),
        (
            "gfx.shadow.rank.cutoff 2",
            "graphics.fine",
            json!("gfx.shadow.rank.cutoff 2"),
        ),
        ("wasm.cabframes 9", "graphics.fine", json!("screens.cabframes 9")),
        ("soundenabled no", "sound.enabled", json!(false)),
        ("sound.volume 0.1", "sound.master", json!(0.1)),
        ("sound.volume.vehicle 0.1", "sound.vehicle", json!(0.1)),
        ("sound.volume.positional 0.1", "sound.environment", json!(0.1)),
        ("sound.volume.ambient 0.1", "sound.ambient", json!(0.1)),
        ("sound.volume.radio 0.1", "sound.radio", json!(0.1)),
        ("sound.outputmode uhj", "sound.output", json!("uhj")),
        ("sound.outputmode stereo-basic", "sound.output", json!("stereo")),
        ("sound.hrtf yes", "sound.output", json!("headphones")),
        (
            "sound.openal.renderer OpenAL Soft on Speakers (Card)",
            "sound.device",
            json!("Speakers (Card)"),
        ),
        ("sound.maxsources 100", "sound.voices", json!(100)),
        ("sound.doppler 0.5", "sound.doppler", json!(0.5)),
        ("sound.efx.lowpass no", "sound.muffling", json!(false)),
        ("sound.efx.airabsorption 2.5", "sound.air_absorption", json!(2.5)),
        ("sound.limiter no", "sound.limiter", json!(false)),
        ("sound.resampler 4-point Sinc", "sound.resampler", json!("sinc")),
        ("sound.resampler Nearest", "sound.resampler", json!("nearest")),
        ("sound.frequency 44100", "sound.mixing_rate", json!(44_100)),
        ("sound.railsinging no", "sound.rail_singing", json!(false)),
        ("gui.showtranscripts no", "sound.captions", json!(false)),
        ("fmradio.enabled no", "sound.receiver", json!(false)),
        ("fmradio.cleansound yes", "sound.receiver_clean", json!(true)),
        (
            "fmradio.stations mine.txt",
            "sound.receiver_stations",
            json!("mine.txt"),
        ),
        ("ui.scale 1.5", "interface.scale", json!(1.5)),
        ("ui.bg.opacity 0.2", "interface.background", json!(0.2)),
        ("inactivepause no", "interface.pause_in_background", json!(false)),
        ("brakespeed 2", "interface.brake_speed", json!(2.0)),
        ("brakestep 0.5", "interface.brake_step", json!(0.5)),
        ("livetraction no", "realism.wire_power", json!(false)),
        ("enabletraction no", "realism.pantographs_break", json!(false)),
        ("friction 0.8", "realism.friction", json!(0.8)),
        ("couplerphysics yes", "realism.couplers_break", json!(true)),
        ("couplerphysics all", "realism.fine", json!("couplerphysics all")),
        ("crashdamage no", "realism.crash_damage", json!(false)),
        ("physics.derailment no", "realism.derailments", json!(false)),
        (
            "physics.derailment old",
            "realism.fine",
            json!("physics.derailment old"),
        ),
        (
            "physics.derailment.runthrough no",
            "realism.switch_damage",
            json!(false),
        ),
        ("physics.weather no", "realism.slippery_rails", json!(false)),
        (
            "physics.trackbuckling auto",
            "realism.fine",
            json!("physics.trackbuckling auto"),
        ),
        (
            "physics.trackbuckling yes",
            "realism.fine",
            json!("physics.trackbuckling scenery"),
        ),
        ("deer no", "realism.animals", json!(false)),
        ("ai.trainman no", "realism.shunter", json!(false)),
    ]
}

#[test]
fn each_line_becomes_its_setting() {
    for (line, id, value) in table() {
        let (settings, said) = taken(line);
        assert_eq!(settings.get(id), Some(value), "{line}");
        assert_eq!(said, [], "{line}");
    }
}

/// What a player of the original can't bring along, as the original has nothing like it.
const NEW_HERE: &[&str] = &[
    "general.experience",
    "general.updates",
    "general.live_weather",
    "general.recordings_kept",
    "general.recordings_size",
    "general.autosaves_kept",
    "general.steam_hours",
    "general.discord",
    "general.discord_joins",
    // there it is opened from a menu, each time
    "general.phone_view",
    "graphics.quality",
    "graphics.sharpness",
    "graphics.beams",
    "graphics.memory",
    "graphics.picture",
    "graphics.air",
    "graphics.particles",
    "graphics.nature",
    "graphics.snow_and_water",
    "graphics.lamp_light",
    "graphics.windscreen",
    "graphics.track",
    "graphics.laid_models",
    "graphics.line_parts",
    "graphics.grass_everywhere",
    "graphics.headset_height",
    "graphics.wire_shadows",
    // the original has names for them, and here they have numbers: the player is told
    "graphics.monitor",
    "graphics.monitor_angle",
    "sound.voice",
    "sound.interface",
    "sound.in_background",
    "sound.microphone",
    "sound.head_radius",
    "interface.hints",
];

#[test]
fn a_window_which_cannot_be_is_told_and_the_others_stay() {
    let (settings, said) = taken(
        "extraviewport A:0,0 0 0 1 1 -1 -1 3 -1 -1 1 1 -1 0 0 0\nextraviewport B 0 0 1 1 1 1\npython.viewport pfd window 0 0 0 0 1 1",
    );
    assert_eq!(
        settings.graphics.extra_views,
        "A:0,0 0 0 1 1 -1 -1 3 -1 -1 1 1 -1 0 0 0"
    );
    assert_eq!(settings.graphics.screen_views, "");
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, "settings.left.wrong");
    assert!(said[0].1.contains("extraviewport") && said[0].1.contains("python.viewport"));
}

#[test]
fn no_setting_is_forgotten() {
    // the switches of the trees have a test of their own
    let trees = ["detail", "wind", "translucency", "simple_shadows", "fade"]
        .map(|part| format!("graphics.tree_{part}"));
    let table = table();
    for setting in info::SETTINGS {
        let taken =
            table.iter().any(|(_, id, _)| *id == setting.id) || trees.iter().any(|id| id == setting.id);
        assert_ne!(taken, NEW_HERE.contains(&setting.id), "{}", setting.id);
    }
}

#[test]
fn the_finer_ones_are_taken_by_their_keys() {
    for (known, id) in [(fine::PICTURE, "graphics.fine"), (fine::RULES, "realism.fine")] {
        for (key, takes) in known {
            let value = match takes {
                fine::Takes::Switch => "no".to_owned(),
                fine::Takes::Number(least, _) => least.to_string(),
                fine::Takes::Two(one, two) => format!("{one} {two}"),
                fine::Takes::Word(words) => words[words.len() - 1].to_owned(),
            };
            let line = format!("{key} {value}");
            let (settings, said) = taken(&line);
            assert_eq!(settings.get(id), Some(json!(line)));
            assert_eq!(said, [], "{line}");
        }
    }
}

#[test]
fn what_stays_behind_is_told_with_its_reason() {
    let (settings, said) = taken(
        "gfx.shading 2\nuart2 yes\nlua.fulllibraries yes\nrendercab yes\nfullscreenmonitor ABC\nnonsense 7\nvsync perhaps\nlang cz\n\
         mousescale 2 2\nsound.railsinging.range 5\n",
    );
    assert_eq!(settings, Settings::default());
    let told = |key: &str, name: &str| {
        let found = said.iter().find(|(own, _)| own == key);
        assert!(
            found.is_some_and(|(_, text)| text.contains(name)),
            "{key}: {said:?}"
        );
    };
    told("settings.left.renderer", "gfx.shading");
    told("settings.left.gone", "uart2");
    told("settings.left.gone", "lua.fulllibraries");
    told("settings.left.missing", "rendercab");
    told("settings.left.monitor", "fullscreenmonitor");
    told("settings.left.unknown", "nonsense");
    told("settings.left.wrong", "vsync");
    told("settings.left.language", "");
    told("settings.left.program", "sound.railsinging.range");
    assert_eq!(said.len(), 8, "one word for each reason: {said:?}");
    assert!(said.iter().all(|(_, text)| !text.contains("mousescale")));
}

#[test]
fn the_weather_in_the_file_is_no_list_of_settings() {
    let (settings, said) =
        taken("weather.manual rain 1\nvsync no\nfriction 0.7\nendweather\nfieldofview 50\n");
    assert!(settings.graphics.vsync && settings.realism.friction == 1.0);
    assert_eq!(settings.graphics.field_of_view, 50.0);
    assert_eq!(said.len(), 1, "only that it isn't a setting: {said:?}");
    assert_eq!(said[0].0, "settings.left.departure");
}

#[test]
fn files_are_taken_in_and_lent_ones_are_only_read() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("eu07.ini");
    fs::write(&file, "friction 0.7\ninclude more.ini end\n").unwrap();
    fs::write(folder.path().join("more.ini"), "friction 0.9\nvsync no\n").unwrap();
    let (mut settings, mut input) = (Settings::default(), InputConfig::default());
    import(folder.path(), &mut settings, &mut input).unwrap();
    assert!(!settings.graphics.vsync);
    assert_eq!(settings.realism.friction, 0.9, "the last line counts");

    let lent = read_lent(&file).unwrap();
    let mut own = Settings::default();
    for (id, value) in &lent {
        own.set(id, value).unwrap();
    }
    assert_eq!(own, settings);
    assert!(read_lent(&folder.path().join("none.ini")).is_err());
}

#[test]
fn gamepads_can_be_refused() {
    let folder = tempfile::tempdir().unwrap();
    let pads = |line: &str| {
        fs::write(folder.path().join("eu07.ini"), line).unwrap();
        let (mut settings, mut input) = (Settings::default(), InputConfig::default());
        import(folder.path(), &mut settings, &mut input).unwrap();
        input.pads
    };
    assert_eq!(pads("vsync no\n"), InputConfig::default().pads);
    let refused = pads("input.gamepad no\n");
    assert_ne!(refused, InputConfig::default().pads);
    assert!(
        refused
            .iter()
            .all(|pad| pad.driving == rsz_input::PadMap::default())
    );
}

/// Nobody hears a difference before they have changed something.
#[test]
fn the_sound_is_that_of_the_mixer_without_a_choice() {
    let (own, mixer) = (Settings::default().sound, rsz_audio::AudioOptions::default());
    assert!((own.doppler - f64::from(mixer.doppler)).abs() < 1e-6);
    assert!((own.air_absorption - f64::from(mixer.air_absorption)).abs() < 1e-6);
    assert_eq!(
        (own.muffling, own.limiter, own.mixing_rate, own.rail_singing),
        (
            mixer.muffling,
            mixer.limiter,
            mixer.mixing_rate,
            mixer.rail_singing
        )
    );
}
