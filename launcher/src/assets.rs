// SPDX-License-Identifier: MPL-2.0
//! What is drawn and set in the window: icons and letters. Everything is a part of the
//! program; nothing is ever fetched.

use std::borrow::Cow;

use gpui_kit::{App, AssetSource, Result, SharedString};

/// The letters of the window.
pub const SANS: &str = "Sofia Sans";
/// The same, narrower: times, numbers and tables.
pub const SEMI: &str = "Sofia Sans Semi Condensed";
/// The same, narrow as on the signs of a station: names of duties and places.
pub const EXTRA: &str = "Sofia Sans Extra Condensed";

/// The mark of RuSzyna: a rail, cut through. It takes the colour of the text.
pub const MARK: &str = "pictures/mark.svg";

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
    Maximise = "maximise",
    Medal = "medal",
    Minimise = "minimise",
    Minus = "minus",
    More = "more",
    Note = "note",
    Outside = "outside",
    Pen = "pen",
    Player = "player",
    Plus = "plus",
    Power = "power",
    Rain = "rain",
    Reload = "reload",
    Restore = "restore",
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

/// The assets for GPUI.
#[derive(Clone, Copy, Debug)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            MARK => Some(Cow::Borrowed(
                include_bytes!("../assets/pictures/mark.svg").as_slice(),
            )),
            path => icon(path).map(Cow::Borrowed),
        })
    }

    fn list(&self, folder: &str) -> Result<Vec<SharedString>> {
        let all = Icon::ALL.iter().map(|icon| icon.path());
        let pictures = [SharedString::new_static(MARK)];
        Ok(all
            .chain(pictures)
            .filter(|path| path.starts_with(folder))
            .collect())
    }
}

/// Gives the letters to GPUI.
pub fn add_fonts(cx: &App) -> Result<()> {
    cx.text_system().add_fonts(vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/SofiaSans-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/SofiaSans-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/SofiaSans-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/SofiaSansSemiCondensed-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/SofiaSansSemiCondensed-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../assets/fonts/SofiaSansExtraCondensed-Bold.ttf").as_slice()),
    ])
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn everything_listed_is_there() {
        let listed = Assets.list("").unwrap();
        assert_eq!(listed.len(), Icon::ALL.len() + 1);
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
                // the widths are one family under one licence
                assert!(family.starts_with("SofiaSans"), "{family}");
                let licence = std::fs::read_to_string(folder.join("SofiaSans-LICENSE.txt")).unwrap();
                assert!(licence.contains("SIL OPEN FONT LICENSE Version 1.1"));
            }
        }
    }
}
