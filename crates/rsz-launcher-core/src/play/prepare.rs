// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/scenery_list.cpp, application/application.cpp
//! From what the player has chosen to the command line of a game.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use rsz_net::Invitation;
use rsz_vfs::Vfs;
use serde::{Deserialize, Serialize};

use super::args::{ClockTime, GameArgs, Reach, Role, Weather};
use crate::classic::{Classic, Consent};
use crate::date::Date;
use crate::folders::Folders;
use crate::library::{Library, Scenery, Train, stored};
use crate::run::SafeMode;
use crate::saves::Saves;
use crate::text::{Level, Message, Notice, Result, say};
use crate::train::{Car, TrainPlace, name_all, names_in, train_text, with_train};

/// The largest scenario copied for a changed train.
const LARGEST: u64 = 256 << 20;
/// How many changed scenarios are kept in the cache.
const KEPT: usize = 8;

/// A password. It is never shown in a log.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Password(pub String);

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(..)")
    }
}

/// How to let others in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Host {
    /// The most players, oneself among them. 8 without a number.
    pub players: Option<u32>,
    /// Who can get in.
    pub reach: Reach,
    /// The UDP port. Without a number any free one.
    pub port: Option<u16>,
    /// The host is asked before somebody comes in.
    pub ask: bool,
    /// What the others have to know.
    pub password: Option<Password>,
    /// What the player is among them. The host may do everything whatever it is.
    pub role: Option<Role>,
}

/// Whose session to go to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Join {
    /// The code or the `ruszyna://` link.
    pub invitation: String,
    /// The password, if there is one.
    #[serde(default)]
    pub password: Option<Password>,
    /// What the player wants to be. The host decides.
    #[serde(default)]
    pub role: Option<Role>,
}

/// With whom to play.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Session {
    /// With nobody.
    #[default]
    Alone,
    /// With others who come here.
    Host(Host),
    /// With others there.
    Join(Join),
}

/// What to start RuSzyna with. Everything left out is as in the scenery.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Start {
    /// The scenery, as `td.scn`. Not needed to join somebody, nor to go on with a saved drive.
    pub scenery: String,
    /// Go on with this saved drive, by its id. The train, the time and the weather are those of the drive.
    pub saved: Option<String>,
    /// The train of the scenery the player drives or changes.
    pub train: Option<TrainPlace>,
    /// Other vehicles in the place of those of the train.
    pub cars: Option<Vec<Car>>,
    /// The vehicle to begin in, if not the first one somebody drives.
    pub vehicle: Option<String>,
    /// Begin beside the track.
    pub on_foot: bool,
    /// When to begin.
    pub time: Option<ClockTime>,
    /// On which day.
    pub date: Option<Date>,
    /// The weather.
    pub weather: Option<Weather>,
    /// Degrees Celsius.
    pub temperature: Option<f64>,
    /// The number all chance follows from.
    pub seed: Option<u64>,
    /// With whom.
    pub session: Session,
    /// What to leave out so that the game starts at all.
    pub safe_mode: SafeMode,
}

/// What to start the original with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClassicStart {
    /// The scenery, as `td.scn`.
    pub scenery: String,
    /// The train of the scenery the player drives or changes.
    pub train: Option<TrainPlace>,
    /// Other vehicles in the place of those of the train. Needs the consent: a copy of the scenario goes into the folder of the
    /// game, and out of it when the game ends.
    pub cars: Option<Vec<Car>>,
    /// The vehicle to begin in, if not the first one somebody drives.
    pub vehicle: Option<String>,
    /// Only look on: the computer drives everything.
    pub on_foot: bool,
    /// The number all chance follows from.
    pub seed: Option<u64>,
    /// What to leave out so that the game starts at all.
    pub safe_mode: SafeMode,
    /// The program, when the installation has several and the newest isn't the one.
    pub program: Option<PathBuf>,
    /// The consent to write into the folder of the game.
    pub consent: Option<Consent>,
}

