// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/scriptscreenrules.cpp, vehicle/dynamic/destinations.cpp, vehicle/cab/cab.cpp, utilities/dictionary.cpp
//! The screens scripts draw on: those of the cabs, and the signs with the destination.

use rsz_text::{Reader, Severity};

use crate::macros::{Words, data, words};
use crate::mmd::walk::{key, number, value};

words! {
    /// The language of the script of a screen.
    pub enum Language {
        /// Python 2, which only the original runs; RuSzyna draws the known ones itself.
        Python,
        /// Lua.
        Lua,
        /// A module of WebAssembly.
        Wasm,
    }

    /// Which vehicles share one picture of a sign.
    pub enum Sharing {
        /// All with the same script and parameters.
        All,
        /// None, each has its own.
        None "name",
        /// Those of the same type.
        Type "type",
    }
}

data! {
    /// A screen of a cab.
    pub struct Screen {
        /// The language of its script.
        pub language: Language,
        /// The script. Of Python, as it is written: the vehicle has it in its folder, unless a folder is given. Of the others,
        /// the path from the folder of the game.
        pub script: String,
        /// The submodel it is drawn on; `none` for a script without a picture.
        pub target: String = "none".to_owned(),
        /// The time between two pictures it asks for: in milliseconds, or in frames for Lua and Wasm. Nothing: that of the settings.
        pub interval: Option<i32>,
        /// What the script gets besides the state of the vehicle.
        pub parameters: Vec<(String, String)>,
    }

    /// The sign with the destination.
    pub struct DestinationSign {
        /// The scripts which can draw it, one for a language, their paths from the folder of the game.
        pub scripts: Vec<SignScript>,
        /// The texture shown while the sign is off.
        pub background: Option<String>,
    }

    /// A script which draws the sign with the destination.
    pub struct SignScript {
        /// Its language.
        pub language: Language,
        /// The path from the folder of the game.
        pub script: String,
        /// Which vehicles share its picture.
        pub sharing: Sharing,
        /// What the script gets besides the destination.
        pub parameters: Vec<(String, String)>,
        /// The texture shown while the sign is off, before that of the sign.
        pub background: Option<String>,
        /// The frames between two pictures it asks for.
        pub interval: Option<i32>,
    }
}

/// `key=value` pairs with `&` between them. The keys come in lower case. A pair without `=` is its own value.
pub(crate) fn parameters(text: &str) -> Vec<(String, String)> {
    text.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, pair));
            (key.to_ascii_lowercase(), value.to_owned())
        })
        .collect()
}

/// The path of a script from the folder of the game: with a folder it is given so, without one it is in `folder`, that of the
/// vehicle. Nothing if it leads out of the folder of the game.
pub fn script_path(folder: &str, script: &str) -> Option<String> {
    // a `\` doesn't make a folder in the original
    let path = if script.contains('/') {
        script.to_owned()
    } else {
        format!("{folder}{script}")
    };
    is_inside(&path).then_some(path)
}

/// The path is a relative one which doesn't leave its folder.
pub fn is_inside(path: &str) -> bool {
    !(path.is_empty() || path.starts_with(['/', '\\']) || path.contains(':'))
        && path.split(['/', '\\']).all(|part| part != "..")
}

/// The path of the script, empty with a fault if it leads out of the folder of the game.
fn checked_path(reader: &Reader, folder: &str, script: &str) -> String {
    script_path(folder, script).unwrap_or_else(|| {
        if !script.is_empty() {
            reader.report(
                Severity::Error,
                format!("the script `{script}` is outside of the folder of the game; left out"),
            );
        }
        String::new()
    })
}

/// What a block of a screen of Lua or Wasm says.
#[derive(Default)]
struct ScriptBlock {
    script: String,
    target: Option<String>,
    interval: Option<i32>,
    parameters: Vec<(String, String)>,
    sharing: Sharing,
    background: Option<String>,
}

impl ScriptBlock {
    fn read(reader: &mut Reader) -> Self {
        let mut block = Self::default();
        while let Some(key) = key(reader).filter(|key| key != "}") {
            match key.as_str() {
                "{" => block.script = value(reader, "the script"),
                "target:" => block.target = Some(value(reader, "the submodel of the screen")),
                "frames:" => block.interval = Some(number(reader, "the frames between two pictures")),
                "parameters:" => {
                    block.parameters = parameters(&value(reader, "the parameters of the script"))
                }
                "instance:" => block.sharing = sharing(reader),
                "background:" => block.background = Some(value(reader, "the texture of the sign")),
                _ => {
                    // perhaps a key of a later version
                    reader.report(
                        Severity::Warning,
                        format!("`{key}` is unknown in a screen; left out with its value"),
                    );
                    value(reader, "its value");
                }
            }
        }
        block
    }
}

