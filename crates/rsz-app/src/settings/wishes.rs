// SPDX-License-Identifier: MPL-2.0
//! What the player can choose of the picture beside the settings of `rsz-launcher-core`: the upscaler, the frames to hold, the marks of a lens, and
//! single effects. They are kept in a file of their own beside those, and given to a screen in the words of the launcher's settings, so whoever
//! draws one kind draws the other: [`Wishes::section`].

use std::collections::BTreeMap;

use rsz_launcher_core::settings::{Choice, Section, Setting, SettingKind, Settings};
use rsz_render::lamps::DarkPlaces;
use rsz_render::picture::WhiteBalance;
use rsz_render::upscaling::Method;
use rsz_render::{AntiAliasing, Settings as Rendered};
use rsz_vfs::UserDir;
use serde_json::Value as Json;

use crate::screens::pages::Page;
use crate::text::say;

/// The file they are kept in, in the folder of the settings.
const FILE: &str = "picture.json";
/// What the ids of all of them begin with.
pub const SECTION: &str = "lens";
/// The longest time the shutter is open, seconds: a 60th.
const SHUTTER: f64 = 1.0 / 60.0;
/// The widest fringes, as a share of the way from the middle of the picture.
const FRINGES: f64 = 0.012;

/// What a wish takes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Switch,
    /// From, to, in steps of.
    Number(f64, f64, f64),
    Whole(f64, f64, f64),
    Choice(&'static [&'static str]),
}

/// All there are: the name in the section, what it takes, whether it goes by the quality until the player says otherwise, and whether only those
/// who look for it need it.
const ALL: [(&str, Kind, bool, bool); 22] = [
    (
        "upscaler",
        Kind::Choice(if cfg!(target_os = "macos") {
            &["off", "blend", "fsr", "dlss", "metalfx"]
        } else {
            &["off", "blend", "fsr", "dlss"]
        }),
        true,
        false,
    ),
    ("sharpness", Kind::Number(0.0, 1.0, 0.05), true, true),
    ("hold", Kind::Whole(0.0, 240.0, 10.0), false, false),
    ("least_scale", Kind::Number(0.25, 1.0, 0.05), true, true),
    ("motion_blur", Kind::Number(0.0, 1.0, 0.1), false, false),
    ("fringes", Kind::Number(0.0, 1.0, 0.1), false, false),
    ("white", Kind::Choice(&["neutral", "warm"]), false, false),
    ("occlusion", Kind::Switch, true, true),
    ("mirrors", Kind::Switch, true, true),
    ("dark_places", Kind::Switch, true, true),
    ("cab_light", Kind::Switch, true, true),
    ("glare_fade", Kind::Switch, true, true),
    ("clouds_in_depth", Kind::Switch, true, true),
    ("hide_covered", Kind::Switch, true, true),
    ("cab_eye", Kind::Switch, true, true),
    ("weather_exposure", Kind::Switch, true, true),
    ("headlight_picture", Kind::Switch, true, true),
    ("fog_dark", Kind::Switch, true, true),
    ("fixed_daylight", Kind::Switch, false, true),
    ("small_casters", Kind::Whole(0.0, 16.0, 1.0), false, true),
    ("shadow_rank", Kind::Whole(1.0, 3.0, 1.0), true, true),
    ("plant_shade", Kind::Switch, false, true),
];

/// The wishes of the player. What isn't in here goes by the quality, or is off.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wishes(BTreeMap<&'static str, Json>);

fn find(id: &str) -> Option<(&'static str, Kind, bool)> {
    let name = id.strip_prefix(SECTION)?.strip_prefix('.')?;
    let found = ALL.iter().find(|(own, ..)| *own == name)?;
    Some((found.0, found.1, found.2))
}

/// The value as it is kept, a number in its range. Nothing when it doesn't fit.
fn checked(kind: Kind, value: &Json) -> Option<Json> {
    match kind {
        Kind::Switch => value.is_boolean().then(|| value.clone()),
        Kind::Choice(choices) => choices.contains(&value.as_str()?).then(|| value.clone()),
        Kind::Number(least, most, _) => {
            let number = value.as_f64().filter(|number| number.is_finite())?;
            Some(number.clamp(least, most).into())
        }
        Kind::Whole(least, most, _) => {
            let number = value.as_f64().filter(|number| number.is_finite())?;
            Some((number.round().clamp(least, most) as i64).into())
        }
    }
}

