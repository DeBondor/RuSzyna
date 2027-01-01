// SPDX-License-Identifier: MPL-2.0
//! From the command line to a game which begins.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use rsz_launcher_core::find::{self, Places};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::play::{GameArgs, Weather};
use rsz_launcher_core::run::{LogFile, RunMark, SafeMode, install_crash_hook};
use rsz_launcher_core::saves::Saves;
use rsz_launcher_core::sessions::scenery_of;
use rsz_launcher_core::settings::{self, Settings, keys};
use rsz_launcher_core::text::Message;
use rsz_playtime::Plan;
use rsz_vfs::UserDir;
use rsz_weather::{Choice, Date, Kind};

use crate::content::files::{OWN_SCENERY, mount, own_world};
use crate::content::{Making, Wish};
use crate::game::{Begin, Setup};
use crate::loader::Files;
use crate::session::lead::LeadWish;
use crate::session::saving::Shelf;
use crate::session::visit::VisitWish;
use crate::session::{Again, Ways};
use crate::shell::args::Args;
use crate::shell::{headless, log, window};
use crate::text::say;
use crate::world::running::RunningMaker;

/// The version, for the marks of a run.
pub const BUILD: &str = env!("CARGO_PKG_VERSION");

/// The mark of this run, for the launcher.
pub struct Mark {
    logs: UserDir,
    mark: Option<RunMark>,
}

impl Mark {
    /// Notes that the run has got further.
    pub fn enter(&mut self, phase: rsz_launcher_core::run::Phase) {
        if let Some(mark) = &mut self.mark
            && let Err(failure) = mark.enter(&self.logs, phase)
        {
            tracing::warn!("the mark of the run can't be written: {failure}");
        }
    }

    /// Notes what draws.
    pub fn renderer(&mut self, name: &str) {
        if let Some(mark) = &mut self.mark
            && let Err(failure) = mark.set_renderer(&self.logs, name)
        {
            tracing::warn!("the mark of the run can't be written: {failure}");
        }
    }

    /// The run ends as it should.
    pub fn end(mut self) {
        if let Some(mark) = self.mark.take()
            && let Err(failure) = mark.end(&self.logs)
        {
            tracing::warn!("the mark of the run can't be removed: {failure}");
        }
    }
}

/// The game and the scenery to play, by what was asked for and what there is.
///
/// Without a scenery it is our own. One which our own world has is played there when no game is named, any other in the
/// installation which is found.
pub fn choose(args: &GameArgs, find: impl FnOnce() -> Option<PathBuf>) -> Result<(PathBuf, String), Message> {
    let own = own_world();
    if let Some(game) = &args.game {
        let scenery = args.scenery.clone().ok_or_else(|| say("fault.no_scenery"))?;
        return Ok((game.clone(), scenery));
    }
    let Some(scenery) = args.scenery.clone() else {
        let own = own.ok_or_else(|| say("fault.no_world"))?;
        return Ok((own, OWN_SCENERY.to_owned()));
    };
    // one with a changed train lies in a folder of its own and needs the world it was made of
    let has = |world: &Path| world.join("scenery").join(scenery_of(&scenery)).is_file();
    match own.filter(|own| has(own)) {
        Some(own) => Ok((own, scenery)),
        None => Ok((find().ok_or_else(|| say("fault.no_world"))?, scenery)),
    }
}

