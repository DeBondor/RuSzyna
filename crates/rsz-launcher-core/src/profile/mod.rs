// SPDX-License-Identifier: MPL-2.0
//! The player: a name, a picture, and the log of their drives. All of it stays on this computer.

mod details;
mod export;
mod log;
mod statistics;

use std::path::{Path, PathBuf};

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

pub use details::{DriveDetails, DriveEvent, LostPoints, ReportForm, drive_report, rules};
pub use export::{ExportFormat, export};
pub use log::{Drive, Drives, FurtherMistakes, Mistakes, Mode, Program, Stop, Vehicle};
pub use statistics::{Level as Qualification, Series, Statistics, statistics};

use crate::store::{read_or_set_aside, write_json};
use crate::text::{Notice, Result, say};

const FILE: &str = "player.json";
const AVATAR: &str = "avatar.png";
/// The side of the picture, pixels.
const AVATAR_SIDE: u32 = 256;
/// The longest name, as in a session.
const LONGEST_NAME: usize = 32;

/// Who plays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    /// The name others see in a session. Empty until the player gives one: the name of the user of the system is never taken.
    pub name: String,
    /// The picture, a PNG file.
    pub avatar: Option<PathBuf>,
}

/// Reads who plays, with a word on it if the file was damaged.
pub fn load(dir: &UserDir) -> Result<(Player, Option<Notice>)> {
    let (mut player, notice) = read_or_set_aside::<Player>(dir, FILE, |text| {
        serde_json::from_str(text).map_err(|error| error.to_string())
    })?;
    player.avatar = if dir.exists(AVATAR) {
        Some(dir.disk_path(AVATAR)?)
    } else {
        None
    };
    Ok((player, notice))
}

/// A name as it is kept: without signs nobody sees, and not too long.
fn clean_name(name: &str) -> String {
    let words: String = name
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    words
        .chars()
        .take(LONGEST_NAME)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// Changes the name.
pub fn set_name(dir: &UserDir, name: &str) -> Result<()> {
    write_json(
        dir,
        FILE,
        &Player {
            name: clean_name(name),
            avatar: None,
        },
    )
}

/// Takes a picture of the player's from any file, or with `None` takes it away. A small copy is kept.
pub fn set_avatar(dir: &UserDir, picture: Option<&Path>) -> Result<()> {
    let Some(picture) = picture else {
        if dir.exists(AVATAR) {
            dir.remove_file(AVATAR)?;
        }
        return Ok(());
    };
    let bad = |error: String| say!("library.bad_picture", file = picture.display(), reason = error);
    let image = rsz_texture::thumbnail_file(picture, AVATAR_SIDE, &rsz_texture::Options::default())
        .map_err(|error| bad(error.to_string()))?;
    // the copy has nothing of what a camera writes into a picture
    let png = image.to_png().map_err(|error| bad(error.to_string()))?;
    Ok(dir.write(AVATAR, &png)?)
}

#[cfg(test)]
mod tests;
