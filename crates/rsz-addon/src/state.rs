// SPDX-License-Identifier: MPL-2.0
//! What is installed, as it is kept on the disk.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::content::Kind;
use crate::error::{Error, Result};
use crate::manifest::Dependency;
use crate::names::is_slug;

/// The version of the format this program writes.
const VERSION: u32 = 1;

/// One installed version of an add-on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    /// Its number, no two the same, which names its folder. A newer package has a higher one.
    pub number: u32,
    /// What the player sees.
    pub name: String,
    /// Empty when nobody said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// Who made it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    /// On what terms.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub licence: String,
    /// A few sentences.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Its page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub homepage: String,
    /// What it brings.
    #[serde(default)]
    pub kinds: Vec<Kind>,
    /// How many files it has, with those the game had already.
    pub files: u64,
    /// How many of them are the same as those of the game, and are not kept twice.
    #[serde(default)]
    pub in_game: u64,
    /// What it takes on the disk, in bytes.
    pub size: u64,
    /// How many scripts were installed.
    #[serde(default)]
    pub scripts: u64,
    /// How many scripts of the archive the player left out.
    #[serde(default)]
    pub scripts_left_out: u64,
    /// BLAKE3 of its content in hexadecimal digits: equal for players who have the same files.
    pub content: String,
    /// The name of the archive it came from.
    #[serde(default)]
    pub archive: String,
    /// When it was installed, in seconds since 1970.
    #[serde(default)]
    pub installed: u64,
    /// What it needs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<Dependency>,
}

/// An add-on with all its versions which are on the disk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Addon {
    /// What tells it from others: the name of its folder and of its layer.
    pub id: String,
    /// Whether the game sees it.
    pub enabled: bool,
    /// Whether the id was given by the author, and not deduced from the name of the archive.
    #[serde(default)]
    pub declared: bool,
    /// The number of the package in use.
    pub current: u32,
    /// From the oldest to the newest; never empty.
    #[serde(rename = "package")]
    pub packages: Vec<Package>,
}

impl Addon {
    /// The version in use.
    pub fn package(&self) -> &Package {
        let current = self
            .packages
            .iter()
            .find(|package| package.number == self.current);
        // `State::check` makes sure of it
        current.unwrap_or(&self.packages[0])
    }

    /// The version [`Store::roll_back`](crate::Store::roll_back) goes to.
    pub fn previous(&self) -> Option<&Package> {
        let older = self.packages.iter().rev();
        older.into_iter().find(|package| package.number < self.current)
    }
}

/// Everything there is to know. The order of the add-ons is that of their layers, from the bottom to the top.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct State {
    pub version: u32,
    /// The number of the next package.
    pub next: u32,
    /// Folders of packages, as `id/number`, which are being made or deleted. Whatever of them is there belongs to nobody.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discard: Vec<String>,
    #[serde(default, rename = "addon", skip_serializing_if = "Vec::is_empty")]
    pub addons: Vec<Addon>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: VERSION,
            next: 1,
            discard: Vec::new(),
            addons: Vec::new(),
        }
    }
}

/// The folder of a package in that of the add-ons.
pub(crate) fn folder_of(id: &str, number: u32) -> String {
    format!("{id}/{number}")
}

/// The other way: the id and the number of a folder this program made.
pub(crate) fn parse_folder(folder: &str) -> Option<(&str, u32)> {
    let (id, number) = folder.split_once('/')?;
    let number: u32 = number.parse().ok()?;
    (is_slug(id) && folder_of(id, number) == folder).then_some((id, number))
}

impl State {
    pub fn to_text(&self) -> Result<String> {
        toml::to_string(self).map_err(|error| Error::BrokenPackage {
            path: STATE.into(),
            reason: error.to_string(),
        })
    }

    /// Reads the state. `Ok(None)` when it's broken.
    pub fn parse(text: &str) -> Result<Option<Self>> {
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        // looked at first, since the rest may be anything in a newer one
        let Ok(Version { version }) = toml::from_str(text) else {
            return Ok(None);
        };
        if version > VERSION {
            return Err(Error::NewerState { version });
        }
        let state: Option<Self> = toml::from_str(text).ok();
        Ok(state.filter(State::check))
    }

