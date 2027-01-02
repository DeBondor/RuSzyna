// SPDX-License-Identifier: MPL-2.0
//! The settings of the player.
//!
//! The file `settings.toml` holds only what differs from the usual, so that better defaults of a later version reach
//! everybody who hasn't chosen otherwise. A wrong entry is left out with a word on it, and the rest counts. The keys are in a
//! file of their own, `keys.toml`: see [`keys`].

mod classic;
pub mod fine;
mod import;
mod info;
pub mod keys;
mod presets;
pub mod views;

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

pub use import::{Imported, import, read_ini, read_lent};
pub use info::{Choice, Section, Setting, SettingKind, is_valid, search, sections};
pub use presets::{Realism, realism, set_realism, suggested_quality};

use crate::store::read_or_set_aside;
use crate::text::{Language, Level, Notice, Result, say};

/// The file of the settings.
const FILE: &str = "settings.toml";

/// How well the player knows the game, as they said at the first start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Experience {
    /// Never drove here. Easy rules, hints, and a lesson first.
    #[default]
    FirstTime,
    /// Knows the beginning.
    PlayedALittle,
    /// Needs no help.
    KnowMyWay,
}

/// The language of the program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageChoice {
    /// That of the system.
    #[default]
    Auto,
    /// Polish.
    Pl,
    /// English.
    En,
}

/// How much the graphics card has to do. The same levels as in the renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // the names say it
pub enum Quality {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
}

/// How the game stands on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowMode {
    /// In a window.
    Windowed,
    /// Over the whole screen, and other programs come to the front at once.
    #[default]
    Borderless,
    /// The screen belongs to the game.
    Fullscreen,
}

/// Against the stairs on edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntiAliasing {
    /// Nothing.
    None,
    /// Two samples a pixel.
    Samples2,
    /// Four.
    Samples4,
    /// Eight.
    Samples8,
    /// The last pictures help.
    Temporal,
}

/// The time of the year the generated trees are made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeSeason {
    /// That of the day which is played.
    Auto,
    /// Young leaves and blossoms.
    Spring,
    /// Full crowns.
    Summer,
    /// Coloured leaves.
    Autumn,
    /// Bare branches.
    Winter,
}

/// How finely what a scenery bends along curves is drawn: bridges, buildings, platforms, walls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // the names say it
pub enum LaidModels {
    /// Not at all, which costs nothing.
    Off,
    Low,
    Medium,
    High,
    Ultra,
}

/// What floats in the air, for the colour of the sky and of the distance. The words are those of the original.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AirKind {
    /// By the place: that of the poles behind the polar circles, that of the countryside elsewhere.
    Auto,
    /// Clean land far from towns.
    Continental,
    /// The countryside.
    Rural,
    /// The soot of a town.
    Urban,
    /// The salt of the sea.
    Maritime,
    /// Dust.
    Desert,
    /// The clear air of the poles.
    Polar,
}

/// What lies on the poles and the fittings of overhead lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineDust {
    /// Nothing, which costs nothing.
    #[default]
    Off,
    /// Dust, more of it the nearer the rails are.
    Dust,
    /// The same, and snow in winter.
    DustAndSnow,
}

/// Pictures made between the drawn ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameGeneration {
    /// Only what is drawn is shown.
    #[default]
    Off,
    /// One between each two: twice as many are shown.
    X2,
    /// The same, made by Apple's MetalFX on a Mac, where the system has it. As [`FrameGeneration::X2`] elsewhere.
    #[serde(rename = "metalfx")]
    MetalFx,
}

/// How a picture drawn smaller is enlarged. The words are those of `rsz_render`, but for `dlss`, which only some builds have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Upscaling {
    /// The last pictures are blended, which is quick.
    Blend,
    /// AMD's FSR, which works on every card.
    Fsr,
    /// NVIDIA's DLSS, on GeForce RTX cards.
    Dlss,
    /// Apple's MetalFX, on a Mac.
    #[serde(rename = "metalfx")]
    MetalFx,
}

