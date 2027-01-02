// SPDX-License-Identifier: MPL-2.0
//! The launcher as one thing: a [`Request`] goes in, [`Event`]s tell how it goes, and a [`Response`] or a failure comes out.
//! The window, the command line and other programs all use it this way.
//!
//! Requests may come from several threads at once. Nothing is kept in memory but the lists of the content: the files of the
//! player are read and written each time, so that a window, a command line and the game get along.

mod content;
mod duties;
mod player;
mod playing;
mod portraits;
mod program;
mod protocol;
mod records;
mod rooms;
mod serve;
mod show;
mod store;
mod updates;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use rsz_vfs::Vfs;
use serde::{Deserialize, Serialize};

pub use content::is_web_address;
pub use duties::{Duty, DutyKind};
pub use protocol::*;
pub use records::{DriveView, RecordRequest, RecordResponse};
pub use rsz_addon::Cancel;
pub use serve::{bad_request, serve};
pub use show::{show, show_event, show_record};

use crate::classic::Classic;
use crate::find::{self, Check, Found, Places, Source};
use crate::folders::Folders;
use crate::library::Library;
use crate::settings::{Experience, LanguageChoice, Realism, Settings, set_realism};
use crate::store::{read_or_set_aside, write_json};
use crate::system::Hardware;
use crate::text::{Language, Message, Notice, Result, say};

/// The file of what only the launcher needs to know.
const FILE: &str = "launcher.json";
/// The names the program of the game may have, without the ending of the system.
const PROGRAMS: [&str; 2] = ["ruszyna-game", "rsz-app"];
/// The shortest time between two events of progress.
const PACE: Duration = Duration::from_millis(50);

/// What the launcher is to work with. The usual is right for a player; tests and several players of one computer change it.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Keeps all files of the player in this folder, and not in the places of the system.
    pub home: Option<PathBuf>,
    /// Uses this installation of MaSzyna without remembering it.
    pub game: Option<PathBuf>,
    /// The program of RuSzyna's game. Without it, the one beside this program.
    pub program: Option<PathBuf>,
    /// The language of the system, as `pl_PL`, for a player who hasn't chosen one. Without it, the system is asked.
    pub system_language: Option<String>,
    /// Where to look for installations. Without it, everywhere they usually are.
    pub places: Option<Places>,
    /// How far to look for a session. Without it, the whole internet; tests stay on this computer.
    pub reach: Option<rsz_net::Reach>,
    /// Where the gamepads and desks come from.
    pub devices: crate::devices::DeviceSource,
    /// Where RuSzyna is installed and the system told of it. Without it, the places of this computer.
    pub program_places: Option<crate::program::Places>,
    /// The folder this program is in. Without it, the one it was started from.
    pub program_folder: Option<PathBuf>,
    /// Where newer versions are looked for.
    pub releases: crate::updates::ReleaseSource,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Remembered {
    /// The folder of the game.
    game: Option<PathBuf>,
    source: Option<Source>,
    /// The player has answered the questions of the first start.
    begun: bool,
    /// The version the player went back from. It isn't put in again by itself.
    declined_update: Option<String>,
}

/// The files of a game with its add-ons, and the lists made of them.
struct Content {
    /// The folder of the game and the layers over it.
    of: (PathBuf, String),
    /// The game alone.
    base: Vfs,
    /// The game with the add-ons.
    vfs: Vfs,
    library: Library,
    /// The board of duties, once it was asked for.
    duties: Mutex<Option<Vec<Duty>>>,
    /// How much rail there is for each train of a scenery, for those which were asked about.
    rooms: Mutex<HashMap<String, Arc<rooms::Rooms>>>,
    /// How long it took.
    took: Duration,
}

/// The launcher.
pub struct Launcher {
    options: Options,
    folders: Folders,
    content: Mutex<Option<Arc<Content>>>,
    hardware: OnceLock<Hardware>,
    /// Held while a file of the player is read, changed and written, so that no change is lost.
    changing: Mutex<()>,
    /// Draws vehicles from the side. Nothing is drawn while a game runs.
    painter: crate::portraits::Painter,
    /// What was found out and not yet said.
    notices: Mutex<Vec<Notice>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // what a thread which panicked was at is made again or is on the disk
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Who asked: is told what happens, and may stop it.
#[derive(Clone, Copy)]
pub struct Asker<'a> {
    cancel: &'a Cancel,
    tell: &'a (dyn Fn(Event) + Sync),
}

impl<'a> Asker<'a> {
    /// Tells everything to `tell`, which may be called from several threads, and stops when `cancel` says so.
    pub fn new(cancel: &'a Cancel, tell: &'a (dyn Fn(Event) + Sync)) -> Self {
        Self { cancel, tell }
    }

