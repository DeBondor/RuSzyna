// SPDX-License-Identifier: MPL-2.0
//! Server configuration: TOML file generated with comments on first start, plus command-line overrides.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Parser, ValueEnum};
use rsz_net::net::Reach;
use rsz_net::roles::Role;
use rsz_sim::load::Wish;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::{Difficulty, Rules};
use rsz_weather::{Choice, Date, Kind};
use serde::{Deserialize, Serialize};

/// Largest configuration file accepted from disk \[bytes\].
const MOST_CONFIG_BYTES: usize = 512 * 1024;
/// Default localhost control port.
pub const DEFAULT_CONTROL_PORT: u16 = 48_630;

/// What happens to a train whose human driver leaves or disconnects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum DriverLeavePolicy {
    /// Bring the train to a stand and leave it braked.
    #[default]
    Brake,
    /// Hand the train over to the computer driver.
    Ai,
    /// Remove the train from the scenery.
    Remove,
    /// Respect what the player chose on a clean leave; brake if disconnected.
    PlayerChoice,
}

/// How the server handles a scheduled daily restart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum RestartMode {
    /// Save, close cleanly, and exit with status 0 so systemd or a supervisor restarts the process.
    #[default]
    Exit,
    /// Reload the scenery fresh in the same process.
    Reload,
}

/// Difficulty setting in configuration and CLI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum ConfigDifficulty {
    /// Engines need no wire, nothing breaks or derails, rails are always dry.
    Easy,
    /// MaSzyna defaults.
    #[default]
    Usual,
    /// Physical couplers, collisions, derailments, icy wires, slippery rails.
    Real,
}

impl From<ConfigDifficulty> for Difficulty {
    fn from(value: ConfigDifficulty) -> Self {
        match value {
            ConfigDifficulty::Easy => Self::Easy,
            ConfigDifficulty::Usual => Self::Usual,
            ConfigDifficulty::Real => Self::Real,
        }
    }
}

/// Role setting in configuration and CLI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum ConfigRole {
    /// Walks and rides.
    Passenger,
    /// Drives a train.
    #[default]
    Driver,
    /// Couples wagons and throws switches.
    Shunter,
    /// Works doors and dispatches trains.
    Conductor,
    /// Controls signals and events.
    Dispatcher,
    /// Full moderation and session control.
    Moderator,
}

impl From<ConfigRole> for Role {
    fn from(value: ConfigRole) -> Self {
        match value {
            ConfigRole::Passenger => Self::Passenger,
            ConfigRole::Driver => Self::Driver,
            ConfigRole::Shunter => Self::Shunter,
            ConfigRole::Conductor => Self::Conductor,
            ConfigRole::Dispatcher => Self::Dispatcher,
            ConfigRole::Moderator => Self::Moderator,
        }
    }
}

impl ConfigRole {
    /// Parses a role name in any case.
    pub fn parse_name(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "passenger" => Some(Self::Passenger),
            "driver" => Some(Self::Driver),
            "shunter" => Some(Self::Shunter),
            "conductor" => Some(Self::Conductor),
            "dispatcher" => Some(Self::Dispatcher),
            "moderator" | "mod" | "admin" => Some(Self::Moderator),
            _ => None,
        }
    }
}

/// Network reach in configuration and CLI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum ConfigReach {
    /// Only 127.0.0.1: nothing leaves this computer.
    Localhost,
    /// Local network and direct addresses, no relay or public directory.
    Local,
    /// Internet over iroh with hole punching, relays, and session codes.
    #[default]
    Internet,
}

impl From<ConfigReach> for Reach {
    fn from(value: ConfigReach) -> Self {
        match value {
            ConfigReach::Localhost => Self::Localhost,
            ConfigReach::Local => Self::Local,
            ConfigReach::Internet => Self::Internet,
        }
    }
}

