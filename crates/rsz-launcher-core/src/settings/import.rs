// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp
//! Taking over the settings of the original from its `eu07.ini` and the files of keys beside it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::path::Path;

use rsz_input::{
    Context, IniFile, InputConfig, KeyboardIni, PadConfig, PadMap, Warning, read_card_settings,
    read_desk_settings, read_gamepad_ini, read_head_settings, read_motion_settings, read_mouse_ini,
    read_uart_ini,
};
use rsz_text::decode;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::fine::{self, Takes};
use super::views::{self, ExtraView, ScreenView};
use super::{Settings, classic};
use crate::text::{Level, Message, Notice, Result, say};

/// The largest of these files.
const LIMIT: u64 = 4 << 20;
/// How fast the original turns the view without an entry on it.
const MOUSE_SCALE: f64 = 1.5;

/// How far the original draws what has no range of its own, metres, without an entry on it.
const DRAW_RANGE: f64 = 2500.0;

/// What was taken over.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Imported {
    /// The ids of the settings which were changed.
    pub settings: Vec<String>,
    /// The files which were read.
    pub files: Vec<String>,
    /// What couldn't be taken over.
    pub notices: Vec<Notice>,
}

/// The entries of an `eu07.ini`: by the key in lower case the words behind it. The last of several counts, as in the original.
pub fn read_ini(bytes: &[u8]) -> BTreeMap<String, Vec<String>> {
    Entries::read(bytes)
        .words
        .into_iter()
        .map(|(key, (_, words))| (key, words))
        .collect()
}

/// Entries of the ini by themselves, and which of them somebody asked for.
#[derive(Default)]
pub(super) struct Entries {
    /// By the key in small letters the number of the line and the words.
    words: BTreeMap<String, (usize, Vec<String>)>,
    /// Those which add up, in their order.
    each: Vec<(String, Vec<String>)>,
    asked: RefCell<BTreeSet<String>>,
    /// Those with a value which says nothing.
    wrong: RefCell<BTreeSet<String>>,
}

impl Entries {
    fn read(bytes: &[u8]) -> Self {
        let mut entries = Self::default();
        let text = decode(bytes);
        let mut in_weather = false;
        for (number, line) in text.lines().enumerate() {
            let line = line.split("//").next().unwrap_or_default();
            let mut words = line
                .split(|letter: char| letter.is_whitespace() || letter == ';')
                .filter(|word| !word.is_empty());
            // the weather of `weather.manual` goes on over the lines up to its end, and its words are no settings
            if in_weather {
                in_weather = !words.any(|word| word.eq_ignore_ascii_case("endweather"));
                continue;
            }
            if let Some(key) = words.next() {
                let key = key.to_lowercase();
                let words: Vec<String> = words.map(str::to_owned).collect();
                in_weather = key == "weather.manual"
                    && !words.iter().any(|word| word.eq_ignore_ascii_case("endweather"));
                if matches!(&*key, "extraviewport" | "python.viewport") {
                    entries.each.push((key.clone(), words.clone()));
                }
                entries.words.insert(key, (number, words));
            }
        }
        entries
    }

    /// All the keys which are there.
    pub(super) fn keys(&self) -> impl Iterator<Item = &str> {
        self.words.keys().map(String::as_str)
    }

    /// The keys somebody asked for, and those of them without a usable value.
    pub(super) fn told(&self) -> (BTreeSet<String>, BTreeSet<String>) {
        (self.asked.borrow().clone(), self.wrong.borrow().clone())
    }

    fn all(&self, key: &str) -> Option<&[String]> {
        let (_, words) = self.words.get(key)?;
        self.asked.borrow_mut().insert(key.to_owned());
        Some(words)
    }

    fn word(&self, key: &str) -> Option<&str> {
        self.all(key)?.first().map(String::as_str)
    }

    /// The first word as `read` takes it. What it doesn't know is noted.
    fn of<T>(&self, key: &str, read: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        let value = self.word(key).and_then(|word| read(&word.to_lowercase()));
        if value.is_none() && self.words.contains_key(key) {
            self.wrong.borrow_mut().insert(key.to_owned());
        }
        value
    }

    fn switch(&self, key: &str) -> Option<bool> {
        self.of(key, fine::switch)
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.of(key, finite)
    }

