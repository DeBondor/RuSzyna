// SPDX-License-Identifier: MPL-2.0
//! Settings and keys: which are shown, and what a pressed key is called.

use rsz_input::{Chord, Key, Modifiers};
use rsz_launcher_core::settings::{Setting, SettingKind};
use rsz_launcher_core::text::Language;
use serde_json::Value as Json;

use crate::format::{decimal, percent};

/// The sections of the settings, in the order they are shown.
pub const SECTIONS: [&str; 5] = ["general", "graphics", "sound", "interface", "realism"];

/// Settings which stand together under a heading: the key of the heading, none for the first ones of a page, and their ids.
type Group = (Option<&'static str>, &'static [&'static str]);

/// Which settings of a section stand together, in the order they are shown.
const GROUPS: &[(&str, &[Group])] = &[
    (
        "general",
        &[
            (
                None,
                &[
                    "general.language",
                    "general.experience",
                    "general.cab_shake",
                    "general.regions",
                    "general.regions_release",
                ],
            ),
            (
                Some("settings.group.saves"),
                &[
                    "general.autosave_minutes",
                    "general.autosaves_kept",
                    "general.recordings",
                    "general.recordings_kept",
                    "general.recordings_size",
                ],
            ),
            (
                Some("settings.group.consents"),
                &[
                    "general.live_weather",
                    "general.live_weather_interval",
                    "general.live_weather_clock",
                    "general.scripts",
                ],
            ),
            (
                Some("settings.group.friends"),
                &["general.steam_hours", "general.discord", "general.discord_joins"],
            ),
            (
                Some("settings.group.more"),
                &[
                    "general.random_seed",
                    "general.odometer_days",
                    "general.physics_log",
                ],
            ),
            (
                Some("settings.group.phone"),
                &["general.phone_view", "general.phone_port"],
            ),
        ],
    ),
    (
        "graphics",
        &[
            (
                Some("settings.group.screen"),
                &[
                    "graphics.window",
                    "graphics.monitor",
                    // the height is chosen with it
                    "graphics.width",
                    "graphics.field_of_view",
                    "graphics.vsync",
                    "graphics.max_fps",
                    "graphics.headset",
                    "graphics.headset_height",
                    "graphics.frame_generation",
                    "graphics.low_latency",
                ],
            ),
            (
                Some("settings.group.windows"),
                &[
                    "graphics.extra_monitors",
                    "graphics.monitor_angle",
                    "graphics.extra_views",
                    "graphics.screen_windows",
                    "graphics.screen_views",
                    "graphics.panel_windows",
                ],
            ),
            (
                Some("settings.group.sharpness"),
                &[
                    "graphics.render_scale",
                    "graphics.upscaling",
                    "graphics.dynamic_fps",
                    "graphics.anti_aliasing",
                    "graphics.sharpness",
                    "graphics.anisotropy",
                    "graphics.memory",
                    "graphics.texture_size",
                ],
            ),
            (
                Some("settings.group.light"),
                &[
                    "graphics.shadow_distance",
                    "graphics.shadows",
                    "graphics.lamp_shadows",
                    "graphics.wire_shadows",
                    "graphics.lamp_light",
                    "graphics.picture",
                    "graphics.reflections",
                    "graphics.ray_tracing",
                    "graphics.beams",
                    "graphics.bloom",
                ],
            ),
            (
                Some("settings.group.weather"),
                &[
                    "graphics.air",
                    "graphics.clouds",
                    "graphics.snow_and_water",
                    "graphics.windscreen",
                    "graphics.particles",
                    "graphics.fireworks",
                    "graphics.line_dust",
                    "graphics.air_kind",
                    "graphics.altitude",
                ],
            ),
            (
                Some("settings.group.land"),
                &[
                    "graphics.nature",
                    "graphics.grass_everywhere",
                    "graphics.track",
                    "graphics.rail_joints",
                    "graphics.laid_models",
                    "graphics.pole_numbers",
                    "graphics.far_supports",
                    "graphics.line_parts",
                    "graphics.line_dust",
                    "graphics.detail_distance",
                    "graphics.model_simplify",
                    "graphics.winter_textures",
                ],
            ),
            (
                Some("settings.group.trees"),
                &[
                    "graphics.trees_for_flat",
                    "graphics.trees_for_models",
                    "graphics.far_terrain",
                    "graphics.globe",
                    "graphics.tree_season",
                    "graphics.tree_leaves",
                    "graphics.tree_detail",
                    "graphics.tree_wind",
                    "graphics.tree_translucency",
                    "graphics.tree_simple_shadows",
                    "graphics.tree_fade",
                ],
            ),
            (Some("settings.group.more"), &["graphics.fine"]),
        ],
    ),
    (
        "sound",
        &[
            (
                None,
                &[
                    "sound.enabled",
                    "sound.output",
                    "sound.head_radius",
                    "sound.captions",
                    "sound.microphone",
                    "sound.in_background",
                    "sound.voices",
                    "sound.device",
                ],
            ),
            (
                Some("settings.group.volume"),
                &[
                    "sound.master",
                    "sound.vehicle",
                    "sound.environment",
                    "sound.ambient",
                    "sound.radio",
                    "sound.voice",
                    "sound.interface",
                ],
            ),
            (
                Some("settings.group.receiver"),
                &[
                    "sound.receiver",
                    "sound.receiver_clean",
                    "sound.receiver_stations",
                ],
            ),
            (
                Some("settings.group.mixing"),
                &[
                    "sound.limiter",
                    "sound.muffling",
                    "sound.rail_singing",
                    "sound.doppler",
                    "sound.air_absorption",
                    "sound.resampler",
                    "sound.mixing_rate",
                ],
            ),
        ],
    ),
    (
        "interface",
        &[
            (None, &["interface.scale"]),
            (
                Some("settings.group.driving"),
                &[
                    "interface.hints",
                    "interface.background",
                    "interface.pause_in_background",
                    "interface.brake_speed",
                    "interface.brake_step",
                ],
            ),
        ],
    ),
    (
        "realism",
        &[
            (
                Some("settings.group.power"),
                &["realism.wire_power", "realism.pantographs_break"],
            ),
            (
                Some("settings.group.rails"),
                &[
                    "realism.friction",
                    "realism.slippery_rails",
                    "realism.switch_damage",
                    "realism.animals",
                ],
            ),
            (
                Some("settings.group.damage"),
                &[
                    "realism.couplers_break",
                    "realism.derailments",
                    "realism.crash_damage",
                ],
            ),
            (Some("settings.group.more"), &["realism.shunter", "realism.fine"]),
        ],
    ),
];

/// What isn't a row of its own there: the sets of quality stand large over the rest, the height goes with the width, and newer versions
/// stand with the program they are of.
const ELSEWHERE: [&str; 3] = ["graphics.quality", "graphics.height", "general.updates"];

/// The settings of a section as they stand together, each group with the key of its heading. One nobody has put anywhere stands with the
/// last ones, so that none is ever missing.
pub fn grouped<'s>(section: &str, settings: &'s [Setting]) -> Vec<(Option<&'static str>, Vec<&'s Setting>)> {
    let known = GROUPS.iter().find(|(id, _)| *id == section);
    let known = known.map_or(&[][..], |(_, groups)| *groups);
    let mut groups: Vec<(Option<&str>, Vec<&Setting>)> = Vec::new();
    for (heading, ids) in known {
        let found = ids
            .iter()
            .filter_map(|id| settings.iter().find(|setting| setting.id == *id));
        groups.push((*heading, found.collect()));
    }
    let is_known = |id: &str| ELSEWHERE.contains(&id) || known.iter().any(|(_, ids)| ids.contains(&id));
    let rest: Vec<_> = settings.iter().filter(|setting| !is_known(&setting.id)).collect();
    match groups.last_mut() {
        Some((_, last)) => last.extend(rest),
        None => groups.push((None, rest)),
    }
    groups.retain(|(_, settings)| !settings.is_empty());
    groups
}

/// What stands under the name of a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sentence {
    /// Nothing: the name says all there is to say, and a sentence would only repeat it.
    None,
    /// What the core has to say.
    Core,
    /// The text of this key: that of the core tells of numbers and units which the player doesn't type in here.
    Own(&'static str),
}

/// What stands under the name of a setting.
pub fn sentence(id: &str) -> Sentence {
    match id {
        "general.language"
        | "graphics.window"
        | "graphics.field_of_view"
        | "graphics.lamp_shadows"
        | "sound.enabled"
        | "sound.master"
        | "sound.voice"
        | "interface.scale"
        | "interface.background"
        | "general.autosave_minutes"
        | "general.recordings_size" => Sentence::None,
        "general.cab_shake" => Sentence::Own("settings.about.shake"),
        "graphics.max_fps" => Sentence::Own("settings.about.max_fps"),
        "graphics.dynamic_fps" => Sentence::Own("settings.about.dynamic_fps"),
        "graphics.shadow_distance" => Sentence::Own("settings.about.shadow_distance"),
        "graphics.detail_distance" => Sentence::Own("settings.about.detail_distance"),
        "graphics.memory" => Sentence::Own("settings.about.memory"),
        _ => Sentence::Core,
    }
}

/// The key of a word on what a setting costs the graphics card, where it is much. As measured in the README of `rsz-render`: what the
/// number of pixels, the clouds, the reflections and the shade take is most of a picture.
pub fn costs(id: &str) -> Option<&'static str> {
    match id {
        "graphics.render_scale" | "graphics.picture" | "graphics.air" | "graphics.extra_monitors" => {
            Some("settings.costs.most")
        }
        "graphics.anti_aliasing"
        | "graphics.shadow_distance"
        | "graphics.nature"
        | "graphics.lamp_shadows"
        | "graphics.detail_distance" => Some("settings.costs.much"),
        _ => None,
    }
}

