// SPDX-License-Identifier: MPL-2.0
//! What the stages of a check share.

use std::collections::HashSet;
use std::hash::Hash;
use std::sync::{Arc, Mutex};

use rayon::prelude::*;
use rsz_model::LoadError;
use rsz_model::eu07m::RiggedError;
use rsz_text::{Diagnostics, Location, RandomSource};
use rsz_vehicle_def::read_fiz;
use rsz_vfs::VfsFile;

use crate::check::Options;
use crate::fault::{By, Fault, Kind};
use crate::find::{Finder, Loaded, Material, is_nothing};
use crate::report::{Collector, lock};
use crate::watch::{Counter, Stage, Watch};

/// The most ways through a file with random choices which are tried.
const MOST_WAYS: usize = 16;

/// Always takes the choice of one number, so that trying the numbers one after another meets all of them.
#[derive(Default)]
pub(crate) struct Nth {
    number: usize,
    most: usize,
}

impl RandomSource for Nth {
    fn below(&mut self, count: usize) -> usize {
        self.most = self.most.max(count);
        self.number.min(count.saturating_sub(1))
    }
}

/// Does the work once for every random choice the work meets.
pub(crate) fn every_way(mut work: impl FnMut(&mut Nth)) {
    let mut number = 0;
    loop {
        let mut nth = Nth { number, most: 0 };
        work(&mut nth);
        number += 1;
        if number >= nth.most.min(MOST_WAYS) {
            return;
        }
    }
}

/// A set many threads put things in.
pub(crate) struct Seen<T>(Mutex<HashSet<T>>);

impl<T> Default for Seen<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T: Eq + Hash> Seen<T> {
    /// It wasn't there yet.
    pub fn is_new(&self, item: T) -> bool {
        lock(&self.0).insert(item)
    }

    pub fn has(&self, item: &T) -> bool {
        lock(&self.0).contains(item)
    }
}

/// The loads a vehicle takes; `None` when there is no such vehicle.
type Loads = Option<Arc<[String]>>;

pub(crate) struct Work<'a> {
    pub finder: Finder,
    pub faults: Collector<'a>,
    pub options: &'a Options,
    pub watch: &'a Watch<'a>,
    models: Seen<(String, String)>,
    pub materials: Seen<(Arc<str>, String)>,
    /// The materials something asked for, whatever its folder.
    pub asked_for: Seen<Arc<str>>,
    /// The models something asked for, their paths in lower case and without the extension.
    pub models_asked_for: Seen<String>,
    told: Seen<Arc<str>>,
    vehicles: Mutex<std::collections::HashMap<String, Loads>>,
}

impl<'a> Work<'a> {
    pub fn new(finder: Finder, faults: Collector<'a>, options: &'a Options, watch: &'a Watch<'a>) -> Self {
        Self {
            finder,
            faults,
            options,
            watch,
            models: Seen::default(),
            materials: Seen::default(),
            asked_for: Seen::default(),
            models_asked_for: Seen::default(),
            told: Seen::default(),
            vehicles: Mutex::default(),
        }
    }

    /// The file belongs to what is asked about.
    pub fn in_scope(&self, file: &VfsFile) -> bool {
        let layer = self.options.layer.as_deref();
        layer.is_none_or(|layer| layer == file.layer().id())
    }

    /// Checks the items side by side until the check is stopped. Gives how many were checked.
    pub fn each<T: Sync>(
        &self,
        stage: Stage,
        items: &[T],
        name: impl Fn(&T) -> &str + Sync,
        check: impl Fn(&T) + Sync,
    ) -> usize {
        let counter = Counter::new(self.watch, stage, items.len());
        items
            .par_iter()
            .filter(|item| {
                if counter.is_cancelled() {
                    return false;
                }
                check(item);
                counter.finished(name(item));
                true
            })
            .count()
    }