/// A game ready to be started.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prepared {
    /// The program. Nothing for RuSzyna itself, whose place the launcher knows.
    pub program: Option<PathBuf>,
    /// The command line.
    pub args: Vec<OsString>,
    /// Variables for the environment.
    pub variables: Vec<(&'static str, OsString)>,
    /// The scenery, for the log.
    pub scenery: String,
    /// What the player should know before.
    pub notices: Vec<Notice>,
}

/// What the choice is made from.
pub struct Choice<'c> {
    /// The folder of the game.
    pub game: &'c Path,
    /// The game with the add-ons.
    pub vfs: &'c Vfs,
    /// What there is to drive.
    pub library: &'c Library,
}

/// A scenery with the train chosen and, if it was changed, its whole new text.
struct Chosen<'c> {
    scenery: &'c Scenery,
    vehicle: Option<String>,
    changed: Option<Vec<u8>>,
}

/// Finds what was chosen, and makes the text of the scenario when the train is another one.
fn choose<'c>(
    choice: &Choice<'c>,
    file: &str,
    place: Option<&TrainPlace>,
    cars: Option<&[Car]>,
    vehicle: Option<&str>,
) -> Result<Chosen<'c>> {
    let scenery = choice
        .library
        .scenery(file)
        .ok_or_else(|| say!("play.no_scenery", file = file))?;
    let train = match place {
        Some(place) => {
            let train = scenery.train(&place.file, place.lines.0);
            Some(train.ok_or_else(|| say!("train.place_lost", file = &place.file, line = place.lines.0))?)
        }
        None => None,
    };
    let mut cars = cars.map(<[Car]>::to_vec);
    let mut changed = None;
    if let Some(cars) = &mut cars {
        let train = train.ok_or_else(|| say!("play.no_place"))?;
        if cars.is_empty() {
            return Err(say!("train.empty").into());
        }
        name_all(cars, names_in(scenery, Some((&train.file, train.lines.0))));
        changed = Some(changed_scenario(choice.vfs, scenery, train, cars)?);
    }
    let own = cars.as_deref().or(train.map(|train| train.cars.as_slice()));
    let vehicle = match vehicle {
        Some(name) => {
            let same = |car: &Car| car.name.eq_ignore_ascii_case(name);
            let elsewhere = || scenery.trains.iter().flat_map(|train| &train.cars).any(same);
            if !own.is_some_and(|cars| cars.iter().any(same)) && !elsewhere() {
                return Err(say!("play.no_vehicle", name = name, file = &scenery.file).into());
            }
            Some(name.to_owned())
        }
        None => own.and_then(|cars| {
            let driven = cars.iter().find(|car| car.crew.drives());
            driven.or(cars.first()).map(|car| car.name.clone())
        }),
    };
    Ok(Chosen {
        scenery,
        vehicle,
        changed,
    })
}

fn changed_scenario(vfs: &Vfs, scenery: &Scenery, train: &Train, cars: &[Car]) -> Result<Vec<u8>> {
    let read = |file: &str| -> Result<Vec<u8>> {
        // a file which is there says itself why it can't be read; of one which is gone a copy may be kept
        if let Some(found) = vfs.find(&format!("scenery/{file}")) {
            return Ok(found.read_limited(LARGEST)?);
        }
        let kept = stored::read_included(vfs, &scenery.file, file, LARGEST);
        Ok(kept.ok_or_else(|| say!("play.packed", file = file))?)
    };
    let place = TrainPlace {
        file: train.file.clone(),
        lines: train.lines,
    };
    let text = read(&scenery.file)?;
    let include = if train.file.eq_ignore_ascii_case(&scenery.file) {
        None
    } else {
        Some(read(&train.file)?)
    };
    with_train(
        &text,
        &scenery.file,
        &place,
        include.as_deref(),
        &train_text(train, cars),
    )
}

fn no_control(text: &str) -> String {
    text.chars()
        .filter(|letter| !letter.is_control())
        .take(100)
        .collect()
}

