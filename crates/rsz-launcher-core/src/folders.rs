// SPDX-License-Identifier: MPL-2.0
//! Where the files of the player are. The game uses the same places, so it takes them from here.

use std::path::Path;

use rsz_vfs::{UserDir, UserLocations};

use crate::text::{Result, say};

/// The folders of the player.
#[derive(Clone, Debug)]
pub struct Folders {
    /// What can't be made again: add-ons, trains, the profile, records of changes.
    pub data: UserDir,
    /// The settings.
    pub settings: UserDir,
    /// What can be made again.
    pub cache: UserDir,
}

impl Folders {
    /// The usual ones of this system.
    pub fn of_player() -> Result<Self> {
        let places = UserLocations::of_player().ok_or_else(|| say!("error.no_folders"))?;
        Ok(Self {
            data: UserDir::open(&places.data, &[])?,
            settings: UserDir::open(&places.settings, &[])?,
            cache: UserDir::open(&places.cache, &[])?,
        })
    }

    /// All in one folder: for a stick, for tests, and for several players of one computer.
    pub fn at(home: &Path) -> Result<Self> {
        let home = UserDir::open(home, &[])?;
        Ok(Self {
            data: home.subfolder("data")?,
            settings: home.subfolder("settings")?,
            cache: home.subfolder("cache")?,
        })
    }

    /// An error when one of them lies in the folder of the game or the other way round: nothing may be written there.
    pub fn apart_from(&self, game: &Path) -> Result<()> {
        for dir in [&self.data, &self.settings, &self.cache] {
            UserDir::open(dir.root(), &[game])?;
        }
        Ok(())
    }

    /// The add-ons.
    pub fn addons(&self) -> Result<UserDir> {
        Ok(self.data.subfolder("addons")?)
    }

    /// The trains the player has put together.
    pub fn trains(&self) -> Result<UserDir> {
        Ok(self.data.subfolder("trains")?)
    }

    /// The profile and the driving log.
    pub fn profile(&self) -> Result<UserDir> {
        Ok(self.data.subfolder("profile")?)
    }

    /// The records of what was changed in the folder of the original game.
    pub fn classic(&self) -> Result<UserDir> {
        Ok(self.data.subfolder("classic")?)
    }

    /// The saved drives.
    pub fn saves(&self) -> Result<UserDir> {
        Ok(self.data.subfolder("saves")?)
    }

    /// The recordings of the black box.
    pub fn recordings(&self) -> Result<UserDir> {
        Ok(self.data.subfolder("recordings")?)
    }

    /// Logs, the mark of a running game and what is left of crashes.
    pub fn logs(&self) -> Result<UserDir> {
        Ok(self.data.subfolder("logs")?)
    }
}