/// What the sound is mixed for. The words are those of `rsz_audio::OutputMode::name`, by which the game finds its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundOutput {
    /// What suits the device: stereo, or the speakers around if it has more channels.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    /// Everything from all sides alike.
    #[serde(rename = "mono")]
    Mono,
    /// Two speakers.
    #[serde(rename = "stereo")]
    Stereo,
    /// Headphones, with the sound as it goes around a head.
    #[serde(rename = "headphones")]
    Headphones,
    /// Two channels which hold all the sides, for a receiver which unfolds UHJ.
    #[serde(rename = "uhj")]
    Uhj,
    /// Four speakers in the corners.
    #[serde(rename = "quad")]
    Quad,
    /// Speakers around, 5.1.
    #[serde(rename = "5.1")]
    Surround51,
    /// Speakers around, 6.1.
    #[serde(rename = "6.1")]
    Surround61,
    /// Speakers around, 7.1.
    #[serde(rename = "7.1")]
    Surround71,
}

impl SoundOutput {
    /// All of them, in the order they are shown.
    pub const ALL: [Self; 9] = [
        Self::Auto,
        Self::Mono,
        Self::Stereo,
        Self::Headphones,
        Self::Uhj,
        Self::Quad,
        Self::Surround51,
        Self::Surround61,
        Self::Surround71,
    ];

    /// The word for it in the file of the settings.
    pub fn word(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Mono => "mono",
            Self::Stereo => "stereo",
            Self::Headphones => "headphones",
            Self::Uhj => "uhj",
            Self::Quad => "quad",
            Self::Surround51 => "5.1",
            Self::Surround61 => "6.1",
            Self::Surround71 => "7.1",
        }
    }
}

/// How a sound is read at another pitch or rate than its own. The words are those of `rsz_audio::Resampler::name`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundResampler {
    /// The sample before the place.
    Nearest,
    /// Between the two around it.
    Linear,
    /// A curve through four, which the library of the original takes unless told otherwise.
    #[default]
    Cubic,
    /// Sixteen samples.
    Sinc,
}

impl SoundResampler {
    /// The word for it in the file of the settings.
    pub fn word(self) -> &'static str {
        match self {
            Self::Nearest => "nearest",
            Self::Linear => "linear",
            Self::Cubic => "cubic",
            Self::Sinc => "sinc",
        }
    }
}

/// What the launcher does about newer versions of RuSzyna.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChoice {
    /// Looks for one, fetches it, and puts it in at its next start.
    #[default]
    Automatic,
    /// Looks for one and tells of it.
    Tell,
    /// Nothing, until it is asked.
    Off,
}

/// Whose physics is written down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhysicsLog {
    /// Nobody's.
    #[default]
    Off,
    /// That of every train, by the vehicle which leads it.
    Trains,
    /// That of every vehicle somebody drives.
    All,
}

macro_rules! sections {
    ($($(#[$doc:meta])* $name:ident { $($(#[$field_doc:meta])* $field:ident: $kind:ty = $default:expr,)* })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name { $($(#[$field_doc])* pub $field: $kind,)* }

        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }
    )*};
}

