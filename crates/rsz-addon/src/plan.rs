// SPDX-License-Identifier: MPL-2.0
//! Looking at an archive: what it has, where it would go, and what is wrong with it. Nothing is written.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};

use blake3::Hash;
use rsz_vfs::{LayerKind, Vfs, VfsFile, VfsPath};
use serde::Serialize;

use crate::archive::{Archive, Visitor, damaged};
use crate::check::{Candidate, check, listing, same_file};
use crate::content::{Class, Kind, ScriptLanguage, is_document, is_readme, kind_of};
use crate::error::{Error, Result};
use crate::fault::{Fault, Faults, Severity};
use crate::layout::{Choice, Layout, arrange};
use crate::limits::Limits;
use crate::manifest::{
    Dependency, MANIFEST, MANIFEST_ALIAS, MANIFEST_LIMIT, Manifest, compare_versions, from_file_name,
};
use crate::names::{decode_text, is_slug, slug};
use crate::store::Store;
use crate::watch::{Meter, Stage, Watch};

/// How to look at an archive, and what the player decided after looking at it once.
#[derive(Clone, Debug, Default)]
pub struct InspectOptions {
    /// What an archive may ask for.
    pub limits: Limits,
    /// The id to install it under. That of an installed add-on makes it a new version of that one.
    pub id: Option<String>,
    /// Which of the versions of [`Fault::Variants`] to take.
    pub root: Option<String>,
    /// The folder of the game everything goes to, as after [`Fault::NoPlace`].
    pub place: Option<VfsPath>,
}

/// A file which will be installed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlannedFile {
    /// Its path in the archive.
    pub source: String,
    /// Its path in the game.
    pub target: VfsPath,
    /// In bytes.
    pub size: u64,
    #[serde(skip)]
    pub(crate) index: usize,
}

/// A script the add-on has. It is a program of somebody else's, so the player should see it before it's installed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Script {
    /// Its path in the game.
    pub path: VfsPath,
    /// What it is written in.
    pub language: ScriptLanguage,
    /// In bytes.
    pub size: u64,
    /// The text, unless it is too long or not a text.
    pub text: Option<String>,
    /// The game has the very same script already.
    pub in_game: bool,
}

/// Whose file another one hides or is hidden by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    /// The installation of the game.
    Game,
    /// An add-on.
    Addon {
        /// Its id.
        id: String,
        /// Whether it's switched on.
        enabled: bool,
    },
}

/// A file which the game or another add-on has too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Conflict {
    /// Its path in the game.
    pub path: VfsPath,
    /// Who else has it.
    pub owner: Owner,
    /// Both have the same size, so they may well be the same file.
    pub same_size: bool,
    /// The entries of both are read, so that none hides the other: only `textures.txt`.
    pub merged: bool,
}

/// What the archive is to the add-ons which are installed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    /// None of them.
    New,
    /// A newer version of the add-on with the same id, or one which nobody can tell the age of.
    Update {
        /// The version installed; empty when nobody said.
        from: String,
    },
    /// The version which is installed.
    Same,
    /// An older version than the one installed.
    Downgrade {
        /// The version installed.
        from: String,
    },
}

/// What an archive has and what would be done with it.
#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    /// The archive.
    pub archive: PathBuf,
    /// What the author says of the add-on, with an id and a name deduced from that of the archive if need be.
    pub about: Manifest,
    /// Whether the author gave the id.
    pub declared: bool,
    /// What it is to the add-ons which are installed.
    pub relation: Relation,
    /// What it brings.
    pub kinds: Vec<Kind>,
    /// The folders of the vehicles in it, as `dynamic/pkp/ep07_v1`.
    pub vehicles: Vec<VfsPath>,
    /// The sceneries in it, as `scenery/l053.scn`.
    pub sceneries: Vec<VfsPath>,
    /// The files which will be installed.
    pub files: Vec<PlannedFile>,
    /// Files for the player to read, kept beside the add-on and not seen by the game. Paths of the archive.
    pub documents: Vec<PlannedFile>,
    /// The size of the files, in bytes.
    pub size: u64,
    /// The scripts among the files.
    pub scripts: Vec<Script>,
    /// The beginning of the readme.
    pub readme: Option<String>,
    /// The files which the game or other add-ons have too.
    pub conflicts: Vec<Conflict>,
    /// The folders of the archive which stand for that of the game; one of them can be chosen by
    /// [`InspectOptions::root`].
    pub roots: Vec<String>,
    /// What is wrong, the worst first.
    pub faults: Vec<Fault>,
    /// How many more faults there are than are listed.
    pub more_faults: usize,
    #[serde(skip)]
    pub(crate) listing: Hash,
    #[serde(skip)]
    pub(crate) limits: Limits,
}