/// The value of one which doesn't go by the quality, before the player has chosen.
fn usual(kind: Kind, by_quality: bool) -> Json {
    match kind {
        _ if by_quality => Json::Null,
        Kind::Switch => false.into(),
        Kind::Number(least, ..) => least.into(),
        Kind::Whole(least, ..) => (least as i64).into(),
        Kind::Choice(choices) => choices.first().copied().unwrap_or_default().into(),
    }
}

impl Wishes {
    /// Whether an id is one of these and not of the launcher's settings.
    pub fn has(id: &str) -> bool {
        find(id).is_some()
    }

    /// Changes one. Null leaves it to the quality. False: there is no such wish, or it doesn't take the value.
    pub fn set(&mut self, id: &str, value: &Json) -> bool {
        let Some((name, kind, _)) = find(id) else {
            return false;
        };
        if value.is_null() {
            self.0.remove(name);
            return true;
        }
        let checked = checked(kind, value);
        let fits = checked.is_some();
        self.0.extend(checked.map(|value| (name, value)));
        fits
    }

    /// Reads them from the folder of the settings. What can't be read is left out.
    pub fn load(dir: &UserDir) -> Self {
        let mut wishes = Self::default();
        if !dir.exists(FILE) {
            return wishes;
        }
        let read = dir.read(FILE, 64 << 10).ok();
        let Some(Json::Object(values)) = read.and_then(|bytes| serde_json::from_slice(&bytes).ok()) else {
            tracing::warn!("{FILE} can't be read, so the picture is as usual");
            return wishes;
        };
        for (name, value) in &values {
            if !wishes.set(&format!("{SECTION}.{name}"), value) {
                tracing::warn!("{FILE}: {name} doesn't take {value}");
            }
        }
        wishes
    }

    /// Writes them into the folder of the settings.
    pub fn save(&self, dir: &UserDir) -> Result<(), rsz_vfs::Error> {
        let values: serde_json::Map<String, Json> = self
            .0
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect();
        dir.write(FILE, Json::Object(values).to_string().as_bytes())
    }

    /// All of them as a section of the settings, with the names of their choices, for a screen.
    pub fn section(&self) -> Section {
        let setting = |(name, kind, by_quality, advanced): &(&'static str, Kind, bool, bool)| {
            let id = format!("{SECTION}.{name}");
            let own = usual(*kind, *by_quality);
            let number = |least: f64, most: f64, step: f64, whole| SettingKind::Number {
                least,
                most,
                step,
                whole,
            };
            Setting {
                name: say(&id),
                help: say(&format!("{id}.help")),
                kind: match *kind {
                    Kind::Switch => SettingKind::Switch,
                    Kind::Number(least, most, step) => number(least, most, step, false),
                    Kind::Whole(least, most, step) => number(least, most, step, true),
                    Kind::Choice(choices) => SettingKind::Choice {
                        choices: choices
                            .iter()
                            .map(|choice| Choice {
                                value: (*choice).to_owned(),
                                name: say(&format!("{id}.{choice}")),
                            })
                            .collect(),
                    },
                },
                by_quality: *by_quality,
                advanced: *advanced,
                value: self.0.get(name).cloned().unwrap_or_else(|| own.clone()),
                usual: own,
                id,
            }
        };
        Section {
            id: SECTION.to_owned(),
            name: say(SECTION),
            settings: ALL.iter().map(setting).collect(),
        }
    }

    fn number(&self, name: &str) -> Option<f64> {
        self.0.get(name)?.as_f64()
    }

    fn switch(&self, name: &str) -> Option<bool> {
        self.0.get(name)?.as_bool()
    }

    fn word(&self, name: &str) -> Option<&str> {
        self.0.get(name)?.as_str()
    }

