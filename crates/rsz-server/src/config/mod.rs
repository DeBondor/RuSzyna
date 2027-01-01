// SPDX-License-Identifier: MPL-2.0
//! The configuration: one TOML file with comments, made on the first start, and the command line over it.

mod cli;
mod read;
mod template;
#[cfg(test)]
mod tests;
mod words;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use rsz_net::roles::Role;
use rsz_sim::Rules;
use rsz_sim::load::Wish;
use rsz_sim::load::ground::GroundDetail;
use rsz_weather::Date;
use serde::{Deserialize, Serialize};

pub use cli::Cli;
pub use read::{
    encode_hex_key, parse_date, parse_hex_key, parse_hm, parse_hms_seconds, parse_weather_choice,
};
pub use template::{DEFAULT_CONFIG_TOML, write_default_toml};
pub use words::{ConfigDifficulty, ConfigReach, ConfigRole, DriverLeavePolicy, Language, RestartMode};

/// Largest configuration file accepted from disk \[bytes\].
const MOST_CONFIG_BYTES: usize = 512 * 1024;
/// Default localhost control port.
pub const DEFAULT_CONTROL_PORT: u16 = 48_630;
/// A token of the control port which is written by hand is at least this long: whoever has it may do everything.
pub const SHORTEST_TOKEN: usize = 16;

/// General server and scenery settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerSection {
    /// Its name: players are greeted with it as they come in.
    pub name: String,
    /// In which language it speaks to them.
    pub language: Language,
    /// Scenery file name under `scenery/`.
    pub scenery: String,
    /// Optional trainset/vehicle set files spawned after the scenery loads.
    pub vehicle_set: Vec<PathBuf>,
    /// Content folders: first is the base MaSzyna/content folder, any further entries are add-ons.
    pub content_dirs: Vec<PathBuf>,
    /// Seed for deterministic weather, drivers and events.
    pub seed: u64,
    /// Difficulty preset.
    pub difficulty: ConfigDifficulty,
    /// Worker threads for vehicle physics (`None` uses default 4).
    pub threads: Option<usize>,
    /// Optional start time override (`HH:MM`).
    pub time: Option<String>,
    /// Optional date override (`YYYY-MM-DD`).
    pub date: Option<String>,
    /// Optional weather override (`scenery`, `climate`, preset name, or METAR/weather text).
    pub weather: Option<String>,
    /// Optional initial air temperature in degrees Celsius.
    pub temperature: Option<f32>,
    /// Keep the logic of the scenery ready only near trains and players, and the rest packed in memory.
    pub regions: bool,
}

impl Default for ServerSection {
    fn default() -> Self {
        Self {
            name: "RuSzyna Dedicated Server".into(),
            language: Language::Both,
            scenery: "testowo_spacer.scn".into(),
            vehicle_set: Vec::new(),
            content_dirs: vec![PathBuf::from("content/testowo")],
            seed: 1,
            difficulty: ConfigDifficulty::Usual,
            threads: Some(4),
            time: None,
            date: None,
            weather: None,
            temperature: None,
            regions: false,
        }
    }
}

/// Multiplayer session, limits, and moderation settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SessionSection {
    /// Optional password required to join.
    pub password: Option<String>,
    /// Default role for new players.
    pub default_role: ConfigRole,
    /// Whether the server must manually approve every join request.
    pub ask_to_join: bool,
    /// Whether players need the same files as the server: the scenery with all it includes, and the definitions of its vehicles.
    pub same_files: bool,
    /// Maximum number of players (2..=64).
    pub max_players: usize,
    /// Maximum number of players in one cab.
    pub max_crew: usize,
    /// Train-to-train collisions between players (off by default on public servers).
    pub collisions: bool,
    /// Seconds to hold a disconnected player's slot and seat.
    pub kept_for_seconds: f64,
    /// Per-player motion bandwidth cap \[KiB/s\].
    pub player_rate_kbps: f64,
    /// Total server upload cap for motion snapshots \[KiB/s\].
    pub upload_rate_kbps: f64,
    /// Total upload cap for joining world state transfers \[KiB/s\].
    pub state_rate_kbps: f64,
    /// Network reach (`internet`, `local`, `localhost`).
    pub reach: ConfigReach,
    /// Optional fixed UDP port for iroh.
    pub port: Option<u16>,
    /// Advertise on the local network.
    pub findable: bool,
    /// Optional custom session-code directory URL.
    pub directory: Option<String>,
    /// What happens to a train when its driver leaves or disconnects.
    pub on_driver_leave: DriverLeavePolicy,
    /// File storing the 32-byte server identity key (keeps the session code stable).
    pub key_file: PathBuf,
    /// File storing persistent bans.
    pub bans_file: PathBuf,
}

