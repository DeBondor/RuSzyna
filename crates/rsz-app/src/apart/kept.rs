// SPDX-License-Identifier: MPL-2.0
//! Which windows the player opened and where they stood, in a file of its own beside the settings.

use std::collections::BTreeMap;

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use super::monitors::{Monitor, is_in_reach};
use super::{Place, What};

/// The file in the folder of the settings.
const FILE: &str = "windows.json";
/// It never gets larger than this, bytes.
const LARGEST: u64 = 64 << 10;
/// So many windows are remembered.
const MOST: usize = 64;
/// The sides a window may have, pixels.
const SIDES: (u32, u32) = (120, 16_384);

/// A window as the player left it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Left {
    /// It is open. Nothing: the player has neither opened nor closed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    open: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<(i32, i32)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<(u32, u32)>,
}

/// All of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// They stay before all other windows.
    pub on_top: bool,
    windows: BTreeMap<String, Left>,
    /// Something isn't in the file yet.
    #[serde(skip)]
    changed: bool,
}

fn key(what: &What) -> Option<String> {
    match what {
        // these stand where the settings say
        What::World(_) => None,
        What::Screen(script) => Some(format!("screen {script}")),
        What::Panel(panel) => Some(format!("panel {}", panel.word())),
    }
}

impl Kept {
    /// As the player left them. A file which can't be read is as none.
    pub fn load(dir: Option<&UserDir>) -> Self {
        let Some(dir) = dir.filter(|dir| dir.exists(FILE)) else {
            return Self::default();
        };
        let read = dir.read(FILE, LARGEST).map_err(|error| error.to_string());
        let read = read.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()));
        read.unwrap_or_else(|error| {
            tracing::warn!("{FILE} can't be read, so the windows stand where they did at first: {error}");
            Self::default()
        })
    }

    /// Writes them, if something changed.
    pub fn save(&mut self, dir: Option<&UserDir>) {
        if !std::mem::take(&mut self.changed) {
            return;
        }
        let Some(dir) = dir else { return };
        let written = serde_json::to_vec_pretty(self)
            .map_err(|error| error.to_string())
            .and_then(|bytes| dir.write(FILE, &bytes).map_err(|error| error.to_string()));
        if let Err(error) = written {
            tracing::warn!("the places of the windows can't be saved: {error}");
        }
    }

    /// Whether something is to be written.
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    fn change(&mut self, what: &What, change: impl FnOnce(&mut Left)) {
        let Some(key) = key(what) else { return };
        if self.windows.len() >= MOST && !self.windows.contains_key(&key) {
            return;
        }
        let left = self.windows.entry(key).or_default();
        let before = *left;
        change(left);
        self.changed |= *left != before;
    }

    fn of(&self, what: &What) -> Left {
        let left = key(what).and_then(|key| self.windows.get(&key));
        left.copied().unwrap_or_default()
    }

    /// Whether it is open; `usual` while the player has said nothing.
    pub fn is_open(&self, what: &What, usual: bool) -> bool {
        self.of(what).open.unwrap_or(usual)
    }

    /// Opens it or closes it.
    pub fn open(&mut self, what: &What, open: bool) {
        self.change(what, |left| left.open = Some(open));
    }

    /// All before the others, or not.
    pub fn set_on_top(&mut self, on_top: bool) {
        self.changed |= self.on_top != on_top;
        self.on_top = on_top;
    }

    /// It was moved there.
    pub fn moved(&mut self, what: &What, position: (i32, i32)) {
        self.change(what, |left| left.position = Some(position));
    }

    /// It was made so large. One which is folded up has no size, which is none to keep.
    pub fn resized(&mut self, what: &What, size: (u32, u32)) {
        if size.0 > 0 && size.1 > 0 {
            self.change(what, |left| left.size = Some(size));
        }
    }

    /// Where it is to be opened, with `size` for the first time. One which stood on a monitor that is gone comes where the system puts it.
    pub fn place(&self, what: &What, size: (u32, u32), monitors: &[Monitor]) -> Place {
        let left = self.of(what);
        let (wide, high) = left.size.unwrap_or(size);
        let size = (wide.clamp(SIDES.0, SIDES.1), high.clamp(SIDES.0, SIDES.1));
        Place::Free {
            position: left
                .position
                .filter(|position| is_in_reach(monitors, *position, size)),
            size,
        }
    }

    /// Everything as at first.
    pub fn reset(&mut self) {
        *self = Self {
            changed: true,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::super::Panel;
    use super::super::monitors::tests::monitor;
    use super::*;

    #[test]
    fn a_window_stands_in_the_next_game_where_it_was_left() {
        let folder = tempfile::tempdir().expect("a folder");
        let dir = UserDir::open(folder.path(), &[]).expect("it can be used");
        let (map, screen) = (What::Panel(Panel::Map), What::Screen("pfd".into()));
        let both = [monitor("A", (0, 0)), monitor("B", (1920, 0))];
        let mut kept = Kept::load(Some(&dir));
        assert!(!kept.is_open(&map, false) && kept.is_open(&screen, true));
        assert_eq!(
            kept.place(&map, (900, 700), &both),
            Place::Free {
                position: None,
                size: (900, 700)
            }
        );
        kept.open(&map, true);
        kept.open(&screen, false);
        kept.moved(&map, (2000, 50));
        kept.resized(&map, (640, 480));
        // folded up
        kept.resized(&map, (0, 0));
        kept.set_on_top(true);
        kept.save(Some(&dir));
        assert!(!kept.is_changed());

        let next = Kept::load(Some(&dir));
        assert_eq!(next, kept);
        assert!(next.is_open(&map, false) && !next.is_open(&screen, true) && next.on_top);
        let place = |monitors| next.place(&map, (900, 700), monitors);
        let size = (640, 480);
        let position = Some((2000, 50));
        assert_eq!(place(&both), Place::Free { position, size });
        // its monitor isn't there today
        assert_eq!(place(&both[..1]), Place::Free { position: None, size });
    }

    #[test]
    fn a_damaged_file_stops_nothing_and_many_windows_are_not_all_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let dir = UserDir::open(folder.path(), &[]).expect("it can be used");
        for wrong in [
            "{ nonsense",
            "[]",
            r#"{"windows": {"panel map": {"size": [-1, 5]}}}"#,
        ] {
            dir.write(FILE, wrong.as_bytes()).expect("it is written");
            assert_eq!(Kept::load(Some(&dir)), Kept::default(), "{wrong}");
        }
        let huge = br#"{"windows": {"panel map": {"open": true, "size": [1, 4000000000]}}}"#;
        dir.write(FILE, huge).expect("it is written");
        let kept = Kept::load(Some(&dir));
        assert_eq!(
            kept.place(&What::Panel(Panel::Map), (5, 5), &[]),
            Place::Free {
                position: None,
                size: (120, 16_384)
            }
        );
        let mut many = Kept::default();
        for number in 0..500 {
            many.open(&What::Screen(number.to_string()), true);
        }
        assert_eq!(many.windows.len(), MOST);
        many.open(&What::World(1), true);
        assert_eq!(many.windows.len(), MOST, "a view of the world isn't kept");
    }
}