    /// Lays them over the settings of the renderer. `settings`: those of the launcher these were made of.
    pub fn over(&self, settings: &Settings, mut made: Rendered) -> Rendered {
        let of_quality = Rendered::of(super::quality(settings));
        let method = match self.word("upscaler") {
            Some("blend") => Some(Method::Blend),
            Some("fsr") => Some(Method::Fsr),
            Some("dlss") => Some(Method::Dlss),
            Some("metalfx") => Some(Method::MetalFx),
            _ => None,
        };
        let hold = self.number("hold").filter(|frames| *frames > 0.0);
        if let Some(method) = method {
            made.upscaling.method = method;
        }
        // the last frames are needed for either, unless the player wants another way against the stairs, or none
        let is_free = settings.graphics.anti_aliasing.is_none() && self.word("upscaler") != Some("off");
        if is_free && (method.is_some() || hold.is_some()) {
            made.anti_aliasing = AntiAliasing::Temporal;
        }
        // off here is off, whatever the other settings say of upscaling
        if self.word("upscaler") == Some("off") && settings.graphics.anti_aliasing.is_none() {
            made.anti_aliasing = of_quality.anti_aliasing;
        }
        if let Some(frames) = hold {
            made.upscaling.frame_time = Some(super::frame_time(frames));
        }
        if let Some(sharpness) = self.number("sharpness") {
            made.upscaling.sharpness = sharpness as f32;
        }
        if let Some(least) = self.number("least_scale") {
            made.upscaling.least_scale = least as f32;
        }
        let picture = &mut made.picture;
        if let Some(share) = self.number("motion_blur") {
            picture.motion_blur = (share * SHUTTER) as f32;
        }
        if let Some(share) = self.number("fringes") {
            picture.fringes = (share * FRINGES) as f32;
        }
        match self.word("white") {
            Some("warm") => picture.white = WhiteBalance::WARM,
            Some(_) => picture.white = WhiteBalance::NEUTRAL,
            None => {}
        }
        let high = Rendered::of(rsz_render::Quality::High);
        // what is switched on at a level which leaves it out is as at High
        let level = |level: u32, high: u32| if level > 0 { level } else { high };
        if let Some(on) = self.switch("occlusion") {
            let own = level(
                of_quality.picture.occlusion_directions,
                high.picture.occlusion_directions,
            );
            picture.occlusion_directions = if on { own } else { 0 };
        }
        if let Some(on) = self.switch("mirrors") {
            let own = level(of_quality.picture.reflection_steps, high.picture.reflection_steps);
            picture.reflection_steps = if on { own } else { 0 };
        }
        if let Some(on) = self.switch("hide_covered") {
            picture.hide_covered = on;
        }
        let lamps = &mut made.lamp_effects;
        match self.switch("dark_places") {
            Some(false) => lamps.dark_places = DarkPlaces::Off,
            Some(true) if lamps.dark_places == DarkPlaces::Off => lamps.dark_places = DarkPlaces::Near,
            _ => {}
        }
        if let Some(on) = self.switch("cab_light") {
            let own = level(of_quality.lamp_effects.cab_light, high.lamp_effects.cab_light);
            lamps.cab_light = if on { own } else { 0 };
        }
        if let Some(on) = self.switch("glare_fade") {
            lamps.glare_fade = on;
        }
        if let Some(rank) = self.number("shadow_rank") {
            made.shadow_rank = rank as i32;
        }
        if let Some(on) = self.switch("plant_shade") {
            made.nature.plant_shade = on;
        }
        let look = &mut made.look;
        if let Some(on) = self.switch("cab_eye") {
            look.cab_eye = on;
        }
        if let Some(on) = self.switch("weather_exposure") {
            look.weather_exposure = on;
        }
        if let Some(on) = self.switch("headlight_picture") {
            look.headlight_picture = on;
        }
        look.fixed_daylight = self.switch("fixed_daylight").unwrap_or(false);
        if let Some(texels) = self.number("small_casters") {
            look.small_casters = texels as f32;
        }
        if let Some(on) = self.switch("fog_dark") {
            made.sky_volume.fog_dark = on;
        }
        match self.switch("clouds_in_depth") {
            Some(false) => made.sky_volume.clouds = false,
            Some(true) if !made.sky_volume.clouds => {
                made.clouds = true;
                let medium = Rendered::of(rsz_render::Quality::Medium).sky_volume;
                made.sky_volume = rsz_render::sky_volume::SkyVolumeSettings {
                    fog: made.sky_volume.fog,
                    ..medium
                };
            }
            _ => {}
        }
        made
    }
}

impl Page for Wishes {
    fn section(&self) -> Section {
        Wishes::section(self)
    }