impl Default for SessionSection {
    fn default() -> Self {
        Self {
            password: None,
            default_role: ConfigRole::Driver,
            ask_to_join: false,
            same_files: true,
            max_players: 32,
            max_crew: 2,
            collisions: false,
            kept_for_seconds: 60.0,
            player_rate_kbps: 40.0,
            upload_rate_kbps: 512.0,
            state_rate_kbps: 1536.0,
            reach: ConfigReach::Local,
            port: None,
            findable: false,
            directory: None,
            on_driver_leave: DriverLeavePolicy::Brake,
            key_file: PathBuf::from("data/server.key"),
            bans_file: PathBuf::from("data/bans.toml"),
        }
    }
}

/// Fixed role assignments by player public key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RolesSection {
    /// Map from 64-character hex public key to role.
    pub by_key: BTreeMap<String, ConfigRole>,
}

/// Autosave and crash-recovery settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AutosaveSection {
    /// Enable periodic autosaves.
    pub enabled: bool,
    /// Seconds between autosaves (0 disables periodic saving).
    pub interval_seconds: u64,
    /// Directory where autosaves and crash-recovery marker are written.
    pub dir: PathBuf,
    /// Number of rotating autosaves to keep, at least 1.
    pub keep: usize,
    /// Automatically restore the newest valid autosave after an unclean shutdown.
    pub restore_after_crash: bool,
}

impl Default for AutosaveSection {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_seconds: 300,
            dir: PathBuf::from("data/saves"),
            keep: 5,
            restore_after_crash: true,
        }
    }
}

/// Scheduled daily restart settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RestartSection {
    /// Daily restart times in `HH:MM` format.
    pub times: Vec<String>,
    /// Offset from UTC in minutes (for example `60` for CET, `120` for CEST, `0` for UTC).
    pub utc_offset_minutes: i32,
    /// Countdown announcements sent to players before restart \[s\].
    pub warning_seconds: Vec<u64>,
    /// Whether a scheduled restart exits cleanly (for systemd) or reloads in-process.
    pub mode: RestartMode,
}

impl Default for RestartSection {
    fn default() -> Self {
        Self {
            times: Vec::new(),
            utc_offset_minutes: 0,
            warning_seconds: vec![300, 60, 10],
            mode: RestartMode::Exit,
        }
    }
}

/// Localhost-only TCP control port settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ControlSection {
    /// Enable the localhost-only control port.
    pub enabled: bool,
    /// TCP port on `127.0.0.1` (0 lets the OS pick a free port).
    pub port: u16,
    /// Optional explicit token. When omitted, a random token is generated and saved to `token_file`.
    pub token: Option<String>,
    /// File storing the generated authentication token.
    pub token_file: PathBuf,
}

impl Default for ControlSection {
    fn default() -> Self {
        Self {
            enabled: true,
            port: DEFAULT_CONTROL_PORT,
            token: None,
            token_file: PathBuf::from("data/control.token"),
        }
    }
}

/// Rotating file logging and privacy settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoggingSection {
    /// Folder for rotating log files (`None` logs to stderr only).
    pub dir: Option<PathBuf>,
    /// Log level filter (`error`, `warn`, `info`, `debug`, `trace`).
    pub level: String,
    /// Maximum size of one log file before rotation \[bytes\].
    pub max_bytes: u64,
    /// Number of rotated log files to retain.
    pub max_files: usize,
    /// Whether player network addresses may appear in logs (false by default).
    pub player_addresses: bool,
}