/// The weather the player chose, in the words of `rsz-weather`.
fn weather(choice: Weather) -> Choice {
    let kind = |kind| Choice::Preset(Some(kind));
    match choice {
        Weather::Climate => Choice::Climate,
        // the clock is that of now from the beginning; the weather is the scenery's own until the player agreed to the question and the
        // answer came
        Weather::Live => Choice::Live,
        Weather::Random => Choice::Preset(None),
        Weather::Typical => kind(Kind::Typical),
        Weather::Fair => kind(Kind::Fair),
        Weather::Overcast => kind(Kind::Overcast),
        Weather::Precipitation => kind(Kind::Precipitation),
        Weather::Showers => kind(Kind::Showers),
        Weather::Storm => kind(Kind::Storm),
        Weather::Fog => kind(Kind::Fog),
        Weather::Frost => kind(Kind::Frost),
        Weather::Thaw => kind(Kind::Thaw),
        Weather::Blizzard => kind(Kind::Blizzard),
        Weather::Gale => kind(Kind::Gale),
        Weather::Heat => kind(Kind::Heat),
    }
}

/// The wish of a command line.
pub fn wish(args: &GameArgs, scenery: String, cache: Option<&UserDir>) -> Wish {
    Wish {
        scenery,
        vehicle: args.vehicle.clone(),
        cache: cache.map(|cache| cache.root().to_owned()),
        kept: cache.cloned(),
        simulated: true,
        time: args.time.map(|time| (time.hour, time.minute)),
        date: args.date.map(|date| Date {
            year: date.year,
            month: date.month,
            day: date.day,
        }),
        weather: args.weather.map(weather),
        temperature: args.temperature.map(|degrees| degrees as f32),
        seed: args.seed.unwrap_or(0),
        now: None,
        script_data: None,
        no_winter: false,
        ground_in_memory: None,
        planet: Default::default(),
        regions: Default::default(),
        making: Making::default(),
        buckling: None,
    }
}

/// The saved drive a command line names: its scenery, and what the launcher had changed of it.
fn take_saved(args: &mut GameArgs, id: &str, folders: Option<&Folders>) -> Result<Saves, Message> {
    let folders = folders.ok_or_else(|| say("save.no_folder"))?;
    let failed = |failure: rsz_launcher_core::text::Failure| failure.message;
    let saves = Saves::open(folders.saves().map_err(failed)?);
    let found = saves.get(id).map_err(failed)?;
    if let Some(fault) = found.fault {
        return Err(fault.message);
    }
    args.scenery = Some(found.header.scenery);
    if args.overlay.is_none() {
        args.overlay = saves.overlay(id).map_err(failed)?;
    }
    Ok(saves)
}

/// The settings of the player as they are now.
pub fn settings_of(folders: Option<&Folders>) -> Settings {
    let settings = folders.and_then(|folders| Settings::load(&folders.settings).ok());
    settings.map(|(settings, _)| settings).unwrap_or_default()
}

/// A number nobody has chosen.
pub fn any_seed() -> u64 {
    use std::hash::{BuildHasher, RandomState};
    // each of these has a key of its own from the system
    RandomState::new().hash_one(std::process::id()) & u64::from(u32::MAX)
}

/// What files of settings of the original say, for this run alone. The last of them counts.
fn lent(files: &[PathBuf]) -> Vec<(String, serde_json::Value)> {
    let read = |file: &PathBuf| {
        settings::read_lent(file)
            .inspect_err(|failure| tracing::warn!("{failure}"))
            .unwrap_or_default()
    };
    files.iter().flat_map(read).collect()
}

/// What a game begins with: the files, the wish and the maker of the world.
pub fn begin(args: &GameArgs, folders: Option<&Folders>, settings: &Settings) -> Result<Begin, Message> {
    let visit = VisitWish::of(args, folders)?;
    begin_with(args, folders, settings, visit)
}

/// The first installation on this computer with which one can play.
fn installation() -> Option<PathBuf> {
    let found = find::find(&Places::of_this_computer());
    let usable = found.into_iter().find(|found| found.check.is_usable());
    usable.map(|found| found.root)
}

/// Whether what is played comes from Steam: only then is the time in it time in a game of Steam.
pub fn is_of_steam(args: &GameArgs) -> bool {
    let game = match &args.game {
        Some(game) => Some(game.clone()),
        None => choose(args, installation).ok().map(|(game, _)| game),
    };
    game.is_some_and(|game| find::is_of_steam(&game))
}