sections! {
    /// What fits nowhere else.
    General {
        /// The language of the program.
        language: LanguageChoice = LanguageChoice::Auto,
        /// How well the player knows the game.
        experience: Experience = Experience::FirstTime,
        /// Newer versions of RuSzyna.
        updates: UpdateChoice = UpdateChoice::Automatic,
        /// Whether the add-ons may run their programs, which draw the screens of vehicles.
        scripts: bool = true,
        /// The player agreed that the game may ask a weather service on the internet for the weather of now.
        live_weather: bool = false,
        /// Seconds between two questions for the weather of now.
        live_weather_interval: u32 = 300,
        /// With the weather of now the clock is that of now, too: the time can't go faster nor be set.
        live_weather_clock: bool = true,
        /// What all chance follows from: a number, or a word which stands for one. Empty: another one for each drive.
        random_seed: String = String::new(),
        /// The odometers of vehicles which weren't driven for so many days are forgotten.
        odometer_days: u32 = 365,
        /// Whose physics is written down while driving, for who examines it.
        physics_log: PhysicsLog = PhysicsLog::Off,
        /// The drives of the player are recorded by the black box.
        recordings: bool = true,
        /// How many recordings are kept, the newest ones.
        recordings_kept: u32 = 50,
        /// How much room they may take together, MiB.
        recordings_size: u32 = 2048,
        /// A drive is saved by itself every so many minutes, 0 for never.
        autosave_minutes: u32 = 5,
        /// How many drives saved by themselves are kept, the newest ones.
        autosaves_kept: u32 = 3,
        /// How strongly a vehicle shakes the view inside it, from 0 (off) to 1 (full).
        cab_shake: f64 = 1.0,
        /// Steam counts the time as time in MaSzyna, when that is from Steam.
        steam_hours: bool = true,
        /// Friends in Discord see what the player drives.
        discord: bool = true,
        /// Friends may come to the session of the player through Discord, or ask to.
        discord_joins: bool = true,
        /// Serves the timetable and cab screens to a phone or tablet in the local network.
        phone_view: bool = false,
        /// TCP port of the phone and tablet view; taken ports are skipped upwards.
        phone_port: u32 = 7424,
        /// Only the tracks, the wires and the places of models near trains are kept ready, for very long lines.
        regions: bool = false,
        /// Those no train has needed for five minutes are packed again.
        regions_release: bool = true,
    }
    /// The picture. A detail without a value goes by the quality.
    Graphics {
        /// The level all details go by.
        quality: Quality = Quality::High,
        /// How the game stands on the screen.
        window: WindowMode = WindowMode::Borderless,
        /// The width of the picture, 0 for that of the screen.
        width: u32 = 0,
        /// The height of the picture, 0 for that of the screen.
        height: u32 = 0,
        /// A picture waits for the screen, so that it isn't torn.
        vsync: bool = true,
        /// The most pictures a second, 0 for no limit.
        max_fps: u32 = 0,
        /// Pictures are made between the drawn ones, so that more are shown than the computer can draw.
        frame_generation: FrameGeneration = FrameGeneration::Off,
        /// The controls are read as late as they can be, so that no frame made of them stands in a queue.
        low_latency: bool = false,
        /// How wide the player sees, degrees from the top to the bottom.
        field_of_view: f64 = 45.0,
        /// The game is seen through a headset for virtual reality, if there is one.
        headset: bool = false,
        /// How much higher the eyes are in it than they would be by themselves, metres.
        headset_height: f64 = 0.0,
        /// Against the stairs on edges.
        anti_aliasing: Option<AntiAliasing> = None,
        /// How the picture gets from the size it is drawn at to that of the screen, with the temporal smoothing of edges.
        upscaling: Option<Upscaling> = None,
        /// How much edges are set off after it, from 0 to 1.
        sharpness: Option<f64> = None,
        /// The scene is drawn as large as this many pictures a second allow, 0 for always the same size.
        dynamic_fps: u32 = 0,
        /// The side of the picture the scene is drawn in, against that of the screen.
        render_scale: Option<f64> = None,
        /// How far shadows of the sun reach, metres; 0 for none.
        shadow_distance: Option<u32> = None,
        /// How many lamps cast shadows at a time.
        lamp_shadows: Option<u32> = None,
        /// Smooth things mirror the sky.
        reflections: Option<bool> = None,
        /// They show what is behind the camera and beside the picture too, followed by rays. It counts from the next start of the game.
        ray_tracing: bool = false,
        /// Clouds with light and shade.
        clouds: Option<bool> = None,
        /// Beams of headlights in fog.
        beams: Option<bool> = None,
        /// Bright things glow.
        bloom: Option<bool> = None,
        /// The distances at which models get simpler are multiplied by this.
        detail_distance: Option<f64> = None,
        /// Samples along a texture seen at an angle.
        anisotropy: Option<u32> = None,
        /// The memory of the card for textures and models, MiB.
        memory: Option<u32> = None,
        /// The level of the shadows: how sharp and how many maps of them. Their distance is a setting of its own.
        shadows: Option<Quality> = None,
        /// The level of what is worked out from the picture: shade in corners, reflections of the scene, motion blur.
        picture: Option<Quality> = None,
        /// The level of clouds, fog and shafts of light in depth.
        air: Option<Quality> = None,
        /// The level of smoke, steam, dust and sparks.
        particles: Option<Quality> = None,
        /// The level of grass, trees and terrain.
        nature: Option<Quality> = None,
        /// The level of snow, puddles, lakes and rivers.
        snow_and_water: Option<Quality> = None,
        /// The level of glare and of the light of lamps in dark places.
        lamp_light: Option<Quality> = None,
        /// The level of rain, snow and dirt on the glass of a cab.
        windscreen: Option<Quality> = None,
        /// The level of rails, sleepers and what holds them: how far each of their finer forms goes.
        track: Option<Quality> = None,
        /// How far the finer forms go of what a scenery lays along curves: bridges, buildings, platforms, walls.
        laid_models: Option<LaidModels> = None,
        /// Dust, and snow in winter, on the poles and the fittings of overhead lines.
        line_dust: LineDust = LineDust::Off,
        /// The wires near the camera cast shadows of the sun.
        wire_shadows: bool = true,
        /// Grass grows also on sceneries which know nothing of it, by the names of their textures.
        grass_everywhere: bool = false,
        /// Fireworks in the night of the New Year's Eve, from 23:45 to 00:07.
        fireworks: bool = true,
        /// Old flat trees are drawn as generated ones.
        trees_for_flat: bool = false,
        /// And so are those a scenery places as models.
        trees_for_models: bool = false,
        /// The ground goes on beyond the near one up to the horizon, coarser the farther it is.
        far_terrain: bool = false,
        /// The scenery lies on a globe: far things sink behind the horizon, and the sun stands as it does where the camera is.
        globe: bool = false,
        /// In winter the textures of winter are taken. Otherwise it is the autumn with the snow on it, and the spring from February.
        winter_textures: bool = true,
        /// The time of the year of the generated trees.
        tree_season: TreeSeason = TreeSeason::Auto,
        /// The part of its leaves a generated tree has.
        tree_leaves: f64 = 1.0,
        /// Generated trees near by have finer leaves and bark.
        tree_detail: bool = false,
        /// Generated trees sway in the wind.
        tree_wind: bool = true,
        /// The sun shines through the leaves of generated trees.
        tree_translucency: bool = false,
        /// Generated trees near by cast a simpler shadow.
        tree_simple_shadows: bool = false,
        /// The levels of generated trees pass into each other instead of changing at once.
        tree_fade: bool = false,
        /// The screen of the computer the game fills, counted from 1; 0 for the one its window is on.
        monitor: u32 = 0,
        /// The other monitors show the world, too.
        extra_monitors: bool = false,
        /// How far the monitors beside the first one are turned to the player, degrees, where `extra_views` has nothing.
        monitor_angle: f64 = 0.0,
        /// What each monitor shows: see [`views::ExtraView`].
        extra_views: String = String::new(),
        /// The screens of the cab may stand in windows of their own.
        screen_windows: bool = false,
        /// Those which do from the beginning: see [`views::ScreenView`].
        screen_views: String = String::new(),
        /// Panels may stand in windows of their own.
        panel_windows: bool = false,
        /// The longest side of a texture, pixels: larger ones are made smaller.
        texture_size: u32 = 4096,
        /// The poles of the overhead line have their number plates.
        pole_numbers: bool = true,
        /// Overhead lines are put together of the models of their parts, and not of plain shapes.
        line_parts: bool = true,
        /// Jointed rails have gaps and fishplates.
        rail_joints: bool = true,
        /// The poles of the overhead line are seen twice as far.
        far_supports: bool = false,
        /// Distant models are drawn with fewer triangles, at most this many pixels from the full mesh; 0 turns it off.
        model_simplify: f64 = 0.0,
        /// How high over the sea the scenery lies, metres: for the colour of the sky.
        altitude: u32 = 200,
        /// What floats in the air.
        air_kind: AirKind = AirKind::Auto,
        /// The finer settings of the original by their keys: see [`fine::PICTURE`].
        fine: String = String::new(),
    }
    /// The sound. The volumes are from 0 to 1.
    Sound {
        /// Whether there is any.
        enabled: bool = true,
        /// The volume of everything.
        master: f64 = 1.0,
        /// Of vehicles.
        vehicle: f64 = 1.0,
        /// Of things in the scenery.
        environment: f64 = 1.0,
        /// Of what is heard everywhere.
        ambient: f64 = 1.0,
        /// Of the radio.
        radio: f64 = 1.0,
        /// Of the other players.
        voice: f64 = 1.0,
        /// Of the menus.
        interface: f64 = 1.0,
        /// What is said is shown as a text.
        captions: bool = false,
        /// The game is heard when another program is in front.
        in_background: bool = true,
        /// What it is mixed for.
        output: SoundOutput = SoundOutput::Auto,
        /// The radius of the head of the player for headphones, millimetres: the larger, the later a sound comes to the far ear.
        head_radius: f64 = 87.5,
        /// The player agreed that the microphone is heard by the others while its key is held.
        microphone: bool = false,
        /// The most sounds heard at a time; the quieter ones wait.
        voices: u32 = 96,
        /// The name of the device it plays on, empty for the default one of the system.
        device: String = String::new(),
        /// The strength of the Doppler effect, 1 as in nature.
        doppler: f64 = 0.25,
        /// Walls take the high tones, and not the volume alone. Off in the original, on here by decision (README of `rsz-audio`).
        muffling: bool = true,
        /// How fast the air takes the high tones over the distance, 0 for not at all.
        air_absorption: f64 = 0.0,
        /// Peaks are turned down before they come. Off, what is too loud is cut.
        limiter: bool = true,
        /// How a sound is read at another pitch than its own.
        resampler: SoundResampler = SoundResampler::Cubic,
        /// The rate it is mixed at, Hz; 0 for that of the device.
        mixing_rate: u32 = 0,
        /// Rails sing before a train.
        rail_singing: bool = true,
        /// The broadcast receivers of the cabs play stations from the internet.
        receiver: bool = true,
        /// The stations as they are sent, without the loudspeaker of the receiver.
        receiver_clean: bool = false,
        /// The file with the list of the stations.
        receiver_stations: String = "fmradio.txt".to_owned(),
    }
    /// What is drawn over the picture.
    Interface {
        /// The size of everything.
        scale: f64 = 1.0,
        /// How dark the ground of the panels is, from 0 to 1.
        background: f64 = 0.65,
        /// The keys are shown beside the things they work.
        hints: bool = true,
        /// The game stops when another program is in front.
        pause_in_background: bool = false,
        /// How many times in a second a held key moves a brake lever over its whole way.
        brake_speed: f64 = 3.0,
        /// How far a key moves the handle of a brake valve with notches.
        brake_step: f64 = 1.0,
    }
    /// The rules of the drive. In a common session the host chooses.
    Rules {
        /// An electric engine runs only under a live wire.
        wire_power: bool = true,
        /// A pantograph breaks where the wire ends.
        pantographs_break: bool = true,
        /// How well wheels hold the rails, against the usual.
        friction: f64 = 1.0,
        /// Couplers tear when driven badly.
        couplers_break: bool = false,
        /// A crash and too much speed do harm.
        crash_damage: bool = true,
        /// Vehicles leave the rails, by the forces on them.
        derailments: bool = true,
        /// Rain, frost and leaves change the grip, and ice gathers on wires.
        slippery_rails: bool = false,
        /// A switch run through from behind stays damaged.
        switch_damage: bool = false,
        /// Deer and wild boars come onto the line.
        animals: bool = true,
        /// Somebody couples and uncouples for the player, too.
        shunter: bool = true,
        /// The finer rules of the original by their keys: see [`fine::RULES`].
        fine: String = String::new(),
    }
}