    fn go_on(&self) -> bool {
        !self.cancel.is_cancelled()
    }

    fn pace(self) -> Pace<'a> {
        Pace {
            asker: self,
            last: Mutex::new(None),
        }
    }
}

/// Lets no more of the progress through than anybody can see.
struct Pace<'a> {
    asker: Asker<'a>,
    last: Mutex<Option<(Instant, String, u64)>>,
}

impl Pace<'_> {
    fn progress(&self, text: Message, done: u64, total: u64, item: &str) {
        let Ok(mut last) = self.last.try_lock() else {
            return;
        };
        if let Some((at, _, told)) = last.as_ref().filter(|(_, key, _)| *key == text.key)
            && (*told == done || (at.elapsed() < PACE && done < total))
        {
            return;
        }
        *last = Some((Instant::now(), text.key.clone(), done));
        (self.asker.tell)(Event::Progress {
            text,
            done,
            total,
            item: item.to_owned(),
        });
    }
}

impl Launcher {
    /// Opens the folders of the player. Nothing else is looked at yet.
    pub fn open(mut options: Options) -> Result<Self> {
        options.system_language = options.system_language.or_else(crate::system::language);
        let folders = match &options.home {
            Some(home) => Folders::at(home)?,
            None => Folders::of_player()?,
        };
        Ok(Self {
            options,
            folders,
            content: Mutex::default(),
            hardware: OnceLock::new(),
            changing: Mutex::default(),
            painter: crate::portraits::Painter::default(),
            notices: Mutex::default(),
        })
    }

    /// The folders of the player.
    pub fn folders(&self) -> &Folders {
        &self.folders
    }

    /// Does what is asked. The call returns when all is done, which for [`Request::Play`] is at the end of the game.
    pub fn handle(&self, request: Request, asker: Asker<'_>) -> Result<Response> {
        use Request as R;
        match request {
            R::State {} => self.state(),
            R::Texts {} => Ok(Response::Texts(crate::text::all().collect())),
            R::Begin { language, experience } => self.begin(language, experience),
            R::FindGames {} => Ok(Response::Games(self.find())),
            R::ChooseGame { path } => self.choose_game(&path),

            R::Library { reload } => self.library(reload, asker),
            R::Duties {} => self.duties(),
            R::Photos {} => Ok(Response::Photos(crate::library::photos(
                &self.content(false)?.vfs,
            ))),
            R::Portrait(wish) => self.portrait(&wish, asker),
            R::Sceneries { search, drivable } => self.sceneries(&search, drivable),
            R::Scenery { file } => self.scenery(&file),
            R::Timetable { name } => self.timetable(&name),
            R::Document { path, addon } => self.document(&path, addon.as_deref()),
            R::Vehicles(query) => Ok(Response::Vehicles(
                self.content(false)?.library.find_vehicles(&query),
            )),
            R::VehicleSeries(query) => Ok(Response::VehicleSeries(
                self.content(false)?.library.vehicle_series(&query),
            )),
            R::Vehicle { id } => self.vehicle(&id),
            R::Picture { path, side } => self.picture(&path, side),
            R::TrainRoom { scenery, train } => {
                let content = self.content(false)?;
                Ok(Response::TrainRoom(content.room(&scenery, &train)))
            }
            R::AddCar { .. } | R::CoupleTrain { .. } | R::TurnTrain { .. } | R::CheckTrain { .. } => {
                self.train(request)
            }
            R::SavedTrains {} | R::SaveTrain { .. } | R::RemoveTrain { .. } => self.saved_trains(request),

            R::Saves {} | R::RenameSave { .. } | R::RemoveSave { .. } => self.saves(&request),

            R::Addons {}
            | R::EnableAddon { .. }
            | R::OrderAddons { .. }
            | R::UninstallAddon { .. }
            | R::RollBackAddon { .. }
            | R::DropOldAddon { .. } => self.change_addons(&request),
            R::InspectAddon(archive) => self.inspect_addon(&archive, asker),
            R::InstallAddon { archive, scripts } => self.install_addon(&archive, &scripts, asker),
            R::CheckAddon { id } => self.check_addon(id.as_deref(), asker),

            R::Play(start) => self.play(&start, asker),
            R::CheckStart(start) => self.check_start(&start),
            R::Preview(start) => self.preview(&start),
            R::ClassicPlan {} => self.classic_plan(),
            R::ClassicApply { consent } => self.classic_apply(&consent, asker),
            R::ClassicUndo {} => self.classic_undo(),
            R::ClassicPlay(start) => self.classic_play(&start, asker),

            R::Settings {}
            | R::ChangeSetting { .. }
            | R::ResetSetting { .. }
            | R::SetRealism { .. }
            | R::SuggestSettings {} => self.change_settings(&request),
            R::ImportSettings {} => self.import_settings(),
            R::SearchSettings { text } => Ok(Response::FoundSettings(crate::settings::search(
                &self.settings()?,
                &text,
            ))),
            R::Keys { place, search } => self.keys(place, &search, None),
            R::ChangeKeys { place, change } => self.keys(place, "", Some(&change)),

            R::Devices { place } => self.devices(place, None),
            R::ChangeDevice { place, change } => self.devices(place, Some(&change)),
            R::WaitForPad {} => {
                let source = &self.options.devices;
                crate::devices::wait_for_press(source, &mut || asker.go_on()).map(Response::Pressed)
            }

            R::Profile {} | R::SetName { .. } | R::SetAvatar { .. } | R::RemoveDrive { .. } => {
                self.change_profile(&request)
            }
            R::ExportDrives {
                to,
                format,
                with_name,
            } => self.export_drives(&to, format, with_name),
            R::Servers {} | R::AddServer(_) | R::RemoveServer { .. } | R::ImportServers { .. } => {
                self.change_servers(&request)
            }
            R::ExportServers { to } => self.export_servers(&to),
            R::LookAtSession { invitation, password } => self.look_at_session(&invitation, password, asker),

            R::Hardware {} => Ok(self.hardware_view()),
            R::Diagnose {} => self.diagnose(),
            R::Repair { repair } => self.repair(&repair),
            R::Report { to } => self.report(to.as_deref()),
            R::Program {}
            | R::InstallProgram { .. }
            | R::InspectUpdate { .. }
            | R::UpdateProgram { .. }
            | R::RollBackProgram {}
            | R::DiscordLink { .. }
            | R::InstallUpdate {}
            | R::RemoveProgram { .. } => self.program_request(&request, asker),
            R::Updates {} | R::LookForUpdate { .. } | R::FetchUpdate {} => {
                self.updates_request(&request, asker)
            }
            R::LastLog { classic } => self.last_log(classic),
        }
    }