    /// Whether it makes sense: somebody may have edited it.
    fn check(&self) -> bool {
        let mut ids = HashSet::new();
        let mut numbers = HashSet::new();
        self.addons.iter().all(|addon| {
            is_slug(&addon.id)
                && ids.insert(&addon.id)
                && addon
                    .packages
                    .iter()
                    .any(|package| package.number == addon.current)
                && addon.packages.is_sorted_by_key(|package| package.number)
                && addon
                    .packages
                    .iter()
                    .all(|package| package.number < self.next && numbers.insert(package.number))
        })
    }

    pub fn has_folder(&self, folder: &str) -> bool {
        parse_folder(folder).is_some_and(|(id, number)| {
            let of_id = self.addons.iter().filter(|addon| addon.id == id);
            of_id
                .flat_map(|addon| &addon.packages)
                .any(|package| package.number == number)
        })
    }
}

/// The name of the file with the state.
pub(crate) const STATE: &str = "addons.toml";

#[cfg(test)]
pub(crate) mod tests {
    use proptest::prelude::*;

    use super::*;

    pub fn package(number: u32) -> Package {
        Package {
            number,
            name: "Próba".into(),
            version: format!("1.{number}"),
            authors: vec!["Ktoś".into()],
            licence: String::new(),
            description: "a\nb \"c\"".into(),
            homepage: String::new(),
            kinds: vec![Kind::Vehicles, Kind::Scripts],
            files: 3,
            in_game: 0,
            size: 7,
            scripts: 1,
            scripts_left_out: 0,
            content: "ab".into(),
            archive: "x.zip".into(),
            installed: 5,
            dependencies: vec![Dependency {
                id: "b".into(),
                version: String::new(),
            }],
        }
    }

    fn state() -> State {
        State {
            next: 5,
            discard: vec!["a/4".into()],
            addons: vec![Addon {
                id: "a".into(),
                enabled: true,
                declared: false,
                current: 3,
                packages: vec![package(1), package(3)],
            }],
            ..State::default()
        }
    }

    #[test]
    fn a_state_is_read_as_it_was_written() {
        for state in [State::default(), state()] {
            assert_eq!(State::parse(&state.to_text().unwrap()).unwrap(), Some(state));
        }
        assert_eq!(state().addons[0].package().number, 3);
        assert_eq!(state().addons[0].previous().unwrap().number, 1);
    }

    #[test]
    fn a_newer_state_is_not_touched() {
        let newer = "version = 2\naddon = \"everything is different\"";
        assert!(matches!(
            State::parse(newer),
            Err(Error::NewerState { version: 2 })
        ));
    }

    #[test]
    fn a_state_without_sense_is_broken() {
        let break_it = |change: fn(&mut State)| {
            let mut state = state();
            change(&mut state);
            assert_eq!(State::parse(&state.to_text().unwrap()).unwrap(), None);
        };
        break_it(|state| state.addons[0].id = "../x".into());
        break_it(|state| state.addons[0].current = 2);
        break_it(|state| state.addons[0].packages.clear());
        break_it(|state| state.addons[0].packages.reverse());
        break_it(|state| state.next = 3);
        break_it(|state| state.addons.push(state.addons[0].clone()));
        assert_eq!(State::parse("").unwrap(), None);
        assert_eq!(State::parse("version = 1\nnext").unwrap(), None);
    }

    #[test]
    fn only_folders_of_packages_are_recognised() {
        assert_eq!(parse_folder("ep07/12"), Some(("ep07", 12)));
        for folder in ["ep07", "../12", "ep07/../x", "ep07/012", "ep07/1/2", "/1", "C:/1"] {
            assert_eq!(parse_folder(folder), None, "{folder}");
        }
    }

    proptest! {
        #[test]
        fn garbage_is_no_state(text in any::<String>()) {
            prop_assert!(!matches!(State::parse(&text), Ok(Some(_))));
        }
    }
}
