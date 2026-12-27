// SPDX-License-Identifier: MPL-2.0
//! Side views of vehicles as they are, drawn by the program of the game: what is asked for and answered, and the pictures which are kept.
//!
//! The launcher has no renderer of its own. `ruszyna-game --portraits` draws, and both programs look for a picture in the same place, so
//! that the launcher needs nobody for one which is there already.

pub mod kept;
mod painter;
pub mod postcards;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use painter::{Hold, Painter, Program};

use crate::text::{Failure, Result, say};
use crate::train::Cargo;

/// The version of the look. Another one makes all pictures anew.
pub const LOOK: u32 = 1;
/// Pixels per metre without a word about it.
pub const SCALE: f32 = 40.0;
/// The scales a picture can have, pixels per metre.
pub const SCALES: std::ops::RangeInclusive<f32> = 8.0..=128.0;
/// The most letters of a name.
const LONGEST_NAME: usize = 260;
/// The rail is so far over the foot of a picture, metres: flanges and the shoes of brakes reach below it.
const BELOW_RAIL: f32 = 0.2;

/// A picture to be drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wish {
    /// The folder of the vehicle under `dynamic`.
    pub folder: String,
    /// The name of its definition, without its extension.
    pub model: String,
    /// The skin; nothing for the textures of the model.
    #[serde(default)]
    pub skin: Option<String>,
    /// What it carries.
    #[serde(default)]
    pub load: Option<Cargo>,
    /// It stands the other way round: its front is on the right, and its other side is seen.
    #[serde(default)]
    pub turned: bool,
    /// Pixels per metre, 8 to 128.
    #[serde(default = "usual_scale")]
    pub scale: f32,
}

fn usual_scale() -> f32 {
    SCALE
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            folder: String::new(),
            model: String::new(),
            skin: None,
            load: None,
            turned: false,
            scale: SCALE,
        }
    }
}

/// Whether a name may be one of a file below a folder of the game: no way out of it, no drive, no letters which control something.
fn is_sound(name: &str, may_be_empty: bool) -> bool {
    let parts = || name.split(['/', '\\']);
    (may_be_empty || !name.trim().is_empty())
        && name.len() <= LONGEST_NAME
        && !name.chars().any(|letter| letter.is_control() || letter == ':')
        && !name.starts_with(['/', '\\'])
        && !parts().any(|part| part == ".." || part == ".")
}

impl Wish {
    /// The wish in the one form it has in the names of the kept pictures, or what is wrong with it.
    pub fn checked(mut self) -> Result<Self> {
        let wrong = |what: &str| -> Failure { say!("portrait.bad_wish", what = what).into() };
        if !is_sound(&self.folder, false) {
            return Err(wrong("folder"));
        }
        if !is_sound(&self.model, false) {
            return Err(wrong("model"));
        }
        // several skins are put together with `|`
        if self.skin.as_deref().is_some_and(|skin| !is_sound(skin, true)) {
            return Err(wrong("skin"));
        }
        if (self.load.as_ref()).is_some_and(|load| !is_sound(&load.kind, true) || load.count < 0) {
            return Err(wrong("load"));
        }
        if !SCALES.contains(&self.scale) {
            return Err(wrong("scale"));
        }
        let plain = |name: &str| name.replace('\\', "/").trim_matches('/').to_lowercase();
        self.folder = plain(&self.folder);
        self.model = plain(&self.model);
        self.skin = self
            .skin
            .map(|skin| plain(&skin))
            .filter(|skin| !skin.is_empty() && skin != "none");
        self.load = self
            .load
            .filter(|load| load.count > 0 && !load.kind.trim().is_empty())
            .map(|load| Cargo {
                kind: load.kind.trim().to_lowercase(),
                count: load.count,
            });
        // a hundredth of a pixel is seen by nobody
        self.scale = (self.scale * 100.0).round() / 100.0;
        Ok(self)
    }

