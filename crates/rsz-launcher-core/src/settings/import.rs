// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp
//! Taking over the settings of the original from its `eu07.ini` and the files of keys beside it.

use std::collections::BTreeMap;
use std::path::Path;

use rsz_input::{
    Context, InputConfig, KeyboardIni, PadConfig, Warning, read_desk_settings, read_gamepad_ini,
    read_head_settings, read_motion_settings, read_mouse_ini, read_uart_ini,
};
use rsz_text::decode;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::Settings;
use crate::text::{Level, Message, Notice, Result, say};

/// The largest of these files.
const LIMIT: u64 = 4 << 20;
/// How fast the original turns the view without an entry on it.
const MOUSE_SCALE: f64 = 1.5;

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
    let text = decode(bytes);
    let mut entries = BTreeMap::new();
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or_default();
        let mut words = line
            .split(|letter: char| letter.is_whitespace() || letter == ';')
            .filter(|word| !word.is_empty());
        if let Some(key) = words.next() {
            entries.insert(key.to_lowercase(), words.map(str::to_owned).collect());
        }
    }
    entries
}

/// Entries of the ini by themselves.
struct Entries(BTreeMap<String, Vec<String>>);

impl Entries {
    fn word(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.first().map(String::as_str)
    }

    fn switch(&self, key: &str) -> Option<bool> {
        match self.word(key)?.to_ascii_lowercase().as_str() {
            "yes" | "true" | "1" => Some(true),
            "no" | "false" | "0" => Some(false),
            _ => None,
        }
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.word(key)?
            .parse()
            .ok()
            .filter(|number: &f64| number.is_finite())
    }
}