/// The unit a number of a setting is told in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Only the number.
    None,
    /// Per cent of a whole.
    Percent,
    /// Degrees.
    Degrees,
    /// Metres.
    Metres,
    /// Millimetres.
    Millimetres,
    /// Minutes between two things.
    Minutes,
    /// Seconds.
    Seconds,
    /// Days.
    Days,
    /// Pixels.
    Pixels,
    /// Hertz.
    Hertz,
    /// Frames a second.
    Frames,
    /// Binary megabytes, told as gigabytes.
    Memory,
    /// As a card says how sharp it reads: `8x`.
    Times,
}

/// Numbers a player chooses from a list, with their unit, and the key of the word for the first of them where it is no amount: 0 for
/// "no limit". What a list offers is easier to choose than a place on a bar, where only a few numbers make sense.
pub struct Stops {
    /// The numbers.
    pub values: &'static [f64],
    /// Their unit.
    pub unit: Unit,
    /// The word for 0.
    pub none: Option<&'static str>,
}

/// What is chosen from a list although it is a number. The others are pulled along a bar.
pub fn stops(id: &str) -> Option<Stops> {
    let of = |values, unit, none| Some(Stops { values, unit, none });
    match id {
        "general.autosave_minutes" => of(
            &[0.0, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0],
            Unit::Minutes,
            Some("settings.never"),
        ),
        "general.autosaves_kept" => of(&[1.0, 3.0, 5.0, 10.0, 20.0, 50.0], Unit::None, None),
        "general.recordings_kept" => of(&[10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0], Unit::None, None),
        "general.recordings_size" => of(
            &[
                512.0, 1024.0, 2048.0, 4096.0, 8192.0, 16_384.0, 32_768.0, 65_536.0,
            ],
            Unit::Memory,
            None,
        ),
        "general.live_weather_interval" => of(&[60.0, 120.0, 180.0, 240.0, 300.0], Unit::Seconds, None),
        "general.odometer_days" => of(
            &[0.0, 30.0, 90.0, 180.0, 365.0, 730.0, 1825.0, 3650.0],
            Unit::Days,
            Some("settings.never"),
        ),
        "graphics.monitor" => of(
            &[0.0, 1.0, 2.0, 3.0, 4.0],
            Unit::None,
            Some("settings.monitor.window"),
        ),
        "graphics.texture_size" => of(&[512.0, 1024.0, 2048.0, 4096.0, 8192.0], Unit::Pixels, None),
        "graphics.altitude" => of(
            &[
                0.0, 100.0, 200.0, 300.0, 500.0, 750.0, 1000.0, 1500.0, 2000.0, 3000.0,
            ],
            Unit::Metres,
            Some("settings.sea"),
        ),
        "sound.mixing_rate" => of(
            &[0.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0],
            Unit::Hertz,
            Some("settings.as_device"),
        ),
        "graphics.max_fps" => of(
            &[0.0, 30.0, 50.0, 60.0, 90.0, 120.0, 144.0, 165.0, 240.0],
            Unit::Frames,
            Some("settings.no_limit"),
        ),
        "graphics.dynamic_fps" => of(
            &[0.0, 30.0, 40.0, 50.0, 60.0, 90.0, 120.0],
            Unit::Frames,
            Some("settings.same_size"),
        ),
        "graphics.render_scale" => of(&[0.5, 0.6, 0.67, 0.75, 0.8, 0.9, 1.0], Unit::Percent, None),
        "graphics.sharpness" => of(
            &[0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.75, 1.0],
            Unit::Percent,
            Some("settings.off"),
        ),
        "graphics.shadow_distance" => of(
            &[0.0, 100.0, 200.0, 300.0, 600.0, 900.0, 1200.0, 2000.0],
            Unit::Metres,
            Some("settings.no_shadows"),
        ),
        "graphics.lamp_shadows" => of(
            &[0.0, 1.0, 2.0, 4.0, 6.0, 8.0],
            Unit::None,
            Some("settings.no_shadows"),
        ),
        "graphics.detail_distance" => of(&[0.5, 0.6, 0.8, 1.0, 1.5, 2.0, 3.0], Unit::Percent, None),
        "graphics.anisotropy" => of(&[1.0, 2.0, 4.0, 8.0, 16.0], Unit::Times, None),
        "graphics.memory" => of(
            &[
                768.0, 1536.0, 2048.0, 3072.0, 4096.0, 6144.0, 8192.0, 12_288.0, 16_384.0, 24_576.0,
            ],
            Unit::Memory,
            None,
        ),
        "sound.voices" => of(&[32.0, 64.0, 96.0, 128.0, 256.0, 512.0], Unit::None, None),
        "interface.scale" => of(
            &[0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5],
            Unit::Percent,
            None,
        ),
        _ => None,
    }
}

