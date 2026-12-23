// SPDX-License-Identifier: MPL-2.0
//! The add-ons for a window: what is installed, what a dropped file would do, installing it, and checking what is there.
//! The work itself is that of `rsz-addon`; nothing of it is done in the folder of the game.

mod check;
mod view;

use std::path::{Path, PathBuf};

use rsz_addon::{InspectOptions, InstallOptions, Plan, Scripts, Store, Watch};
use rsz_vfs::{Vfs, VfsPath};
use serde::{Deserialize, Serialize};

pub use check::{AddonCheck, FaultGroup, FaultPlace, check};
pub use view::{
    AddonView, AddonsView, ConflictView, OtherVersion, OverlapView, PlanView, RelationKind, ScriptView,
    label, labels,
};

use crate::text::{Result, say};

/// Which archive, and how the player has answered what couldn't be guessed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Archive {
    /// The `.zip` or `.7z` file.
    pub path: PathBuf,
    /// The folder of the archive which stands for that of the game, one of those the plan names.
    pub root: Option<String>,
    /// The folder of the game everything goes to, as `dynamic/pkp`.
    pub place: Option<String>,
    /// The add-on it is a new version of, when the archive doesn't say.
    pub id: Option<String>,
}

/// What to do with the scripts of an add-on: they are programs of somebody else's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case")]
pub enum ScriptChoice {
    /// Install nothing if there are any.
    #[default]
    Ask,
    /// Install the add-on without them.
    LeaveOut,
    /// Install them. The player has seen them.
    Install {
        /// The mark of the scripts which were shown, from the plan. If the archive has others by now, nothing is installed.
        seen: String,
    },
}

fn plan(archive: &Archive, game: &Vfs, store: &Store, watch: &mut dyn Watch) -> Result<Plan> {
    let place = match archive
        .place
        .as_deref()
        .map(str::trim)
        .filter(|place| !place.is_empty())
    {
        Some(place) => Some(
            VfsPath::parse(place)
                .map_err(|error| say!("addons.bad_place", place = place, reason = error.to_string()))?,
        ),
        None => None,
    };
    let options = InspectOptions {
        id: archive.id.clone().filter(|id| !id.is_empty()),
        root: archive.root.clone(),
        place,
        ..InspectOptions::default()
    };
    Ok(rsz_addon::inspect(
        &archive.path,
        &options,
        Some(game),
        Some(store),
        watch,
    )?)
}

/// Looks at an archive and says what it would do. Nothing is written.
pub fn inspect(archive: &Archive, game: &Vfs, store: &Store, watch: &mut dyn Watch) -> Result<PlanView> {
    Ok(PlanView::new(&plan(archive, game, store, watch)?, store))
}

/// Installs an archive, as a new add-on or as a new version of one, and gives its id. An error or a stop leaves everything as it
/// was.
pub fn install(
    archive: &Archive,
    scripts: &ScriptChoice,
    game: &Vfs,
    store: &mut Store,
    watch: &mut dyn Watch,
) -> Result<String> {
    let plan = plan(archive, game, store, watch)?;
    let scripts = match scripts {
        ScriptChoice::Ask => Scripts::Ask,
        ScriptChoice::LeaveOut => Scripts::LeaveOut,
        ScriptChoice::Install { seen } if *seen == view::mark_of_scripts(&plan) => Scripts::Install,
        ScriptChoice::Install { .. } => {
            return Err(say!("addons.other_scripts", file = file_name(&archive.path)).into());
        }
    };
    let options = InstallOptions {
        scripts,
        ..InstallOptions::default()
    };
    Ok(store.install(&plan, &options, Some(game), watch)?.id.clone())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests;