    /// All the lines of a key which adds up, as the list which is kept of them. Without one which can be read there is none.
    fn list<T: Display>(&self, key: &str, count: usize, read: impl Fn(&[&str]) -> Option<T>) -> Option<Json> {
        self.all(key)?;
        let mut found = Vec::new();
        for (_, words) in self.each.iter().filter(|(own, _)| own == key) {
            let words: Vec<&str> = words.iter().take(count).map(String::as_str).collect();
            match read(&words).filter(|_| found.len() < views::MOST) {
                Some(entry) => found.push(entry),
                None => drop(self.wrong.borrow_mut().insert(key.to_owned())),
            }
        }
        (!found.is_empty()).then(|| views::listed(&found).into())
    }

    /// Whether the first key stands below the second, so that it counts. Both may set the same.
    fn later(&self, key: &str, other: &str) -> bool {
        let line = |key| self.words.get(key).map(|(number, _)| *number);
        line(key) > line(other)
    }

    /// The finer settings of a list as the field for them holds them, but for those which have one of their own.
    fn fine(&self, known: &[(&str, Takes)]) -> Vec<String> {
        let mut kept = Vec::new();
        for (key, takes) in known {
            if matches!(*key, "physics.derailment" | "couplerphysics") {
                continue;
            }
            // the first names of these keys, which the original still takes
            let older = key.strip_prefix("screens.").map(|part| format!("wasm.{part}"));
            let older = older.and_then(|older| self.all(&older));
            let Some(words) = self.all(key).or(older) else {
                continue;
            };
            let count = if matches!(takes, Takes::Two(..)) { 2 } else { 1 };
            let words: Vec<&str> = words.iter().take(count).map(String::as_str).collect();
            match fine::checked(known, &format!("{key} {}", words.join(" "))) {
                Ok(entry) => kept.push(entry),
                Err(_) => drop(self.wrong.borrow_mut().insert((*key).to_owned())),
            }
        }
        kept
    }
}

fn finite(word: &str) -> Option<f64> {
    word.parse().ok().filter(|number: &f64| number.is_finite())
}