/// The numbers of a list with the one which holds among them, as it may come from a file.
pub fn offered(stops: &Stops, now: Option<f64>) -> Vec<f64> {
    let mut values = stops.values.to_vec();
    if let Some(now) = now.filter(|now| !values.iter().any(|value| (value - now).abs() < 0.004)) {
        values.push(now);
        values.sort_by(f64::total_cmp);
    }
    values
}

/// A number with its unit, as the player reads it.
pub fn with_unit(value: f64, unit: Unit, language: Language) -> String {
    use crate::format::with_unit;
    let polish = language == Language::Polish;
    match unit {
        Unit::None => decimal(value, usize::from(value.fract().abs() > 0.004), language),
        Unit::Percent => percent(value, language),
        Unit::Degrees => format!("{}°", decimal(value, 0, language)),
        Unit::Metres => with_unit(value, 0, "m", language),
        Unit::Millimetres => with_unit(value, usize::from(value.fract().abs() > 0.004), "mm", language),
        Unit::Minutes => with_unit(value, 0, "min", language),
        Unit::Seconds => with_unit(value, 0, "s", language),
        Unit::Days => with_unit(value, 0, if polish { "dni" } else { "days" }, language),
        Unit::Pixels => with_unit(value, 0, "px", language),
        Unit::Hertz => with_unit(value, 0, "Hz", language),
        Unit::Frames => with_unit(value, 0, if polish { "kl./s" } else { "fps" }, language),
        Unit::Memory if value < 1024.0 => with_unit(value, 0, "MB", language),
        Unit::Memory => {
            let whole = value % 1024.0 < 0.5;
            with_unit(value / 1024.0, usize::from(!whole), "GB", language)
        }
        Unit::Times => format!("{}×", decimal(value, 0, language)),
    }
}