    /// How far the rail is over the foot of the picture, pixels. The same for all vehicles of a scale.
    pub fn rail(&self) -> u32 {
        (self.scale * BELOW_RAIL).round() as u32
    }
}

/// A picture of a vehicle: a png with a transparent background and straight alpha.
///
/// Pictures of one scale make a train when the rails are on one line and the vehicle of each begins (`from`) where that of the one before it
/// ends (`to`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Portrait {
    /// The file.
    pub file: PathBuf,
    /// Its width, pixels.
    pub width: u32,
    /// Its height, pixels.
    pub height: u32,
    /// Over the buffers, metres.
    pub length: f64,
    /// Pixels per metre.
    pub scale: f32,
    /// The top of the rail is so many pixels over the foot of the picture.
    pub rail: u32,
    /// The left buffers are so many pixels from the left edge. What reaches farther, as a plough or a cable, is left of it.
    pub from: f64,
    /// The right buffers are.
    pub to: f64,
}

/// What the launcher writes to the program which draws, one on a line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToPainter {
    /// Any number, for the answer.
    pub id: u64,
    /// What is to be drawn.
    #[serde(flatten)]
    pub wish: Wish,
}

/// What that program answers, one on a line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FromPainter {
    /// The number of the wish; 0 for a line whose number can't be read.
    pub id: u64,
    /// What became of it.
    #[serde(flatten)]
    pub what: Painted,
}

/// What became of a wish.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Painted {
    /// It is there.
    Portrait(Portrait),
    /// It can't be drawn.
    Fault(crate::text::Message),
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn wish(folder: &str, model: &str) -> Wish {
        Wish {
            folder: folder.into(),
            model: model.into(),
            ..Wish::default()
        }
    }

    #[test]
    fn one_vehicle_has_one_form() {
        let one = Wish {
            skin: Some("None".into()),
            load: Some(Cargo {
                kind: "Coal".into(),
                count: 0,
            }),
            ..wish("PKP\\EP07_v1/", "EP07-1010")
        };
        assert_eq!(one.checked().unwrap(), wish("pkp/ep07_v1", "ep07-1010"));
    }

    #[test]
    fn a_wish_leads_nowhere_else() {
        for folder in [
            "",
            " ",
            "..",
            "a/../../b",
            "c:/windows",
            "/etc",
            "\\\\host\\share",
            "a\nb",
        ] {
            let failure = wish(folder, "x").checked().unwrap_err();
            assert_eq!(failure.message.key, "portrait.bad_wish", "{folder:?}");
        }
        assert!(wish("a", "../x").checked().is_err());
        assert!(wish(&"a".repeat(1000), "x").checked().is_err());
        for scale in [0.0, -1.0, 7.9, 1e9, f32::NAN, f32::INFINITY] {
            let one = Wish {
                scale,
                ..wish("a", "b")
            };
            assert!(one.checked().is_err(), "{scale}");
        }
    }

    #[test]
    fn a_line_has_only_what_is_needed() {
        let line = r#"{"id":3,"folder":"testowo","model":"tek4","skin":"tek4_mieta"}"#;
        let read: ToPainter = serde_json::from_str(line).unwrap();
        assert_eq!((read.id, read.wish.scale, read.wish.rail()), (3, 40.0, 8));
        let back: ToPainter = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
        assert_eq!(back, read);
    }

    proptest! {
        #[test]
        fn garbage_is_refused_or_sound(folder in ".{0,40}", model in ".{0,40}", skin in proptest::option::of(".{0,40}"),
                                       count in any::<i32>(), scale in any::<f32>()) {
            let load = Some(Cargo { kind: folder.clone(), count });
            let one = Wish { folder, model, skin, load, turned: false, scale };
            if let Ok(checked) = one.checked() {
                prop_assert!(SCALES.contains(&checked.scale));
                prop_assert!(!checked.folder.contains("..") || !checked.folder.split('/').any(|part| part == ".."));
                prop_assert_eq!(checked.clone().checked().unwrap(), checked);
            }
        }
    }
}