/// Command-line arguments for `rsz-server`.
#[derive(Clone, Debug, Parser)]
#[command(name = "rsz-server", about = "RuSzyna dedicated server (headless)")]
pub struct Cli {
    /// Path to the TOML configuration file (created with defaults and comments if absent).
    #[arg(short = 'c', long, default_value = "server.toml")]
    pub config: PathBuf,
    /// Write a commented default configuration file to `--config` and exit.
    #[arg(long)]
    pub write_config: bool,
    /// Scenery file under `scenery/` (for example `testowo_spacer.scn`).
    #[arg(short = 's', long)]
    pub scenery: Option<String>,
    /// Extra vehicle set / trainset files to spawn at startup (repeatable).
    #[arg(short = 'v', long = "vehicle-set")]
    pub vehicle_set: Vec<PathBuf>,
    /// Content folders (first is the base installation, subsequent ones are add-ons; repeatable).
    #[arg(long = "content")]
    pub content_dirs: Vec<PathBuf>,
    /// Server display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Session password (pass empty string to clear).
    #[arg(long)]
    pub password: Option<String>,
    /// Default role for newly joining players.
    #[arg(long)]
    pub role: Option<ConfigRole>,
    /// Maximum number of players (2..=64).
    #[arg(long)]
    pub max_players: Option<usize>,
    /// Difficulty preset.
    #[arg(long)]
    pub difficulty: Option<ConfigDifficulty>,
    /// What happens to a train when its driver leaves or disconnects.
    #[arg(long)]
    pub on_driver_leave: Option<DriverLeavePolicy>,
    /// Autosave interval in seconds (0 disables periodic autosave).
    #[arg(long)]
    pub autosave_interval: Option<u64>,
    /// Directory where autosaves and crash markers are stored.
    #[arg(long)]
    pub autosave_dir: Option<PathBuf>,
    /// Daily UTC restart times in `HH:MM` format (repeatable).
    #[arg(long = "restart-time")]
    pub restart_times: Vec<String>,
    /// Network reach.
    #[arg(long)]
    pub reach: Option<ConfigReach>,
    /// UDP port for iroh (0 = automatic).
    #[arg(long)]
    pub port: Option<u16>,
    /// Advertise on the local network (LAN discovery).
    #[arg(long)]
    pub findable: Option<bool>,
    /// Allow train-to-train collisions between players.
    #[arg(long)]
    pub collisions: Option<bool>,
    /// Localhost-only TCP control port (0 = OS-assigned).
    #[arg(long)]
    pub control_port: Option<u16>,
    /// Authentication token for the localhost control port.
    #[arg(long)]
    pub control_token: Option<String>,
    /// Disable the localhost control port.
    #[arg(long)]
    pub no_control: bool,
    /// Directory for rotating log files.
    #[arg(long)]
    pub log_dir: Option<PathBuf>,
    /// Log verbosity filter (`error`, `warn`, `info`, `debug`, `trace`).
    #[arg(long)]
    pub log_level: Option<String>,
    /// Include player network addresses in logs (off by default for privacy).
    #[arg(long)]
    pub log_player_addresses: bool,
    /// Restore simulation from a specific save file at startup.
    #[arg(long)]
    pub load: Option<PathBuf>,
    /// Disable reading interactive commands from stdin.
    #[arg(long)]
    pub no_console: bool,
    /// Random seed for the scenery.
    #[arg(long)]
    pub seed: Option<u64>,
    /// Physics worker thread count.
    #[arg(long)]
    pub threads: Option<usize>,
}

/// General server and scenery settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerSection {
    /// Display name of the server.
    pub name: String,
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
}

impl Default for ServerSection {
    fn default() -> Self {
        Self {
            name: "RuSzyna Dedicated Server".into(),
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
        }
    }
}

/// Multiplayer session, limits, and moderation settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionSection {
    /// Optional password required to join.
    pub password: Option<String>,
    /// Default role for new players.
    pub default_role: ConfigRole,
    /// Whether the server must manually approve every join request.
    pub ask_to_join: bool,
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
            max_players: 32,
            max_crew: 2,
            collisions: false,
            kept_for_seconds: 60.0,
            player_rate_kbps: 40.0,
            upload_rate_kbps: 512.0,
            state_rate_kbps: 1536.0,
            reach: ConfigReach::Internet,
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
#[serde(default)]
pub struct RolesSection {
    /// Map from 64-character hex public key to role.
    pub by_key: BTreeMap<String, ConfigRole>,
}