/// All settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// What fits nowhere else.
    pub general: General,
    /// The picture.
    pub graphics: Graphics,
    /// The sound.
    pub sound: Sound,
    /// What is drawn over the picture.
    pub interface: Interface,
    /// The rules of the drive.
    pub realism: Rules,
}

impl Settings {
    /// Reads the settings from the player's folder, with a word on each entry which is wrong.
    pub fn load(dir: &UserDir) -> Result<(Self, Vec<Notice>)> {
        let mut notices = Vec::new();
        let ((settings, wrong), damaged) = read_or_set_aside(dir, FILE, Self::read)?;
        notices.extend(damaged);
        notices.extend(wrong);
        Ok((settings, notices))
    }

    /// Reads a file of settings. An error only when it isn't TOML at all.
    fn read(text: &str) -> Result<(Self, Vec<Notice>), String> {
        let table: toml::Table = toml::from_str(text).map_err(|error| error.message().to_owned())?;
        let values = serde_json::to_value(table).map_err(|error| error.to_string())?;
        let mut settings = Self::default();
        let mut notices = Vec::new();
        for setting in info::SETTINGS {
            let Some(value) = values.pointer(&setting.pointer()) else {
                continue;
            };
            if let Err(failure) = settings.set(setting.id, value) {
                notices.push(Notice {
                    level: Level::Warning,
                    message: failure.message,
                });
            }
        }
        Ok((settings, notices))
    }

