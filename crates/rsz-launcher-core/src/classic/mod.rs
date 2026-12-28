// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): starter/eu07_starter.cpp
//! The original MaSzyna, for players who still want to start it.
//!
//! It knows one folder only, so the add-ons and a changed scenario have to be copied into that. This happens only with a
//! [`Consent`] naming the folder, and every step is written into a [`Journal`] which puts everything back exactly. The add-ons
//! and the scenario have a journal each: a scenario comes and goes with every start, the add-ons stay.

mod journal;
mod program;
mod textures;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_addon::{Store, mount};
use rsz_vfs::{Layer, LayerKind, LayerSource, UserDir, Vfs, VfsFile, VfsPath};
use serde::{Deserialize, Serialize};

pub use journal::{Applied, Consent, Journal, Undone};
pub use program::{executables, explain_exit, has_avx2, preflight};

use crate::text::{Failure, Level, Notice, Result, say};
use journal::Source;

/// Changed when other files would be written for the same add-ons.
const WAY: &str = "1";
/// The files of the programs in Python, which the original runs with all rights of the player.
const SCRIPTS: [&str; 2] = ["py", "lua"];
/// How many names of a list are given.
const SHOWN: usize = 200;

/// What applying the add-ons would do to the folder of the original.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClassicPlan {
    /// The folder of the game which would be written to. A consent has to name it.
    pub game: PathBuf,
    /// The add-ons which are switched on, the lowest first.
    pub addons: Vec<String>,
    /// Exactly these are applied already, so that nothing would be done.
    pub up_to_date: bool,
    /// How many files would be new.
    pub added: usize,
    /// How many files of the game would be replaced, a copy of each being kept.
    pub replaced: usize,
    /// How much would be written, copies included.
    pub bytes: u64,
    /// The databases of skins which would be put together from the game's and the add-ons'.
    pub merged: Vec<String>,
    /// Programs among the files, which the original runs without any limits. At most 200 of them.
    pub scripts: Vec<String>,
    /// What to know before.
    pub notices: Vec<Notice>,
}

/// The original game with what this program has changed in its folder.
#[derive(Debug)]
pub struct Classic {
    game: PathBuf,
    addons: Journal,
    scenario: Journal,
}

/// A file of an add-on.
struct Copied(VfsFile);

impl Source for Copied {
    fn content(&self) -> Result<Vec<u8>> {
        Ok(self.0.read()?)
    }
}

/// A database of skins put together from several, the lowest first.
struct Merged(Vec<VfsFile>);

impl Source for Merged {
    fn content(&self) -> Result<Vec<u8>> {
        let files = self.0.iter().map(VfsFile::read).collect::<Result<Vec<_>, _>>()?;
        Ok(textures::merge(&files))
    }
}

type Files = Vec<(VfsPath, Box<dyn Source>)>;

impl Classic {
    /// The game in this folder, with the journals in a folder of the player's.
    pub fn new(game: &Path, journals: &UserDir) -> Result<Self> {
        Ok(Self {
            game: game.to_owned(),
            addons: Journal::open(journals.subfolder("addons")?),
            scenario: Journal::open(journals.subfolder("scenario")?),
        })
    }

    /// What of the add-ons is in the folder of the game now.
    pub fn applied(&self) -> Result<Option<Applied>> {
        self.addons.applied()
    }

    /// Whether anything of this program's is in the folder of the game, a scenario included.
    pub fn is_changed(&self) -> bool {
        // a journal which can't be read stands for changes, too
        [&self.addons, &self.scenario]
            .iter()
            .any(|journal| !matches!(journal.applied(), Ok(None)))
    }