    fn remembered(&self) -> Result<Remembered> {
        let read = |text: &str| serde_json::from_str(text).map_err(|error| error.to_string());
        let (remembered, notice) = read_or_set_aside::<Remembered>(&self.folders.settings, FILE, read)?;
        lock(&self.notices).extend(notice);
        Ok(remembered)
    }

    fn find(&self) -> Vec<Found> {
        match &self.options.places {
            Some(places) => find::find(places),
            None => find::find(&Places::of_this_computer()),
        }
    }

    /// The installation in use. A player who hasn't chosen any gets the best there is, which is right for nearly everybody.
    fn found(&self) -> Result<Option<Found>> {
        if let Some(game) = &self.options.game {
            return Ok(Some(chosen(game)?));
        }
        let _one_at_a_time = lock(&self.changing);
        let mut remembered = self.remembered()?;
        if let Some(root) = remembered.game {
            // it stays the chosen one when its disk is away; the check says that it isn't there
            let (check, source) = (find::check(&root), remembered.source.unwrap_or(Source::Chosen));
            return Ok(Some(Found { root, source, check }));
        }
        let best = self.find().into_iter().find(|found| found.check.is_usable());
        if let Some(best) = &best {
            self.folders.apart_from(&best.root)?;
            remembered.game = Some(best.root.clone());
            remembered.source = Some(best.source);
            write_json(&self.folders.settings, FILE, &remembered)?;
        }
        Ok(best)
    }

    /// The folder of the game, and what is known of it.
    fn game(&self) -> Result<(PathBuf, Check)> {
        let found = self.found()?.ok_or_else(|| say!("error.no_game"))?;
        Ok((found.root, found.check))
    }

    /// The folder of a game which is whole enough to drive with.
    fn usable_game(&self) -> Result<PathBuf> {
        let (root, check) = self.game()?;
        match check
            .findings
            .into_iter()
            .find(|finding| finding.level == crate::text::Level::Fault)
        {
            Some(fault) => Err(fault.message.into()),
            None => Ok(root),
        }
    }

    fn choose_game(&self, path: &Path) -> Result<Response> {
        let found = chosen(path)?;
        self.folders
            .apart_from(&found.root)
            .map_err(|_| say!("diagnosis.folders_in_game", path = found.root.display()))?;
        {
            let _one_at_a_time = lock(&self.changing);
            let mut remembered = self.remembered()?;
            remembered.game = Some(found.root);
            remembered.source = Some(found.source);
            write_json(&self.folders.settings, FILE, &remembered)?;
        }
        self.state()
    }

