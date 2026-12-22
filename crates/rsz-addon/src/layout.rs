// SPDX-License-Identifier: MPL-2.0
//! Finding out where in the game the files of an archive belong.
//!
//! Authors pack the whole game, or only `dynamic/pkp/ep07_v1`, or only what is in it, with any folders around. First the
//! folders the game knows are looked for, at any depth. Then folders with the definitions of vehicles, and those with
//! sceneries. What is left is matched with the vehicles the game has.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rsz_vfs::{Vfs, VfsPath};

use crate::content::is_readme;

/// The folders of the game which nearly every add-on has one of.
const STRONG: &[&str] = &["dynamic", "scenery", "models", "textures", "sounds", "scripts"];
/// Those which are the game's only beside one of the others: anybody may call a folder `data`.
const WEAK: &[&str] = &["data", "fonts", "lang", "terrain", "python"];
/// The folders of `dynamic`, known also without the game.
const FLEETS: &[&str] = &[
    "air", "bdz", "cd", "db", "gantry", "parts", "pkp", "river", "road", "rzd", "static", "zssk",
];
/// Where a vehicle goes when nothing says which railway it is of.
const FLEET: &str = "pkp";

/// Where one file goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    /// Its path in the game.
    pub target: VfsPath,
    /// The folder of the archive which stands for that of the game, an index in [`Layout::roots`].
    pub root: usize,
}

/// Where the files of an archive go.
#[derive(Debug, Default)]
pub(crate) struct Layout {
    /// For every file, in the order they were given in.
    pub places: Vec<Option<Place>>,
    /// The folders of the archive which stand for that of the game.
    pub roots: Vec<String>,
    /// Folders whose place isn't certain, with that place.
    pub guesses: Vec<(String, String)>,
    /// There's content which could belong anywhere.
    pub placeless: bool,
}

/// What the player decided.
#[derive(Clone, Debug, Default)]
pub(crate) struct Choice<'a> {
    /// The name for a vehicle whose files are in no folder.
    pub name: &'a str,
    /// Only this root.
    pub root: Option<&'a str>,
    /// Everything into this folder of the game.
    pub place: Option<&'a VfsPath>,
}

/// A folder of the archive.
#[derive(Default)]
struct Folder<'a> {
    /// As it is written.
    path: &'a str,
    /// The files in it, without those of its folders.
    files: Vec<usize>,
    /// The names of its folders, in lowercase.
    folders: BTreeSet<&'a str>,
}

/// The vehicles the game has.
struct Fleets<'a> {
    vfs: Option<&'a Vfs>,
    names: BTreeSet<String>,
    /// The folder of a vehicle, with the path of the game, by its name in lowercase.
    vehicles: HashMap<String, VfsPath>,
}

impl<'a> Fleets<'a> {
    fn new(vfs: Option<&'a Vfs>) -> Self {
        let mut fleets = Self {
            vfs,
            names: FLEETS.iter().map(|&name| name.to_owned()).collect(),
            vehicles: HashMap::new(),
        };
        let folders = |of: &str| -> Vec<VfsPath> {
            let list = vfs.and_then(|vfs| Some(vfs.folders_in(of).ok()?.cloned().collect()));
            list.unwrap_or_default()
        };
        for fleet in folders("dynamic") {
            for vehicle in folders(&fleet) {
                fleets.vehicles.insert(last(vehicle.key()).to_owned(), vehicle);
            }
            fleets.names.insert(last(fleet.key()).to_owned());
        }
        fleets
    }

    /// The vehicle which has most of these files, if any has at least a half.
    fn with_files(&self, names: &[&str]) -> Option<&VfsPath> {
        let vfs = self.vfs?;
        // every vehicle has this one
        let names: Vec<_> = names
            .iter()
            .filter(|name| !name.eq_ignore_ascii_case("textures.txt"))
            .collect();
        let count = |vehicle: &VfsPath| {
            let has = |name: &&&str| vfs.find(&format!("{vehicle}/{name}")).is_some();
            names.iter().filter(|name| has(name)).count()
        };
        let counted = self.vehicles.values().map(|vehicle| (count(vehicle), vehicle));
        let (count, best) = counted.max_by(|(a, x), (b, y)| a.cmp(b).then_with(|| y.cmp(x)))?;
        (count > 0 && count * 2 >= names.len()).then_some(best)
    }
}