    /// Writes the settings into the player's folder.
    pub fn save(&self, dir: &UserDir) -> Result<()> {
        Ok(dir.write(FILE, self.to_toml().as_bytes())?)
    }

    /// What differs from the usual, as TOML.
    pub fn to_toml(&self) -> String {
        let (own, usual) = (self.values(), Self::default().values());
        let mut text = String::new();
        let mut section = "";
        for setting in info::SETTINGS {
            let place = setting.pointer();
            let value = own.pointer(&place).unwrap_or(&Json::Null);
            if value.is_null() || Some(value) == usual.pointer(&place) {
                continue;
            }
            let (name, field) = setting.id.split_once('.').unwrap_or(("", setting.id));
            if name != section {
                text.push_str(if text.is_empty() { "" } else { "\n" });
                text.push_str(&format!("[{name}]\n"));
                section = name;
            }
            // the words, the numbers and yes or no are written the same in both languages
            text.push_str(&format!("{field} = {value}\n"));
        }
        text
    }

    fn values(&self) -> Json {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// The value of a setting, null for one which goes by the quality. `None` when there is no such setting.
    pub fn get(&self, id: &str) -> Option<Json> {
        let setting = info::find(id)?;
        Some(
            self.values()
                .pointer(&setting.pointer())
                .cloned()
                .unwrap_or_default(),
        )
    }

    /// Changes a setting. Numbers are brought into their range; anything else which doesn't fit is refused.
    pub fn set(&mut self, id: &str, value: &Json) -> Result<()> {
        let setting = info::find(id).ok_or_else(|| say!("settings.unknown", id = id))?;
        let wrong = || say!("settings.wrong", id = id, value = value.to_string());
        let value = setting.checked(value).ok_or_else(wrong)?;
        let mut values = self.values();
        *values.pointer_mut(&setting.pointer()).ok_or_else(wrong)? = value;
        *self = serde_json::from_value(values).map_err(|_| wrong())?;
        Ok(())
    }

    /// Brings a setting, or with `None` all of them, back to what is usual.
    pub fn reset(&mut self, id: Option<&str>) -> Result<()> {
        let usual = Self::default();
        match id {
            None => *self = usual,
            Some(id) => {
                let value = usual.get(id).ok_or_else(|| say!("settings.unknown", id = id))?;
                self.set(id, &value)?;
            }
        }
        Ok(())
    }

    /// The language to show. `system` is the one of the system, as `pl_PL`.
    pub fn language(&self, system: Option<&str>) -> Language {
        match self.general.language {
            LanguageChoice::Pl => Language::Polish,
            LanguageChoice::En => Language::English,
            // whoever speaks neither will rather read English
            LanguageChoice::Auto => system.map_or(Language::Polish, |code| {
                Language::from_code(code).unwrap_or(Language::English)
            }),
        }
    }
}

#[cfg(test)]
mod taken_tests;
#[cfg(test)]
mod tests;