/// The settings which have a counterpart here, with their values.
fn counterparts(ini: &Entries) -> Vec<(&'static str, Json)> {
    let mut found = Vec::new();
    let mut take = |id: &'static str, value: Option<Json>| {
        found.extend(value.map(|value| (id, value)));
    };
    let switch = |key: &str| ini.switch(key).map(Json::from);
    let number = |key: &str| ini.number(key).map(Json::from);

    let language = ini.word("lang").map(str::to_lowercase);
    take(
        "general.language",
        language.filter(|code| speaks(code)).map(Json::from),
    );
    let window = match (ini.switch("fullscreen"), ini.switch("fullscreenwindowed")) {
        (Some(true), Some(true)) => Some("borderless"),
        (Some(true), _) => Some("fullscreen"),
        (Some(false), _) => Some("windowed"),
        _ => None,
    };
    take("graphics.window", window.map(Json::from));
    // on the whole screen the size of the screen is the better one, whatever stands in an old file
    if window == Some("windowed") {
        take("graphics.width", number("width"));
        take("graphics.height", number("height"));
    }
    take("graphics.vsync", switch("vsync"));
    take("graphics.headset", switch("vr.enabled"));
    let views = ini.list("extraviewport", 16, ExtraView::read);
    take("graphics.extra_monitors", views.is_some().then(|| true.into()));
    take("graphics.extra_views", views);
    take("graphics.screen_windows", switch("python.displaywindows"));
    take(
        "graphics.screen_views",
        ini.list("python.viewport", 8, ScreenView::read),
    );
    take("graphics.panel_windows", switch("ui.viewports"));
    // the original draws less far to get there, and here the picture gets smaller
    take("graphics.max_fps", number("fpslimit"));
    // the original makes up to three pictures between, with the help of NVIDIA
    let generated = ini.of("gfx.framegeneration", |word| match word {
        "off" | "no" | "1" => Some("off"),
        "x2" | "x3" | "x4" => Some("x2"),
        _ => None,
    });
    take("graphics.frame_generation", generated.map(Json::from));
    let reflex = ini.of("gfx.reflex", |word| match word {
        "boost" | "2" => Some(true),
        _ => fine::switch(word),
    });
    take("graphics.low_latency", reflex.map(Json::from));
    take("graphics.dynamic_fps", number("targetfps"));
    take("graphics.field_of_view", number("fieldofview"));
    let samples = ini.number("multisampling").map(|level| match level as i64 {
        ..=0 => "none",
        1 => "samples2",
        2 => "samples4",
        _ => "samples8",
    });
    // the same in the newer words, which know more ways
    let edges = ini.of("gfx.antialiasing", |word| {
        Some(match word {
            "off" | "no" | "none" | "0" => ("none", None),
            "msaax2" => ("samples2", None),
            "msaax4" => ("samples4", None),
            "msaax8" | "msaax16" => ("samples8", None),
            "taa" => ("temporal", None),
            "fsr" | "fsraa" => ("temporal", Some("fsr")),
            "dlss" | "dlaa" => ("temporal", Some("dlss")),
            // elsewhere that program leaves it out, too
            "metalfx" if cfg!(target_os = "macos") => ("temporal", Some("metalfx")),
            _ => return None,
        })
    });
    let edges = match (samples, edges) {
        (Some(samples), Some(_)) if ini.later("multisampling", "gfx.antialiasing") => Some((samples, None)),
        (samples, edges) => edges.or(samples.map(|samples| (samples, None))),
    };
    take("graphics.anti_aliasing", edges.map(|(way, _)| Json::from(way)));
    take(
        "graphics.upscaling",
        edges.and_then(|(_, way)| way).map(Json::from),
    );
    // percents, or a part
    let scale = ini
        .number("gfx.buffer.percent")
        .map(|scale| if scale > 4.0 { scale * 0.01 } else { scale });
    take("graphics.render_scale", scale.map(Json::from));
    take("graphics.anisotropy", number("anisotropicfiltering"));
    take("graphics.texture_size", number("maxtexturesize"));
    take(
        "graphics.detail_distance",
        ini.number("basedrawrange").map(|range| json!(range / DRAW_RANGE)),
    );
    let shadows = [ini.switch("shadows"), ini.switch("gfx.shadowmap.enabled")];
    // `shadowtune size - range -`
    let tuned: Option<Vec<f64>> = ini
        .all("shadowtune")
        .map(|words| words.iter().map_while(|word| finite(word)).collect());
    if let Some([size, _, range, ..]) = tuned.as_deref() {
        let size = size.clamp(512.0, 8192.0);
        let level = if size < 2048.0 {
            "medium"
        } else if size < 4096.0 {
            "high"
        } else {
            "ultra"
        };
        take("graphics.shadows", Some(json!(level)));
        take(
            "graphics.shadow_distance",
            Some(json!(range.max(75.0 * (size / 2048.0).max(1.0)))),
        );
    } else if tuned.is_some() {
        ini.wrong.borrow_mut().insert("shadowtune".to_owned());
    }
    if shadows.contains(&Some(false)) {
        take("graphics.shadow_distance", Some(json!(0)));
    }
    take("graphics.lamp_shadows", number("gfx.lights.shadows.headlights"));
    take("graphics.bloom", switch("gfx.postfx.bloom"));
    let clouds = ini
        .word("gfx.clouds")
        .map(|word| fine::switch(word) != Some(false));
    take("graphics.clouds", clouds.map(Json::from));
    take("graphics.pole_numbers", switch("gfx.catenary.pole_numbers"));
    take("graphics.rail_joints", switch("gfx.railjoints"));
    take("graphics.far_supports", switch("gfx.catenary.far_supports"));
    take("graphics.model_simplify", number("gfx.models.simplify"));
    // the dust is always there in the original, which has a switch for the snow alone; off is as we have it without the key
    let snow = ini.switch("gfx.catenary.snow") == Some(true);
    take("graphics.line_dust", snow.then(|| json!("dust_and_snow")));
    take("graphics.altitude", number("gfx.atmosphere.altitude"));
    take(
        "graphics.air_kind",
        ini.word("gfx.atmosphere.aerosol")
            .map(|word| json!(word.to_lowercase())),
    );
    take("graphics.reflections", switch("gfx.envmap.enabled"));
    take("graphics.ray_tracing", switch("gfx.raytracing"));
    take("graphics.fireworks", switch("fireworks"));
    take("graphics.trees_for_flat", switch("treegenx.classic"));
    take("graphics.trees_for_models", switch("treegenx.classicmodels"));
    take("graphics.far_terrain", switch("gfx.terrain.far"));
    take("graphics.globe", switch("world.planet"));
    take("graphics.winter_textures", switch("seasons.wintertextures"));
    // the original takes any other word for the first
    let season = ini.word("treegenx.season").map(|season| {
        let known = ["spring", "summer", "autumn", "winter"];
        let found = known.iter().find(|known| season.eq_ignore_ascii_case(known));
        found.copied().unwrap_or("auto")
    });
    take("graphics.tree_season", season.map(Json::from));
    take("graphics.tree_leaves", number("treegenx.share"));
    take("graphics.tree_detail", switch("treegenx.detail"));
    take("graphics.tree_wind", switch("treegenx.wind"));
    take("graphics.tree_translucency", switch("treegenx.translucency"));
    take("graphics.tree_simple_shadows", switch("treegenx.shadowlod"));
    take("graphics.tree_fade", switch("treegenx.lodfade"));

    take("sound.enabled", switch("soundenabled"));
    take("sound.master", number("sound.volume"));
    take("sound.vehicle", number("sound.volume.vehicle"));
    take("sound.environment", number("sound.volume.positional"));
    take("sound.ambient", number("sound.volume.ambient"));
    take("sound.radio", number("sound.volume.radio"));
    // `stereo-basic` comes to the same as `stereo`. For headphones the original has a switch of its own, which counts when the
    // output isn't told.
    let around = ini.of("sound.hrtf", |word| {
        if word == "auto" {
            Some(false)
        } else {
            fine::switch(word)
        }
    });
    let output = ini.word("sound.outputmode").map(str::to_lowercase);
    let output = match output.as_deref() {
        None | Some("auto") if around == Some(true) => Some("headphones"),
        Some("stereo-basic") => Some("stereo"),
        output => output,
    };
    take("sound.output", output.map(Json::from));
    let device = ini.all("sound.openal.renderer").map(|words| words.join(" "));
    // its library puts its own name before that of the device
    let device = device.map(|name| {
        name.trim_matches('"')
            .trim_start_matches("OpenAL Soft on ")
            .to_owned()
    });
    take("sound.device", device.map(Json::from));
    take("sound.voices", number("sound.maxsources"));
    take("sound.doppler", number("sound.doppler"));
    take("sound.muffling", switch("sound.efx.lowpass"));
    take("sound.air_absorption", number("sound.efx.airabsorption"));
    let limiter = ini.of("sound.limiter", |word| {
        if word == "auto" {
            Some(true)
        } else {
            fine::switch(word)
        }
    });
    take("sound.limiter", limiter.map(Json::from));
    let resampler = ini
        .all("sound.resampler")
        .map(|words| words.join(" ").to_lowercase());
    let resampler = resampler.and_then(|name| {
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        // the library has many, and here is one of each kind
        let kinds: [(&[&str], &str); 4] = [
            (&["sinc"], "sinc"),
            (&["cubic", "gauss", "spline"], "cubic"),
            (&["linear"], "linear"),
            (&["nearest", "point"], "nearest"),
        ];
        let found = kinds.iter().find(|(words, _)| has(words)).map(|(_, kind)| *kind);
        if found.is_none() && !name.is_empty() {
            ini.wrong.borrow_mut().insert("sound.resampler".to_owned());
        }
        found
    });
    take("sound.resampler", resampler.map(Json::from));
    take("sound.mixing_rate", number("sound.frequency"));
    take("sound.captions", switch("gui.showtranscripts"));
    take("sound.receiver", switch("fmradio.enabled"));
    take("sound.receiver_clean", switch("fmradio.cleansound"));
    take(
        "sound.receiver_stations",
        ini.word("fmradio.stations").map(Json::from),
    );
    // off, or how loud
    let singing = ini.of("sound.railsinging", |word| {
        fine::switch(word).or_else(|| finite(word).map(|gain| gain > 0.0))
    });
    take("sound.rail_singing", singing.map(Json::from));

    take("interface.scale", number("ui.scale"));
    take("interface.background", number("ui.bg.opacity"));
    take("interface.pause_in_background", switch("inactivepause"));
    take("interface.brake_speed", number("brakespeed"));
    take("interface.brake_step", number("brakestep"));

    // without wires loaded no engine could run by them
    let wires = ini.switch("loadtraction").unwrap_or(true);
    let live = ini
        .switch("livetraction")
        .map(|live| live && wires)
        .or((!wires).then_some(false));
    take("realism.wire_power", live.map(Json::from));
    take("realism.pantographs_break", switch("enabletraction"));
    take("realism.friction", number("friction"));
    let couplers = ini.of("couplerphysics", |word| {
        if word == "all" {
            Some((true, true))
        } else {
            fine::switch(word).map(|on| (on, false))
        }
    });
    take("realism.couplers_break", couplers.map(|(on, _)| Json::from(on)));
    let model = ini.of("physics.derailment", |word| match word {
        "old" | "new" | "monitor" => Some(word.to_owned()),
        word => fine::switch(word).map(|on| if on { "new" } else { "off" }.to_owned()),
    });
    take(
        "realism.derailments",
        model.as_ref().map(|model| json!(model != "off")),
    );
    take("realism.switch_damage", switch("physics.derailment.runthrough"));
    take("realism.slippery_rails", switch("physics.weather"));
    take("realism.animals", switch("deer"));
    take("realism.shunter", switch("ai.trainman"));
    let mut rules = ini.fine(fine::RULES);
    // `all` joins the vehicles of the computer's trains, too
    if couplers == Some((true, true)) {
        rules.push("couplerphysics all".to_owned());
    }
    rules.extend(
        model
            .filter(|model| matches!(&**model, "old" | "monitor"))
            .map(|model| format!("physics.derailment {model}")),
    );
    take(
        "realism.fine",
        (!rules.is_empty()).then(|| json!(rules.join("; "))),
    );
    let picture = ini.fine(fine::PICTURE);
    take(
        "graphics.fine",
        (!picture.is_empty()).then(|| json!(picture.join("; "))),
    );
    take("realism.crash_damage", switch("crashdamage"));
    take("general.scripts", switch("python.enabled"));
    take("general.recordings", switch("blackbox"));
    take("general.autosave_minutes", number("autosave"));
    take("general.live_weather_interval", number("weather.live.interval"));
    take("general.live_weather_clock", switch("weather.live.locktime"));
    take("general.random_seed", ini.word("randomseed").map(Json::from));
    take("general.odometer_days", number("odometer.expiry"));
    let logs = [ini.switch("physicslog"), ini.switch("physicslog.trains")];
    let log = match logs {
        [Some(true), _] => Some("all"),
        [_, Some(true)] => Some("trains"),
        [None, None] => None,
        _ => Some("off"),
    };
    take("general.physics_log", log.map(Json::from));
    take("general.regions", switch("world.regions"));
    take("general.regions_release", switch("world.regions.release"));
    // `shakefactor BF RL UD`: mean of the up to three multipliers, 0 to 1
    let shake = ini.all("shakefactor").and_then(|words| {
        let mut sum = 0.0;
        let mut count = 0_u32;
        for word in words.iter().take(3) {
            if let Some(value) = word.parse::<f64>().ok().filter(|value| value.is_finite()) {
                sum += value.max(0.0);
                count += 1;
            }
        }
        (count > 0).then(|| Json::from((sum / f64::from(count)).clamp(0.0, 1.0)))
    });
    take("general.cab_shake", shake);
    let phone_port = ini.number("remotetimetable.port").map(|port| {
        let port = port.round() as i64;
        Json::from(if (1..=65_535).contains(&port) { port } else { 7424 })
    });
    take("general.phone_port", phone_port);
    found
}