impl Default for LoggingSection {
    fn default() -> Self {
        Self {
            dir: Some(PathBuf::from("data/logs")),
            level: "info".into(),
            max_bytes: 10 * 1024 * 1024,
            max_files: 7,
            player_addresses: false,
        }
    }
}

/// Full dedicated server configuration.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    /// General server and scenery settings.
    pub server: ServerSection,
    /// Multiplayer session settings.
    pub session: SessionSection,
    /// Fixed roles by public key.
    pub roles: RolesSection,
    /// Autosave and crash recovery settings.
    pub autosave: AutosaveSection,
    /// Scheduled restart settings.
    pub restart: RestartSection,
    /// Localhost-only control port settings.
    pub control: ControlSection,
    /// Rotating log settings.
    pub logging: LoggingSection,
}

/// Why a configuration could not be read or validated.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// I/O failure reading or writing the file.
    #[error("configuration I/O error at {path}: {source}")]
    Io {
        /// File path.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// File exceeded the safety size limit.
    #[error("configuration file {path} is too large ({bytes} bytes, max {MOST_CONFIG_BYTES})")]
    TooLarge {
        /// File path.
        path: PathBuf,
        /// Actual size.
        bytes: usize,
    },
    /// Invalid TOML syntax or types.
    #[error("invalid TOML configuration: {0}")]
    Toml(#[from] toml::de::Error),
    /// Semantically invalid configuration field.
    #[error("invalid configuration value: {0}")]
    Invalid(String),
}

impl ServerConfig {
    /// Parses a TOML string safely with size limits.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        if text.len() > MOST_CONFIG_BYTES {
            return Err(ConfigError::TooLarge {
                path: PathBuf::from("<memory>"),
                bytes: text.len(),
            });
        }
        let config: Self = toml::from_str(text)?;
        config.validate()?;
        Ok(config)
    }

    /// Loads configuration from `path`. If `path` does not exist, writes a commented default file
    /// and returns `(ServerConfig::default(), true)`.
    pub fn load_or_create(path: &Path) -> Result<(Self, bool), ConfigError> {
        if !path.exists() {
            write_default_toml(path)?;
            return Ok((Self::default(), true));
        }
        let metadata = fs::metadata(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if metadata.len() > MOST_CONFIG_BYTES as u64 {
            return Err(ConfigError::TooLarge {
                path: path.to_path_buf(),
                bytes: metadata.len() as usize,
            });
        }
        let text = fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Ok((Self::from_toml(&text)?, false))
    }

    /// Validates all fields and numeric bounds.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.server.scenery.trim().is_empty() {
            return Err(ConfigError::Invalid("server.scenery must not be empty".into()));
        }
        if self.session.password.as_deref().is_some_and(str::is_empty) {
            return Err(ConfigError::Invalid(
                "session.password must not be empty: leave it out for a session without one".into(),
            ));
        }
        if self.server.content_dirs.is_empty() {
            return Err(ConfigError::Invalid(
                "server.content_dirs must list at least one folder".into(),
            ));
        }
        if !(2..=rsz_net::message::MAX_PLAYERS).contains(&self.session.max_players) {
            return Err(ConfigError::Invalid(format!(
                "session.max_players must be between 2 and {}",
                rsz_net::message::MAX_PLAYERS
            )));
        }
        if self.session.max_crew == 0 || self.session.max_crew > 16 {
            return Err(ConfigError::Invalid(
                "session.max_crew must be between 1 and 16".into(),
            ));
        }
        for (name, value) in [
            ("session.kept_for_seconds", self.session.kept_for_seconds),
            ("session.player_rate_kbps", self.session.player_rate_kbps),
            ("session.upload_rate_kbps", self.session.upload_rate_kbps),
            ("session.state_rate_kbps", self.session.state_rate_kbps),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(ConfigError::Invalid(format!(
                    "{name} must be a positive finite number"
                )));
            }
        }
        if let Some(time) = &self.server.time {
            parse_hm(time).ok_or_else(|| {
                ConfigError::Invalid(format!("server.time '{time}' must be HH:MM (00:00..23:59)"))
            })?;
        }
        if let Some(date) = &self.server.date {
            parse_date(date)
                .ok_or_else(|| ConfigError::Invalid(format!("server.date '{date}' must be YYYY-MM-DD")))?;
        }
        if let Some(temp) = self.server.temperature
            && (!temp.is_finite() || !(-90.0..=60.0).contains(&temp))
        {
            return Err(ConfigError::Invalid(
                "server.temperature must be between -90 and 60 C".into(),
            ));
        }
        for time in &self.restart.times {
            parse_hm(time)
                .ok_or_else(|| ConfigError::Invalid(format!("restart.times entry '{time}' must be HH:MM")))?;
        }
        if !(-720..=840).contains(&self.restart.utc_offset_minutes) {
            return Err(ConfigError::Invalid(
                "restart.utc_offset_minutes must be between -720 and 840".into(),
            ));
        }
        for key in self.roles.by_key.keys() {
            if parse_hex_key(key).is_none() {
                return Err(ConfigError::Invalid(format!(
                    "roles.by_key entry '{key}' must be a 64-character hex public key"
                )));
            }
        }
        if self.autosave.keep == 0 {
            return Err(ConfigError::Invalid("autosave.keep must be at least 1".into()));
        }
        let token = self.control.token.as_deref().map(str::trim);
        if token.is_some_and(|token| token.len() < SHORTEST_TOKEN || token.contains(char::is_whitespace)) {
            return Err(ConfigError::Invalid(format!(
                "control.token must have at least {SHORTEST_TOKEN} characters and no spaces"
            )));
        }
        if self.logging.level.parse::<tracing::Level>().is_err() {
            return Err(ConfigError::Invalid(format!(
                "logging.level '{}' must be error, warn, info, debug or trace",
                self.logging.level
            )));
        }
        if self.logging.max_bytes < 1024 {
            return Err(ConfigError::Invalid(
                "logging.max_bytes must be at least 1024".into(),
            ));
        }
        Ok(())
    }

    /// Builds a [`Wish`] for `rsz-sim` from the server configuration.
    pub fn wish(&self) -> Result<Wish, ConfigError> {
        let time = match &self.server.time {
            Some(text) => Some(
                parse_hm(text)
                    .ok_or_else(|| ConfigError::Invalid(format!("invalid server.time '{text}'")))?,
            ),
            None => None,
        };
        let date = match &self.server.date {
            Some(text) => Some(
                parse_date(text)
                    .ok_or_else(|| ConfigError::Invalid(format!("invalid server.date '{text}'")))?,
            ),
            None => None,
        };
        let weather = self.server.weather.as_deref().map(parse_weather_choice);
        Ok(Wish {
            scenery: self.server.scenery.clone(),
            seed: self.server.seed,
            time,
            date,
            weather,
            temperature: self.server.temperature,
            ground: GroundDetail::Walk,
            // No rendering on a dedicated server: skip eager vehicle submodel mesh scanning.
            vehicle_models: false,
            now: Some(now()),
            regions: rsz_sim::regions::Settings {
                on: self.server.regions,
                ..Default::default()
            },
            ..Wish::default()
        })
    }

    /// Builds session [`Rules`] from the configured difficulty and thread count.
    pub fn rules(&self) -> Rules {
        let mut rules = Rules::of(self.server.difficulty.into()).for_session();
        if let Some(threads) = self.server.threads {
            rules.threads = Some(threads.max(1));
        }
        rules
    }

    /// Resolves configured fixed roles by player public key.
    pub fn role_map(&self) -> BTreeMap<[u8; 32], Role> {
        self.roles
            .by_key
            .iter()
            .filter_map(|(hex, role)| Some((parse_hex_key(hex)?, (*role).into())))
            .collect()
    }
}

/// The day and the seconds since midnight on the clock of this computer, for a scenery which plays today or now.
fn now() -> (Date, f64) {
    use chrono::{Datelike, Timelike};
    let now = chrono::Local::now();
    let date = Date {
        year: now.year(),
        month: now.month() as u8,
        day: now.day() as u8,
    };
    (date, f64::from(now.num_seconds_from_midnight()))
}
