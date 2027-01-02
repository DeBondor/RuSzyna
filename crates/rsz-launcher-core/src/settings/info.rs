// SPDX-License-Identifier: MPL-2.0
//! What a screen needs to show the settings without knowing them one by one: their kinds, ranges, names and explanations.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::fine::{self, Takes};
use super::views;
use crate::text::{Message, plain, say};

/// What a setting takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// Yes or no.
    Switch,
    /// A whole number from, to, in steps of.
    Whole(i64, i64, i64),
    /// A number from, to, in steps of.
    Number(f64, f64, f64),
    /// One of these.
    Choice(&'static [&'static str]),
    /// A name of at most so many letters.
    Text(usize),
    /// Entries of these finer settings.
    Fine(&'static [(&'static str, Takes)]),
    /// Views of the world on other monitors.
    Views,
    /// Screens of cabs in windows of their own.
    Screens,
}

/// An entry of the list of settings.
#[derive(Clone, Copy, Debug)]
pub(super) struct Entry {
    /// The section and the field.
    pub id: &'static str,
    pub kind: Kind,
    /// It may be left to the quality.
    pub by_quality: bool,
    /// For those who look for it.
    pub advanced: bool,
}

const fn simple(id: &'static str, kind: Kind) -> Entry {
    Entry {
        id,
        kind,
        by_quality: false,
        advanced: false,
    }
}

const fn advanced(id: &'static str, kind: Kind) -> Entry {
    Entry {
        id,
        kind,
        by_quality: false,
        advanced: true,
    }
}

const fn detail(id: &'static str, kind: Kind) -> Entry {
    Entry {
        id,
        kind,
        by_quality: true,
        advanced: true,
    }
}

/// The ways to enlarge a picture which may be there on this system.
const UPSCALERS: Kind = Kind::Choice(if cfg!(target_os = "macos") {
    &["blend", "fsr", "dlss", "metalfx"]
} else {
    &["blend", "fsr", "dlss"]
});

/// What may make pictures between the drawn ones on this system.
const GENERATORS: Kind = Kind::Choice(if cfg!(target_os = "macos") {
    &["off", "x2", "metalfx"]
} else {
    &["off", "x2"]
});

/// The levels of quality, for the whole and for each kind of effects.
const LEVELS: Kind = Kind::Choice(&["low", "medium", "high", "ultra"]);
/// The most bytes of a field of finer settings: all of them at once fit.
const LONGEST_FINE: usize = 8192;
const VOLUME: Kind = Kind::Number(0.0, 1.0, 0.05);