/// Makes the command line of RuSzyna. A changed scenario is written into the cache of the player.
pub fn prepare(start: &Start, choice: &Choice<'_>, folders: &Folders, player: &str) -> Result<Prepared> {
    let mut args = GameArgs {
        game: Some(choice.game.to_owned()),
        player: Some(no_control(player)).filter(|name| !name.is_empty()),
        safe_mode: Some(start.safe_mode).filter(|level| *level != SafeMode::Off),
        ..GameArgs::default()
    };
    let mut prepared = Prepared::default();
    let mut password = None;
    let mut notices = Vec::new();
    match &start.session {
        Session::Join(join) => {
            Invitation::parse(&join.invitation).map_err(|error| Message::from(error.sentence()))?;
            args.join = Some(join.invitation.trim().to_owned());
            password = join.password.clone();
            args.role = join.role;
        }
        Session::Host(host) => {
            args.host = true;
            args.players = host.players.map(|players| players.clamp(2, 64));
            args.reach = Some(host.reach);
            args.port = host.port;
            args.ask = host.ask;
            password = host.password.clone();
            args.role = host.role;
            if host.reach == Reach::Internet && !host.ask && password.is_none() {
                notices.push(Notice {
                    level: Level::Note,
                    message: say!("play.open_session"),
                });
            }
        }
        Session::Alone => {}
    }
    if let Some(id) = start.saved.as_deref().filter(|_| args.join.is_none()) {
        let saves = Saves::open(folders.saves()?);
        // all of it is read by the game; here it is enough that there is something to read
        let found = saves.get(id)?;
        if let Some(fault) = found.fault {
            return Err(fault.message.into());
        }
        let overlay = saves.overlay(id)?;
        if overlay.is_none() && choice.library.scenery(&found.header.scenery).is_none() {
            return Err(say!("play.no_scenery", file = &found.header.scenery).into());
        }
        args.saved = Some(id.to_owned());
        args.overlay = overlay;
        args.scenery = Some(found.header.scenery.clone());
        prepared.scenery = found.header.scenery;
    } else if args.join.is_none() {
        let chosen = choose(
            choice,
            &start.scenery,
            start.train.as_ref(),
            start.cars.as_deref(),
            start.vehicle.as_deref(),
        )?;
        args.on_foot = start.on_foot;
        args.vehicle = chosen.vehicle.filter(|_| !start.on_foot);
        args.scenery = Some(chosen.scenery.file.clone());
        prepared.scenery = chosen.scenery.file.clone();
        args.time = start.time;
        args.date = start.date;
        args.weather = start.weather;
        args.temperature = start
            .temperature
            .filter(|degrees| degrees.is_finite())
            .map(|degrees| degrees.clamp(-60.0, 60.0));
        args.seed = start.seed;
        if start.weather == Some(Weather::Live) {
            notices.push(Notice {
                level: Level::Note,
                message: say!("play.live_weather"),
            });
        }
        if let Some(text) = &chosen.changed {
            let hash = blake3::hash(text).to_hex();
            let overlay = folders
                .cache
                .subfolder(&format!("overlay/{}", hash.get(..16).unwrap_or_default()))?;
            let name = format!("${}", chosen.scenery.file.trim_start_matches('$'));
            overlay.write(&format!("scenery/{name}"), text)?;
            args.overlay = Some(overlay.root().to_owned());
            args.scenery = Some(name);
            forget_old_overlays(folders);
        }
    }
    prepared.args = args.to_args();
    prepared
        .variables
        .extend(password.map(|password| (super::PASSWORD_VARIABLE, password.0.into())));
    prepared.notices = notices;
    Ok(prepared)
}

/// Those a running game reads are among the newest.
fn forget_old_overlays(folders: &Folders) {
    let mut all = folders.cache.list("overlay").unwrap_or_default();
    all.sort_by_key(|entry| std::cmp::Reverse(entry.modified));
    for entry in all.into_iter().skip(KEPT) {
        let _ = folders.cache.remove_folder(&format!("overlay/{}", entry.name));
    }
}

