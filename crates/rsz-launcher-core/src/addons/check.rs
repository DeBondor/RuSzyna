// SPDX-License-Identifier: MPL-2.0
//! Checking an add-on or the game itself: whether the files are as they were installed, and what is wrong in them.

use std::sync::{Arc, Mutex};

use rsz_addon::{Reporter, Store};
use rsz_check::{Options, Watch as CheckWatch};
use rsz_text::Severity;
use rsz_vfs::{Layer, LayerSource, Vfs, VfsPath};
use serde::{Deserialize, Serialize};

use crate::text::{Level, Message, Notice, Result, say};

/// How many files or groups of faults are listed; the rest are only counted.
const LISTED: usize = 200;
/// How many places of one group.
const PLACES: usize = 10;

/// Where a fault is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultPlace {
    /// The file, from the folder of the game.
    pub file: String,
    /// The line, or 0 for the whole file.
    pub line: u32,
    /// More about it, in English: what the parser says.
    pub detail: String,
    /// The same in both languages, as far as it is known.
    #[serde(default)]
    pub said: Message,
    /// What needs it: a few vehicles and sceneries.
    pub users: Vec<String>,
}

/// Faults of one kind about one thing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultGroup {
    /// How much it matters.
    pub level: Level,
    /// The word for the kind, as `missing_texture`.
    pub kind: String,
    /// What is wrong.
    pub title: Message,
    /// How to repair it.
    pub repair: Message,
    /// The first of the places.
    pub places: Vec<FaultPlace>,
    /// How many places there are.
    pub count: usize,
}

/// What a check found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonCheck {
    /// The add-on, or nothing for the game.
    pub addon: Option<String>,
    /// The outcome in a sentence.
    pub summary: Notice,
    /// Files of the add-on which aren't as they were installed, each with what is the matter.
    pub files: Vec<Notice>,
    /// How many such files there are.
    pub file_count: usize,
    /// What is wrong in the content, the worst first.
    pub faults: Vec<FaultGroup>,
    /// How many groups there are.
    pub fault_count: usize,
    /// Everything was looked at. Not so when the check was stopped.
    pub complete: bool,
}

fn both(make: impl Fn(rsz_addon::Language) -> String, key: String) -> Message {
    Message {
        key,
        pl: make(rsz_addon::Language::Polish),
        en: make(rsz_addon::Language::English),
    }
}

fn level(severity: Severity) -> Level {
    match severity {
        Severity::Error => Level::Fault,
        Severity::Warning => Level::Warning,
        Severity::Info => Level::Note,
    }
}