/// The last part of a path.
fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The folder a path is in, `None` for the outermost.
fn parent(path: &str) -> Option<&str> {
    if path.is_empty() {
        return None;
    }
    Some(path.rsplit_once('/').map_or("", |(folder, _)| folder))
}

/// The folders around, from the nearest, down to the outermost, which is "".
fn around(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(parent(path), |path| parent(path))
}

/// Where a folder of the archive goes.
struct Rule {
    target: VfsPath,
    root: String,
}

/// Finds out where the files go. `files` are the paths in the archive, without programs, archives and junk.
pub(crate) fn arrange(files: &[VfsPath], game: Option<&Vfs>, choice: &Choice<'_>) -> Layout {
    let mut folders: BTreeMap<&str, Folder<'_>> = BTreeMap::new();
    folders.entry("").or_default();
    for (index, file) in files.iter().enumerate() {
        // lowercase has the same number of parts, though not always of bytes
        let mut key = parent(file.key());
        let mut path = parent(file.as_str());
        let mut child = None;
        while let (Some(at), Some(written)) = (key, path) {
            let known = folders.contains_key(at);
            let folder = folders.entry(at).or_default();
            if folder.path.is_empty() {
                folder.path = written;
            }
            match child {
                None => folder.files.push(index),
                Some(child) => {
                    folder.folders.insert(last(child));
                }
            }
            // those around it are known too, then
            if known {
                break;
            }
            child = Some(at);
            (key, path) = (parent(at), parent(written));
        }
    }
    let arranger = Arranger {
        files,
        folders,
        fleets: Fleets::new(game),
        name: choice.name,
    };
    if let Some(place) = choice.place {
        return arranger.put(place);
    }
    let (rules, guesses) = arranger.rules();
    arranger.apply(&rules, guesses, choice.root)
}

struct Arranger<'a> {
    files: &'a [VfsPath],
    folders: BTreeMap<&'a str, Folder<'a>>,
    fleets: Fleets<'a>,
    name: &'a str,
}

type Rules<'a> = BTreeMap<&'a str, Rule>;
type Guesses = Vec<(String, String)>;

impl<'a> Arranger<'a> {
    fn has_file(&self, folder: &str, extensions: &[&str]) -> bool {
        self.folders.get(folder).is_some_and(|folder| {
            let has = |&index: &usize| {
                self.files[index]
                    .extension()
                    .is_some_and(|extension| extensions.contains(&extension))
            };
            folder.files.iter().any(has)
        })
    }

    fn has_vehicle(&self, folder: &str) -> bool {
        self.has_file(folder, &["fiz", "mmd"])
    }

    /// Whether the folder has at least one of a vehicle, or of a name of one the game has in the same fleet.
    fn is_fleet(&self, key: &str, folder: &Folder<'_>) -> bool {
        let fleet = last(key);
        self.fleets.names.contains(fleet)
            && folder.folders.iter().any(|&name| {
                let known = self.fleets.vehicles.get(name);
                known.is_some_and(|vehicle| vehicle.key() == format!("dynamic/{fleet}/{name}"))
                    || self.has_vehicle(&join(key, name))
            })
    }

    /// Whether a folder named as one of the game's is only wrapped around it, as a `Scenery` which has `dynamic`,
    /// `models` and `scenery` in it.
    fn is_wrapper(&self, key: &str, folder: &Folder<'_>) -> bool {
        let strong = folder.folders.iter().filter(|name| STRONG.contains(name)).count();
        let main = ["dynamic", "scenery"]
            .iter()
            .any(|name| folder.folders.contains(name));
        if strong >= 2 && main {
            return true;
        }
        let dynamic = join(key, "dynamic");
        let inner = self.folders.get(dynamic.as_str());
        inner.is_some_and(|inner| inner.folders.iter().any(|name| self.fleets.names.contains(*name)))
    }