    /// Reads a model and tells of its faults, but only once.
    pub fn read_model(&self, path: &str) -> Arc<Loaded> {
        let loaded = self.finder.load(path);
        let file: Arc<str> = match &loaded.info {
            Some(info) => info.file.clone(),
            None => path.into(),
        };
        self.faults.add_text(std::mem::take(&mut lock(&loaded.said)), "");
        if let Some(error) = &loaded.error
            && self.told.is_new(file)
        {
            let error = match error {
                RiggedError::Load(error) => error,
                error => {
                    let at = Location::new(format!("{path}.ng3d"), 0);
                    self.faults
                        .add(Fault::new(Kind::BrokenModel, at, error.to_string()));
                    return loaded;
                }
            };
            let (file, kind, what) = match error {
                LoadError::NotFound { path } => (path.clone(), Kind::Unreadable, error.to_string()),
                LoadError::Io { path, source } => {
                    self.unreadable(path, source);
                    return loaded;
                }
                LoadError::Binary { path, source } => (path.clone(), Kind::BrokenModel, source.to_string()),
                LoadError::Empty { path } => (
                    path.clone(),
                    Kind::BrokenModel,
                    "there are no submodels".to_owned(),
                ),
            };
            self.faults.add(Fault::new(kind, Location::new(file, 0), what));
        }
        loaded
    }

    /// Reads a model and checks its materials, looked for from the folder.
    pub fn check_model(&self, path: &str, folder: &str, user: &str) -> Arc<Loaded> {
        let loaded = self.read_model(path);
        self.models_asked_for.is_new(path.to_lowercase());
        if let Some(info) = &loaded.info
            && self.models.is_new((path.to_lowercase(), folder.to_lowercase()))
        {
            for name in &info.materials {
                let at = Location::new(info.file.clone(), 0);
                self.check_material(name, folder, at, user, Kind::MissingTexture);
            }
        }
        loaded
    }

    /// Checks that there is something for the name, and that what it names is there too.
    pub fn check_material<'b>(
        &self,
        name: &str,
        folder: &str,
        at: Location,
        by: impl Into<By<'b>>,
        kind: Kind,
    ) -> bool {
        let by = by.into();
        match self.finder.material(folder, name) {
            Material::Generated | Material::Texture(_) => true,
            Material::File(path) => {
                self.asked_for.is_new(path.clone());
                self.check_textures(&path, folder, by.name);
                true
            }
            Material::Missing(name) if is_nothing(&name) => true,
            Material::Missing(name) => {
                self.faults.add(Fault::new(kind, at, name).detail(folder).by(by));
                false
            }
        }
    }

    pub fn check_sound<'b>(
        &self,
        name: &str,
        folder: Option<&str>,
        at: impl FnOnce() -> Location,
        by: impl Into<By<'b>>,
    ) {
        if is_nothing(name) || self.finder.sound(folder, name).is_some() {
            return;
        }
        let name = name.replace('\\', "/");
        let fault = Fault::new(Kind::MissingSound, at(), name).by(by);
        self.faults.add(fault.detail(folder.unwrap_or_default()));
    }

    /// The loads the vehicle `folder/definition` of `dynamic/` takes; `None` if there is no such vehicle.
    pub fn loads(&self, vehicle: &str) -> Loads {
        let key = vehicle.to_lowercase();
        if let Some(known) = lock(&self.vehicles).get(&key) {
            return known.clone();
        }
        let path = format!("dynamic/{vehicle}.fiz");
        let loads = self.finder.file(&path).and_then(|_| {
            let (folder, name) = path.rsplit_once('/')?;
            // its faults are told when the vehicles are checked
            let read = read_fiz(
                &self.finder.vfs,
                &format!("{folder}/"),
                name,
                &Diagnostics::default(),
            );
            let loads = read.map(|fiz| fiz.load.accepted.into_iter().map(|load| load.name).collect());
            Some(loads.unwrap_or_default())
        });
        lock(&self.vehicles).insert(key, loads.clone());
        loads
    }

    pub fn unreadable(&self, file: &str, reason: impl ToString) {
        let reason = reason.to_string();
        // the path on the disk is left out: it may tell who the user is
        let mut roots = self
            .finder
            .vfs
            .layers()
            .iter()
            .map(|layer| layer.root().to_string_lossy());
        let reason = match reason.rsplit_once(": ") {
            Some((path, why)) if roots.any(|root| path.contains(&*root)) => why,
            _ => &reason,
        };
        let at = Location::new(file, 0);
        self.faults.add(Fault::new(Kind::Unreadable, at, reason));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_random_choice_is_met() {
        let mut met = Vec::new();
        every_way(|nth| met.push((nth.below(3), nth.below(2))));
        assert_eq!(met, [(0, 0), (1, 1), (2, 1)]);
        let mut times = 0;
        every_way(|_| times += 1);
        assert_eq!(times, 1);
        times = 0;
        every_way(|nth| {
            nth.below(usize::MAX);
            times += 1;
        });
        assert_eq!(times, MOST_WAYS);
    }
}
