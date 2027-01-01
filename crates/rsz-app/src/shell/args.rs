// SPDX-License-Identifier: MPL-2.0
//! The command line: that of the launcher, and what the mode without a window needs.

use std::ffi::OsString;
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
    #[arg(long, value_name = "NUMBER")]
    // with the diagnostic channel or a script the pictures may be asked for there
    #[cfg_attr(not(feature = "diagnostics"), arg(requires = "screenshot"))]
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
    /// So many pictures a second in --headless-frames, by the clock of the game. What is done some sixty times a second is not in each of
    /// them then, as in a fast window
    #[arg(long, value_name = "NUMBER", hide = true, default_value_t = 60.0)]
    pub frame_rate: f64,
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
    /// Another value for any setting in --headless-frames by its id, as interface.scale=1.5, panels.timetable=full, graphics.air=low or
    /// lens.upscaler=fsr. May be given several times
    #[arg(long, value_name = "ID=VALUE")]
    pub set: Vec<SetArg>,
    /// Lets the computer drive the train of the player in --headless-frames
    #[arg(long)]
    pub autopilot: bool,
    /// Does this in --headless-frames when all else is set, one after another: key:F2 presses a key and key:lctrl+c one with another held, click:640,360 the mouse at a
    /// pixel, wheel:3 turns it there, look:200,50 moves it, type:testowo writes, wait:2 lets seconds pass
    #[arg(long, value_name = "WHAT", allow_hyphen_values = true)]
    pub input: Vec<InputArg>,
    /// Puts the player there on foot in --headless-frames, as --camera has it: at x,y,z in metres, looking along yaw
    #[arg(long, value_name = "PLACE", allow_hyphen_values = true)]
    pub stand: Option<CameraArg>,
    /// Turns the torch on in --headless-frames
    #[arg(long)]
    pub torch: bool,
    /// Draws side views of vehicles without a window, for the launcher: reads what is wanted from the standard input and answers in the
    /// standard output, a line of JSON for each, until the input ends
    #[arg(long, conflicts_with_all = ["headless_frames", "trial"])]
    pub portraits: bool,
    /// Lets Steam count the time until the standard input ends, and does nothing else. The game starts itself so
    #[arg(long, hide = true, conflicts_with_all = ["headless_frames", "trial", "portraits"])]
    pub playtime: bool,
    /// Plays without a window and without a card by the lines of a file, to try sessions and saving
    #[arg(long, value_name = "FILE", hide = true)]
    pub trial: Option<PathBuf>,
    /// Opens the door for other programs during --headless-frames, if the settings of the player do
    #[arg(long)]
    pub programs: bool,
    /// Points at a place of the picture in --headless-frames, as 640x400 pixels from its left upper corner
    #[arg(long, value_name = "XxY")]
    pub pointer: Option<Size>,
    /// Ends the game after so many seconds, for trying the window
    #[arg(long, value_name = "SECONDS", hide = true)]
    pub quit_after: Option<f64>,
    /// With --quit-after: how long the card works on each part of a picture, too
    #[arg(long, hide = true)]
    pub passes: bool,
    /// Opens the diagnostic channel on this port of 127.0.0.1; 0 takes a free one, which the log tells
    #[cfg(feature = "diagnostics")]
    #[arg(long, value_name = "PORT", hide = true)]
    pub diagnostics_port: Option<u16>,
    /// What a tool has to say first on the diagnostic channel. Without it the game makes one and writes it to the log
    #[cfg(feature = "diagnostics")]
    #[arg(long, value_name = "TOKEN", hide = true, requires = "diagnostics_port")]
    #[arg(value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub diagnostics_token: Option<String>,
    /// Plays the input written in this file, line by line, once the scenery is there. The player's own is ignored from its first one on
    #[cfg(feature = "diagnostics")]
    #[arg(long, value_name = "FILE", hide = true)]
    pub input_script: Option<PathBuf>,
}