/// Autosave and crash-recovery settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutosaveSection {
    /// Enable periodic autosaves.
    pub enabled: bool,
    /// Seconds between autosaves (0 disables periodic saving).
    pub interval_seconds: u64,
    /// Directory where autosaves and crash-recovery marker are written.
    pub dir: PathBuf,
    /// Number of rotating autosaves to keep.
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
#[serde(default)]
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
#[serde(default)]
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
#[serde(default)]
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
#[serde(default)]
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

    /// Applies command-line overrides on top of the loaded file configuration.
    pub fn apply_cli(&mut self, cli: &Cli) {
        if let Some(scenery) = &cli.scenery {
            self.server.scenery.clone_from(scenery);
        }
        if !cli.vehicle_set.is_empty() {
            self.server.vehicle_set.clone_from(&cli.vehicle_set);
        }
        if !cli.content_dirs.is_empty() {
            self.server.content_dirs.clone_from(&cli.content_dirs);
        }
        if let Some(name) = &cli.name {
            self.server.name.clone_from(name);
        }
        if let Some(password) = &cli.password {
            self.session.password = (!password.is_empty()).then(|| password.clone());
        }
        if let Some(role) = cli.role {
            self.session.default_role = role;
        }
        if let Some(max_players) = cli.max_players {
            self.session.max_players = max_players;
        }
        if let Some(difficulty) = cli.difficulty {
            self.server.difficulty = difficulty;
        }
        if let Some(policy) = cli.on_driver_leave {
            self.session.on_driver_leave = policy;
        }
        if let Some(interval) = cli.autosave_interval {
            self.autosave.interval_seconds = interval;
            self.autosave.enabled = interval > 0;
        }
        if let Some(dir) = &cli.autosave_dir {
            self.autosave.dir.clone_from(dir);
        }
        if !cli.restart_times.is_empty() {
            self.restart.times.clone_from(&cli.restart_times);
        }
        if let Some(reach) = cli.reach {
            self.session.reach = reach;
        }
        if let Some(port) = cli.port {
            self.session.port = (port != 0).then_some(port);
        }
        if let Some(findable) = cli.findable {
            self.session.findable = findable;
        }
        if let Some(collisions) = cli.collisions {
            self.session.collisions = collisions;
        }
        if let Some(port) = cli.control_port {
            self.control.port = port;
        }
        if let Some(token) = &cli.control_token {
            self.control.token = Some(token.clone());
        }
        if cli.no_control {
            self.control.enabled = false;
        }
        if let Some(dir) = &cli.log_dir {
            self.logging.dir = Some(dir.clone());
        }
        if let Some(level) = &cli.log_level {
            self.logging.level.clone_from(level);
        }
        if cli.log_player_addresses {
            self.logging.player_addresses = true;
        }
        if let Some(seed) = cli.seed {
            self.server.seed = seed;
        }
        if let Some(threads) = cli.threads {
            self.server.threads = Some(threads);
        }
    }

    /// Validates all fields and numeric bounds.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.server.scenery.trim().is_empty() {
            return Err(ConfigError::Invalid("server.scenery must not be empty".into()));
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
                return Err(ConfigError::Invalid(format!("{name} must be a positive finite number")));
            }
        }
        if let Some(time) = &self.server.time {
            parse_hm(time).ok_or_else(|| {
                ConfigError::Invalid(format!("server.time '{time}' must be HH:MM (00:00..23:59)"))
            })?;
        }
        if let Some(date) = &self.server.date {
            parse_date(date).ok_or_else(|| {
                ConfigError::Invalid(format!("server.date '{date}' must be YYYY-MM-DD"))
            })?;
        }
        if let Some(temp) = self.server.temperature
            && (!temp.is_finite() || !(-90.0..=60.0).contains(&temp))
        {
            return Err(ConfigError::Invalid(
                "server.temperature must be between -90 and 60 C".into(),
            ));
        }
        for time in &self.restart.times {
            parse_hm(time).ok_or_else(|| {
                ConfigError::Invalid(format!("restart.times entry '{time}' must be HH:MM"))
            })?;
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
            Some(text) => Some(parse_hm(text).ok_or_else(|| {
                ConfigError::Invalid(format!("invalid server.time '{text}'"))
            })?),
            None => None,
        };
        let date = match &self.server.date {
            Some(text) => Some(parse_date(text).ok_or_else(|| {
                ConfigError::Invalid(format!("invalid server.date '{text}'"))
            })?),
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

/// Parses `HH:MM` into `(hour, minute)`.
pub fn parse_hm(text: &str) -> Option<(u8, u8)> {
    let (h, m) = text.trim().split_once(':')?;
    let hour: u8 = h.parse().ok()?;
    let minute: u8 = m.parse().ok()?;
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// Parses `HH:MM` or `HH:MM:SS` into seconds since midnight.
pub fn parse_hms_seconds(text: &str) -> Option<f64> {
    let mut parts = text.trim().split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = parts.next()?.parse().ok()?;
    let second: f64 = match parts.next() {
        Some(sec) => sec.parse().ok()?,
        None => 0.0,
    };
    if parts.next().is_some() || hour >= 24 || minute >= 60 || !second.is_finite() || !(0.0..60.0).contains(&second) {
        return None;
    }
    Some(f64::from(hour * 3600 + minute * 60) + second)
}

/// Parses `YYYY-MM-DD` into a validated [`Date`].
pub fn parse_date(text: &str) -> Option<Date> {
    let mut parts = text.trim().split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Date::new(year, month, day)
}

/// Interprets a weather configuration string into a [`Choice`].
pub fn parse_weather_choice(text: &str) -> Choice {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("scenery") || trimmed.is_empty() {
        Choice::Scenery
    } else if trimmed.eq_ignore_ascii_case("climate") || trimmed.eq_ignore_ascii_case("random") {
        Choice::Climate
    } else if let Some(kind) = Kind::from_name(trimmed) {
        Choice::Preset(Some(kind))
    } else {
        Choice::Manual(trimmed.split_whitespace().map(str::to_owned).collect())
    }
}

/// Parses a 64-character hex string into a 32-byte key.
pub fn parse_hex_key(text: &str) -> Option<[u8; 32]> {
    let trimmed = text.trim();
    if trimmed.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (slot, chunk) in out.iter_mut().zip(trimmed.as_bytes().chunks_exact(2)) {
        let hi = hex_nibble(chunk[0])?;
        let lo = hex_nibble(chunk[1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

/// Encodes 32 bytes as lowercase hex.
pub fn encode_hex_key(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Default TOML configuration file with comments explaining every setting.
pub const DEFAULT_CONFIG_TOML: &str = r#"# RuSzyna Dedicated Server configuration
# Generated automatically on first start. Edit the values below and restart the server.
# Command-line flags override any matching value in this file (run `rsz-server --help`).

[server]
# Display name of this server shown in logs and status output.
name = "RuSzyna Dedicated Server"
# Scenery file inside `scenery/` of the content folders.
scenery = "testowo_spacer.scn"
# Optional extra trainset / vehicle set files (scenery syntax) spawned right after loading.
vehicle_set = []
# Content folders in layer order: first is the MaSzyna installation (or testowo),
# any further folders are layered on top as add-ons.
content_dirs = ["content/testowo"]
# Seed for deterministic weather, events and computer drivers.
seed = 1
# Difficulty preset: "easy", "usual", or "real".
difficulty = "usual"
# Physics worker threads (4 is typically fastest on multi-core servers).
threads = 4
# Optional overrides for start time ("HH:MM"), date ("YYYY-MM-DD"), weather
# ("scenery", "climate", preset such as "fair"/"storm"/"blizzard", or METAR text),
# and temperature (degrees Celsius). Uncomment to override the scenery defaults:
# time = "10:30"
# date = "2026-06-21"
# weather = "fair"
# temperature = 18.0

[session]
# Optional password required to join. Leave commented out for an open server.
# password = "secret"
# Default role for newly joining players:
# "passenger", "driver", "shunter", "conductor", "dispatcher", "moderator".
default_role = "driver"
# Ask for manual approval before letting a new player join.
ask_to_join = false
# Maximum simultaneous players (2..=64).
max_players = 32
# Maximum players allowed in a single cab at once.
max_crew = 2
# Train-to-train collisions between players (false is recommended on public servers).
collisions = false
# Seconds to keep a disconnected player's seat and slot before removing them.
kept_for_seconds = 60.0
# Bandwidth limits (KiB/s): per player motion, total motion upload, total world-state transfer.
player_rate_kbps = 40.0
upload_rate_kbps = 512.0
state_rate_kbps = 1536.0
# Network reach: "internet" (iroh relays + code), "local" (LAN/direct), "localhost" (127.0.0.1 only).
reach = "internet"
# Optional fixed UDP port for iroh (comment out to pick any free port).
# port = 48625
# Advertise on the local network (LAN discovery).
findable = false
# Optional custom session-code directory URL.
# directory = "https://example.invalid/pkarr"
# What happens to a train when its driver leaves or disconnects:
# "brake" (bring to a stop), "ai" (hand to computer driver),
# "remove" (remove the train), or "player_choice" (honour clean leave, brake on disconnect).
on_driver_leave = "brake"
# Path to the server's 32-byte secret key (created once so the session code stays stable).
key_file = "data/server.key"
# Path to the persistent ban list.
bans_file = "data/bans.toml"

[roles]
# Assign fixed roles to trusted players by their 64-character hex public key:
# [roles.by_key]
# "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" = "moderator"

[autosave]
# Periodically save the full simulation state on a background thread without stalling ticks.
enabled = true
interval_seconds = 300
dir = "data/saves"
# Number of rotating autosave files to keep.
keep = 5
# Automatically restore the newest valid autosave if the previous run ended uncleanly.
restore_after_crash = true

[restart]
# Optional daily restart times in "HH:MM" (uses utc_offset_minutes below; empty disables).
# Example: times = ["04:00"]
times = []
# Offset from UTC in minutes (0 = UTC, 60 = CET, 120 = CEST).
utc_offset_minutes = 0
# Chat warnings sent before a scheduled restart (seconds).
warning_seconds = [300, 60, 10]
# "exit" closes cleanly with status 0 (recommended with systemd Restart=always);
# "reload" resets the scenery in-process.
mode = "exit"

[control]
# Localhost-only TCP control port (always bound strictly to 127.0.0.1).
enabled = true
port = 48630
# Explicit authentication token. When commented out, a random 64-char token is generated
# on first start and written to token_file.
# token = "replace-with-a-long-random-token"
token_file = "data/control.token"

[logging]
# Directory for rotating server log files.
dir = "data/logs"
# Log level: "error", "warn", "info", "debug", or "trace".
level = "info"
# Rotate server.log once it reaches this size in bytes (default: 10 MiB).
max_bytes = 10485760
# Number of rotated log files to keep.
max_files = 7
# Privacy: never log player IP/network addresses unless explicitly enabled here.
player_addresses = false
"#;

/// Writes the commented default configuration file to `path`, creating parent folders as needed.
pub fn write_default_toml(path: &Path) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(path, DEFAULT_CONFIG_TOML).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn default_toml_parses_and_validates() {
        let parsed = ServerConfig::from_toml(DEFAULT_CONFIG_TOML).expect("default TOML is valid");
        assert_eq!(parsed, ServerConfig::default());
        assert!(!parsed.session.collisions);
        assert!(!parsed.logging.player_addresses);
        assert!(parsed.control.enabled);
    }

    #[test]
    fn first_start_creates_commented_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/server.toml");
        let (cfg, created) = ServerConfig::load_or_create(&path).unwrap();
        assert!(created);
        assert_eq!(cfg, ServerConfig::default());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# RuSzyna Dedicated Server configuration"));
        let (again, created_again) = ServerConfig::load_or_create(&path).unwrap();
        assert!(!created_again);
        assert_eq!(again, cfg);
    }

    #[test]
    fn hex_key_roundtrip_and_rejects_bad_input() {
        let raw = [0xab_u8; 32];
        let encoded = encode_hex_key(&raw);
        assert_eq!(encoded.len(), 64);
        assert_eq!(parse_hex_key(&encoded), Some(raw));
        assert_eq!(parse_hex_key(&encoded.to_uppercase()), Some(raw));
        assert_eq!(parse_hex_key("deadbeef"), None);
        assert_eq!(parse_hex_key(&"g".repeat(64)), None);
    }

    #[test]
    fn time_and_date_parsers_validate_ranges() {
        assert_eq!(parse_hm("04:30"), Some((4, 30)));
        assert_eq!(parse_hm("24:00"), None);
        assert_eq!(parse_hm("12:60"), None);
        assert_eq!(parse_hms_seconds("01:02:03.5"), Some(3723.5));
        assert_eq!(parse_date("2026-06-21"), Date::new(2026, 6, 21));
        assert_eq!(parse_date("2026-02-30"), None);
    }

    proptest! {
        #[test]
        fn garbage_toml_never_panics(input in ".*") {
            let _ = ServerConfig::from_toml(&input);
            let _ = parse_hm(&input);
            let _ = parse_hms_seconds(&input);
            let _ = parse_date(&input);
            let _ = parse_hex_key(&input);
            let _ = parse_weather_choice(&input);
        }
    }
}