fn sharing(reader: &mut Reader) -> Sharing {
    let word = value(reader, "name or type");
    Sharing::from_word(&word).unwrap_or_else(|| {
        reader.report(
            Severity::Warning,
            format!("instance: {word}: expected name or type; all vehicles share the sign"),
        );
        Sharing::All
    })
}

/// `luascreen:` and `wasmscreen:`
pub(crate) fn read_script_screen(reader: &mut Reader, language: Language, folder: &str) -> Option<Screen> {
    let block = ScriptBlock::read(reader);
    let script = checked_path(reader, folder, &block.script);
    (!script.is_empty()).then(|| Screen {
        language,
        script,
        target: block.target.unwrap_or_else(|| "none".to_owned()),
        interval: block.interval,
        parameters: block.parameters,
    })
}

/// `pyscreen:`, a block or the old `<submodel> <script>`.
pub(crate) fn read_python_screen(reader: &mut Reader) -> Screen {
    let mut screen = Screen {
        target: String::new(),
        ..Screen::default()
    };
    while let Some(key) = key(reader).filter(|key| key != "}") {
        match key.as_str() {
            "{" => screen.script = value(reader, "the script"),
            "target:" => screen.target = value(reader, "the submodel of the screen"),
            "updatetime:" => screen.interval = Some(number(reader, "the time between two pictures")),
            "parameters:" => screen.parameters = parameters(&value(reader, "the parameters of the script")),
            _ => {
                if !screen.script.is_empty() {
                    let fault = format!(
                        "`{key}` is unknown in a screen; taken as its submodel, and what follows as its script"
                    );
                    reader.report(Severity::Error, fault);
                }
                screen.target = key;
                screen.script = value(reader, "the script");
                break;
            }
        }
    }
    screen
}

impl DestinationSign {
    /// `pydestinationsign:`
    pub(crate) fn read_python(&mut self, reader: &mut Reader, folder: &str) {
        let mut sign = SignScript::default();
        while let Some(key) = key(reader).filter(|key| key != "}") {
            match key.as_str() {
                "{" => sign.script = value(reader, "the script"),
                // nothing makes use of it
                "update:" => drop(value(reader, "the time between two pictures")),
                "instance:" => sign.sharing = sharing(reader),
                "parameters:" => sign.parameters = parameters(&value(reader, "the parameters of the script")),
                "background:" => self.background = Some(value(reader, "the texture of the sign")),
                _ => reader.report(
                    Severity::Warning,
                    format!("`{key}` is unknown in `pydestinationsign:`"),
                ),
            }
        }
        if !sign.script.is_empty() && !sign.script.contains('/') {
            sign.script = format!("{folder}{}", sign.script);
        }
        self.add(sign);
    }

    /// `luadestinationsign:` and `wasmdestinationsign:`
    pub(crate) fn read_script(&mut self, reader: &mut Reader, language: Language, folder: &str) {
        let block = ScriptBlock::read(reader);
        self.add(SignScript {
            language,
            script: checked_path(reader, folder, &block.script),
            sharing: block.sharing,
            parameters: block.parameters,
            background: block.background,
            interval: block.interval,
        });
    }

    fn add(&mut self, sign: SignScript) {
        self.scripts.retain(|known| known.language != sign.language);
        if !sign.script.is_empty() {
            self.scripts.push(sign);
        }
    }

    /// The script of that language.
    pub fn script(&self, language: Language) -> Option<&SignScript> {
        self.scripts.iter().find(|sign| sign.language == language)
    }
}

#[cfg(test)]
mod tests {
    use rsz_text::{Diagnostics, NoFiles};

    use super::*;

    const FOLDER: &str = "dynamic/test/loco_v1/";

