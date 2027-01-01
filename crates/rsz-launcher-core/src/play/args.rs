// SPDX-License-Identifier: MPL-2.0
//! The command line of the game. The launcher writes it and the game reads it, both from this one description.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use clap::{Args, ValueEnum};
use serde::{Deserialize, Serialize};

use crate::date::Date;
use crate::run::SafeMode;

/// The variable of the environment the password of a session is given in. On the command line every program could read it.
pub const PASSWORD_VARIABLE: &str = "RUSZYNA_PASSWORD";

/// An hour and a minute of a day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ClockTime {
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
}

impl FromStr for ClockTime {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let read = || {
            let (hour, minute) = text.trim().split_once(':')?;
            let number = |part: &str| {
                part.parse()
                    .ok()
                    .filter(|_| part.len() <= 2 && !part.starts_with('+'))
            };
            Some((number(hour)?, number(minute)?))
        };
        match read() {
            Some((hour, minute)) if hour < 24 && minute < 60 => Ok(Self { hour, minute }),
            _ => Err(format!("expected a time as 14:05, found `{text}`")),
        }
    }
}

impl TryFrom<String> for ClockTime {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<ClockTime> for String {
    fn from(time: ClockTime) -> Self {
        time.to_string()
    }
}

impl fmt::Display for ClockTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

/// Which weather there is. Without one it is that of the scenery. The words are those of `rsz-weather`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum Weather {
    /// Drawn from the climate of the place and the month.
    Climate,
    /// The one of now at the place, from the reports of airports. Asks a service on the internet.
    Live,
    /// Any of those below, as often as each comes.
    Random,
    /// An average day of the month.
    Typical,
    /// Little cloud.
    Fair,
    /// A low grey sky, dry.
    Overcast,
    /// Steady rain or snow.
    Precipitation,
    /// Passing showers.
    Showers,
    /// A thunderstorm.
    Storm,
    /// Fog.
    Fog,
    /// Clear and very cold.
    Frost,
    /// Mild air over lying snow.
    Thaw,
    /// Heavy snow in a strong wind.
    Blizzard,
    /// A very strong wind.
    Gale,
    /// A hot spell.
    Heat,
}

/// Who can get into a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum Reach {
    /// Only games on this computer.
    Localhost,
    /// The local network, and whoever has the link.
    Local,
    /// Everybody who has the code.
    #[default]
    Internet,
}

/// What a player wants to be in a session. The host decides whether they are; whoever keeps order is chosen by the host alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum Role {
    /// Walks and rides.
    Passenger,
    /// Drives a train of their own.
    #[default]
    Driver,
    /// Couples wagons and works switches by hand.
    Shunter,
    /// Doors, departures, tickets.
    Conductor,
    /// Signals and routes.
    Dispatcher,
}

impl Role {
    /// All of them, in the order they are shown.
    pub const ALL: [Self; 5] = [
        Self::Driver,
        Self::Dispatcher,
        Self::Conductor,
        Self::Shunter,
        Self::Passenger,
    ];
}

impl From<Role> for rsz_net::roles::Role {
    fn from(role: Role) -> Self {
        match role {
            Role::Passenger => Self::Passenger,
            Role::Driver => Self::Driver,
            Role::Shunter => Self::Shunter,
            Role::Conductor => Self::Conductor,
            Role::Dispatcher => Self::Dispatcher,
        }
    }
}

/// The number a word stands for, or the number it is. The same one as in the original, so that two who play them can agree on a word.
pub fn seed_of(word: &str) -> u64 {
    word.parse().unwrap_or_else(|_| {
        let add = |hash: u32, letter: u8| hash.wrapping_mul(31).wrapping_add(letter.into());
        word.bytes().fold(0_u32, add).into()
    })
}

