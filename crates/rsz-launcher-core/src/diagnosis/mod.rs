// SPDX-License-Identifier: MPL-2.0
//! What usually goes wrong, found before the player has to ask: each thing with an explanation and, where there is one, a
//! repair. And a report for whoever is asked for help, without anything personal in it.

mod report;

use std::path::Path;

use rsz_addon::{Problem, Store};
use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

pub use report::report;

use crate::addons::AddonsView;
use crate::classic::{Classic, preflight};
use crate::date::Date;
use crate::find;
use crate::folders::Folders;
use crate::run::{CrashNote, DriverGuard, effects_message, forget_failures, last_crash};
use crate::system::{Hardware, free_space, size};
use crate::text::{Level, Message, Notice, Result, say};

/// Below this much free room nothing more can be installed, and the system itself suffers.
const NO_ROOM: u64 = 1 << 30;
/// Below this much a larger add-on won't fit.
const LITTLE_ROOM: u64 = 5 << 30;

/// Something which can be done at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Repair {
    /// Switches an add-on on which another one needs.
    EnableAddon {
        /// Its id.
        id: String,
    },
    /// Switches an add-on off.
    DisableAddon {
        /// Its id.
        id: String,
    },
    /// Forgets an add-on whose files are gone.
    UninstallAddon {
        /// Its id.
        id: String,
    },
    /// Puts the folder of the original game back as it was.
    UndoClassic,
    /// Lets the driver try again what it crashed on.
    ForgetDriverCrashes,
    /// Forgets the starts which failed, so that no safe mode is offered.
    ForgetFailures,
    /// Deletes what was kept only for speed.
    ClearCache,
    /// Deletes the damaged files which were put aside.
    RemoveDamaged,
}

impl Repair {
    /// What it does, for a button.
    pub fn message(&self) -> Message {
        match self {
            Self::EnableAddon { id } => say!("repair.enable_addon", id = id),
            Self::DisableAddon { id } => say!("repair.disable_addon", id = id),
            Self::UninstallAddon { id } => say!("repair.uninstall_addon", id = id),
            Self::UndoClassic => say!("repair.undo_classic"),
            Self::ForgetDriverCrashes => say!("repair.forget_driver_crashes"),
            Self::ForgetFailures => say!("repair.forget_failures"),
            Self::ClearCache => say!("repair.clear_cache"),
            Self::RemoveDamaged => say!("repair.remove_damaged"),
        }
    }
}

/// A repair with its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairOffer {
    /// What to ask for.
    pub repair: Repair,
    /// What it does.
    pub text: Message,
}

/// Something which was found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// What it is, why it matters and what a player can do.
    pub notice: Notice,
    /// What the program can do.
    pub repair: Option<RepairOffer>,
}

/// The whole of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnosis {
    /// What was found, the worst first.
    pub findings: Vec<Finding>,
    /// The last crash of the game, if there was one since the last good start.
    pub crash: Option<CrashNote>,
}

/// What is looked at.
pub struct Subject<'s> {
    /// The folders of the player.
    pub folders: &'s Folders,
    /// The folder of the game, if one is chosen.
    pub game: Option<&'s Path>,
    /// The add-ons, unless another program has them open.
    pub store: Option<&'s Store>,
    /// The program of RuSzyna's game, if it's there.
    pub program: Option<&'s Path>,
    /// The computer.
    pub hardware: &'s Hardware,
    /// The day.
    pub today: Date,
}

#[derive(Default)]
struct Findings(Vec<Finding>);

impl Findings {
    fn add(&mut self, level: Level, message: Message, repair: Option<Repair>) {
        self.notice(Notice { level, message }, repair);
    }

    fn notice(&mut self, notice: Notice, repair: Option<Repair>) {
        let repair = repair.map(|repair| RepairOffer {
            text: repair.message(),
            repair,
        });
        self.0.push(Finding { notice, repair });
    }
}

/// Looks at everything which can be looked at within a second. What is in the files of the game and of the add-ons is a matter of
/// [`addons::check`](crate::addons::check).
pub fn diagnose(subject: &Subject<'_>) -> Result<Diagnosis> {
    let mut found = Findings::default();
    let logs = subject.folders.logs()?;
    match subject.game {
        None => found.add(Level::Fault, say!("error.no_game"), None),
        Some(game) => look_at_game(game, subject, &mut found)?,
    }
    if subject.program.is_none() {
        found.add(Level::Fault, say!("play.no_program"), None);
    }
    let (list, broken) = crate::system::drivers::DriverList::newest(&subject.folders.settings);
    for notice in broken.into_iter().chain(list.notices(subject.hardware)) {
        found.notice(notice, None);
    }
    for notice in subject.hardware.notices(subject.today) {
        found.notice(notice, None);
    }
    let drawn = crate::run::last_renderer(&logs);
    if let Some(notice) = drawn.and_then(|renderer| subject.hardware.drawn_by(&renderer)) {
        found.notice(notice, None);
    }
    look_at_room(subject.folders, &mut found);
    match subject.store {
        Some(store) => look_at_addons(store, &mut found)?,
        None => found.add(Level::Note, say!("error.busy"), None),
    }

    let failed = crate::run::failed_runs(&logs);
    let mut crash = None;
    if let Some(last) = failed.last() {
        let message = if last.failed_to_start() {
            say!("diagnosis.failed_start", count = failed.len())
        } else {
            say!("diagnosis.failed_run", at = crate::date::stamp(last.mark.started))
        };
        found.add(Level::Warning, message, Some(Repair::ForgetFailures));
        crash = last_crash(&logs, None, last.mark.started.saturating_sub(2))?;
    }
    let crashed = DriverGuard::known_current(&logs, subject.hardware, env!("CARGO_PKG_VERSION"))?;
    if !crashed.is_empty() {
        found.add(
            Level::Warning,
            say!("diagnosis.driver_crashes", names = effects_message(&crashed)),
            Some(Repair::ForgetDriverCrashes),
        );
    }
    let damaged = damaged_files(subject.folders);
    if !damaged.is_empty() {
        let names = damaged
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        found.add(
            Level::Note,
            say!("diagnosis.damaged", files = names),
            Some(Repair::RemoveDamaged),
        );
    }
    found
        .0
        .sort_by_key(|finding| std::cmp::Reverse(finding.notice.level));
    Ok(Diagnosis {
        findings: found.0,
        crash,
    })
}