/// The sizes of the picture which are offered, 0 standing for that of the screen.
pub const SIZES: &[(u32, u32)] = &[
    (0, 0),
    (1280, 720),
    (1600, 900),
    (1920, 1080),
    (1920, 1200),
    (2560, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
];

/// Whether a setting is other than usual.
pub fn is_changed(setting: &Setting) -> bool {
    setting.value != setting.usual
}

/// The number of a setting, or its usual one when the quality decides.
pub fn number(setting: &Setting) -> f64 {
    let of = |value: &Json| value.as_f64();
    of(&setting.value)
        .or_else(|| of(&setting.usual))
        .unwrap_or_default()
}

/// A number of a setting which is pulled along a bar, as the player reads it.
pub fn shown_number(setting: &Setting, value: f64, language: Language) -> String {
    let unit = match (setting.id.as_str(), &setting.kind) {
        ("graphics.field_of_view" | "graphics.monitor_angle", _) => Unit::Degrees,
        ("sound.head_radius", _) => Unit::Millimetres,
        ("interface.brake_speed" | "interface.brake_step", _) => Unit::None,
        (_, SettingKind::Number { least, most, .. }) if *least >= 0.0 && *most <= 3.0 => Unit::Percent,
        _ => Unit::None,
    };
    with_unit(value, unit, language)
}

/// The value next to a number, one step up or down, on the raster of the steps.
pub fn stepped(setting: &Setting, value: f64, up: bool) -> f64 {
    let SettingKind::Number {
        least, most, step, ..
    } = setting.kind
    else {
        return value;
    };
    let steps = (value - least) / step;
    let steps = if up {
        (steps + 1e-6).floor() + 1.0
    } else {
        (steps - 1e-6).ceil() - 1.0
    };
    (least + steps * step).clamp(least, most)
}

/// A number as the settings keep it: whole ones without a point, and without the dust of the arithmetic.
pub fn as_json(setting: &Setting, value: f64) -> Json {
    match setting.kind {
        SettingKind::Number { whole: true, .. } => (value.round() as i64).into(),
        _ => ((value * 1000.0).round() / 1000.0).into(),
    }
}

/// What a key is with Shift on the usual keyboards, as GPUI gives the letter and not the key.
const SHIFTED: &[(&str, &str)] = &[
    ("!", "1"),
    ("@", "2"),
    ("#", "3"),
    ("$", "4"),
    ("%", "5"),
    ("^", "6"),
    ("&", "7"),
    ("*", "8"),
    ("(", "9"),
    (")", "0"),
    ("_", "-"),
    ("+", "="),
    ("{", "["),
    ("}", "]"),
    ("|", "\\"),
    (":", ";"),
    ("\"", "'"),
    ("<", ","),
    (">", "."),
    ("?", "/"),
    ("~", "`"),
];

/// The names GPUI has for keys where the game has others.
const NAMES: &[(&str, &str)] = &[
    ("escape", "esc"),
    ("pageup", "page_up"),
    ("pagedown", "page_down"),
];

/// The combination of keys which was pressed, if the game knows the key.
pub fn chord(key: &str, ctrl: bool, shift: bool, alt: bool) -> Option<Chord> {
    let key = key.to_lowercase();
    let find = |table: &[(&str, &'static str)]| {
        table
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, known)| *known)
    };
    let unshifted = find(SHIFTED);
    let name = unshifted.or_else(|| find(NAMES)).unwrap_or(&key);
    let modifiers = Modifiers {
        shift: shift || unshifted.is_some(),
        ctrl,
        alt,
    };
    Key::from_name(name).map(|key| Chord::new(key, modifiers))
}