    fn set(&mut self, id: &str, value: &Json) -> bool {
        Wishes::set(self, id, value)
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_finds_a_name_for_everything() {
        let section = Wishes::default().section();
        assert_eq!(section.settings.len(), ALL.len());
        for setting in &section.settings {
            for message in [&setting.name, &setting.help] {
                assert!(
                    !message.pl.is_empty() && message.pl != message.key,
                    "{}",
                    message.key
                );
            }
            assert_eq!(setting.value, setting.usual);
            assert_eq!(setting.by_quality, setting.usual.is_null(), "{}", setting.id);
        }
    }

    #[test]
    fn nothing_is_changed_without_a_wish() {
        let settings = Settings::default();
        let made = super::super::of_renderer(&settings);
        assert_eq!(Wishes::default().over(&settings, made.clone()), made);
    }

    #[test]
    fn the_shades_of_plants_of_an_ini_stay_unless_the_player_wishes_otherwise() {
        let mut settings = Settings::default();
        settings.graphics.fine = "gfx.grass.light yes".into();
        let shaded = |wishes: &Wishes| {
            let made = wishes.over(&settings, super::super::of_renderer(&settings));
            made.nature.plant_shade
        };
        let mut wishes = Wishes::default();
        assert!(shaded(&wishes));
        assert!(wishes.set("lens.plant_shade", &false.into()));
        assert!(!shaded(&wishes));
    }

    #[test]
    fn a_wish_holds_over_the_quality() {
        let mut settings = Settings::default();
        let mut wishes = Wishes::default();
        for (id, value) in [
            ("lens.upscaler", Json::from("fsr")),
            ("lens.hold", 60.into()),
            ("lens.motion_blur", 0.5.into()),
            ("lens.mirrors", false.into()),
        ] {
            assert!(wishes.set(id, &value), "{id}");
        }
        // which a Mac alone has
        assert_eq!(
            Wishes::default().set("lens.upscaler", &"metalfx".into()),
            cfg!(target_os = "macos")
        );
        assert!(!wishes.set("lens.upscaler", &"xess".into()) && !wishes.set("graphics.bloom", &true.into()));
        let over = |settings: &Settings| wishes.over(settings, super::super::of_renderer(settings));
        let made = over(&settings);
        assert_eq!(made.anti_aliasing, AntiAliasing::Temporal);
        assert!((made.upscaling.frame_time.unwrap_or_default() - 15.0).abs() < 0.01);
        assert_eq!(made.picture.reflection_steps, 0);
        assert!((made.picture.motion_blur - 1.0 / 120.0).abs() < 1e-6);
        // who chose samples keeps them
        settings.graphics.anti_aliasing = Some(rsz_launcher_core::settings::AntiAliasing::Samples4);
        assert_eq!(over(&settings).anti_aliasing, AntiAliasing::Samples(4));
    }

    #[test]
    fn every_wish_changes_the_picture() {
        let settings = Settings::default();
        for (name, kind, ..) in ALL {
            let values: Vec<Json> = match kind {
                Kind::Switch => vec![true.into(), false.into()],
                Kind::Number(least, most, _) | Kind::Whole(least, most, _) => vec![least.into(), most.into()],
                Kind::Choice(choices) => choices.iter().map(|choice| (*choice).into()).collect(),
            };
            let made = values.iter().map(|value| {
                let mut wishes = Wishes::default();
                assert!(wishes.set(&format!("{SECTION}.{name}"), value), "{name}: {value}");
                format!(
                    "{:?}",
                    wishes.over(&settings, super::super::of_renderer(&settings))
                )
            });
            let made: std::collections::HashSet<String> = made.collect();
            assert!(made.len() > 1, "nobody reads {name}");
        }
    }

    #[test]
    fn they_come_back_from_the_disk() {
        let folder = tempfile::tempdir().expect("a folder");
        let dir = UserDir::open(folder.path(), &[]).expect("a folder of the player");
        assert_eq!(Wishes::load(&dir), Wishes::default());
        let mut wishes = Wishes::default();
        wishes.set("lens.white", &"warm".into());
        wishes.set("lens.sharpness", &7.into());
        wishes.save(&dir).expect("it is written");
        let read = Wishes::load(&dir);
        assert_eq!(read, wishes);
        assert_eq!(read.number("sharpness"), Some(1.0), "in its range");
        dir.write(FILE, b"{ \"white\": 3, \"hold\": ")
            .expect("it is written");
        assert_eq!(Wishes::load(&dir), Wishes::default());
    }
}