/// How Steam counts the time as time in MaSzyna: this program is started once more for it, see [`rsz_playtime`].
pub fn hours() -> Option<Plan> {
    let program = std::env::current_exe().ok()?;
    Plan::new(find::STEAM_APP, move || {
        let mut command = Command::new(&program);
        command.arg("--playtime");
        command
    })
}

fn begin_with(
    args: &GameArgs,
    folders: Option<&Folders>,
    settings: &Settings,
    visit: Option<VisitWish>,
) -> Result<Begin, Message> {
    let mut args = args.clone();
    let settings = &crate::settings::lend(settings.clone(), &lent(&args.ini));
    args.seed = args.seed.or_else(|| crate::settings::seed(settings));
    let saved = match args.saved.clone().filter(|_| visit.is_none()) {
        Some(id) => Some((take_saved(&mut args, &id, folders)?, id)),
        None => None,
    };
    let scenery_told: Arc<OnceLock<String>> = Arc::default();
    let addons = args.safe_mode.unwrap_or_default() < SafeMode::WithoutAddons;
    let own_folders = folders.cloned();
    let cache = folders.map(|folders| &folders.cache);
    let (files, wish): (Files, Wish) = if visit.is_some() {
        // what is played there is only known at their door
        let (told, own) = (Arc::clone(&scenery_told), args.clone());
        let files = move || {
            let scenery = told.get().cloned();
            let (game, _) = choose(&GameArgs { scenery, ..own }, installation)?;
            mount(&game, None, own_folders.as_ref(), addons)
        };
        (Box::new(files), wish(&args, String::new(), cache))
    } else {
        let (game, scenery) = choose(&args, installation)?;
        tracing::info!("the scenery {scenery} from {}", game.display());
        let overlay = args.overlay.clone();
        let files = move || mount(&game, overlay.as_deref(), own_folders.as_ref(), addons);
        (Box::new(files), wish(&args, scenery, cache))
    };
    let is_visit = visit.is_some();
    let maker = RunningMaker {
        vehicle: args.vehicle.clone(),
        on_foot: args.on_foot,
        player: args.player.clone(),
        cache: cache.cloned(),
        folders: folders.cloned(),
        rules: settings.realism.clone(),
        keep: rsz_launcher_core::recordings::keep(settings),
        without_recording: !settings.general.recordings,
        lead: LeadWish::of(&args, folders),
        visit,
        saved,
        shelf: Shelf::of(folders, args.overlay.clone()),
        scenery: scenery_told,
        ..RunningMaker::default()
    };
    Ok(Begin {
        files,
        wish,
        maker: Box::new(maker),
        live_weather: !is_visit && matches!(args.weather, Some(Weather::Live)),
    })
}

/// How a game begins another one: a saved drive, or the same session again.
pub fn ways(args: &GameArgs, folders: Option<&Folders>) -> Ways {
    let saves = folders.and_then(|folders| folders.saves().ok()).map(Saves::open);
    // another session takes the place of the one the game was begun with, also for a second try with a password
    let (own, own_folders) = (Mutex::new(args.clone()), folders.cloned());
    let again = move |again: &Again| again_with(&own, own_folders.as_ref(), again);
    Ways {
        again: Some(Arc::new(again)),
        saves,
        visits: args.join.is_some(),
    }
}