/// What the safe mode sets over the settings of the original, for this start only.
fn safe_settings(level: SafeMode, game: &Path) -> String {
    let ini = std::fs::read(game.join("eu07.ini"))
        .map(|bytes| crate::settings::read_ini(&bytes))
        .unwrap_or_default();
    let now = ini
        .get("gfxrenderer")
        .and_then(|words| words.first())
        .map(|word| word.to_lowercase());
    // it has two ways of drawing, and a driver seldom fails in both
    let other = if now.is_some_and(|now| now.starts_with("vulkan")) {
        "default"
    } else {
        "vulkan"
    };
    let low = "maxtexturesize 1024\nmultisampling 0\nanisotropicfiltering 1\ndynamiclights 1\ngfx.shadowmap.enabled no\n\
        gfx.envmap.enabled no\ngfx.extraeffects no\ngfx.postfx.motionblur.enabled no\n\
        gfx.postfx.chromaticaberration.enabled no\ngfx.smoke no\n";
    let lowest = "maxtexturesize 512\nfullscreen no\nwidth 1280\nheight 720\npython.enabled no\ngfx.drawrange.factor.max 1\n";
    let lowest = if level >= SafeMode::Lowest { lowest } else { "" };
    format!("gfxrenderer {other}\n{low}{lowest}")
}

/// Makes the command line of the original.
pub fn prepare_classic(
    start: &ClassicStart,
    choice: &Choice<'_>,
    folders: &Folders,
    classic: &Classic,
) -> Result<Prepared> {
    let programs = classic.programs();
    let program = match &start.program {
        // only a program of the game itself: the request may come from a file somebody has sent
        Some(wanted) => programs
            .into_iter()
            .find(|program| program.file_name() == wanted.file_name()),
        None => programs.into_iter().next(),
    };
    let program = program.ok_or_else(|| say!("play.no_classic", path = choice.game.display()))?;
    let chosen = choose(
        choice,
        &start.scenery,
        start.train.as_ref(),
        start.cars.as_deref(),
        start.vehicle.as_deref(),
    )?;
    let mut prepared = Prepared {
        scenery: chosen.scenery.file.clone(),
        ..Prepared::default()
    };
    for problem in crate::classic::preflight(&program) {
        prepared.notices.push(Notice {
            level: Level::Warning,
            message: problem,
        });
    }
    if chosen.scenery.addon.is_some() && !choice.game.join("scenery").join(&chosen.scenery.file).exists() {
        return Err(say!("play.not_applied", file = &chosen.scenery.file).into());
    }
    let scenery = match &chosen.changed {
        Some(text) => {
            let consent = start.consent.clone().unwrap_or(Consent {
                write_to: PathBuf::new(),
            });
            classic.write_scenario(&chosen.scenery.file, text, &consent)?
        }
        None => chosen.scenery.file.clone(),
    };
    prepared.program = Some(program);
    prepared.args = vec!["-s".into(), scenery.into()];
    // the original calls it a ghost
    let vehicle = if start.on_foot {
        Some("ghostview".to_owned())
    } else {
        chosen.vehicle
    };
    if let Some(vehicle) = vehicle {
        prepared.args.extend(["-v".into(), vehicle.into()]);
    }
    if let Some(seed) = start.seed {
        prepared.args.extend(["-seed".into(), seed.to_string().into()]);
    }
    if start.safe_mode != SafeMode::Off {
        let dir = folders.classic()?;
        dir.write(
            "safe_mode.ini",
            safe_settings(start.safe_mode, choice.game).as_bytes(),
        )?;
        prepared
            .args
            .extend(["-ini".into(), dir.disk_path("safe_mode.ini")?.into_os_string()]);
        prepared.variables.push(("EU07_SAFE_MODE", "1".into()));
    }
    // it then leaves telling of errors to us
    prepared.variables.push((
        "EU07_LAUNCHER",
        concat!("ruszyna/", env!("CARGO_PKG_VERSION")).into(),
    ));
    Ok(prepared)
}
