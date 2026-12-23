// SPDX-License-Identifier: MPL-2.0
//! Trains the player has put together and keeps for another time.

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use super::Car;
use crate::store::{read_json, write_json};
use crate::text::{Result, say};

/// The most vehicles of a kept train: more than any game would bear.
const MOST_CARS: usize = 2000;

/// A kept train.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedTrain {
    /// What tells it from others.
    pub id: String,
    /// What the player calls it.
    pub name: String,
    /// When it was kept, in seconds since 1970.
    pub at: u64,
    /// Its vehicles.
    pub cars: Vec<Car>,
}

/// The kept trains, each in a file of its own, so that one may be given to a friend.
#[derive(Clone, Debug)]
pub struct Compositions {
    dir: UserDir,
}

impl Compositions {
    /// Those in this folder of the player's.
    pub fn open(dir: UserDir) -> Self {
        Self { dir }
    }

    /// All of them by name. Files which can't be read are passed over.
    pub fn list(&self) -> Vec<SavedTrain> {
        let entries = self.dir.list("").unwrap_or_default();
        let ids = entries
            .iter()
            .filter_map(|entry| entry.name.strip_suffix(".json"));
        let mut trains: Vec<SavedTrain> = ids.filter_map(|id| self.get(id).ok()).collect();
        trains.sort_by_cached_key(|train| (train.name.to_lowercase(), train.id.clone()));
        trains
    }

    /// One of them.
    pub fn get(&self, id: &str) -> Result<SavedTrain> {
        let mut train: SavedTrain = read_json(&self.dir, &file(id))?.ok_or_else(|| not_saved(id))?;
        train.id = id.to_owned();
        train.cars.truncate(MOST_CARS);
        Ok(train)
    }

    /// Keeps a train. One of the same name is replaced.
    pub fn save(&self, name: &str, cars: &[Car]) -> Result<SavedTrain> {
        let name = name.trim();
        if name.is_empty() {
            return Err(say!("train.no_name").into());
        }
        let known = self.list();
        let id = match known
            .iter()
            .find(|train| train.name.to_lowercase() == name.to_lowercase())
        {
            Some(train) => train.id.clone(),
            None => {
                let simple = |letter: char| {
                    if letter.is_ascii_alphanumeric() {
                        letter.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                };
                let short: String = name.chars().take(40).map(simple).collect();
                let short = format!("train-{}", short.trim_matches('-'));
                let taken = known.into_iter().map(|train| train.id).collect();
                super::free_name(&short, &taken)
            }
        };
        let train = SavedTrain {
            id,
            name: name.to_owned(),
            at: crate::date::now(),
            cars: cars.iter().take(MOST_CARS).cloned().collect(),
        };
        write_json(&self.dir, &file(&train.id), &train)?;
        Ok(train)
    }

    /// Forgets one.
    pub fn remove(&self, id: &str) -> Result<()> {
        if !self.dir.exists(&file(id)) {
            return Err(not_saved(id));
        }
        Ok(self.dir.remove_file(&file(id))?)
    }
}

/// The failure of asking for a train which isn't kept.
pub fn not_saved(id: &str) -> crate::text::Failure {
    say!("train.not_saved", id = id).into()
}

/// An id is a name of a file: anything which would lead elsewhere is no id of ours.
fn file(id: &str) -> String {
    let id: String = id
        .chars()
        .filter(|letter| letter.is_alphanumeric() || matches!(letter, '-' | '_'))
        .collect();
    format!("{id}.json")
}