impl Plan {
    /// Whether the add-on can be installed.
    pub fn is_installable(&self) -> bool {
        self.refusals().next().is_none()
    }

    /// The faults because of which it can't.
    pub fn refusals(&self) -> impl Iterator<Item = &Fault> {
        self.faults
            .iter()
            .filter(|fault| fault.severity() == Severity::Refusal)
    }
}

/// Looks at an archive. `game` is the installation, alone or with add-ons on it, `store` the add-ons which are installed;
/// without them there are no conflicts, and places are guessed worse.
///
/// An archive which can't be read at all is an error. One which can be read but not installed gives a plan with its faults.
pub fn inspect(
    path: &Path,
    options: &InspectOptions,
    game: Option<&Vfs>,
    store: Option<&Store>,
    watch: &mut dyn Watch,
) -> Result<Plan> {
    if let Some(id) = options.id.as_ref().filter(|id| !is_slug(id)) {
        return Err(Error::BadId(id.clone()));
    }
    let mut archive = Archive::open(path, &options.limits)?;
    let mut faults = Faults::default();
    let candidates = check(&archive, &options.limits, &mut faults);

    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let (name, version) = from_file_name(&file_name);
    let (manifests, candidates): (Vec<_>, Vec<_>) = candidates
        .into_iter()
        .partition(|file| [MANIFEST, MANIFEST_ALIAS].contains(&name_key(&file.path).as_str()));
    let manifest = manifests
        .iter()
        .min_by_key(|file| (depth(&file.path), name_key(&file.path) != MANIFEST));

    let folder_name = slug(&name).unwrap_or_else(|| "addon".into());
    let choice = Choice {
        name: &folder_name,
        root: options.root.as_deref(),
        place: options.place.as_ref(),
    };
    let paths: Vec<_> = candidates.iter().map(|file| file.path.clone()).collect();
    let layout = arrange(&paths, game, &choice);
    let (files, documents) = sort_out(&archive, &candidates, &layout, &mut faults);

    // nothing of a hostile archive is unpacked, not even a readme
    let texts = if faults.refused() {
        Texts::default()
    } else {
        let readme = documents
            .iter()
            .filter(|file| matches!(extension(&file.source), Some("txt" | "md" | "nfo" | "diz")))
            .min_by_key(|file| (!is_readme(&parse(&file.source)), depth(&parse(&file.source))));
        let scripts = files.iter().filter(|file| language(&file.target).is_some());
        Texts::read(&mut archive, manifest, readme, scripts, watch)?
    };

    let mut about = Manifest::default();
    if let Some(text) = &texts.manifest {
        match Manifest::parse(&decode_text(text)) {
            Ok(manifest) => about = manifest,
            Err(reason) => faults.push(Fault::BadManifest { reason }),
        }
    } else if let Some(manifest) = manifest.filter(|_| !faults.refused()) {
        faults.push(Fault::BadManifest {
            reason: format!("{} is too large", manifest.path),
        });
    }
    if about.name.is_empty() {
        about.name = name;
    }
    if about.version.is_empty() {
        about.version = version;
    }
    let declared = !about.id.is_empty() && options.id.is_none();
    if let Some(id) = &options.id {
        about.id.clone_from(id);
    } else if !declared {
        about.id = deduce_id(&folder_name, &files, store)?;
    }

    let relation = relation(&about, store);
    if let Some(store) = store {
        for dependency in &about.dependencies {
            let known = store.get(&dependency.id).map(|addon| addon.package());
            if known.is_none_or(|package| compare_versions(&package.version, &dependency.version).is_lt()) {
                faults.push(missing(dependency));
            }
        }
    }
    let conflicts = conflicts(&files, &about.id, game, store)?;
    let scripts = files
        .iter()
        .filter_map(|file| {
            let bytes = texts.scripts.get(&file.index);
            Some(Script {
                path: file.target.clone(),
                language: language(&file.target)?,
                size: file.size,
                text: bytes
                    .filter(|bytes| !bytes.contains(&0))
                    .map(|bytes| decode_text(bytes)),
                in_game: bytes.is_some_and(|bytes| {
                    let theirs = in_game(game, &file.target);
                    theirs.is_some_and(|theirs| {
                        theirs
                            .read_limited(TEXT_LIMIT)
                            .is_ok_and(|theirs| theirs == *bytes)
                    })
                }),
            })
        })
        .collect();

    let mut vehicles = BTreeSet::new();
    let mut kinds = BTreeSet::new();
    for file in &files {
        let kind = kind_of(&file.target);
        kinds.insert(kind);
        if kind == Kind::Vehicles {
            vehicles.insert(file.target.parent());
        }
    }
    // textures of its own vehicles are nothing to mention
    let foreign = |file: &PlannedFile| {
        kind_of(&file.target) == Kind::Liveries
            && !vehicles.iter().any(|vehicle| file.target.starts_with(vehicle))
    };
    if kinds.contains(&Kind::Vehicles) && !files.iter().any(foreign) {
        kinds.remove(&Kind::Liveries);
    }
    let sceneries = files
        .iter()
        .map(|file| &file.target)
        .filter(|path| path.extension() == Some("scn") && path.key().starts_with("scenery/"));
    let (faults, more_faults) = faults.finish();
    Ok(Plan {
        archive: path.to_owned(),
        declared,
        relation,
        kinds: kinds.into_iter().collect(),
        vehicles: vehicles.into_iter().collect(),
        sceneries: sceneries.cloned().collect(),
        size: files.iter().map(|file| file.size).sum(),
        files,
        documents,
        scripts,
        readme: texts.readme.map(|bytes| decode_text(&bytes)),
        conflicts,
        about,
        roots: layout.roots,
        faults,
        more_faults,
        listing: listing(&archive),
        limits: options.limits.clone(),
    })
}