fn again_with(own: &Mutex<GameArgs>, folders: Option<&Folders>, again: &Again) -> Result<Begin, Message> {
    let mut own = own.lock().unwrap_or_else(PoisonError::into_inner);
    let settings = settings_of(folders);
    match again {
        Again::GoOn(id) => {
            let args = GameArgs {
                saved: Some(id.clone()),
                join: None,
                overlay: None,
                vehicle: None,
                on_foot: false,
                ..own.clone()
            };
            begin(&args, folders, &settings)
        }
        Again::Join(password) => {
            let visit = VisitWish::of(&own, folders)?;
            let visit = visit.map(|visit| VisitWish {
                password: password.clone().or(visit.password.clone()),
                ..visit
            });
            begin_with(&own, folders, &settings, visit)
        }
        Again::Visit(way) => {
            // nothing of the drive which was played belongs there
            *own = GameArgs {
                game: own.game.clone(),
                player: own.player.clone().or_else(|| name_of(folders)),
                join: Some(way.clone()),
                safe_mode: own.safe_mode,
                home: own.home.clone(),
                ..GameArgs::default()
            };
            let visit = VisitWish::of(&own, folders)?;
            let visit = visit.map(|visit| VisitWish {
                password: None,
                ..visit
            });
            begin_with(&own, folders, &settings, visit)
        }
    }
}

/// The name the player gave themselves in the launcher. A game which is begun alone isn't told it.
fn name_of(folders: Option<&Folders>) -> Option<String> {
    let profile = folders?.profile().ok()?;
    let (player, _) = rsz_launcher_core::profile::load(&profile).ok()?;
    Some(player.name).filter(|name| !name.trim().is_empty())
}

fn open_folders(home: Option<&Path>) -> Option<Folders> {
    let folders = match home {
        Some(home) => Folders::at(home),
        None => Folders::of_player(),
    };
    folders
        .inspect_err(|failure| eprintln!("the folders of the player can't be used: {failure}"))
        .ok()
}

/// Whether the player never chose any keys: neither here nor in the launcher.
pub fn is_first(folders: Option<&Folders>) -> bool {
    folders.is_some_and(|folders| !folders.settings.exists("keys.toml"))
}

/// How the game is set up for the player whose folders these are.
pub fn setup(args: &GameArgs, folders: Option<&Folders>) -> Setup {
    let (mut settings, mut own_keys) = (Settings::default(), rsz_input::InputConfig::default());
    if let Some(folders) = folders {
        match Settings::load(&folders.settings) {
            Ok((read, notices)) => {
                settings = read;
                notices
                    .iter()
                    .for_each(|notice| tracing::warn!("{}", notice.message));
            }
            Err(failure) => tracing::warn!("the settings can't be read: {failure}"),
        }
        match keys::load(&folders.settings) {
            Ok((read, notices)) => {
                own_keys = read;
                notices
                    .iter()
                    .for_each(|notice| tracing::warn!("{}", notice.message));
            }
            Err(failure) => tracing::warn!("the keys can't be read: {failure}"),
        }
    }
    let pictures = folders.and_then(|folders| folders.data.subfolder("pictures").ok());
    Setup {
        lent: lent(&args.ini),
        settings,
        settings_dir: folders.map(|folders| folders.settings.clone()),
        keys: own_keys,
        safe_mode: args.safe_mode.unwrap_or_default(),
        cache: folders.map(|folders| folders.cache.clone()),
        pictures,
        system_language: rsz_launcher_core::system::language(),
        sound: true,
        threaded: true,
    }
}