/// All settings, in the order they are shown and written in.
pub(super) const SETTINGS: &[Entry] = &[
    simple("general.language", Kind::Choice(&["auto", "pl", "en"])),
    simple(
        "general.experience",
        Kind::Choice(&["first_time", "played_a_little", "know_my_way"]),
    ),
    simple("general.updates", Kind::Choice(&["automatic", "tell", "off"])),
    advanced("general.scripts", Kind::Switch),
    advanced("general.live_weather", Kind::Switch),
    advanced("general.live_weather_interval", Kind::Whole(60, 300, 30)),
    advanced("general.live_weather_clock", Kind::Switch),
    advanced("general.random_seed", Kind::Text(64)),
    advanced("general.odometer_days", Kind::Whole(0, 3650, 5)),
    advanced("general.physics_log", Kind::Choice(&["off", "trains", "all"])),
    advanced("general.recordings", Kind::Switch),
    advanced("general.recordings_kept", Kind::Whole(1, 1000, 10)),
    advanced("general.recordings_size", Kind::Whole(64, 65_536, 256)),
    simple("general.autosave_minutes", Kind::Whole(0, 60, 1)),
    advanced("general.autosaves_kept", Kind::Whole(1, 50, 1)),
    simple("general.cab_shake", Kind::Number(0.0, 1.0, 0.05)),
    simple("general.steam_hours", Kind::Switch),
    simple("general.discord", Kind::Switch),
    simple("general.discord_joins", Kind::Switch),
    simple("general.phone_view", Kind::Switch),
    advanced("general.phone_port", Kind::Whole(1, 65_535, 1)),
    advanced("general.regions", Kind::Switch),
    advanced("general.regions_release", Kind::Switch),
    simple("graphics.quality", LEVELS),
    simple(
        "graphics.window",
        Kind::Choice(&["windowed", "borderless", "fullscreen"]),
    ),
    advanced("graphics.width", Kind::Whole(0, 16_384, 1)),
    advanced("graphics.height", Kind::Whole(0, 16_384, 1)),
    simple("graphics.vsync", Kind::Switch),
    advanced("graphics.max_fps", Kind::Whole(0, 1000, 10)),
    advanced("graphics.frame_generation", GENERATORS),
    advanced("graphics.low_latency", Kind::Switch),
    simple("graphics.field_of_view", Kind::Number(10.0, 75.0, 1.0)),
    simple("graphics.headset", Kind::Switch),
    advanced("graphics.headset_height", Kind::Number(-0.6, 0.6, 0.01)),
    detail(
        "graphics.anti_aliasing",
        Kind::Choice(&["none", "samples2", "samples4", "samples8", "temporal"]),
    ),
    detail("graphics.upscaling", UPSCALERS),
    detail("graphics.sharpness", Kind::Number(0.0, 1.0, 0.05)),
    advanced("graphics.dynamic_fps", Kind::Whole(0, 240, 5)),
    detail("graphics.render_scale", Kind::Number(0.25, 1.0, 0.05)),
    detail("graphics.shadow_distance", Kind::Whole(0, 2000, 50)),
    detail("graphics.lamp_shadows", Kind::Whole(0, 8, 1)),
    detail("graphics.reflections", Kind::Switch),
    advanced("graphics.ray_tracing", Kind::Switch),
    detail("graphics.clouds", Kind::Switch),
    detail("graphics.beams", Kind::Switch),
    detail("graphics.bloom", Kind::Switch),
    detail("graphics.detail_distance", Kind::Number(0.3, 3.0, 0.1)),
    detail("graphics.anisotropy", Kind::Whole(1, 16, 1)),
    detail("graphics.memory", Kind::Whole(512, 32_768, 256)),
    detail("graphics.shadows", LEVELS),
    detail("graphics.picture", LEVELS),
    detail("graphics.air", LEVELS),
    detail("graphics.particles", LEVELS),
    detail("graphics.nature", LEVELS),
    detail("graphics.snow_and_water", LEVELS),
    detail("graphics.lamp_light", LEVELS),
    detail("graphics.windscreen", LEVELS),
    detail("graphics.track", LEVELS),
    detail(
        "graphics.laid_models",
        Kind::Choice(&["off", "low", "medium", "high", "ultra"]),
    ),
    advanced(
        "graphics.line_dust",
        Kind::Choice(&["off", "dust", "dust_and_snow"]),
    ),
    advanced("graphics.wire_shadows", Kind::Switch),
    advanced("graphics.grass_everywhere", Kind::Switch),
    advanced("graphics.fireworks", Kind::Switch),
    advanced("graphics.trees_for_flat", Kind::Switch),
    advanced("graphics.trees_for_models", Kind::Switch),
    advanced("graphics.far_terrain", Kind::Switch),
    advanced("graphics.globe", Kind::Switch),
    advanced("graphics.winter_textures", Kind::Switch),
    advanced(
        "graphics.tree_season",
        Kind::Choice(&["auto", "spring", "summer", "autumn", "winter"]),
    ),
    advanced("graphics.tree_leaves", Kind::Number(0.05, 1.0, 0.05)),
    advanced("graphics.tree_detail", Kind::Switch),
    advanced("graphics.tree_wind", Kind::Switch),
    advanced("graphics.tree_translucency", Kind::Switch),
    advanced("graphics.tree_simple_shadows", Kind::Switch),
    advanced("graphics.tree_fade", Kind::Switch),
    advanced("graphics.monitor", Kind::Whole(0, 16, 1)),
    simple("graphics.extra_monitors", Kind::Switch),
    simple("graphics.monitor_angle", Kind::Number(0.0, 90.0, 1.0)),
    advanced("graphics.extra_views", Kind::Views),
    simple("graphics.screen_windows", Kind::Switch),
    advanced("graphics.screen_views", Kind::Screens),
    simple("graphics.panel_windows", Kind::Switch),
    advanced("graphics.texture_size", Kind::Whole(64, 8192, 64)),
    advanced("graphics.pole_numbers", Kind::Switch),
    advanced("graphics.line_parts", Kind::Switch),
    advanced("graphics.rail_joints", Kind::Switch),
    advanced("graphics.far_supports", Kind::Switch),
    advanced("graphics.model_simplify", Kind::Number(0.0, 16.0, 0.5)),
    advanced("graphics.altitude", Kind::Whole(0, 9000, 50)),
    advanced(
        "graphics.air_kind",
        Kind::Choice(&[
            "auto",
            "continental",
            "rural",
            "urban",
            "maritime",
            "desert",
            "polar",
        ]),
    ),
    advanced("graphics.fine", Kind::Fine(fine::PICTURE)),
    simple("sound.enabled", Kind::Switch),
    simple(
        "sound.output",
        Kind::Choice(&[
            "auto",
            "mono",
            "stereo",
            "headphones",
            "uhj",
            "quad",
            "5.1",
            "6.1",
            "7.1",
        ]),
    ),
    simple("sound.master", VOLUME),
    simple("sound.vehicle", VOLUME),
    simple("sound.environment", VOLUME),
    simple("sound.ambient", VOLUME),
    simple("sound.radio", VOLUME),
    simple("sound.voice", VOLUME),
    simple("sound.interface", VOLUME),
    simple("sound.captions", Kind::Switch),
    advanced("sound.in_background", Kind::Switch),
    simple("sound.microphone", Kind::Switch),
    advanced("sound.head_radius", Kind::Number(60.0, 120.0, 0.5)),
    advanced("sound.voices", Kind::Whole(16, 512, 16)),
    advanced("sound.device", Kind::Text(200)),
    advanced("sound.doppler", Kind::Number(0.0, 10.0, 0.05)),
    advanced("sound.muffling", Kind::Switch),
    advanced("sound.air_absorption", Kind::Number(0.0, 10.0, 0.1)),
    advanced("sound.limiter", Kind::Switch),
    advanced(
        "sound.resampler",
        Kind::Choice(&["nearest", "linear", "cubic", "sinc"]),
    ),
    advanced("sound.mixing_rate", Kind::Whole(0, 192_000, 8000)),
    advanced("sound.rail_singing", Kind::Switch),
    simple("sound.receiver", Kind::Switch),
    advanced("sound.receiver_clean", Kind::Switch),
    advanced("sound.receiver_stations", Kind::Text(200)),
    simple("interface.scale", Kind::Number(0.75, 2.5, 0.05)),
    advanced("interface.background", Kind::Number(0.0, 1.0, 0.05)),
    simple("interface.hints", Kind::Switch),
    advanced("interface.pause_in_background", Kind::Switch),
    advanced("interface.brake_speed", Kind::Number(0.1, 10.0, 0.1)),
    advanced("interface.brake_step", Kind::Number(0.1, 3.0, 0.1)),
    advanced("realism.wire_power", Kind::Switch),
    advanced("realism.pantographs_break", Kind::Switch),
    advanced("realism.friction", Kind::Number(0.5, 1.5, 0.05)),
    advanced("realism.couplers_break", Kind::Switch),
    advanced("realism.crash_damage", Kind::Switch),
    advanced("realism.derailments", Kind::Switch),
    advanced("realism.slippery_rails", Kind::Switch),
    advanced("realism.switch_damage", Kind::Switch),
    advanced("realism.animals", Kind::Switch),
    advanced("realism.shunter", Kind::Switch),
    advanced("realism.fine", Kind::Fine(fine::RULES)),
];