/// The settings which have a counterpart here, with their values.
fn counterparts(ini: &Entries) -> Vec<(&'static str, Json)> {
    let mut found = Vec::new();
    let mut take = |id: &'static str, value: Option<Json>| {
        found.extend(value.map(|value| (id, value)));
    };
    let switch = |key: &str| ini.switch(key).map(Json::from);
    let number = |key: &str| ini.number(key).map(Json::from);

    take(
        "general.language",
        ini.word("lang").map(|code| json!(code.to_lowercase())),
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
    take("graphics.max_fps", number("targetfps"));
    take("graphics.field_of_view", number("fieldofview"));
    let samples = ini.number("multisampling").map(|level| match level as i64 {
        ..=0 => "none",
        1 => "samples2",
        2 => "samples4",
        _ => "samples8",
    });
    take("graphics.anti_aliasing", samples.map(Json::from));
    take("graphics.anisotropy", number("anisotropicfiltering"));
    if ini.switch("gfx.shadowmap.enabled") == Some(false) {
        take("graphics.shadow_distance", Some(json!(0)));
    }
    take("graphics.reflections", switch("gfx.envmap.enabled"));
    take("graphics.trees_for_flat", switch("treegenx.classic"));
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
    // `uhj` and `stereo-basic` have no counterpart, and the two kinds of stereo come to the same
    let output = ini
        .word("sound.outputmode")
        .map(|word| match &*word.to_lowercase() {
            "stereo-basic" | "uhj" => "stereo".to_owned(),
            // the original has a switch of its own for it
            "auto"
                if ini
                    .word("sound.hrtf")
                    .is_some_and(|word| word.eq_ignore_ascii_case("on")) =>
            {
                "headphones".to_owned()
            }
            word => word.to_owned(),
        });
    take("sound.output", output.map(Json::from));

    take("interface.scale", number("ui.scale"));
    take("interface.background", number("ui.bg.opacity"));
    take("interface.pause_in_background", switch("inactivepause"));

    // without wires loaded no engine could run by them
    let wires = ini.switch("loadtraction").unwrap_or(true);
    let live = ini
        .switch("livetraction")
        .map(|live| live && wires)
        .or((!wires).then_some(false));
    take("realism.wire_power", live.map(Json::from));
    take("realism.pantographs_break", switch("enabletraction"));
    take("realism.friction", number("friction"));
    // `all` joins the vehicles of the computer's trains, too
    let couplers = ini
        .word("couplerphysics")
        .map(|word| !matches!(word.to_lowercase().as_str(), "no" | "false" | "0"));
    take("realism.couplers_break", couplers.map(Json::from));
    take("realism.crash_damage", switch("crashdamage"));
    take("general.scripts", switch("python.enabled"));
    // `shakefactor BF RL UD`: mean of the up to three multipliers, 0 to 1
    let shake = ini.0.get("shakefactor").and_then(|words| {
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
    found
}

/// Takes over what has a counterpart from the files in the folder of the original. Only what is there changes.
pub fn import(root: &Path, settings: &mut Settings, input: &mut InputConfig) -> Result<Imported> {
    let mut imported = Imported::default();
    let read = |name: &str| {
        use std::io::Read;
        let mut bytes = Vec::new();
        let file = std::fs::File::open(root.join(name)).ok()?;
        file.take(LIMIT).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    };
    let ini =
        read("eu07.ini").ok_or_else(|| say!("settings.no_ini", path = root.join("eu07.ini").display()))?;
    imported.files.push("eu07.ini".to_owned());
    for (id, value) in counterparts(&Entries(read_ini(&ini))) {
        let before = settings.clone();
        match settings.set(id, &value) {
            Ok(()) if *settings != before => imported.settings.push(id.to_owned()),
            Ok(()) => {}
            Err(failure) => imported.notices.push(Notice {
                level: Level::Note,
                message: failure.message,
            }),
        }
    }

    let mut warnings: Vec<(&str, Vec<Warning>)> = Vec::new();
    let entries = Entries(read_ini(&ini));
    if let Some(scale) = entries.number("mousescale").filter(|scale| *scale != 0.0) {
        input.mouse.sensitivity = (scale.abs() / MOUSE_SCALE).clamp(0.05, 20.0);
        // a minus in front of the second number turns it round
        let second = entries
            .0
            .get("mousescale")
            .and_then(|words| words.get(1)?.parse::<f64>().ok());
        input.mouse.invert_y = second.is_some_and(|scale| scale < 0.0);
    }
    let (desk, more) = read_desk_settings(&ini);
    input.desk = desk;
    warnings.push(("eu07.ini", more));
    let (head, more) = read_head_settings(&ini);
    input.head = head;
    warnings.push(("eu07.ini", more));
    let (motion, more) = read_motion_settings(&ini);
    input.motion = motion;
    warnings.push(("eu07.ini", more));
    if let Some(bytes) = read("eu07_input-keyboard.ini") {
        let keyboard = KeyboardIni::read(&bytes);
        let mut all = keyboard.warnings.clone();
        for context in Context::ALL {
            all.extend(keyboard.apply(input.keys_mut(context)));
        }
        warnings.push(("eu07_input-keyboard.ini", all));
    }
    if let Some(bytes) = read("eu07_input-mouse.ini") {
        warnings.push((
            "eu07_input-mouse.ini",
            read_mouse_ini(&bytes, input.keys_mut(Context::Driving)),
        ));
    }
    if let Some(bytes) = read("eu07_input-gamepad.ini") {
        let (driving, more) = read_gamepad_ini(&bytes);
        // it is for whatever gamepad there is
        input.pads.retain(|pad| pad.device.is_some());
        input.pads.push(PadConfig {
            driving,
            ..PadConfig::default()
        });
        warnings.push(("eu07_input-gamepad.ini", more));
    }
    if let Some(bytes) = read("eu07_input-uart.ini") {
        let (pins, more) = read_uart_ini(&bytes);
        input.desk.pins = pins;
        warnings.push(("eu07_input-uart.ini", more));
    }
    for (file, list) in warnings {
        if !imported.files.iter().any(|known| known == file) {
            imported.files.push(file.to_owned());
        }
        let said = list.iter().take(20).map(|warning| Notice {
            level: Level::Note,
            message: say!(
                "settings.ini_warning",
                file = file,
                reason = Message::plain(warning.to_string())
            ),
        });
        imported.notices.extend(said);
    }
    Ok(imported)
}