/// Runs the program.
pub fn run(args: Args) -> ExitCode {
    if args.playtime {
        // it has no log, no settings and no folders: they are those of the game beside which it runs
        return ExitCode::from(rsz_playtime::helper::run());
    }
    let folders = open_folders(args.game.home.as_deref());
    if args.portraits {
        // it works beside the launcher and the game, whose log and marks are not its own
        log::begin(None);
        return match crate::portrait::run(&args.game, folders.as_ref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                tracing::error!("{message}");
                ExitCode::FAILURE
            }
        };
    }
    let logs = folders.as_ref().and_then(|folders| folders.logs().ok());
    log::begin(logs.as_ref().and_then(|logs| LogFile::begin(logs).ok()));
    if let Some(logs) = &logs {
        install_crash_hook(logs.clone(), BUILD.to_owned());
    }
    tracing::info!("RuSzyna {BUILD}");
    super::console::watch();
    if let Some(script) = &args.trial {
        return match crate::session::trial::run(&args, script, folders.as_ref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                println!("FAILED: {message}");
                ExitCode::FAILURE
            }
        };
    }
    if args.headless_frames.is_some() {
        return match headless::run(&args, folders.as_ref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                tracing::error!("{message}");
                ExitCode::FAILURE
            }
        };
    }
    let scenery = args
        .game
        .scenery
        .clone()
        .unwrap_or_else(|| OWN_SCENERY.to_owned());
    let mark = logs.map(|logs| Mark {
        mark: RunMark::begin(&logs, BUILD, &scenery, args.game.safe_mode.unwrap_or_default())
            .inspect_err(|failure| tracing::warn!("the mark of the run can't be written: {failure}"))
            .ok(),
        logs,
    });
    match window::run(&args, folders.as_ref(), mark) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_word_our_own_world_is_played() {
        let (world, scenery) =
            choose(&GameArgs::default(), || panic!("nothing has to be found")).expect("our own");
        assert!(world.ends_with("testowo"));
        assert_eq!(scenery, OWN_SCENERY);
    }

    #[test]
    fn a_scenery_is_looked_for_in_our_own_world_first() {
        let args = |scenery: &str| GameArgs {
            scenery: Some(scenery.into()),
            ..GameArgs::default()
        };
        for scenery in ["testowo_jazda.scn", "$testowo_jazda.scn"] {
            let (world, played) = choose(&args(scenery), || None).expect("our own");
            assert!(world.ends_with("testowo"));
            assert_eq!(played, scenery);
        }
        let (world, scenery) = choose(&args("td.scn"), || Some("D:/game".into())).expect("the installation");
        assert_eq!((world, scenery.as_str()), (PathBuf::from("D:/game"), "td.scn"));
        assert!(choose(&args("td.scn"), || None).is_err());
    }

    #[test]
    fn a_game_needs_a_scenery() {
        let args = GameArgs {
            game: Some("D:/game".into()),
            ..GameArgs::default()
        };
        assert_eq!(
            choose(&args, || None).expect_err("none is named").key,
            "fault.no_scenery"
        );
    }

    #[test]
    fn every_weather_of_the_launcher_is_known() {
        use clap::ValueEnum;
        for choice in Weather::value_variants() {
            let words = choice.to_possible_value().expect("a word");
            match weather(*choice) {
                Choice::Preset(Some(kind)) => assert_eq!(kind.name(), words.get_name()),
                Choice::Live => assert_eq!(words.get_name(), "live"),
                _ => assert!(["climate", "random"].contains(&words.get_name())),
            }
        }
    }

    #[test]
    fn a_session_chosen_in_discord_takes_the_place_of_the_drive() {
        let own = Mutex::new(GameArgs {
            game: Some("D:/game".into()),
            player: Some("Ann".into()),
            scenery: Some("td.scn".into()),
            vehicle: Some("EU07-001".into()),
            saved: Some("2026-12-24-21-04".into()),
            ..GameArgs::default()
        });
        let way = format!("ruszyna://join/{}?at=192.0.2.1:7000", "01".repeat(32));
        assert!(again_with(&own, None, &Again::Visit(way.clone())).is_ok());
        let after = own.lock().expect("nobody else has it").clone();
        assert_eq!(after.join.as_deref(), Some(way.as_str()));
        assert_eq!(
            (after.game, after.player),
            (Some("D:/game".into()), Some("Ann".into()))
        );
        assert_eq!((after.scenery, after.vehicle, after.saved), (None, None, None));
        // a second try, with a password, goes to the same place
        assert!(again_with(&own, None, &Again::Join(Some("semafor".into()))).is_ok());
        assert_eq!(own.lock().expect("nobody else has it").join, Some(way));
        assert!(again_with(&own, None, &Again::Visit("nothing".into())).is_err());
    }
}