pub(super) fn find(id: &str) -> Option<&'static Entry> {
    SETTINGS.iter().find(|setting| setting.id == id)
}

/// Whether there is a setting of this id which takes this value.
pub fn is_valid(id: &str, value: &Json) -> bool {
    find(id).and_then(|setting| setting.checked(value)).is_some()
}

impl Entry {
    /// Where it is among the values.
    pub fn pointer(&self) -> String {
        format!("/{}", self.id.replace('.', "/"))
    }

    /// The value as it is kept, a number in its range. `None` when it doesn't fit.
    pub fn checked(&self, value: &Json) -> Option<Json> {
        if value.is_null() {
            return self.by_quality.then_some(Json::Null);
        }
        match self.kind {
            Kind::Switch => value.is_boolean().then(|| value.clone()),
            Kind::Choice(choices) => choices.contains(&value.as_str()?).then(|| value.clone()),
            Kind::Whole(least, most, _) => {
                // `1080.0` is as good as `1080`
                let number = value
                    .as_i64()
                    .or_else(|| value.as_f64().map(|number| number.round() as i64))?;
                Some(number.clamp(least, most).into())
            }
            Kind::Number(least, most, _) => {
                let number = value.as_f64().filter(|number| number.is_finite())?;
                Some(number.clamp(least, most).into())
            }
            Kind::Text(longest) => {
                let text = value.as_str()?.trim();
                let fits = text.chars().count() <= longest && !text.chars().any(char::is_control);
                fits.then(|| text.into())
            }
            Kind::Fine(known) => {
                let text = value.as_str().filter(|text| text.len() <= LONGEST_FINE)?;
                fine::checked(known, text).ok().map(Json::from)
            }
            Kind::Views => {
                let views = views::extra_views(value.as_str()?).ok()?;
                Some(views::listed(&views).into())
            }
            Kind::Screens => {
                let screens = views::screen_views(value.as_str()?).ok()?;
                Some(views::listed(&screens).into())
            }
        }
    }
}