/// Checks an add-on, or without an id the game. `vfs` is the game with the enabled add-ons, `game` the game alone. `progress` is told of
/// what is being done, how much of it is done and how much there is, from several threads.
pub fn check(
    id: Option<&str>,
    vfs: &Vfs,
    game: &Vfs,
    store: &Store,
    cancel: &rsz_addon::Cancel,
    progress: &(dyn Fn(&str, u64, u64, &str) + Sync),
) -> Result<AddonCheck> {
    let mut found = AddonCheck {
        addon: id.map(str::to_owned),
        ..AddonCheck::default()
    };
    let mut whole = vfs.clone();
    let mut wrong = 0;
    if let Some(id) = id {
        let mut watch = Reporter::new(cancel.clone(), |now: &rsz_addon::Progress<'_>| {
            progress("verifying", now.done, now.total, now.file);
        });
        let verified = store.verify(id, Some(game), &mut watch)?;
        let path = |path: &VfsPath| path.to_string();
        let mut add = |files: Vec<String>, say: &dyn Fn(String) -> Message| {
            wrong += files.len();
            let room = LISTED.saturating_sub(found.files.len());
            let notices = files.into_iter().take(room).map(|file| Notice {
                level: Level::Fault,
                message: say(file),
            });
            found.files.extend(notices);
        };
        add(verified.missing.iter().map(path).collect(), &|file| {
            say!("addons.file_missing", file = file)
        });
        add(verified.changed.iter().map(path).collect(), &|file| {
            say!("addons.file_changed", file = file)
        });
        add(verified.added, &|file| say!("addons.file_added", file = file));
        add(verified.gone_from_game.iter().map(path).collect(), &|file| {
            say!("addons.file_gone", file = file)
        });
        if vfs.layer(id).is_none() {
            // it is switched off, so it is laid on top for the check only
            let layer = Layer::scan(LayerSource::addon(id, store.folder(id)?))?;
            whole = Vfs::new(vfs.layers().iter().cloned().chain([Arc::new(layer)]).collect())?;
        }
    }
    found.file_count = wrong;

    let layer = match id {
        Some(id) => id.to_owned(),
        None => game
            .layers()
            .first()
            .map(|layer| layer.id().to_owned())
            .unwrap_or_default(),
    };
    // the check is done on many threads, and a listener shouldn't have to care
    let last = Mutex::new(());
    let tell = |now: &rsz_check::Progress<'_>| {
        if let Ok(_one) = last.try_lock() {
            progress(now.stage.key(), now.done as u64, now.total as u64, now.item);
        }
    };
    let watch = CheckWatch {
        cancel: cancel.clone(),
        progress: Some(&tell),
    };
    let options = Options {
        layer: Some(layer.clone()),
        ..Options::default()
    };
    let report = rsz_check::check(&whole, &options, &watch)
        .map_err(|error| say!("addons.no_check", reason = error.to_string()))?;
    let groups = report.groups();
    found.complete = report.complete;
    found.fault_count = groups.len();
    for group in groups.iter().take(LISTED) {
        let Some(first) = group.faults.first() else {
            continue;
        };
        let kind = group.kind.key();
        let places = group.faults.iter().take(PLACES).map(|fault| {
            // of a group which shares its target the title says it already
            let is_own = fault.target != first.target;
            let joined = |own: &str, detail: &str| {
                let own = if is_own { own } else { "" };
                let texts = [own, detail].into_iter().filter(|text| !text.is_empty());
                texts.collect::<Vec<_>>().join("; ")
            };
            let said = |language| {
                let own = rsz_check::texts::target_of(fault, language);
                joined(&own, &rsz_check::texts::detail_of(fault, language))
            };
            FaultPlace {
                file: fault.at.file.to_string(),
                line: fault.at.line,
                detail: joined(&fault.target, &fault.detail),
                said: both(said, format!("check.{kind}.detail")),
                users: fault.users.clone(),
            }
        });
        found.faults.push(FaultGroup {
            level: level(group.severity),
            kind: kind.to_owned(),
            title: both(
                |language| rsz_check::texts::title_of(first, language),
                format!("check.{kind}.title"),
            ),
            repair: both(
                |language| rsz_check::texts::repair(first, language),
                format!("check.{kind}.repair"),
            ),
            places: places.collect(),
            count: group.faults.len(),
        });
    }
    let faults = report.count(Severity::Error, None);
    let warnings = report.count(Severity::Warning, None);
    let message = |key_message: Message, level| Notice {
        level,
        message: key_message,
    };
    found.summary = if !found.complete {
        message(say!("addons.check_stopped"), Level::Note)
    } else if wrong > 0 {
        message(say!("addons.check_files", count = wrong), Level::Fault)
    } else if found.addon.is_none() && faults + warnings > 0 {
        // whether the files of the game are whole, only Steam knows
        message(
            say!("addons.check_game", faults = faults, warnings = warnings),
            Level::Warning,
        )
    } else if faults > 0 {
        message(
            say!("addons.check_faults", faults = faults, warnings = warnings),
            Level::Fault,
        )
    } else if warnings > 0 {
        message(say!("addons.check_warnings", warnings = warnings), Level::Warning)
    } else {
        message(say!("addons.check_good"), Level::Note)
    };
    Ok(found)
}