/// The command line with the options of the original, `-s`, `-v`, `-seed` and `-ini`, as the ones here, so that an old shortcut goes on working.
/// What follows each of them is its value, whatever it begins with.
pub fn classic(line: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    let mut made = Vec::new();
    let mut line = line.into_iter();
    while let Some(word) = line.next() {
        let (name, small) = match word.to_str() {
            Some("-s") => ("--scenery=", true),
            Some("-v") => ("--vehicle=", true),
            Some("-seed") => ("--seed=", false),
            Some("-ini") => ("--ini=", false),
            _ => {
                made.push(word);
                continue;
            }
        };
        let Some(value) = line.next() else {
            made.push(word);
            break;
        };
        let mut option = OsString::from(name);
        // the names of sceneries and vehicles are in small letters there
        match value.to_str().filter(|_| small) {
            Some(value) => option.push(value.to_lowercase()),
            None => option.push(value),
        }
        made.push(option);
    }
    made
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

/// Something the player does in a picture without a window.
#[derive(Clone, Debug, PartialEq)]
pub enum InputArg {
    /// A key is pressed and let go.
    Key(rsz_input::Key),
    /// The last of the keys is pressed while the others are held.
    Keys(Vec<rsz_input::Key>),
    /// The left button of the mouse at a pixel.
    Click(f32, f32),
    /// Notches of the wheel.
    Wheel(f32),
    /// The mouse is moved by so many counts.
    Look(f64, f64),
    /// Letters.
    Type(String),
    /// Seconds.
    Wait(f64),
}

impl FromStr for InputArg {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let wrong = || format!("expected something as key:F2 or click:640,360, found `{text}`");
        let (what, value) = text.split_once(':').ok_or_else(wrong)?;
        let number = |text: &str| {
            text.trim()
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())
        };
        let pair = || {
            let (one, other) = value.split_once(',')?;
            Some((number(one)?, number(other)?))
        };
        let read = match what {
            // the plus of the keypad is in the name of its key
            "key" if value.contains('+') && !value.ends_with('+') => value
                .split('+')
                .map(|name| rsz_input::Key::from_name(&name.trim().to_ascii_lowercase()))
                .collect::<Option<_>>()
                .map(Self::Keys),
            "key" => rsz_input::Key::from_name(&value.to_ascii_lowercase()).map(Self::Key),
            "click" => pair().map(|(x, y)| Self::Click(x as f32, y as f32)),
            "wheel" => number(value).map(|notches| Self::Wheel(notches as f32)),
            "look" => pair().map(|(x, y)| Self::Look(x, y)),
            "type" => Some(Self::Type(value.to_owned())),
            "wait" => number(value).map(|seconds| Self::Wait(seconds.clamp(0.0, 3600.0))),
            _ => None,
        };
        read.ok_or_else(wrong)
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
    Front,
    Rear,
    Bogie,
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
            ViewArg::Front => View::Front,
            ViewArg::Rear => View::Rear,
            ViewArg::Bogie => View::Bogie,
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
    Session,
    Chat,
    Drives,
    Microphone,
    Devices,
    Layout,
    Map,
    Trains,
    Vehicle,
    Hands,
    Conductor,
    Task,
    Realism,
    Drive,
    Debug,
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
            ScreenArg::Session => Menu::Session,
            ScreenArg::Chat => Menu::Chat,
            ScreenArg::Drives => Menu::Drives,
            ScreenArg::Microphone => Menu::Microphone,
            ScreenArg::Devices => Menu::Devices,
            ScreenArg::Layout => Menu::Layout,
            ScreenArg::Map => Menu::Map,
            ScreenArg::Trains => Menu::Trains,
            ScreenArg::Vehicle => Menu::Vehicle,
            ScreenArg::Hands => Menu::Hands,
            ScreenArg::Conductor => Menu::Conductor,
            ScreenArg::Task => Menu::Task,
            ScreenArg::Realism => Menu::Realism,
            ScreenArg::Drive => Menu::Drive,
            ScreenArg::Debug => Menu::Debug,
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
    fn the_options_of_the_original_still_work() {
        let read = |words: &[&str]| {
            let line = ["ruszyna-game"].iter().chain(words).map(OsString::from);
            Args::try_parse_from(classic(line))
        };
        let args = read(&[
            "-s",
            "TD.scn",
            "-v",
            "-EP07-1001",
            "-seed",
            "ala",
            "-ini",
            "A.ini",
            "-ini",
            "b.ini",
            "--mute",
        ]);
        let args = args.expect("a line of the original");
        assert_eq!(args.game.scenery.as_deref(), Some("td.scn"));
        assert_eq!(args.game.vehicle.as_deref(), Some("-ep07-1001"));
        // 97 * 31 * 31 + 108 * 31 + 97, by seed_of() there
        assert_eq!(args.game.seed, Some(96_662));
        assert_eq!(args.game.ini, [PathBuf::from("A.ini"), PathBuf::from("b.ini")]);
        assert!(args.mute);
        assert_eq!(read(&["-seed", "0"]).expect("a number").game.seed, Some(0));
        assert!(read(&["-s"]).is_err() && read(&["-edit"]).is_err());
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
        assert_eq!("key:F2".parse(), Ok(InputArg::Key(rsz_input::Key::F2)));
        let both = vec![rsz_input::Key::LeftCtrl, rsz_input::Key::C];
        assert_eq!("key:lctrl+c".parse(), Ok(InputArg::Keys(both)));
        assert_eq!("click:10,20.5".parse(), Ok(InputArg::Click(10.0, 20.5)));
        assert_eq!("type:a:b".parse(), Ok(InputArg::Type("a:b".into())));
        for wrong in ["key:nothing", "click:1", "wheel:nan", "F2"] {
            assert!(wrong.parse::<InputArg>().is_err(), "{wrong}");
        }
        for wrong in ["1,2,3", "1,2,3,4,x", "1,2,3,4,5,6", "nan,0,0,0,0", ""] {
            assert!(wrong.parse::<CameraArg>().is_err(), "{wrong}");
        }
        assert!("0x5".parse::<Size>().is_err() && "99999x5".parse::<Size>().is_err());
        assert!(Args::try_parse_from(["ruszyna-game", "--screenshot=a.png"]).is_err());
    }

    #[cfg(not(feature = "diagnostics"))]
    #[test]
    fn diagnostic_flags_are_absent_without_feature() {
        assert!(Args::try_parse_from(["ruszyna-game", "--diagnostics-port=7007"]).is_err());
        assert!(Args::try_parse_from(["ruszyna-game", "--diagnostics-token=secret"]).is_err());
        assert!(Args::try_parse_from(["ruszyna-game", "--input-script=test.txt"]).is_err());
    }

    #[cfg(feature = "diagnostics")]
    #[test]
    fn diagnostic_flags_parse_and_stay_hidden() {
        use clap::CommandFactory;

        let args = Args::try_parse_from([
            "ruszyna-game",
            "--headless-frames=100",
            "--diagnostics-port=7007",
            "--diagnostics-token=tok123",
            "--input-script=selftest.txt",
        ])
        .expect("diagnostic args");
        assert_eq!(args.headless_frames, Some(100));
        assert!(args.screenshot.is_none());
        assert_eq!(args.diagnostics_port, Some(7007));
        assert_eq!(args.diagnostics_token.as_deref(), Some("tok123"));
        assert_eq!(args.input_script, Some(PathBuf::from("selftest.txt")));

        let refused = |args: &[&str]| {
            let args = std::iter::once("ruszyna-game").chain(args.iter().copied());
            Args::try_parse_from(args).is_err()
        };
        assert!(refused(&["--diagnostics-token=a"]), "a token for nothing");
        assert!(refused(&["--diagnostics-port=1", "--diagnostics-token="]));
        assert!(refused(&["--diagnostics-port=65536"]));

        let help = Args::command().render_help().to_string();
        assert!(!help.contains("--diagnostics-port"));
        assert!(!help.contains("--diagnostics-token"));
        assert!(!help.contains("--input-script"));
    }
}
