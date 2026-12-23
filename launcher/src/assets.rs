// SPDX-License-Identifier: MPL-2.0
//! What is drawn and set in the window: icons, the pictures of the first page and the letters. Everything is a part of the
//! program; nothing is ever fetched.

use std::borrow::Cow;

use gpui_kit::{App, AssetSource, Result, SharedString};

/// The letters of the window.
pub const SANS: &str = "Fira Sans";
/// The letters of times and numbers of trains, all of the same width.
pub const MONO: &str = "Fira Mono";

/// The mark of RuSzyna: a rail, cut through, on an enamel plate.
pub const LOGO: &str = "pictures/logo.svg";
/// The line at dusk.
pub const DUSK: &str = "pictures/dusk.svg";
/// The line in the morning.
pub const MORNING: &str = "pictures/morning.svg";

macro_rules! icons {
    ($($name:ident = $file:literal),* $(,)?) => {
        /// An icon. They are drawn in the colour of the text.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[allow(missing_docs)] // the names say what they show
        pub enum Icon {
            $($name),*
        }

        impl Icon {
            /// All of them.
            pub const ALL: &[Self] = &[$(Self::$name),*];

            /// Where it is among the assets.
            pub fn path(self) -> SharedString {
                SharedString::new_static(match self {
                    $(Self::$name => concat!("icons/", $file, ".svg")),*
                })
            }
        }

        fn icon(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $file, ".svg") => {
                    Some(include_bytes!(concat!("../assets/icons/", $file, ".svg")))
                })*
                _ => None,
            }
        }
    };
}

icons! {
    Addons = "addons",
    Bin = "bin",
    Check = "check",
    Clock = "clock",
    Close = "close",
    Cloud = "cloud",
    Copy = "copy",
    Coupling = "coupling",
    Desk = "desk",
    Dice = "dice",
    Document = "document",
    Down = "down",
    Drive = "drive",
    Fault = "fault",
    Fog = "fog",
    Folder = "folder",
    Globe = "globe",
    Go = "go",
    Grip = "grip",
    Help = "help",
    Home = "home",
    Key = "key",
    Learn = "learn",
    Left = "left",
    Length = "length",
    Lock = "lock",
    Log = "log",
    Medal = "medal",
    Minus = "minus",
    Note = "note",
    Outside = "outside",
    Player = "player",
    Plus = "plus",
    Power = "power",
    Rain = "rain",
    Reload = "reload",
    Right = "right",
    Script = "script",
    Search = "search",
    Settings = "settings",
    Snow = "snow",
    Speed = "speed",
    Storm = "storm",
    Sun = "sun",
    Together = "together",
    Tools = "tools",
    Train = "train",
    Turn = "turn",
    Undo = "undo",
    Up = "up",
    Walk = "walk",
    Warning = "warning",
    Weight = "weight",
    Wind = "wind",
}

/// The picture of the line has names in place of its colours, as it is drawn once and shown at two times of the day.
const LINE: &str = include_str!("../assets/pictures/line.svg");

const COLOURS: [(&str, &str, &str); 16] = [
    // name, at dusk, in the morning
    ("sky_top", "#141d33", "#9fb9cf"),
    ("sky_mid", "#4a4365", "#d6dcd9"),
    ("sky_low", "#e08a55", "#f6dfae"),
    ("sun", "#ffc36b", "#fff3c9"),
    ("cloud", "#f0a26e", "#ffffff"),
    ("hill", "#2f3049", "#8ba3a8"),
    ("forest", "#1a2030", "#4f6d63"),
    ("window", "#ffd98a", "#35505a"),
    ("ground_far", "#2b2b38", "#a9b18a"),
    ("ground_near", "#12161d", "#7f8c66"),
    ("ballast", "#262a33", "#a39c8f"),
    ("sleeper", "#3c3a3d", "#7d7468"),
    ("rail", "#5d5a5c", "#5b5650"),
    ("shine", "#ffc892", "#fdfbf2"),
    ("mast", "#10151d", "#46525a"),
    ("head", "#0a0d12", "#23292e"),
];

fn line(dusk: bool) -> Vec<u8> {
    let mut text = LINE.to_owned();
    for (name, dark, light) in COLOURS {
        text = text.replace(&format!("{{{name}}}"), if dusk { dark } else { light });
    }
    text.into_bytes()
}

/// The assets for GPUI.
#[derive(Clone, Copy, Debug)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            LOGO => Some(Cow::Borrowed(
                include_bytes!("../assets/pictures/logo.svg").as_slice(),
            )),
            DUSK => Some(Cow::Owned(line(true))),
            MORNING => Some(Cow::Owned(line(false))),
            path => icon(path).map(Cow::Borrowed),
        })
    }

    fn list(&self, folder: &str) -> Result<Vec<SharedString>> {
        let all = Icon::ALL.iter().map(|icon| icon.path());
        let pictures = [LOGO, DUSK, MORNING].map(SharedString::new_static);
        Ok(all
            .chain(pictures)
            .filter(|path| path.starts_with(folder))
            .collect())
    }
}

/// Gives the letters to GPUI.
pub fn add_fonts(cx: &App) -> Result<()> {
    cx.text_system().add_fonts(vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/FiraSans-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/FiraSans-Bold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/FiraMono-Medium.ttf").as_slice()),
    ])
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn everything_listed_is_there() {
        let listed = Assets.list("").unwrap();
        assert_eq!(listed.len(), Icon::ALL.len() + 3);
        for path in &listed {
            let bytes = Assets.load(path).unwrap().unwrap_or_else(|| panic!("no {path}"));
            let text = std::str::from_utf8(&bytes).unwrap();
            assert!(
                text.contains("SPDX-License-Identifier: MPL-2.0"),
                "{path} has no licence"
            );
            assert!(text.contains("viewBox"), "{path} has no size");
            for foreign in ["http-equiv", "<script", "<image", "href", "{", "<text"] {
                assert!(!text.contains(foreign), "{path} has {foreign}");
            }
        }
        assert!(Assets.load("icons/none.svg").unwrap().is_none());
    }

    #[test]
    fn no_file_was_forgotten() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        let files = std::fs::read_dir(folder).unwrap().count();
        assert_eq!(files, Icon::ALL.len());
    }

    #[test]
    fn each_font_has_its_licence() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
        for entry in std::fs::read_dir(&folder).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if let Some((family, _)) = name.strip_suffix(".ttf").and_then(|name| name.split_once('-')) {
                let licence = std::fs::read_to_string(folder.join(format!("{family}-LICENSE.txt"))).unwrap();
                assert!(licence.contains("SIL OPEN FONT LICENSE Version 1.1"), "{family}");
            }
        }
    }
}