    fn rules(&self) -> (Rules<'a>, Guesses) {
        let mut rules = Rules::new();
        let mut guesses = Guesses::new();
        let mut guess = |from: &str, to: &VfsPath| guesses.push((from.to_owned(), to.to_string()));

        // the outer folders come before the inner ones
        for (&key, folder) in &self.folders {
            if rules.contains_key(key) || around(key).any(|outer| rules.contains_key(outer)) {
                continue;
            }
            let name = last(key);
            let root = || parent(folder.path).unwrap_or_default().to_owned();
            let beside_strong = || {
                let outer = parent(key).and_then(|outer| self.folders.get(outer));
                outer.is_some_and(|outer| outer.folders.iter().any(|name| STRONG.contains(name)))
            };
            let known = STRONG.contains(&name) || (WEAK.contains(&name) && beside_strong());
            if known {
                if !self.is_wrapper(key, folder) {
                    rules.insert(key, rule(name, root()));
                }
                continue;
            }
            if self.is_fleet(key, folder) {
                rules.insert(key, rule(&format!("dynamic/{name}"), root()));
                continue;
            }
            let has_known = folder
                .folders
                .iter()
                .any(|name| matches!(*name, "dynamic" | "scenery"));
            if self.has_vehicle(key) && !has_known {
                let rule = self.vehicle(key, folder, root());
                guess(folder.path, &rule.target);
                rules.insert(key, rule);
            }
        }
        // textures for a vehicle the game has, in a folder with its name
        for (&key, folder) in &self.folders {
            let inside = around(key).any(|outer| rules.contains_key(outer));
            if inside || rules.contains_key(key) || folder.files.is_empty() && folder.folders.is_empty() {
                continue;
            }
            if let Some(vehicle) = self.fleets.vehicles.get(last(key)) {
                let root = parent(folder.path).unwrap_or_default().to_owned();
                guess(folder.path, vehicle);
                rules.insert(key, rule(vehicle, root));
            }
        }
        // sceneries lie in `scenery` itself, their parts in folders of it
        for (&key, folder) in &self.folders {
            if rules.contains_key(key) || around(key).any(|outer| rules.contains_key(outer)) {
                continue;
            }
            let target = if self.has_file(key, &["scn"]) || (key.is_empty() && self.has_file(key, SCENERY)) {
                "scenery".to_owned()
            } else if self.has_file(key, SCENERY) {
                format!("scenery/{}", last(folder.path))
            } else {
                continue;
            };
            let rule = rule(&target, folder.path.to_owned());
            guess(folder.path, &rule.target);
            rules.insert(key, rule);
        }
        if rules.is_empty() {
            let index = self.common();
            let files = self.folders.get(index).map(|folder| folder.files.as_slice());
            let names: Vec<_> = files
                .unwrap_or_default()
                .iter()
                .map(|&file| self.files[file].file_name())
                .collect();
            if let Some(vehicle) = self.fleets.with_files(&names) {
                let path = self.folders.get(index).map_or("", |folder| folder.path);
                guess(path, vehicle);
                rules.insert(index, rule(vehicle, path.to_owned()));
            }
        }
        (rules, guesses)
    }

    /// The place of a folder with the definition of a vehicle.
    fn vehicle(&self, key: &str, folder: &Folder<'_>, root: String) -> Rule {
        let name = last(folder.path);
        if let Some(known) = self.fleets.vehicles.get(last(key)) {
            return rule(known, root);
        }
        let names: Vec<_> = folder
            .files
            .iter()
            .map(|&file| self.files[file].file_name())
            .collect();
        if let Some(known) = self.fleets.with_files(&names) {
            return rule(known, root);
        }
        let name = if name.is_empty() { self.name } else { name };
        rule(&format!("dynamic/{FLEET}/{name}"), root)
    }

