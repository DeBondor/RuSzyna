// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/destinations.cpp
//! Signs with the destination and textures drawn by a script in Lua or WebAssembly: `make:<script>.lua?<parameters>`. Those in Python
//! are in [`rsz_pyhost::signs`], which has the rest of it: who has a sign, and when it is lit.

use rsz_pyhost::Values;
use rsz_pyhost::signs::{MadeTexture, SignOwner};
use rsz_pyhost::state::Journey;
use rsz_vehicle_def::screens::{DestinationSign, Language, SignScript};

use super::{ScreenKind, ScreenLanguage, ScreenRequest};
use crate::files::is_safe_relative_path;

/// A texture which a script in Lua or WebAssembly makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptTexture {
    /// The path of the script from the folder of the game.
    pub script: String,
    /// What the script is given.
    given: MadeTexture,
    name: String,
}

impl ScriptTexture {
    /// Takes the name of a texture apart. Nothing for any other texture, those made in Python among them, and for a script
    /// outside of the folder of the game.
    pub fn parse(name: &str) -> Option<Self> {
        let rest = name.strip_prefix("make:")?;
        let (script, parameters) = rest.split_once('?').unwrap_or((rest, ""));
        if ScreenLanguage::of(script).is_none() || !is_safe_relative_path(script) {
            return None;
        }
        Some(Self {
            script: script.to_owned(),
            // the parameters are the same for all languages; which script it is doesn't matter there
            given: MadeTexture::parse(&format!("make:script?{parameters}"))?,
            name: name.to_owned(),
        })
    }

    /// The vehicle whose timetable the script is given.
    pub fn timetable_of(&self) -> Option<&str> {
        self.given.timetable_of()
    }

    /// What the script is given; `journey` is the timetable of [`Self::timetable_of`]. To be made anew for every picture, so that
    /// the sign follows the journey.
    pub fn values(&self, journey: Option<&Journey>) -> Values {
        self.given.values(journey)
    }

    /// The screen to add. Vehicles with the same name of a texture, as those of one train, get one screen. `frames` is what the
    /// sign asks for; a texture which isn't a sign with a destination is to be drawn once, by submitting it once.
    pub fn request(&self, frames: i32) -> ScreenRequest {
        ScreenRequest {
            kind: ScreenKind::External,
            script: self.script.clone(),
            parameters: Values::default(),
            key: self.name.clone(),
            frames,
        }
    }
}

/// The script which draws the sign of a vehicle: that in Lua while Lua screens are on, else that of WebAssembly while those are,
/// else that in Python.
pub fn chosen(sign: &DestinationSign, runs: impl Fn(ScreenLanguage) -> bool) -> Option<&SignScript> {
    sign.script(Language::Lua)
        .filter(|_| runs(ScreenLanguage::Lua))
        .or_else(|| sign.script(Language::Wasm).filter(|_| runs(ScreenLanguage::Wasm)))
        .or_else(|| sign.script(Language::Python))
}

/// As [`rsz_pyhost::signs::destination_texture`], for signs in every language: the name of the texture, and the frames between two
/// pictures which a script in Lua or WebAssembly asks for.
pub fn destination_texture(
    owner: &SignOwner,
    sign: Option<&DestinationSign>,
    train: &str,
    station: &str,
    runs: impl Fn(ScreenLanguage) -> bool,
    find: impl Fn(&str) -> Option<String>,
) -> Option<(String, i32)> {
    let script = sign.and_then(|sign| chosen(sign, runs));
    // the name of the texture is made the same way for every language
    let as_python = script.map(|script| DestinationSign {
        scripts: vec![SignScript {
            language: Language::Python,
            ..script.clone()
        }],
        background: None,
    });
    let name = rsz_pyhost::signs::destination_texture(owner, as_python.as_ref(), train, station, find)?;
    Some((name, script.and_then(|script| script.interval).unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::screens::Sharing;

    use super::*;

    fn sign(languages: &[(Language, &str)]) -> DestinationSign {
        DestinationSign {
            scripts: languages
                .iter()
                .map(|(language, script)| SignScript {
                    language: *language,
                    script: (*script).to_owned(),
                    sharing: Sharing::None,
                    parameters: vec![("kod_e".to_owned(), "IC".to_owned())],
                    background: None,
                    interval: (*language == Language::Lua).then_some(60),
                })
                .collect(),
            background: None,
        }
    }

    const OWNER: SignOwner = SignOwner {
        name: "wagon-7",
        type_name: "111a",
        driven_from: "ep07-001",
        train: Some("5310"),
    };

    #[test]
    fn a_texture_is_told_by_its_script() {
        let made =
            ScriptTexture::parse("make:scripts/Led.lua?$timetable=ep07-001&_id1=5310&Tekst=Ala ma kota")
                .unwrap();
        assert_eq!(made.script, "scripts/Led.lua");
        assert_eq!(made.timetable_of(), Some("ep07-001"));
        let values = made.values(None);
        assert_eq!(values.get("tekst"), Some(&"Ala ma kota".into()));
        assert_eq!(values.get("_id1"), Some(&"5310".into()));
        assert_eq!(values.get("$timetable"), None);
        let request = made.request(30);
        assert_eq!((request.kind, request.frames), (ScreenKind::External, 30));
        assert!(request.key.starts_with("make:scripts/Led.lua?"));
        assert!(ScriptTexture::parse("make:led.wasm").is_some());
        for name in [
            "make:led?x=1",
            "led.lua",
            "make:../led.lua",
            "make:/led.lua",
            "make:c:/led.lua",
            "make:.lua",
        ] {
            assert_eq!(ScriptTexture::parse(name), None, "{name}");
        }
    }

    #[test]
    fn the_sign_in_lua_comes_first_while_it_runs() {
        use ScreenLanguage::{Lua, Wasm};
        let sign = sign(&[
            (Language::Python, "p"),
            (Language::Lua, "l.lua"),
            (Language::Wasm, "w.wasm"),
        ]);
        let name = |runs: &[ScreenLanguage]| {
            let texture = |_: &str| None;
            destination_texture(
                &OWNER,
                Some(&sign),
                "5310",
                "Kraków",
                |language| runs.contains(&language),
                texture,
            )
        };
        let rest = "?$timetable=ep07-001&_id1=5310&_id2=wagon-7&kod_e=IC";
        assert_eq!(name(&[Lua, Wasm]), Some((format!("make:l.lua{rest}"), 60)));
        assert_eq!(name(&[Wasm]), Some((format!("make:w.wasm{rest}"), 0)));
        assert_eq!(name(&[]), Some((format!("make:p{rest}"), 0)));
        // a texture on the disk before any script, and a train without a timetable has no sign
        let found = destination_texture(
            &OWNER,
            Some(&sign),
            "",
            "Kraków",
            |_| true,
            |name| Some(name.to_owned()),
        );
        assert_eq!(found.map(|(name, _)| name), Some("krakow@111a".to_owned()));
        assert_eq!(
            destination_texture(&OWNER, Some(&sign), "none", "", |_| true, |_| None),
            None
        );
        assert_eq!(
            destination_texture(&OWNER, None, "5310", "", |_| true, |_| None),
            None
        );
    }
}