/// The settings an `eu07.ini` has, by their ids, for who wants them for one run and not for good. Its keys and desks are left.
pub fn read_lent(file: &Path) -> Result<Vec<(String, Json)>> {
    let missing = || say!("settings.no_ini", path = file.display());
    let name = file.file_name().ok_or_else(missing)?.to_string_lossy();
    let folder = file.parent().unwrap_or(Path::new(""));
    let ini = IniFile::read(&name, |name| read_file(&folder.join(name))).ok_or_else(missing)?;
    let found = counterparts(&Entries::read(ini.bytes()));
    Ok(found
        .into_iter()
        .map(|(id, value)| (id.to_owned(), value))
        .collect())
}

/// A file, but no more than the limit of it.
fn read_file(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(LIMIT)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// Whether there are texts in the language of the code.
fn speaks(code: &str) -> bool {
    matches!(code, "pl" | "en")
}

/// Takes over what has a counterpart from the files in the folder of the original. Only what is there changes.
pub fn import(root: &Path, settings: &mut Settings, input: &mut InputConfig) -> Result<Imported> {
    let mut imported = Imported::default();
    // an `include` takes another file in, and nothing from outside of the folder is asked for
    let whole = |name: &str| IniFile::read(name, |name| read_file(&root.join(name)));
    let ini =
        whole("eu07.ini").ok_or_else(|| say!("settings.no_ini", path = root.join("eu07.ini").display()))?;
    let mut files: Vec<String> = ini.files().to_vec();
    let entries = Entries::read(ini.bytes());
    let note = |message| Notice {
        level: Level::Note,
        message,
    };
    for (id, value) in counterparts(&entries) {
        let before = settings.clone();
        match settings.set(id, &value) {
            Ok(()) if *settings != before => imported.settings.push(id.to_owned()),
            Ok(()) => {}
            Err(failure) => imported.notices.push(note(failure.message)),
        }
    }
    if entries
        .word("lang")
        .is_some_and(|code| !speaks(&code.to_lowercase()))
    {
        imported.notices.push(note(say!("settings.left.language")));
    }

    let mut warnings: Vec<(String, Warning)> = Vec::new();
    if let Some(scale) = entries.number("mousescale").filter(|scale| *scale != 0.0) {
        input.mouse.sensitivity = (scale.abs() / MOUSE_SCALE).clamp(0.05, 20.0);
        // a minus in front of the second number turns it round
        let second = entries.all("mousescale").and_then(|words| finite(words.get(1)?));
        input.mouse.invert_y = second.is_some_and(|scale| scale < 0.0);
    }
    let (desk, mut more) = read_desk_settings(ini.bytes());
    input.desk = desk;
    let (head, others) = read_head_settings(ini.bytes());
    input.head = head;
    more.extend(others);
    let (motion, others) = read_motion_settings(ini.bytes());
    input.motion = motion;
    more.extend(others);
    let (card, lamps, others) = read_card_settings(ini.bytes());
    input.card = card;
    input.lock_lamps = lamps;
    more.extend(others);
    warnings.extend(ini.trace(more));
    if let Some(file) = whole("eu07_input-keyboard.ini") {
        let keyboard = KeyboardIni::read(file.bytes());
        let mut all = keyboard.warnings.clone();
        for context in Context::ALL {
            all.extend(keyboard.apply(input.keys_mut(context)));
        }
        files.extend_from_slice(file.files());
        warnings.extend(file.trace(all));
    }
    if let Some(file) = whole("eu07_input-mouse.ini") {
        let more = read_mouse_ini(file.bytes(), input.keys_mut(Context::Driving));
        files.extend_from_slice(file.files());
        warnings.extend(file.trace(more));
    }
    let gamepads = entries.switch("input.gamepad") != Some(false);
    if let Some(file) = whole("eu07_input-gamepad.ini").filter(|_| gamepads) {
        let (driving, more) = read_gamepad_ini(file.bytes());
        // it is for whatever gamepad there is
        input.pads.retain(|pad| pad.device.is_some());
        input.pads.push(PadConfig {
            driving,
            ..PadConfig::default()
        });
        files.extend_from_slice(file.files());
        warnings.extend(file.trace(more));
    }
    if !gamepads {
        // no switch here: gamepads are there and do nothing
        input.pads = vec![PadConfig {
            driving: PadMap::default(),
            walking: PadMap::default(),
            ..PadConfig::default()
        }];
    }
    if let Some(file) = whole("eu07_input-uart.ini") {
        let (pins, more) = read_uart_ini(file.bytes());
        input.desk.pins = pins;
        files.extend_from_slice(file.files());
        warnings.extend(file.trace(more));
    }
    for file in files {
        if !imported.files.contains(&file) {
            imported.files.push(file);
        }
    }
    imported.notices.extend(classic::left(&entries));
    let mut said: BTreeMap<&str, usize> = BTreeMap::new();
    for (file, warning) in &warnings {
        let count = said.entry(file).or_default();
        *count += 1;
        if *count <= 20 {
            imported.notices.push(note(say!(
                "settings.ini_warning",
                file = &**file,
                reason = Message::plain(warning.to_string())
            )));
        }
    }
    Ok(imported)
}