fn look_at_game(game: &Path, subject: &Subject<'_>, found: &mut Findings) -> Result<()> {
    for notice in find::check(game).findings {
        found.notice(notice, None);
    }
    if subject.folders.apart_from(game).is_err() {
        found.add(
            Level::Fault,
            say!("diagnosis.folders_in_game", path = game.display()),
            None,
        );
    }
    let classic = Classic::new(game, &subject.folders.classic()?)?;
    let programs = classic.programs();
    if let Some(program) = programs.first() {
        for problem in preflight(program) {
            found.add(Level::Warning, say!("diagnosis.classic", problem = problem), None);
        }
    }
    let undo = Some(Repair::UndoClassic);
    match classic.applied() {
        Err(failure) => found.add(Level::Fault, failure.message, None),
        Ok(Some(applied)) if !applied.finished => {
            found.add(Level::Fault, say!("diagnosis.classic_unfinished"), undo)
        }
        Ok(Some(applied)) => {
            let at = crate::date::stamp(applied.at);
            found.add(
                Level::Note,
                say!("diagnosis.classic_applied", count = applied.files, at = at),
                undo,
            );
        }
        // the scenario of a game which was closed together with the launcher
        Ok(None) if classic.is_changed() => found.add(Level::Note, say!("diagnosis.classic_scenario"), undo),
        Ok(None) => {}
    }
    Ok(())
}

fn look_at_room(folders: &Folders, found: &mut Findings) {
    if let Some(notice) = room_notice(folders) {
        found.notice(notice, Some(Repair::ClearCache));
    }
}

/// A word on the disk the files of the player are on, if there is little room.
pub(crate) fn room_notice(folders: &Folders) -> Option<Notice> {
    let free = free_space(folders.data.root())?;
    let (level, message) = room(free, &folders.data.root().display().to_string())?;
    Some(Notice { level, message })
}

fn room(free: u64, path: &str) -> Option<(Level, Message)> {
    match free {
        0..NO_ROOM => Some((
            Level::Fault,
            say!("diagnosis.no_room", path = path, free = size(free)),
        )),
        NO_ROOM..LITTLE_ROOM => Some((
            Level::Warning,
            say!("diagnosis.little_room", path = path, free = size(free)),
        )),
        _ => None,
    }
}

fn look_at_addons(store: &Store, found: &mut Findings) -> Result<()> {
    for problem in store.problems() {
        let message = problem.message().into();
        match problem {
            Problem::Disabled { id, .. } => {
                found.add(Level::Warning, message, Some(Repair::EnableAddon { id }))
            }
            Problem::FolderMissing { addon } => {
                found.add(Level::Fault, message, Some(Repair::UninstallAddon { id: addon }));
            }
            Problem::Missing { addon, .. } | Problem::Old { addon, .. } => {
                found.add(Level::Warning, message, Some(Repair::DisableAddon { id: addon }));
            }
        }
    }
    let view = AddonsView::new(store)?;
    for notice in view.notices {
        found.notice(notice, None);
    }
    if view.hidden > 0 {
        found.add(Level::Note, say!("diagnosis.overlaps", count = view.hidden), None);
    }
    Ok(())
}

/// Every damaged file which was put aside, with its folder.
fn damaged_files(folders: &Folders) -> Vec<(UserDir, String)> {
    let more = [folders.profile(), folders.logs(), folders.trains()]
        .into_iter()
        .flatten();
    let dirs = [folders.settings.clone(), folders.data.clone()]
        .into_iter()
        .chain(more);
    dirs.flat_map(|dir| {
        let entries = dir.list("").unwrap_or_default().into_iter();
        let names = entries.filter(|entry| !entry.is_folder && entry.name.ends_with(".damaged"));
        names.map(|entry| (dir.clone(), entry.name)).collect::<Vec<_>>()
    })
    .collect()
}

/// Does a repair which concerns neither the add-ons nor the folder of the game; those are done by whoever holds them.
pub fn repair_files(repair: &Repair, folders: &Folders) -> Result<()> {
    match repair {
        Repair::ForgetDriverCrashes => DriverGuard::forget(&folders.logs()?),
        Repair::ForgetFailures => forget_failures(&folders.logs()?),
        Repair::ClearCache => {
            for entry in folders.cache.list("")? {
                if entry.is_folder {
                    folders.cache.remove_folder(&entry.name)?;
                } else {
                    folders.cache.remove_file(&entry.name)?;
                }
            }
            Ok(())
        }
        Repair::RemoveDamaged => {
            for (dir, name) in damaged_files(folders) {
                dir.remove_file(&name)?;
            }
            Ok(())
        }
        Repair::EnableAddon { .. }
        | Repair::DisableAddon { .. }
        | Repair::UninstallAddon { .. }
        | Repair::UndoClassic => Err(say!("error.bad_request", reason = "a repair for somebody else").into()),
    }
}

#[cfg(test)]
mod tests;
