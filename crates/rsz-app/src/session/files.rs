// SPDX-License-Identifier: MPL-2.0
//! Whether two games have the same files, and the small files of a player for sessions.

use rsz_core::EventId;
use rsz_events::Events;
use rsz_launcher_core::find;
use rsz_launcher_core::library::Scenery;
use rsz_launcher_core::sessions::{self, AddonLabel};
use rsz_launcher_core::text::Result;
use rsz_launcher_core::train::Car;
use rsz_net::content::Manifest;
use rsz_sim::Simulation;
use rsz_vfs::{UserDir, Vfs};

use crate::content::Content;

/// The version of the installation, as others are told it.
fn version(files: &Vfs) -> String {
    files
        .layers()
        .first()
        .and_then(|layer| find::check(layer.root()).version.line())
        .unwrap_or_default()
}

/// The add-ons which are switched on. While the launcher changes them they aren't known, and a difference is told without them.
fn addons(dir: Option<&UserDir>) -> Vec<AddonLabel> {
    dir.and_then(|dir| rsz_addon::Store::open(dir.clone()).ok())
        .map(|store| rsz_launcher_core::addons::labels(&store))
        .unwrap_or_default()
}

/// What others need to have for this scenery.
pub fn offer(content: &Content, addon_folder: Option<&UserDir>) -> Result<Manifest> {
    let cars: Vec<Car> = content
        .trains
        .iter()
        .flat_map(|train| &train.vehicles)
        .filter_map(|entry| entry.kind.as_ref())
        .map(|kind| Car {
            folder: kind
                .folder
                .trim_matches('/')
                .trim_start_matches("dynamic/")
                .to_owned(),
            model: kind.type_name.clone(),
            ..Car::default()
        })
        .collect();
    let scenery = Scenery {
        file: content.scenery.clone(),
        ..Scenery::default()
    };
    sessions::offer(
        &content.files,
        &scenery,
        &cars,
        &version(&content.files),
        &addons(addon_folder),
    )
}

/// What is here of all a host asks for.
pub fn answer(wanted: &Manifest, files: &Vfs, addon_folder: Option<&UserDir>) -> Manifest {
    sessions::answer(wanted, files, &version(files), &addons(addon_folder))
}

/// The events which throw one switch and do nothing else: a shunter may set them off.
pub fn events_of_shunters(simulation: &Simulation, content: &Content) -> Vec<EventId> {
    let read = simulation.content();
    let events = Events::new(std::sync::Arc::clone(&read.program), read.seed);
    let map = rsz_map::Map::new(
        &content.entries,
        &read.network,
        &read.wires,
        &events,
        &rsz_map::Options::default(),
    );
    let switches = map.switches().iter();
    switches.flat_map(|switch| switch.events).flatten().collect()
}

/// The key of this game, if one is kept: by it the others know it again.
pub fn key(keep: Option<&UserDir>, name: &str) -> Option<[u8; 32]> {
    let dir = keep.filter(|dir| dir.exists(name))?;
    dir.read(name, 32).ok()?.try_into().ok()
}

/// Keeps the key for the next time.
pub fn keep_key(keep: Option<&UserDir>, name: &str, key: &[u8; 32]) {
    if let Some(dir) = keep
        && self::key(keep, name).as_ref() != Some(key)
        && let Err(error) = dir.write(name, key)
    {
        tracing::warn!("the key of this game can't be kept: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let dir = UserDir::open(folder.path(), &[]).expect("it can be used");
        assert_eq!(key(Some(&dir), "a.key"), None);
        keep_key(Some(&dir), "a.key", &[7; 32]);
        assert_eq!(key(Some(&dir), "a.key"), Some([7; 32]));
        // one which was cut off is none
        dir.write("a.key", &[1, 2, 3]).expect("it is written");
        assert_eq!(key(Some(&dir), "a.key"), None);
        assert_eq!(key(None, "a.key"), None);
    }
}