    /// The innermost folder all the files are in, but for readmes.
    fn common(&self) -> &'a str {
        let mut at = "";
        while let Some((&key, folder)) = self.folders.get_key_value(at) {
            let mut inner = folder.folders.iter();
            let only_readmes = folder.files.iter().all(|&file| is_readme(&self.files[file]));
            let (Some(name), None, true) = (inner.next(), inner.next(), only_readmes) else {
                return key;
            };
            let next = join(at, name);
            let Some((&next, _)) = self.folders.get_key_value(next.as_str()) else {
                return key;
            };
            at = next;
        }
        at
    }

    /// Everything into one folder of the game.
    fn put(&self, place: &VfsPath) -> Layout {
        let common = self.common();
        let root = self.folders.get(common).map_or("", |folder| folder.path);
        let rules = Rules::from([(common, rule(place, root.to_owned()))]);
        self.apply(&rules, Guesses::new(), None)
    }

    fn apply(&self, rules: &Rules<'_>, guesses: Guesses, only: Option<&str>) -> Layout {
        let mut layout = Layout {
            guesses,
            ..Layout::default()
        };
        // folders written in two ways become one
        let mut spelling: HashMap<String, String> = HashMap::new();
        let only = only.map(|root| VfsPath::parse(root).unwrap_or_default());
        for file in self.files {
            let found = around(file.key()).find_map(|folder| Some((folder, rules.get(folder)?)));
            let place = found.and_then(|(folder, rule)| {
                let root = VfsPath::parse(&rule.root).unwrap_or_default();
                // readmes beside a vehicle or a scenery without a folder of its own
                if folder.is_empty() && !file.contains('/') && is_readme(file) {
                    return None;
                }
                if only.as_ref().is_some_and(|only| *only != root) {
                    return None;
                }
                let depth = if folder.is_empty() {
                    0
                } else {
                    folder.split('/').count()
                };
                let rest: Vec<&str> = file.split('/').skip(depth).collect();
                let target = VfsPath::parse(&join(&rule.target, &rest.join("/"))).ok()?;
                // of the interpreter's own folder only this is content
                if target.key().starts_with("python/") && !target.key().starts_with("python/local/") {
                    return None;
                }
                let target = spelled(&target, &mut spelling);
                let known = layout.roots.iter().position(|known| *known == rule.root);
                let root = known.unwrap_or_else(|| {
                    layout.roots.push(rule.root.clone());
                    layout.roots.len() - 1
                });
                Some(Place { target, root })
            });
            layout.places.push(place);
        }
        if rules.is_empty() {
            self.loose(&mut layout);
        }
        layout
    }

    /// Files without any folder to tell by: models go with the models. Textures alone could belong anywhere.
    fn loose(&self, layout: &mut Layout) {
        let folder_of = |file: &VfsPath| match file.extension()? {
            "e3d" | "t3d" => Some("models"),
            "dds" | "mat" | "tga" | "bmp" | "png" => Some("textures"),
            "ogg" | "wav" => Some("sounds"),
            _ => None,
        };
        let has_models = self.files.iter().any(|file| folder_of(file) == Some("models"));
        layout.placeless = !has_models && self.files.iter().any(|file| folder_of(file).is_some());
        if !has_models {
            return;
        }
        let common = self.common();
        let depth = if common.is_empty() {
            0
        } else {
            common.split('/').count()
        };
        let root = self.folders.get(common).map_or("", |folder| folder.path);
        layout.roots = vec![root.to_owned()];
        let mut used = BTreeSet::new();
        for (file, place) in self.files.iter().zip(&mut layout.places) {
            let rest: Vec<&str> = file.split('/').skip(depth).collect();
            let target = folder_of(file).and_then(|to| {
                used.insert(to);
                VfsPath::parse(&format!("{to}/{}", rest.join("/"))).ok()
            });
            *place = target.map(|target| Place { target, root: 0 });
        }
        let to = used.into_iter().collect::<Vec<_>>().join(", ");
        layout.guesses.push((root.to_owned(), to));
    }
}

/// What a scenery is made of, but for `.inc`, which vehicles have too.
const SCENERY: &[&str] = &["scn", "scm", "sbt", "ctr"];

fn rule(target: &str, root: String) -> Rule {
    Rule {
        // names of folders which passed the check, put together
        target: VfsPath::parse(target).unwrap_or_default(),
        root,
    }
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// The path with its folders written as they were the first time.
fn spelled(path: &VfsPath, known: &mut HashMap<String, String>) -> VfsPath {
    let mut key = String::new();
    let mut text = String::new();
    let mut parts = path.split('/').zip(path.key().split('/')).peekable();
    while let Some((part, part_key)) = parts.next() {
        key = join(&key, part_key);
        text = join(&text, part);
        if parts.peek().is_some() {
            text = known.entry(key.clone()).or_insert(text).clone();
        }
    }
    VfsPath::parse(&text).unwrap_or_else(|_| path.clone())
}