    /// Tells one state of the add-ons from another.
    fn fingerprint(&self, store: &Store, version: &str) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(format!("{WAY}\n{version}\n").as_bytes());
        for addon in store.addons().iter().filter(|addon| addon.enabled) {
            let number = (addon.current, &addon.package().content);
            hasher.update(format!("{} {number:?}\n", addon.id).as_bytes());
        }
        hasher.finalize().to_hex().to_string()
    }

    fn layers(&self, store: &Store) -> Result<Vfs> {
        Ok(mount(
            Arc::new(Layer::scan(LayerSource::installation(&self.game))?),
            store.layers(),
        )?)
    }

    /// What applying the add-ons which are switched on would do. Writes nothing. `version` is the one of the game: after an
    /// update of it the add-ons have to be applied again.
    pub fn plan(&self, store: &Store, version: &str) -> Result<ClassicPlan> {
        let applied = self.addons.applied()?;
        let fingerprint = self.fingerprint(store, version);
        let up_to_date = applied
            .as_ref()
            .is_some_and(|now| now.finished && now.fingerprint == fingerprint);
        let mut plan = ClassicPlan {
            game: self.game.clone(),
            addons: store
                .addons()
                .iter()
                .filter(|addon| addon.enabled)
                .map(|addon| addon.id.clone())
                .collect(),
            up_to_date,
            ..ClassicPlan::default()
        };
        if up_to_date {
            return Ok(plan);
        }
        let vfs = self.layers(store)?;
        for file in of_addons(&vfs)? {
            let path = file.path();
            plan.bytes += file.indexed_size();
            let layers = vfs.providers(path.as_str());
            match layers
                .iter()
                .find(|file| file.layer().kind() == LayerKind::Installation)
            {
                Some(old) => {
                    plan.replaced += 1;
                    plan.bytes += old.indexed_size();
                }
                None => plan.added += 1,
            }
            if is_merged(&path) && layers.len() > 1 && plan.merged.len() < SHOWN {
                plan.merged.push(path.to_string());
            }
            if path
                .extension()
                .is_some_and(|extension| SCRIPTS.contains(&extension))
                && plan.scripts.len() < SHOWN
            {
                plan.scripts.push(path.to_string());
            }
        }
        let mut tell = |level, message| plan.notices.push(Notice { level, message });
        if !plan.scripts.is_empty() {
            tell(
                Level::Warning,
                say!("classic.scripts", count = plan.scripts.len()),
            );
        }
        if applied.is_some() {
            tell(Level::Note, say!("classic.earlier"));
        }
        if let Some(free) = crate::system::free_space(&self.game)
            && free < plan.bytes
        {
            let (needed, free) = (crate::system::size(plan.bytes), crate::system::size(free));
            tell(
                Level::Fault,
                say!("classic.no_space", needed = needed, free = free),
            );
        }
        Ok(plan)
    }

    /// Copies the add-ons which are switched on into the folder of the game, in place of those applied before. After a failure
    /// or a cancel the folder is as it was without any add-ons.
    ///
    /// `go_on` is told how many files of how many are done, and which is next.
    pub fn apply(
        &self,
        store: &Store,
        version: &str,
        consent: &Consent,
        go_on: &mut dyn FnMut(usize, usize, &str) -> bool,
    ) -> Result<()> {
        consent.allows(&self.game)?;
        if self.plan(store, version)?.up_to_date {
            return Ok(());
        }
        // the lists have to be made of the game as it is without the add-ons applied before
        self.addons.undo(&self.game)?;
        let vfs = self.layers(store)?;
        let files: Files = of_addons(&vfs)?
            .into_iter()
            .map(|file| {
                let path = file.path().clone();
                let mut layers = if is_merged(&path) {
                    vfs.providers(path.as_str())
                } else {
                    Vec::new()
                };
                let source: Box<dyn Source> = if layers.len() > 1 {
                    layers.reverse();
                    Box::new(Merged(layers))
                } else {
                    Box::new(Copied(file))
                };
                (path, source)
            })
            .collect();
        let total = files.len();
        let fingerprint = self.fingerprint(store, version);
        self.addons
            .apply(&self.game, consent, &fingerprint, &files, &mut |done, name| {
                go_on(done, total, name)
            })
    }

    /// Takes the add-ons out of the folder of the game again, and the scenario.
    pub fn undo(&self) -> Result<Undone> {
        let scenario = self.scenario.undo(&self.game)?;
        let mut undone = self.addons.undo(&self.game)?;
        undone.left.extend(scenario.left);
        undone.left_folder = undone.left_folder.or(scenario.left_folder);
        Ok(undone)
    }

    /// Writes a scenario changed by the player into the folder of the game, for one start, and gives the name of its file. Its
    /// name begins with `$`, as those the original starter makes, which no list of sceneries shows.
    pub fn write_scenario(&self, name: &str, content: &[u8], consent: &Consent) -> Result<String> {
        consent.allows(&self.game)?;
        let name = format!("${}", name.trim_start_matches('$'));
        let path = VfsPath::parse(&format!("scenery/{name}")).map_err(|error| bad_name(&name, &error))?;
        let source: Box<dyn Source> = Box::new(content.to_vec());
        self.scenario
            .apply(&self.game, consent, "", &[(path, source)], &mut |_, _| true)?;
        Ok(name)
    }

    /// Takes the scenario out again.
    pub fn remove_scenario(&self) -> Result<Undone> {
        self.scenario.undo(&self.game)
    }

    /// The programs of the game, the newest first.
    pub fn programs(&self) -> Vec<PathBuf> {
        executables(&self.game)
    }
}

fn bad_name(name: &str, error: &rsz_vfs::PathError) -> Failure {
    say!("error.bad_file", file = name, reason = error.to_string()).into()
}

/// The files of the add-ons a player sees, each once.
fn of_addons(vfs: &Vfs) -> Result<Vec<VfsFile>> {
    Ok(vfs
        .walk("")?
        .filter(|file| file.layer().kind() == LayerKind::Addon)
        .collect())
}

fn is_merged(path: &VfsPath) -> bool {
    path.key().starts_with("dynamic/") && path.file_name().eq_ignore_ascii_case("textures.txt")
}

#[cfg(test)]
mod tests;