/// The same combination on the numeric keypad, which GPUI doesn't tell from the other keys. Nothing for a key which isn't
/// there.
pub fn on_keypad(chord: Chord) -> Option<Chord> {
    let name = match chord.key.name() {
        "enter" => "num_enter".to_owned(),
        // the plus of the main keys is a shifted `=`
        "=" if chord.modifiers.shift => "num_+".to_owned(),
        "8" if chord.modifiers.shift => "num_8".to_owned(),
        name @ ("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "-" | "/" | "." | "=") => {
            format!("num_{name}")
        }
        // without Num Lock the keypad moves
        "insert" => "num_0".to_owned(),
        "end" => "num_1".to_owned(),
        "down" => "num_2".to_owned(),
        "page_down" => "num_3".to_owned(),
        "left" => "num_4".to_owned(),
        "right" => "num_6".to_owned(),
        "home" => "num_7".to_owned(),
        "up" => "num_8".to_owned(),
        "page_up" => "num_9".to_owned(),
        "delete" => "num_.".to_owned(),
        _ => return None,
    };
    let mut modifiers = chord.modifiers;
    if chord.key.name() == "=" {
        modifiers.shift = false;
    }
    Key::from_name(&name).map(|key| Chord::new(key, modifiers))
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::settings::{Settings, sections};
    use rsz_launcher_core::text::Message;

    use super::*;

    fn number_setting(least: f64, most: f64, step: f64, whole: bool, value: Json) -> Setting {
        Setting {
            id: "x".to_owned(),
            name: Message::plain("x"),
            help: Message::plain("x"),
            kind: SettingKind::Number {
                least,
                most,
                step,
                whole,
            },
            by_quality: true,
            advanced: false,
            value,
            usual: 0.5.into(),
        }
    }

    #[test]
    fn numbers_step_on_their_raster() {
        let volume = number_setting(0.0, 1.0, 0.05, false, 0.5.into());
        assert!((stepped(&volume, 0.5, true) - 0.55).abs() < 1e-9);
        assert!((stepped(&volume, 0.52, true) - 0.55).abs() < 1e-9);
        assert!((stepped(&volume, 0.52, false) - 0.5).abs() < 1e-9);
        assert_eq!(stepped(&volume, 1.0, true), 1.0);
        assert_eq!(stepped(&volume, 0.0, false), 0.0);
        assert_eq!(as_json(&volume, 0.1 + 0.2), Json::from(0.3));
        assert_eq!(shown_number(&volume, 0.55, Language::English), "55%");
        let mut step = 0.0;
        for _ in 0..20 {
            step = stepped(&volume, step, true);
        }
        assert_eq!(step, 1.0);
    }

    #[test]
    fn whole_numbers_and_those_of_the_quality() {
        let distance = number_setting(0.0, 2000.0, 50.0, true, Json::Null);
        assert_eq!(number(&distance), 0.5);
        assert_eq!(as_json(&distance, 149.6), Json::from(150));
        assert_eq!(shown_number(&distance, 1500.0, Language::Polish), "1500");
        let mut view = number_setting(10.0, 75.0, 1.0, false, 45.into());
        assert_eq!(shown_number(&view, 45.0, Language::Polish), "45");
        view.id = "graphics.field_of_view".to_owned();
        assert_eq!(shown_number(&view, 45.0, Language::Polish), "45°");
        assert!(is_changed(&view));
    }

    /// Every setting of the core has its place, and every place a setting.
    #[test]
    fn every_setting_stands_somewhere() {
        let sections = sections(&Settings::default());
        for section in &sections {
            let (_, groups) = GROUPS.iter().find(|(id, _)| *id == section.id).unwrap();
            let named: Vec<&str> = groups.iter().flat_map(|(_, ids)| ids.iter().copied()).collect();
            for setting in &section.settings {
                let id = setting.id.as_str();
                assert!(
                    named.contains(&id) || ELSEWHERE.contains(&id),
                    "{id} stands nowhere"
                );
            }
            for id in named {
                assert!(
                    section.settings.iter().any(|setting| setting.id == id),
                    "there is no {id}"
                );
            }
        }
        assert_eq!(sections.len(), GROUPS.len());
        let ids: Vec<_> = sections.iter().map(|section| section.id.as_str()).collect();
        assert_eq!(ids, SECTIONS);
    }

    #[test]
    fn an_unknown_setting_stands_with_the_last_ones() {
        let settings = [number_setting(0.0, 1.0, 0.1, false, 0.5.into())];
        let groups = grouped("sound", &settings);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1[0].id, "x");
        assert_eq!(grouped("new", &settings)[0].0, None);
    }

    #[test]
    fn a_list_offers_only_what_the_setting_takes_and_what_is_usual() {
        for setting in sections(&Settings::default())
            .iter()
            .flat_map(|section| &section.settings)
        {
            let Some(stops) = stops(&setting.id) else {
                continue;
            };
            let SettingKind::Number { least, most, .. } = setting.kind else {
                panic!("{} is no number", setting.id);
            };
            for value in stops.values {
                assert!((least..=most).contains(value), "{}: {value}", setting.id);
            }
            assert!(stops.values.is_sorted(), "{}", setting.id);
            assert_eq!(stops.none.is_some(), stops.values[0] == 0.0, "{}", setting.id);
            if let Some(usual) = setting.usual.as_f64() {
                assert!(
                    offered(&stops, Some(usual)).len() == stops.values.len(),
                    "{}: {usual}",
                    setting.id
                );
            }
        }
        let memory = stops("graphics.memory").unwrap();
        assert!(
            offered(&memory, Some(5000.0)).contains(&5000.0),
            "one from a file is kept"
        );
        assert!(offered(&memory, Some(5000.0)).is_sorted());
    }

    #[test]
    fn numbers_have_their_units() {
        let polish = |value, unit| with_unit(value, unit, Language::Polish).replace('\u{a0}', " ");
        assert_eq!(polish(1536.0, Unit::Memory), "1,5 GB");
        assert_eq!(polish(768.0, Unit::Memory), "768 MB");
        assert_eq!(polish(8192.0, Unit::Memory), "8 GB");
        assert_eq!(polish(60.0, Unit::Frames), "60 kl./s");
        assert_eq!(polish(87.5, Unit::Millimetres), "87,5 mm");
        assert_eq!(polish(16.0, Unit::Times), "16×");
        assert_eq!(with_unit(60.0, Unit::Frames, Language::English), "60\u{a0}fps");
    }

    #[test]
    fn pressed_keys_have_the_names_of_the_game() {
        let name = |key, ctrl, shift, alt| chord(key, ctrl, shift, alt).map(|chord| chord.to_string());
        assert_eq!(name("a", false, false, false).as_deref(), Some("a"));
        assert_eq!(name("A", true, true, false).as_deref(), Some("ctrl+shift+a"));
        assert_eq!(name("escape", false, false, false).as_deref(), Some("esc"));
        assert_eq!(
            name("pagedown", false, false, true).as_deref(),
            Some("alt+page_down")
        );
        assert_eq!(name("!", false, false, false).as_deref(), Some("shift+1"));
        assert_eq!(name("f5", false, false, false).as_deref(), Some("f5"));
        assert_eq!(name("ą", false, false, false), None);
        assert_eq!(name("", false, false, false), None);
        for (_, plain) in SHIFTED.iter().chain(NAMES) {
            assert!(Key::from_name(plain).is_some(), "{plain}");
        }
    }

    #[test]
    fn keys_of_the_keypad() {
        let keypad = |key, shift| on_keypad(chord(key, false, shift, false)?).map(|chord| chord.to_string());
        assert_eq!(keypad("5", false).as_deref(), Some("num_5"));
        assert_eq!(keypad("+", false).as_deref(), Some("num_+"));
        assert_eq!(keypad("-", false).as_deref(), Some("num_-"));
        assert_eq!(keypad("enter", false).as_deref(), Some("num_enter"));
        assert_eq!(keypad("pageup", false).as_deref(), Some("num_9"));
        assert_eq!(keypad("a", false), None);
    }
}