/// What the game is started with. `rsz-app` takes it into its own command line with `#[command(flatten)]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Args)]
#[serde(default)]
pub struct GameArgs {
    /// The folder of MaSzyna, whose sceneries and vehicles are used
    #[arg(long, value_name = "FOLDER")]
    pub game: Option<PathBuf>,
    /// The scenery, as td.scn
    #[arg(long, value_name = "FILE")]
    pub scenery: Option<String>,
    /// A folder laid over the game and the add-ons, with a scenery the launcher has changed
    #[arg(long, value_name = "FOLDER")]
    pub overlay: Option<PathBuf>,
    /// The vehicle to begin in. Without it, the first one somebody drives
    #[arg(long, value_name = "NAME")]
    pub vehicle: Option<String>,
    /// Begin beside the track and not in a vehicle
    #[arg(long, conflicts_with = "vehicle")]
    pub on_foot: bool,
    /// The name the others see
    #[arg(long, value_name = "NAME")]
    pub player: Option<String>,
    /// The time to begin at, as 14:05. Without it, the one of the scenery
    #[arg(long, value_name = "HH:MM")]
    pub time: Option<ClockTime>,
    /// The day, as 2026-12-22. Without it, the one of the scenery, or today
    #[arg(long, value_name = "DAY")]
    pub date: Option<Date>,
    /// The weather. Without it, the one of the scenery
    #[arg(long, value_enum)]
    pub weather: Option<Weather>,
    /// The temperature, degrees Celsius
    #[arg(long, value_name = "DEGREES", allow_negative_numbers = true)]
    pub temperature: Option<f64>,
    /// What all chance follows from, so that a drive can be repeated: a number, or a word which stands for one
    #[arg(long, value_name = "NUMBER", value_parser = |word: &str| Ok::<_, std::convert::Infallible>(seed_of(word)))]
    pub seed: Option<u64>,
    /// An eu07.ini whose settings hold for this run alone, over those of the player. May be given several times
    #[arg(long, value_name = "FILE")]
    pub ini: Vec<PathBuf>,
    /// Let others in
    #[arg(long, conflicts_with = "join")]
    pub host: bool,
    /// The most players, oneself among them
    #[arg(long, value_name = "NUMBER", requires = "host")]
    pub players: Option<u32>,
    /// Who can get in
    #[arg(long, value_enum, requires = "host")]
    pub reach: Option<Reach>,
    /// The UDP port others come in by. Without it, any free one
    #[arg(long, value_name = "NUMBER", requires = "host")]
    pub port: Option<u16>,
    /// Ask before letting somebody in
    #[arg(long, requires = "host")]
    pub ask: bool,
    /// Go to the session of somebody else, by its code or its ruszyna:// link
    #[arg(long, value_name = "CODE")]
    pub join: Option<String>,
    /// What to be in the session, as far as the host allows it
    #[arg(long, value_enum)]
    pub role: Option<Role>,
    /// Go on with a saved drive, by the name of its folder. The rest of the line only says what is to be other than it was
    #[arg(long = "continue", value_name = "DRIVE", conflicts_with = "join")]
    pub saved: Option<String>,
    /// Leave out what may keep the game from starting: low, lowest or without_addons
    #[arg(long, value_name = "LEVEL")]
    pub safe_mode: Option<SafeMode>,
    /// Keep all files of the player in this folder
    #[arg(long, value_name = "FOLDER")]
    pub home: Option<PathBuf>,
}

impl GameArgs {
    /// The command line, without the name of the program.
    pub fn to_args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        // with a sign of equality, so that a value beginning with a dash is no option
        let mut add = |name: &str, value: Option<OsString>| {
            if let Some(value) = value {
                let mut arg = OsString::from(format!("--{name}="));
                arg.push(value);
                args.push(arg);
            }
        };
        let text = |value: &Option<String>| value.clone().map(OsString::from);
        let path = |value: &Option<PathBuf>| value.clone().map(PathBuf::into_os_string);
        let word = |value: Option<clap::builder::PossibleValue>| value.map(|value| value.get_name().into());
        add("game", path(&self.game));
        add("scenery", text(&self.scenery));
        add("overlay", path(&self.overlay));
        add("vehicle", text(&self.vehicle));
        add("player", text(&self.player));
        add("time", self.time.map(|time| time.to_string().into()));
        add("date", self.date.map(|date| date.to_string().into()));
        add(
            "weather",
            word(self.weather.and_then(|weather| weather.to_possible_value())),
        );
        add(
            "temperature",
            self.temperature.map(|degrees| degrees.to_string().into()),
        );
        add("seed", self.seed.map(|seed| seed.to_string().into()));
        add("players", self.players.map(|players| players.to_string().into()));
        add(
            "reach",
            word(self.reach.and_then(|reach| reach.to_possible_value())),
        );
        add("port", self.port.map(|port| port.to_string().into()));
        add("join", text(&self.join));
        add("role", word(self.role.and_then(|role| role.to_possible_value())));
        add("continue", text(&self.saved));
        add("safe-mode", self.safe_mode.map(|level| level.word().into()));
        add("home", path(&self.home));
        for file in &self.ini {
            add("ini", Some(file.clone().into_os_string()));
        }
        for (name, given) in [
            ("--on-foot", self.on_foot),
            ("--host", self.host),
            ("--ask", self.ask),
        ] {
            if given {
                args.push(name.into());
            }
        }
        args
    }
}