/// The longest script or readme shown.
const TEXT_LIMIT: u64 = 1 << 20;
/// The largest document kept.
const DOCUMENT_LIMIT: u64 = 64 << 20;
/// What the game writes into its folder; no use to a reader.
const NOT_DOCUMENTS: &[&str] = &["errors.txt", "log.txt", "nodebank.txt"];

fn parse(path: &str) -> VfsPath {
    VfsPath::parse(path).unwrap_or_default()
}

fn depth(path: &VfsPath) -> usize {
    path.split('/').count()
}

fn extension(path: &str) -> Option<&'static str> {
    let path = parse(path);
    let extension = path.extension()?;
    ["txt", "md", "nfo", "diz"]
        .into_iter()
        .find(|known| *known == extension)
}

fn name_key(path: &VfsPath) -> String {
    path.key().rsplit('/').next().unwrap_or_default().to_owned()
}

fn language(path: &VfsPath) -> Option<ScriptLanguage> {
    match crate::content::classify(path) {
        Class::Script(language) => Some(language),
        _ => None,
    }
}

fn missing(dependency: &Dependency) -> Fault {
    Fault::MissingDependency {
        id: dependency.id.clone(),
        version: dependency.version.clone(),
    }
}

/// Tells the files for the game from those for the player and from the rest, and reports the rest.
fn sort_out(
    archive: &Archive,
    candidates: &[Candidate],
    layout: &Layout,
    faults: &mut Faults,
) -> (Vec<PlannedFile>, Vec<PlannedFile>) {
    let mut files: Vec<PlannedFile> = Vec::new();
    let mut documents: Vec<PlannedFile> = Vec::new();
    let mut taken: HashMap<VfsPath, (usize, usize)> = HashMap::new();
    let mut variants = BTreeSet::new();
    let mut left_out: BTreeMap<String, usize> = BTreeMap::new();
    let roots: Vec<VfsPath> = layout.roots.iter().map(|root| parse(root)).collect();
    // the folders above the game's, where people put readmes
    let above = |folder: &VfsPath| folder.is_empty() || roots.iter().any(|root| root.starts_with(folder));

    for (file, place) in candidates.iter().zip(&layout.places) {
        let entry = &archive.entries[file.index];
        let planned = |target: &VfsPath| PlannedFile {
            source: file.path.to_string(),
            target: target.clone(),
            size: entry.size,
            index: file.index,
        };
        if let Some(place) = place {
            match taken.get(&place.target) {
                None => {
                    taken.insert(place.target.clone(), (file.index, place.root));
                    files.push(planned(&place.target));
                }
                Some(&(other, _)) if same_file(entry, &archive.entries[other]) => {}
                Some(&(_, root)) if root != place.root => {
                    variants.extend([layout.roots[root].clone(), layout.roots[place.root].clone()]);
                }
                // two folders which became one, as `EP07` and `pkp/ep07`
                Some(&(other, _)) => faults.push(Fault::Repeated {
                    path: file.path.to_string(),
                    other: archive.entries[other].name.clone(),
                }),
            }
            continue;
        }
        let folder = file.path.parent();
        let known = NOT_DOCUMENTS.contains(&name_key(&file.path).as_str());
        if (is_readme(&file.path) || above(&folder)) && is_document(&file.path) && !known {
            if entry.size <= DOCUMENT_LIMIT && documents.len() < 200 {
                documents.push(planned(&file.path));
            }
        } else if above(&folder) && looks_like_content(&file.path) {
            faults.push(Fault::NotPlaced {
                path: file.path.to_string(),
            });
        } else {
            // counted by the folder beside those of the game
            let root = roots
                .iter()
                .filter(|root| file.path.starts_with(root))
                .map(|root| root.len())
                .max();
            let from = root.filter(|&len| len > 0).map_or(0, |len| len + 1);
            let rest = file.path.get(from..).unwrap_or(&file.path);
            let name = rest.split_once('/').map_or("", |(folder, _)| folder);
            let folder = format!("{}{name}", file.path.get(..from).unwrap_or_default());
            *left_out.entry(folder).or_default() += 1;
        }
    }
    for (folder, count) in left_out {
        let folder = if folder.is_empty() { "/".into() } else { folder };
        faults.push(Fault::NotContent { folder, files: count });
    }
    if !variants.is_empty() {
        faults.push(Fault::Variants {
            roots: variants.into_iter().collect(),
        });
    }
    if files.is_empty() && faults.refused() {
        // why there are none is told already
    } else if files.is_empty() {
        faults.push(if layout.placeless {
            Fault::NoPlace
        } else {
            Fault::NothingFound
        });
    } else {
        for (from, to) in &layout.guesses {
            faults.push(Fault::Guessed {
                from: from.clone(),
                to: to.clone(),
            });
        }
    }
    (files, documents)
}

