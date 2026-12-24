// SPDX-License-Identifier: MPL-2.0
//! The command line: that of the launcher, and what the mode without a window needs.

use std::path::PathBuf;
use std::str::FromStr;

use clap::Parser;
use rsz_core::glam::DVec3;
use rsz_launcher_core::play::GameArgs;

use crate::camera::{Bookmark, View};
use crate::screens::Menu;

/// The game RuSzyna. The launcher starts it; without an option it plays the small world which comes with it.
#[derive(Clone, Debug, Parser)]
#[command(name = "ruszyna-game", version)]
pub struct Args {
    /// What the launcher gives.
    #[command(flatten)]
    pub game: GameArgs,
    /// Play no sound
    #[arg(long)]
    pub mute: bool,
    /// Pictures without a window: draw so many frames from each camera, save the last one, and end
    #[arg(long, value_name = "NUMBER", requires = "screenshot")]
    pub headless_frames: Option<u32>,
    /// Where the picture of --headless-frames goes, as walk.png. With several cameras a number is put before the ending
    #[arg(long, value_name = "FILE", requires = "headless_frames")]
    pub screenshot: Option<PathBuf>,
    /// A camera for --headless-frames as x,y,z,yaw,pitch in metres and degrees; yaw 0 looks along +z, 90 along +x. May be given
    /// several times. Without one it is the eyes of the player
    #[arg(long, value_name = "PLACE", allow_hyphen_values = true)]
    pub camera: Vec<CameraArg>,
    /// The size of the pictures of --headless-frames
    #[arg(long, value_name = "WIDTHxHEIGHT", default_value = "1280x720")]
    pub size: Size,
    /// The way of looking in --headless-frames, when no camera is given
    #[arg(long, value_enum)]
    pub view: Option<ViewArg>,
    /// Lets so many seconds pass in --headless-frames before the first picture
    #[arg(long, value_name = "SECONDS", default_value_t = 0.0)]
    pub advance: f64,
    /// Flies ahead during --headless-frames, so many metres a second, to see whether the frames keep pace
    #[arg(long, value_name = "SPEED", default_value_t = 0.0)]
    pub fly: f64,
    /// Opens a screen in --headless-frames
    #[arg(long, value_enum)]
    pub screen: Option<ScreenArg>,
    /// The level of quality of --headless-frames in place of that of the settings: low, medium, high or ultra
    #[arg(long, value_name = "LEVEL")]
    pub quality: Option<String>,
    /// The language of --headless-frames in place of that of the settings: pl or en
    #[arg(long, value_name = "CODE")]
    pub language: Option<String>,
    /// Draws the interface over the pictures of --headless-frames
    #[arg(long)]
    pub interface: bool,
    /// Another value for a setting in --headless-frames, as interface.scale=1.5 or panels.timetable=full. May be given several times
    #[arg(long, value_name = "ID=VALUE")]
    pub set: Vec<SetArg>,
    /// Lets the computer drive the train of the player in --headless-frames
    #[arg(long)]
    pub autopilot: bool,
    /// Puts the player there on foot in --headless-frames, as --camera has it: at x,y,z in metres, looking along yaw
    #[arg(long, value_name = "PLACE", allow_hyphen_values = true)]
    pub stand: Option<CameraArg>,
    /// Turns the torch on in --headless-frames
    #[arg(long)]
    pub torch: bool,
    /// Ends the game after so many seconds, for trying the window
    #[arg(long, value_name = "SECONDS", hide = true)]
    pub quit_after: Option<f64>,
}

/// A place to look from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraArg(pub Bookmark);

impl FromStr for CameraArg {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let numbers: Vec<f64> = text
            .split(',')
            .filter_map(|number| number.trim().parse().ok())
            .filter(|number: &f64| number.is_finite())
            .collect();
        match numbers[..] {
            [x, y, z, yaw, pitch] if text.split(',').count() == 5 => Ok(Self(Bookmark {
                position: DVec3::new(x, y, z),
                yaw: yaw.to_radians(),
                pitch: pitch.to_radians(),
            })),
            _ => Err(format!("expected x,y,z,yaw,pitch, found `{text}`")),
        }
    }
}

/// A setting and its value.
#[derive(Clone, Debug, PartialEq)]
pub struct SetArg {
    /// The id of the setting.
    pub id: String,
    /// The value: a number, yes or no as `true` and `false`, or a word.
    pub value: serde_json::Value,
}

impl FromStr for SetArg {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (id, value) = text
            .split_once('=')
            .ok_or_else(|| format!("expected a setting as interface.scale=1.5, found `{text}`"))?;
        Ok(Self {
            id: id.trim().to_owned(),
            // what isn't a number or a yes is a word
            value: serde_json::from_str(value.trim()).unwrap_or_else(|_| value.trim().into()),
        })
    }
}

/// Width and height, pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size(pub u32, pub u32);