/// What a setting takes, for a screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SettingKind {
    /// Yes or no.
    Switch,
    /// A number.
    Number {
        /// The least.
        least: f64,
        /// The most.
        most: f64,
        /// How far a step of a slider goes.
        step: f64,
        /// Only whole numbers.
        whole: bool,
    },
    /// One of several.
    Choice {
        /// All there are.
        choices: Vec<Choice>,
    },
    /// A name to be typed, or chosen from what the computer has.
    Text {
        /// The most letters.
        longest: usize,
    },
}

/// One of the values of a setting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// The value.
    pub value: String,
    /// What it is called.
    pub name: Message,
}

/// A setting, for a screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    /// What to change it by.
    pub id: String,
    /// What it is called.
    pub name: Message,
    /// What it does.
    pub help: Message,
    /// What it takes.
    #[serde(flatten)]
    pub kind: SettingKind,
    /// It may be null, which leaves it to the quality.
    pub by_quality: bool,
    /// It belongs under "Advanced".
    pub advanced: bool,
    /// The value it has.
    pub value: Json,
    /// The value it has at first.
    pub usual: Json,
}

/// Settings which belong together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Its name in the ids.
    pub id: String,
    /// What it is called.
    pub name: Message,
    /// Its settings.
    pub settings: Vec<Setting>,
}

/// All settings with their values, for a screen.
pub fn sections(settings: &super::Settings) -> Vec<Section> {
    let (own, usual) = (settings.values(), super::Settings::default().values());
    let value = |values: &Json, entry: &Entry| values.pointer(&entry.pointer()).cloned().unwrap_or_default();
    let mut sections: Vec<Section> = Vec::new();
    for entry in SETTINGS {
        let name = entry.id.split('.').next().unwrap_or_default();
        let kind = match entry.kind {
            Kind::Switch => SettingKind::Switch,
            Kind::Text(longest) => SettingKind::Text { longest },
            Kind::Fine(_) => SettingKind::Text {
                longest: LONGEST_FINE,
            },
            Kind::Views | Kind::Screens => SettingKind::Text {
                longest: views::LONGEST,
            },
            Kind::Whole(least, most, step) => SettingKind::Number {
                least: least as f64,
                most: most as f64,
                step: step as f64,
                whole: true,
            },
            Kind::Number(least, most, step) => SettingKind::Number {
                least,
                most,
                step,
                whole: false,
            },
            Kind::Choice(choices) => SettingKind::Choice {
                choices: choices
                    .iter()
                    .map(|choice| Choice {
                        value: (*choice).to_owned(),
                        // a level is called the same wherever it stands
                        name: match entry.kind == LEVELS {
                            true => say!(&format!("setting.graphics.quality.{choice}")),
                            false => say!(&format!("setting.{}.{choice}", entry.id)),
                        },
                    })
                    .collect(),
            },
        };
        let setting = Setting {
            id: entry.id.to_owned(),
            name: say!(&format!("setting.{}", entry.id)),
            help: say!(&format!("setting.{}.help", entry.id)),
            kind,
            by_quality: entry.by_quality,
            advanced: entry.advanced,
            value: value(&own, entry),
            usual: value(&usual, entry),
        };
        match sections.last_mut().filter(|section| section.id == name) {
            Some(section) => section.settings.push(setting),
            None => sections.push(Section {
                id: name.to_owned(),
                name: say!(&format!("setting.{name}")),
                settings: vec![setting],
            }),
        }
    }
    sections
}

/// The settings which have all words of a search in their names, explanations or choices, in either language: whoever looks for
/// "vsync" finds it in Polish, too. Letters with marks may be typed without them.
pub fn search(settings: &super::Settings, text: &str) -> Vec<Setting> {
    let wanted = plain(text);
    let words: Vec<&str> = wanted.split_whitespace().collect();
    let fits = |setting: &Setting| {
        let mut all = setting.id.clone();
        let mut add = |message: &Message| {
            for text in [&message.pl, &message.en] {
                all.push(' ');
                all.push_str(text);
            }
        };
        add(&setting.name);
        add(&setting.help);
        if let SettingKind::Choice { choices } = &setting.kind {
            choices.iter().for_each(|choice| add(&choice.name));
        }
        let all = plain(&all);
        words.iter().all(|word| all.contains(word))
    };
    if words.is_empty() {
        return Vec::new();
    }
    sections(settings)
        .into_iter()
        .flat_map(|section| section.settings)
        .filter(fits)
        .collect()
}