fn looks_like_content(path: &VfsPath) -> bool {
    let content = [
        "dds", "mat", "tga", "e3d", "t3d", "fiz", "mmd", "inc", "scn", "scm", "ctr", "sbt", "ogg", "wav",
        "py", "lua", "wasm",
    ];
    path.extension()
        .is_some_and(|extension| content.contains(&extension))
}

/// What is read of an archive for the plan.
#[derive(Default)]
struct Texts {
    manifest: Option<Vec<u8>>,
    readme: Option<Vec<u8>>,
    /// By the index in the archive.
    scripts: HashMap<usize, Vec<u8>>,
}

impl Texts {
    /// All the scripts together.
    const SCRIPTS_LIMIT: u64 = 64 << 20;
    /// How much of a 7z is unpacked only to get to a readme or a script. A description is always read.
    const PATIENCE: u64 = 4 << 30;

    fn read<'a>(
        archive: &mut Archive,
        manifest: Option<&Candidate>,
        readme: Option<&PlannedFile>,
        scripts: impl Iterator<Item = &'a PlannedFile>,
        watch: &mut dyn Watch,
    ) -> Result<Self> {
        let size = |index: usize| archive.entries[index].size;
        let manifest = manifest
            .map(|file| file.index)
            .filter(|&index| size(index) <= MANIFEST_LIMIT);
        let mut room = Self::SCRIPTS_LIMIT;
        let mut wanted: BTreeSet<usize> = scripts
            .filter(|file| {
                let fits = file.size <= TEXT_LIMIT.min(room);
                room -= if fits { file.size } else { 0 };
                fits
            })
            .map(|file| file.index)
            .collect();
        let readme = readme.map(|file| file.index);
        wanted.extend(manifest);
        wanted.extend(readme);
        let total = if archive.is_solid() {
            archive
                .entries
                .iter()
                .fold(0, |sum: u64, entry| sum.saturating_add(entry.size))
        } else {
            wanted.iter().map(|&index| size(index)).sum()
        };
        let mut reader = TextReader {
            texts: Self::default(),
            manifest,
            readme,
            names: archive.entries.iter().map(|entry| entry.name.clone()).collect(),
            meter: Meter::new(watch, Stage::Inspecting, total),
            skipped: 0,
            tired: false,
        };
        reader.meter.advance(0, "")?;
        if wanted.is_empty() {
            return Ok(reader.texts);
        }
        match archive.read(&|index| wanted.contains(&index), &mut reader) {
            Err(Error::Cancelled) if reader.tired => {}
            result => result?,
        }
        Ok(reader.texts)
    }
}

struct TextReader<'a> {
    texts: Texts,
    manifest: Option<usize>,
    readme: Option<usize>,
    names: Vec<String>,
    meter: Meter<'a>,
    skipped: u64,
    tired: bool,
}

