// SPDX-License-Identifier: MPL-2.0
//! From the command line to a game which begins.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rsz_launcher_core::find::{self, Places};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::play::{GameArgs, Weather};
use rsz_launcher_core::run::{LogFile, RunMark, SafeMode, install_crash_hook};
use rsz_launcher_core::settings::{Settings, keys};
use rsz_launcher_core::text::Message;
use rsz_vfs::UserDir;
use rsz_weather::{Choice, Date, Kind};

use crate::content::Wish;
use crate::content::files::{OWN_SCENERY, mount, own_world};
use crate::game::{Begin, Setup};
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
    let has = |world: &Path| world.join("scenery").join(&scenery).is_file();
    match own.filter(|own| has(own)) {
        Some(own) => Ok((own, scenery)),
        None => Ok((find().ok_or_else(|| say("fault.no_world"))?, scenery)),
    }
}

/// The weather the player chose, in the words of `rsz-weather`.
fn weather(choice: Weather) -> Option<Choice> {
    let kind = |kind| Some(Choice::Preset(Some(kind)));
    match choice {
        Weather::Climate => Some(Choice::Climate),
        // the scenery's own until the player agreed to the question and the answer came
        Weather::Live => None,
        Weather::Random => Some(Choice::Preset(None)),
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
        cache: cache.map(|cache| cache.root().to_owned()),
        kept: cache.cloned(),
        simulated: true,
        time: args.time.map(|time| (time.hour, time.minute)),
        date: args.date.map(|date| Date {
            year: date.year,
            month: date.month,
            day: date.day,
        }),
        weather: args.weather.and_then(weather),
        temperature: args.temperature.map(|degrees| degrees as f32),
        seed: args.seed.unwrap_or(0),
        now: None,
        script_data: None,
        ground_in_memory: None,
    }
}

/// What a game begins with: the files, the wish and the maker of the world.
pub fn begin(args: &GameArgs, folders: Option<&Folders>, settings: &Settings) -> Result<Begin, Message> {
    if args.host || args.join.is_some() {
        return Err(say("fault.no_session"));
    }
    let find = || {
        let found = find::find(&Places::of_this_computer());
        found
            .into_iter()
            .find(|found| found.check.is_usable())
            .map(|found| found.root)
    };
    let (game, scenery) = choose(args, find)?;
    tracing::info!("the scenery {scenery} from {}", game.display());
    let addons = args.safe_mode.unwrap_or_default() < SafeMode::WithoutAddons;
    let (overlay, own_folders) = (args.overlay.clone(), folders.cloned());
    let maker = RunningMaker {
        vehicle: args.vehicle.clone(),
        on_foot: args.on_foot,
        player: args.player.clone(),
        cache: folders.map(|folders| folders.cache.clone()),
        folders: folders.cloned(),
        rules: settings.realism.clone(),
        keep: rsz_launcher_core::recordings::keep(settings),
        without_recording: !settings.general.recordings,
    };
    Ok(Begin {
        files: Box::new(move || mount(&game, overlay.as_deref(), own_folders.as_ref(), addons)),
        wish: wish(args, scenery, folders.map(|folders| &folders.cache)),
        maker: Box::new(maker),
        live_weather: matches!(args.weather, Some(Weather::Live)),
    })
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
    let folders = open_folders(args.game.home.as_deref());
    let logs = folders.as_ref().and_then(|folders| folders.logs().ok());
    log::begin(logs.as_ref().and_then(|logs| LogFile::begin(logs).ok()));
    if let Some(logs) = &logs {
        install_crash_hook(logs.clone(), BUILD.to_owned());
    }
    tracing::info!("RuSzyna {BUILD}");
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
        let (world, _) = choose(&args("testowo_jazda.scn"), || None).expect("our own");
        assert!(world.ends_with("testowo"));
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
                Some(Choice::Preset(Some(kind))) => assert_eq!(kind.name(), words.get_name()),
                Some(_) => assert!(["climate", "random"].contains(&words.get_name())),
                None => assert_eq!(words.get_name(), "live"),
            }
        }
    }
}