    fn with<T>(text: &str, read: impl FnOnce(&mut Reader) -> T) -> (T, Diagnostics) {
        let diagnostics = Diagnostics::default();
        let result = read(&mut Reader::from_text(
            &NoFiles,
            "",
            "screen.mmd",
            text,
            &diagnostics,
        ));
        (result, diagnostics)
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_cab_screen_with_every_key() {
        let text = "{ ekran.wasm target: screen01 frames: 6 parameters: id=1&mode=full } next:";
        let ((screen, next), faults) = with(text, |reader| {
            let screen = read_script_screen(reader, Language::Wasm, FOLDER);
            (screen, value(reader, "the next key"))
        });
        let expected = Screen {
            language: Language::Wasm,
            script: "dynamic/test/loco_v1/ekran.wasm".to_owned(),
            target: "screen01".to_owned(),
            interval: Some(6),
            parameters: pairs(&[("id", "1"), ("mode", "full")]),
        };
        assert_eq!(screen, Some(expected));
        assert_eq!(next, "next:", "the reading stops at the end of the block");
        assert!(faults.is_empty());
    }

    #[test]
    fn the_keys_left_out_keep_their_defaults_and_an_unknown_one_is_skipped_with_its_value() {
        let text = "{ tablica.wasm later: 12 instance: name background: tablica_off }";
        let (sign, faults) = with(text, |reader| {
            let mut sign = DestinationSign::default();
            sign.read_script(reader, Language::Wasm, FOLDER);
            sign
        });
        let script = sign.script(Language::Wasm).expect("a script");
        assert_eq!(script.script, "dynamic/test/loco_v1/tablica.wasm");
        assert_eq!((script.sharing, script.interval), (Sharing::None, None));
        assert_eq!(script.background.as_deref(), Some("tablica_off"));
        assert!(script.parameters.is_empty());
        assert_eq!(faults.len(), 1);
    }

    #[test]
    fn a_path_stays_in_its_folder() {
        for path in ["font.png", "data/font.png", "data\\font.png", "data/..font.png"] {
            assert!(is_inside(path), "{path}");
        }
        for path in [
            "",
            "../eu07.ini",
            "data/../../eu07.ini",
            "data\\..\\x",
            "..",
            "/etc/passwd",
            "\\windows",
            "c:/windows/win.ini",
        ] {
            assert!(!is_inside(path), "{path}");
        }
    }

    #[test]
    fn a_script_is_in_the_folder_of_the_vehicle_or_from_that_of_the_game() {
        let path = |script| script_path(FOLDER, script);
        assert_eq!(
            path("screen.lua").as_deref(),
            Some("dynamic/test/loco_v1/screen.lua")
        );
        assert_eq!(path("scripts/screen.lua").as_deref(), Some("scripts/screen.lua"));
        assert_eq!(
            path("lua\\screen.lua").as_deref(),
            Some("dynamic/test/loco_v1/lua\\screen.lua")
        );
        for outside in [
            "../../../screen.lua",
            "scripts/../../screen.lua",
            "..\\..\\screen.lua",
            "/screen.lua",
            "c:/games/screen.lua",
        ] {
            assert_eq!(path(outside), None, "{outside}");
        }
        assert_eq!(script_path("../outside/", "screen.lua"), None);
    }

    #[test]
    fn a_screen_of_python_is_a_block_or_two_words() {
        let (screen, _) = with(
            "{ ekran target: screen01 updatetime: 500 parameters: A=1&$timetable=x }",
            read_python_screen,
        );
        assert_eq!(
            (screen.script.as_str(), screen.target.as_str(), screen.interval),
            ("ekran", "screen01", Some(500))
        );
        assert_eq!(screen.parameters, pairs(&[("a", "1"), ("$timetable", "x")]));
        let ((screen, next), faults) = with("screen02 ekran2 i-shp: x", |reader| {
            (read_python_screen(reader), key(reader))
        });
        assert_eq!(
            (screen.script.as_str(), screen.target.as_str(), screen.interval),
            ("ekran2", "screen02", None)
        );
        assert_eq!(next.as_deref(), Some("i-shp:"));
        assert!(faults.is_empty());
    }

    #[test]
    fn a_sign_has_a_script_for_each_language() {
        let text =
            "{ sign update: 1 instance: type background: off } { other/sign.lua } { ../../../sign.lua }";
        let (sign, faults) = with(text, |reader| {
            let mut sign = DestinationSign::default();
            sign.read_python(reader, FOLDER);
            sign.read_script(reader, Language::Lua, FOLDER);
            let both = sign.clone();
            sign.read_script(reader, Language::Lua, FOLDER);
            assert_eq!(
                sign.scripts.len(),
                1,
                "a script outside of the folder of the game"
            );
            both
        });
        assert_eq!(
            sign.script(Language::Python).map(|sign| sign.script.as_str()),
            Some("dynamic/test/loco_v1/sign")
        );
        assert_eq!(
            sign.script(Language::Python).map(|sign| sign.sharing),
            Some(Sharing::Type)
        );
        assert_eq!(
            sign.script(Language::Lua).map(|sign| sign.script.as_str()),
            Some("other/sign.lua")
        );
        assert_eq!(sign.background.as_deref(), Some("off"));
        assert!(faults.has_errors());
    }
}