impl Visitor for TextReader<'_> {
    fn file(&mut self, index: usize, content: &mut dyn Read) -> Result<()> {
        let mut bytes = Vec::new();
        content
            .take(TEXT_LIMIT)
            .read_to_end(&mut bytes)
            .map_err(|error| damaged(&self.names[index], &error))?;
        self.meter.advance(bytes.len() as u64, &self.names[index])?;
        if self.manifest == Some(index) {
            self.texts.manifest = Some(bytes);
        } else if self.readme == Some(index) {
            self.texts.readme = Some(bytes);
        } else {
            self.texts.scripts.insert(index, bytes);
        }
        Ok(())
    }

    fn skipped(&mut self, bytes: u64) -> Result<()> {
        self.skipped = self.skipped.saturating_add(bytes);
        self.meter.advance(bytes, "")?;
        if self.skipped > Texts::PATIENCE && (self.manifest.is_none() || self.texts.manifest.is_some()) {
            self.tired = true;
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

/// An id made of the name of the archive. Two add-ons by different people may well be packed as `ep07.zip`, so it's taken
/// for a new version of the installed one only if they have most files in common.
fn deduce_id(name: &str, files: &[PlannedFile], store: Option<&Store>) -> Result<String> {
    let Some(store) = store else {
        return Ok(name.to_owned());
    };
    let candidates = std::iter::once(name.to_owned()).chain((2..).map(|number| {
        // room for the number
        format!("{}-{number}", name.get(..name.len().min(56)).unwrap_or(name))
    }));
    for id in candidates {
        let Some(addon) = store.get(&id) else {
            return Ok(id);
        };
        if addon.declared {
            continue;
        }
        let known: std::collections::HashSet<_> =
            store.files(&id)?.into_iter().map(|record| record.path).collect();
        let common = files.iter().filter(|file| known.contains(&file.target)).count();
        if common * 2 >= known.len().min(files.len()) {
            return Ok(id);
        }
    }
    Ok(name.to_owned())
}

fn relation(about: &Manifest, store: Option<&Store>) -> Relation {
    let Some(addon) = store.and_then(|store| store.get(&about.id)) else {
        return Relation::New;
    };
    let from = addon.package().version.clone();
    if from.is_empty() || about.version.is_empty() {
        return Relation::Update { from };
    }
    match compare_versions(&about.version, &from) {
        std::cmp::Ordering::Greater => Relation::Update { from },
        std::cmp::Ordering::Equal => Relation::Same,
        std::cmp::Ordering::Less => Relation::Downgrade { from },
    }
}

/// The file of the installation itself, not of an add-on on it.
pub(crate) fn in_game(game: Option<&Vfs>, path: &VfsPath) -> Option<VfsFile> {
    let files = game?.providers(path);
    files
        .into_iter()
        .find(|file| file.layer().kind() == LayerKind::Installation)
}

/// Whether the entries of all the files of this name are read, instead of those of the highest layer only.
pub(crate) fn is_merged(path: &VfsPath) -> bool {
    path.key().starts_with("dynamic/") && name_key(path) == "textures.txt"
}

fn conflicts(
    files: &[PlannedFile],
    id: &str,
    game: Option<&Vfs>,
    store: Option<&Store>,
) -> Result<Vec<Conflict>> {
    let mut conflicts = Vec::new();
    let mut add = |file: &PlannedFile, owner: Owner, size: u64| {
        conflicts.push(Conflict {
            path: file.target.clone(),
            owner,
            same_size: size == file.size,
            merged: is_merged(&file.target),
        });
    };
    for file in files {
        if let Some(theirs) = in_game(game, &file.target) {
            add(file, Owner::Game, theirs.indexed_size());
        }
    }
    let ours: HashMap<&VfsPath, &PlannedFile> = files.iter().map(|file| (&file.target, file)).collect();
    let others = store.map(Store::addons).unwrap_or_default();
    for addon in others.iter().filter(|addon| addon.id != id) {
        let records = store.map_or(Ok(Vec::new()), |store| store.files(&addon.id));
        // one whose list is broken is told of by `Store::verify`
        for record in records
            .unwrap_or_default()
            .iter()
            .filter(|record| !record.in_game)
        {
            if let Some(file) = ours.get(&record.path) {
                let owner = Owner::Addon {
                    id: addon.id.clone(),
                    enabled: addon.enabled,
                };
                add(file, owner, record.size);
            }
        }
    }
    Ok(conflicts)
}
