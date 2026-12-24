// SPDX-License-Identifier: MPL-2.0
//! What the window remembers for itself: its theme and size, the last drive and the lessons which were read. Everything else
//! belongs to `rsz-launcher-core`.

use std::collections::BTreeSet;

use rsz_launcher_core::play::{Session, Start};
use serde::{Deserialize, Serialize};

use crate::theme::ThemeChoice;

/// The file of it, in the folder with the settings of the player.
pub const FILE: &str = "window.json";
/// The largest file which is read.
pub const LIMIT: u64 = 256 * 1024;

/// A drive which can be begun again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LastDrive {
    /// What was asked for, without a session.
    pub start: Start,
    /// The title of the scenery.
    pub scenery: String,
    /// What the train is.
    pub train: String,
    /// When it was, seconds since 1970.
    pub at: u64,
}

impl LastDrive {
    /// Keeps a drive. Sessions end and their passwords are secret, so only what one drove is kept.
    pub fn new(start: &Start, scenery: String, train: String, at: u64) -> Self {
        Self {
            start: Start {
                session: Session::Alone,
                ..start.clone()
            },
            scenery,
            train,
            at,
        }
    }
}

/// What the window remembers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// Light or dark.
    pub theme: ThemeChoice,
    /// Moves nothing, even if the system would.
    pub reduced_motion: bool,
    /// The size of the window in pixels of the usual size.
    pub size: Option<(f32, f32)>,
    /// The window filled the screen.
    pub maximized: bool,
    /// The last drive.
    pub last: Option<LastDrive>,
    /// The lessons which were read to the end.
    pub lessons: BTreeSet<String>,
}

impl Memory {
    /// Reads it. A file which can't be understood is as good as none: nothing in it is worth a question.
    pub fn read(text: &str) -> Self {
        let mut memory: Self = serde_json::from_str(text).unwrap_or_default();
        // a size from another screen or a broken file must not make a window nobody can use
        memory.size = memory.size.filter(|(width, height)| {
            (640.0..=16_384.0).contains(width) && (400.0..=16_384.0).contains(height)
        });
        memory
    }

    /// Writes it.
    pub fn write(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::play::{Join, Password};

    use super::*;

    #[test]
    fn it_comes_back() {
        let mut memory = Memory {
            theme: ThemeChoice::Light,
            size: Some((1280.0, 720.0)),
            ..Memory::default()
        };
        memory.lessons.insert("signals".to_owned());
        memory.last = Some(LastDrive {
            scenery: "Testowo".to_owned(),
            ..LastDrive::default()
        });
        assert_eq!(Memory::read(&memory.write()), memory);
    }

    #[test]
    fn a_broken_file_is_none() {
        for text in ["", "{", "[]", "{\"theme\":7}", "\0"] {
            assert_eq!(Memory::read(text), Memory::default(), "{text:?}");
        }
        assert_eq!(Memory::read("{\"size\":[1.0,1.0]}").size, None);
        assert_eq!(Memory::read("{\"size\":[1e30,900.0]}").size, None);
    }

    #[test]
    fn no_password_is_kept() {
        let start = Start {
            session: Session::Join(Join {
                invitation: "ruszyna://join/x".to_owned(),
                password: Some(Password("secret".to_owned())),
                role: None,
            }),
            ..Start::default()
        };
        let kept = LastDrive::new(&start, "S".to_owned(), "T".to_owned(), 1);
        let memory = Memory {
            last: Some(kept),
            ..Memory::default()
        };
        assert!(!memory.write().contains("secret"));
        assert!(!memory.write().contains("ruszyna://"));
    }

    proptest::proptest! {
        #[test]
        fn any_text_can_be_read(text in ".{0,200}") {
            Memory::read(&text);
        }
    }
}
