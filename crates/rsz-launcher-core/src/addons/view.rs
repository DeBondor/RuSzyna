// SPDX-License-Identifier: MPL-2.0
//! What a window shows of the add-ons.

use rsz_addon::{Addon, Kind, Owner, Package, Plan, Relation, Severity, Store};
use serde::{Deserialize, Serialize};

use crate::sessions::AddonLabel;
use crate::text::{Level, Message, Notice, Result, say};

/// How many files of a kind are listed; the rest are only counted.
const LISTED: usize = 200;

/// Another version of an add-on which is still on the disk.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtherVersion {
    /// Its number, to go to it.
    pub number: u32,
    /// Its version, empty when nobody said.
    pub version: String,
    /// When it was installed, in seconds since 1970.
    pub installed: u64,
}

/// An add-on which is installed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonView {
    /// What tells it from others.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Empty when nobody said.
    pub version: String,
    /// Who made it.
    pub authors: Vec<String>,
    /// On what terms.
    pub licence: String,
    /// A few sentences.
    pub description: String,
    /// Its page.
    pub homepage: String,
    /// What it brings.
    pub kinds: Vec<Message>,
    /// The game sees it.
    pub enabled: bool,
    /// How many files it has.
    pub files: u64,
    /// What it takes on the disk, in bytes.
    pub size: u64,
    /// How many scripts were installed.
    pub scripts: u64,
    /// When it was installed, in seconds since 1970.
    pub installed: u64,
    /// The archive it came from.
    pub archive: String,
    /// Equal for players who have the same files.
    pub content: String,
    /// The other versions on the disk, the newest first.
    pub others: Vec<OtherVersion>,
    /// What there is to read, by paths for a request of a document.
    pub documents: Vec<String>,
    /// What is wrong with it.
    pub notices: Vec<Notice>,
}

/// A file which several of the enabled add-ons have.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlapView {
    /// Its path in the game.
    pub path: String,
    /// The ids of the add-ons, from the bottom to the top. The game sees the file of the last one.
    pub addons: Vec<String>,
    /// All have the same file.
    pub same: bool,
    /// The entries of all are read: so it is with `textures.txt`.
    pub merged: bool,
}

/// All add-ons.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonsView {
    /// From the bottom to the top: a file of a later one hides that of an earlier one.
    pub addons: Vec<AddonView>,
    /// The files several of them have, those which matter first.
    pub overlaps: Vec<OverlapView>,
    /// How many files are hidden by others, also those not listed.
    pub hidden: usize,
    /// How many are the same in all or are put together, so that nothing is lost.
    pub harmless: usize,
    /// What was put in order after a crash.
    pub notices: Vec<Notice>,
}

fn note(level: Level, message: impl Into<Message>) -> Notice {
    Notice {
        level,
        message: message.into(),
    }
}

fn kinds(kinds: &[Kind]) -> Vec<Message> {
    kinds.iter().map(|kind| kind.message().into()).collect()
}

/// How others know an add-on.
pub fn label(addon: &Addon) -> AddonLabel {
    let package = addon.package();
    AddonLabel {
        id: addon.id.clone(),
        name: package.name.clone(),
        version: package.version.clone(),
    }
}

/// The enabled add-ons as others know them.
pub fn labels(store: &Store) -> Vec<AddonLabel> {
    store
        .addons()
        .iter()
        .filter(|addon| addon.enabled)
        .map(label)
        .collect()
}

impl AddonView {
    fn new(addon: &Addon, store: &Store) -> Self {
        let now = addon.package();
        let other = |package: &Package| OtherVersion {
            number: package.number,
            version: package.version.clone(),
            installed: package.installed,
        };
        let documents = store
            .documents(&addon.id)
            .ok()
            .into_iter()
            .flat_map(|folder| crate::store::files_below(&folder));
        Self {
            id: addon.id.clone(),
            name: now.name.clone(),
            version: now.version.clone(),
            authors: now.authors.clone(),
            licence: now.licence.clone(),
            description: now.description.clone(),
            homepage: now.homepage.clone(),
            kinds: kinds(&now.kinds),
            enabled: addon.enabled,
            files: now.files,
            size: now.size,
            scripts: now.scripts,
            installed: now.installed,
            archive: now.archive.clone(),
            content: now.content.clone(),
            others: addon
                .packages
                .iter()
                .rev()
                .filter(|package| package.number != addon.current)
                .map(other)
                .collect(),
            documents: documents.collect(),
            notices: match now.scripts_left_out {
                0 => Vec::new(),
                count => vec![note(
                    Level::Warning,
                    say!("addons.without_scripts", count = count),
                )],
            },
        }
    }
}