    fn begin(&self, language: LanguageChoice, experience: Experience) -> Result<Response> {
        {
            let _one_at_a_time = lock(&self.changing);
            let mut settings = self.settings()?;
            settings.general.language = language;
            settings.general.experience = experience;
            set_realism(
                &mut settings,
                if experience == Experience::FirstTime {
                    Realism::Easy
                } else {
                    Realism::Usual
                },
            );
            settings.interface.hints = experience != Experience::KnowMyWay;
            settings.graphics.quality = crate::settings::suggested_quality(self.hardware()).0;
            settings.save(&self.folders.settings)?;
            let mut remembered = self.remembered()?;
            remembered.begun = true;
            write_json(&self.folders.settings, FILE, &remembered)?;
        }
        self.state()
    }

    fn state(&self) -> Result<Response> {
        let settings = self.settings()?;
        let logs = self.folders.logs()?;
        // a game which died while no launcher was there
        let died = crate::run::review(&logs)?;
        if let Some(died) = &died {
            let notice = self.report_found(died)?;
            lock(&self.notices).push(notice);
        }
        let found = self.found()?;
        let applied = |found: &Found| -> Result<usize> {
            Ok(self
                .classic(&found.root)?
                .applied()?
                .map_or(0, |applied| applied.files))
        };
        let game = match found {
            Some(found) => Some(GameState {
                version: found.check.version.line(),
                // a journal which can't be read is a matter for the diagnosis
                applied: applied(&found).unwrap_or(0),
                found,
            }),
            None => None,
        };
        let crash = match died {
            Some(died) => crate::run::last_crash(&logs, None, died.mark.started.saturating_sub(2))?,
            None => None,
        };
        let (player, notice) = crate::profile::load(&self.folders.profile()?)?;
        let mut notices = std::mem::take(&mut *lock(&self.notices));
        notices.extend(notice);
        Ok(Response::State(Box::new(State {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            first_start: !self.remembered()?.begun,
            language: settings.language(self.options.system_language.as_deref()),
            experience: settings.general.experience,
            game,
            can_play: self.program().is_some(),
            player,
            safe_mode: crate::run::safe_mode(&logs),
            crash,
            home: self.folders.data.root().to_owned(),
            notices,
        })))
    }

    fn settings(&self) -> Result<Settings> {
        let (settings, notices) = Settings::load(&self.folders.settings)?;
        let mut waiting = lock(&self.notices);
        for notice in notices {
            if !waiting.contains(&notice) {
                waiting.push(notice);
            }
        }
        Ok(settings)
    }

    /// The language to show.
    pub fn language(&self) -> Language {
        self.settings()
            .unwrap_or_default()
            .language(self.options.system_language.as_deref())
    }

    fn hardware(&self) -> &Hardware {
        self.hardware.get_or_init(Hardware::of_this_computer)
    }

    /// What the list of bad drivers says of the cards of this computer.
    fn driver_notices(&self) -> Vec<Notice> {
        let (list, broken) = crate::system::drivers::DriverList::newest(&self.folders.settings);
        broken.into_iter().chain(list.notices(self.hardware())).collect()
    }

    fn classic(&self, game: &Path) -> Result<Classic> {
        Classic::new(game, &self.folders.classic()?)
    }

    /// The program of the game.
    fn program(&self) -> Option<PathBuf> {
        if let Some(program) = &self.options.program {
            return Some(program.clone()).filter(|program| program.is_file());
        }
        let own = std::env::current_exe().ok()?;
        let folder = own.parent()?;
        let names = PROGRAMS
            .iter()
            .map(|name| format!("{name}{}", std::env::consts::EXE_SUFFIX));
        names
            .map(|name| folder.join(name))
            .find(|program| program.is_file())
    }

    /// Writes a file where the player wants it, but never into the folder of the game.
    fn write_for_player(&self, to: &Path, content: &[u8]) -> Result<Response> {
        let whole = std::path::absolute(to).map_err(crate::text::io_failure(to))?;
        let folder = whole.parent().unwrap_or(&whole);
        let real = std::fs::canonicalize(folder).map_err(crate::text::io_failure(folder))?;
        if let Some(found) = self.found()?
            && let Ok(game) = std::fs::canonicalize(&found.root)
            && real.starts_with(game)
        {
            return Err(say!("error.in_game", path = to.display()).into());
        }
        std::fs::write(&whole, content).map_err(crate::text::io_failure(&whole))?;
        Ok(Response::File(whole))
    }
}

fn chosen(path: &Path) -> Result<Found> {
    Ok(find::chosen(path).ok_or_else(|| say!("find.not_a_game", path = path.display()))?)
}

#[cfg(test)]
mod tests;