impl FromStr for Size {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let sides = text
            .split_once('x')
            .and_then(|(width, height)| Some((width.trim().parse().ok()?, height.trim().parse().ok()?)));
        match sides {
            Some((width @ 16..=8192, height @ 16..=8192)) => Ok(Self(width, height)),
            _ => Err(format!("expected a size as 1280x720, found `{text}`")),
        }
    }
}

/// The ways of looking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
#[allow(missing_docs)]
pub enum ViewArg {
    Eyes,
    Behind,
    Orbit,
    Above,
    Coupling,
    Trackside,
}

impl From<ViewArg> for View {
    fn from(view: ViewArg) -> Self {
        match view {
            ViewArg::Eyes => View::Eyes,
            ViewArg::Behind => View::Behind,
            ViewArg::Orbit => View::Orbit,
            ViewArg::Above => View::Above,
            ViewArg::Coupling => View::Coupling,
            ViewArg::Trackside => View::Trackside,
        }
    }
}

/// The screens which can be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
#[allow(missing_docs)]
pub enum ScreenArg {
    Pause,
    Settings,
    Keys,
    Credits,
    Weather,
    Quit,
    Map,
    Trains,
    Hands,
    Realism,
    Drive,
    /// That of the loading, before it is over.
    Loading,
}

impl ScreenArg {
    /// The menu it is; nothing for the loading.
    pub fn menu(self) -> Option<Menu> {
        Some(match self {
            ScreenArg::Pause => Menu::Pause,
            ScreenArg::Settings => Menu::Settings,
            ScreenArg::Keys => Menu::Keys,
            ScreenArg::Credits => Menu::Credits,
            ScreenArg::Weather => Menu::Weather,
            ScreenArg::Quit => Menu::Quit,
            ScreenArg::Map => Menu::Map,
            ScreenArg::Trains => Menu::Trains,
            ScreenArg::Hands => Menu::Hands,
            ScreenArg::Realism => Menu::Realism,
            ScreenArg::Drive => Menu::Drive,
            ScreenArg::Loading => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rsz_launcher_core::play::{ClockTime, Weather};

    proptest! {
        #[test]
        fn no_word_breaks_the_reading(text in "[-0-9.,xeEinfa ]{0,40}") {
            if let Ok(CameraArg(camera)) = text.parse() {
                prop_assert!(camera.position.is_finite() && camera.yaw.is_finite());
            }
            if let Ok(Size(width, height)) = text.parse() {
                prop_assert!(width.min(height) >= 16 && width.max(height) <= 8192);
            }
        }

        #[test]
        fn a_camera_is_read_as_it_was_written(numbers in prop::array::uniform5(-1e5f64..1e5)) {
            let text = numbers.map(|number| number.to_string()).join(", ");
            let CameraArg(camera) = text.parse().expect("a camera");
            prop_assert_eq!(camera.position.to_array(), [numbers[0], numbers[1], numbers[2]]);
            prop_assert!((camera.yaw.to_degrees() - numbers[3]).abs() < 1e-6);
        }
    }

    #[test]
    fn what_the_launcher_writes_is_read() {
        let written = GameArgs {
            game: Some("D:/Games/MaSzyna".into()),
            scenery: Some("$td.scn".into()),
            overlay: Some("D:/Player/cache/overlay/1".into()),
            vehicle: Some("-EP07-1001".into()),
            time: Some(ClockTime { hour: 14, minute: 5 }),
            weather: Some(Weather::Storm),
            temperature: Some(-7.5),
            seed: Some(9),
            home: Some("D:/Player".into()),
            ..GameArgs::default()
        };
        let line = std::iter::once("ruszyna-game".into()).chain(written.to_args());
        let read = Args::try_parse_from(line).expect("the same words");
        assert_eq!(read.game, written);
        assert!(read.headless_frames.is_none() && !read.mute);
    }

    #[test]
    fn cameras_and_sizes() {
        let words = [
            "ruszyna-game",
            "--headless-frames=3",
            "--screenshot=a.png",
            "--camera=-4.1,2.6,53,170,-5",
            "--camera",
            "-1,2,3,0,0",
            "--size=640x360",
            "--set=interface.scale=1.5",
            "--set=panels.timetable=full",
        ];
        let args = Args::try_parse_from(words).expect("a sound line");
        assert_eq!(args.camera.len(), 2);
        assert_eq!(args.camera[0].0.position, DVec3::new(-4.1, 2.6, 53.0));
        assert!((args.camera[0].0.yaw - 170_f64.to_radians()).abs() < 1e-12);
        assert_eq!(args.size, Size(640, 360));
        assert_eq!(
            (args.set[0].id.as_str(), &args.set[0].value),
            ("interface.scale", &1.5.into())
        );
        assert_eq!(args.set[1].value, "full");
        for wrong in ["1,2,3", "1,2,3,4,x", "1,2,3,4,5,6", "nan,0,0,0,0", ""] {
            assert!(wrong.parse::<CameraArg>().is_err(), "{wrong}");
        }
        assert!("0x5".parse::<Size>().is_err() && "99999x5".parse::<Size>().is_err());
        assert!(Args::try_parse_from(["ruszyna-game", "--screenshot=a.png"]).is_err());
    }
}