impl AddonsView {
    /// Everything there is to know of the installed add-ons.
    pub fn new(store: &Store) -> Result<Self> {
        let mut addons: Vec<AddonView> = store
            .addons()
            .iter()
            .map(|addon| AddonView::new(addon, store))
            .collect();
        for problem in store.problems() {
            use rsz_addon::Problem::{Disabled, FolderMissing, Missing, Old};
            let (Missing { addon: id, .. }
            | Disabled { addon: id, .. }
            | Old { addon: id, .. }
            | FolderMissing { addon: id }) = &problem;
            if let Some(addon) = addons.iter_mut().find(|addon| addon.id == *id) {
                let level = if matches!(problem, FolderMissing { .. }) {
                    Level::Fault
                } else {
                    Level::Warning
                };
                addon.notices.push(note(level, problem.message()));
            }
        }
        // one whose records are damaged is told of by its own check
        let mut overlaps = store.overlaps().unwrap_or_default();
        let harmless = overlaps
            .iter()
            .filter(|overlap| overlap.same || overlap.merged)
            .count();
        let hidden = overlaps.len() - harmless;
        overlaps.sort_by_key(|overlap| (overlap.same, overlap.merged));
        let overlaps = overlaps.into_iter().take(LISTED).map(|overlap| OverlapView {
            path: overlap.path.to_string(),
            addons: overlap.addons,
            same: overlap.same,
            merged: overlap.merged,
        });
        let mut notices = Vec::new();
        let recovery = store.recovery();
        if recovery.rebuilt.is_some() {
            notices.push(note(Level::Warning, say!("addons.rebuilt")));
        }
        if recovery.discarded > 0 {
            notices.push(note(
                Level::Note,
                say!("addons.discarded", count = recovery.discarded),
            ));
        }
        Ok(Self {
            addons,
            overlaps: overlaps.collect(),
            hidden,
            harmless,
            notices,
        })
    }
}

/// What an archive is to the installed add-ons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    /// None of them.
    #[default]
    New,
    /// A newer version of one.
    Update,
    /// The version which is installed.
    Same,
    /// An older version of one.
    Downgrade,
}

/// A script of an add-on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptView {
    /// Its path in the game.
    pub path: String,
    /// `python`, `lua` or `wasm`.
    pub language: String,
    /// In bytes.
    pub size: u64,
    /// The text, unless it is too long or not a text.
    pub text: Option<String>,
    /// The game has the very same one already.
    pub in_game: bool,
}

/// A file which the game or another add-on has too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictView {
    /// Its path in the game.
    pub path: String,
    /// The add-on which has it, or nothing for the game.
    pub addon: Option<String>,
    /// Both have the same size, so they may well be the same file.
    pub same_size: bool,
    /// The entries of both are read.
    pub merged: bool,
}

/// What an archive has and what would be done with it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanView {
    /// The name of the archive.
    pub archive: String,
    /// The id it would have.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Empty when nobody said.
    pub version: String,
    /// Who made it.
    pub authors: Vec<String>,
    /// On what terms.
    pub licence: String,
    /// A few sentences.
    pub description: String,
    /// Its page.
    pub homepage: String,
    /// What it is to the installed add-ons.
    pub relation: RelationKind,
    /// The version which is installed, if there is one.
    pub installed: Option<String>,
    /// What it brings.
    pub kinds: Vec<Message>,
    /// The folders of the vehicles in it.
    pub vehicles: Vec<String>,
    /// The sceneries in it.
    pub sceneries: Vec<String>,
    /// How many files it has.
    pub files: usize,
    /// How large they are, in bytes.
    pub size: u64,
    /// The scripts, all of them.
    pub scripts: Vec<ScriptView>,
    /// The mark of the scripts, to say that these were seen.
    pub scripts_seen: String,
    /// There are scripts the game doesn't have: the player has to be asked.
    pub asks_for_scripts: bool,
    /// The beginning of the readme.
    pub readme: Option<String>,
    /// The files which are there already, those which would be hidden first.
    pub conflicts: Vec<ConflictView>,
    /// How many there are, also those not listed.
    pub conflict_count: usize,
    /// The folders which stand for that of the game, when there are several to choose from.
    pub roots: Vec<String>,
    /// What is wrong, the worst first.
    pub notices: Vec<Notice>,
    /// How many more things are wrong.
    pub more_notices: usize,
    /// Whether it can be installed.
    pub installable: bool,
}

/// Two archives with the same scripts have the same mark. What a script is, is told by its text; of one without a text by its
/// size and that of the archive.
pub(super) fn mark_of_scripts(plan: &Plan) -> String {
    let mut hasher = blake3::Hasher::new();
    let archive = std::fs::metadata(&plan.archive).ok();
    for script in plan.scripts.iter().filter(|script| !script.in_game) {
        let path = script.path.as_str();
        hasher
            .update(&(path.len() as u64).to_le_bytes())
            .update(path.as_bytes())
            .update(&script.size.to_le_bytes());
        match &script.text {
            Some(text) => hasher
                .update(&[1])
                .update(blake3::hash(text.as_bytes()).as_bytes()),
            None => hasher.update(
                format!(
                    "{:?}",
                    archive.as_ref().map(|data| (data.len(), data.modified().ok()))
                )
                .as_bytes(),
            ),
        };
    }
    hasher
        .finalize()
        .to_hex()
        .get(..32)
        .unwrap_or_default()
        .to_owned()
}

impl PlanView {
    pub(super) fn new(plan: &Plan, store: &Store) -> Self {
        let (relation, installed) = match &plan.relation {
            Relation::New => (RelationKind::New, None),
            Relation::Update { from } => (RelationKind::Update, Some(from.clone())),
            Relation::Same => (RelationKind::Same, Some(plan.about.version.clone())),
            Relation::Downgrade { from } => (RelationKind::Downgrade, Some(from.clone())),
        };
        let language = |script: &rsz_addon::Script| match script.language {
            rsz_addon::ScriptLanguage::Python => "python",
            rsz_addon::ScriptLanguage::Lua => "lua",
            rsz_addon::ScriptLanguage::Wasm => "wasm",
        };
        let scripts = plan.scripts.iter().map(|script| ScriptView {
            path: script.path.to_string(),
            language: language(script).to_owned(),
            size: script.size,
            text: script.text.clone(),
            in_game: script.in_game,
        });
        let mut conflicts: Vec<ConflictView> = (plan.conflicts.iter())
            // those of an add-on which is off hide nothing, and those of the present version of this one go with it
            .filter(|conflict| match &conflict.owner {
                Owner::Game => true,
                Owner::Addon { id, enabled } => *enabled && *id != plan.about.id,
            })
            .map(|conflict| ConflictView {
                path: conflict.path.to_string(),
                addon: match &conflict.owner {
                    Owner::Game => None,
                    Owner::Addon { id, .. } => Some(
                        store
                            .get(id)
                            .map_or_else(|| id.clone(), |addon| addon.package().name.clone()),
                    ),
                },
                same_size: conflict.same_size,
                merged: conflict.merged,
            })
            .collect();
        conflicts.sort_by_key(|conflict| (conflict.merged, conflict.same_size));
        let conflict_count = conflicts.len();
        conflicts.truncate(LISTED);
        let level = |severity| {
            if severity == Severity::Refusal {
                Level::Fault
            } else {
                Level::Warning
            }
        };
        let paths = |paths: &[rsz_vfs::VfsPath]| paths.iter().map(ToString::to_string).collect();
        Self {
            archive: super::file_name(&plan.archive),
            id: plan.about.id.clone(),
            name: plan.about.name.clone(),
            version: plan.about.version.clone(),
            authors: plan.about.authors.clone(),
            licence: plan.about.licence.clone(),
            description: plan.about.description.clone(),
            homepage: plan.about.homepage.clone(),
            relation,
            installed,
            kinds: kinds(&plan.kinds),
            vehicles: paths(&plan.vehicles),
            sceneries: paths(&plan.sceneries),
            files: plan.files.len(),
            size: plan.size,
            scripts: scripts.collect(),
            scripts_seen: mark_of_scripts(plan),
            asks_for_scripts: plan.scripts.iter().any(|script| !script.in_game),
            readme: plan.readme.clone(),
            conflicts,
            conflict_count,
            roots: if plan.roots.len() > 1 {
                plan.roots.clone()
            } else {
                Vec::new()
            },
            notices: plan
                .faults
                .iter()
                .map(|fault| note(level(fault.severity()), fault.message()))
                .collect(),
            more_notices: plan.more_faults,
            installable: plan.is_installable(),
        }
    }
}
