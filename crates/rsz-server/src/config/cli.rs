// SPDX-License-Identifier: MPL-2.0
//! What is given on the command line. It counts over the file.

use std::path::PathBuf;

use clap::Parser;

use super::{ConfigDifficulty, ConfigError, ConfigReach, ConfigRole, DriverLeavePolicy, ServerConfig};

/// Command-line arguments for `rsz-server`.
#[derive(Clone, Debug, Parser)]
#[command(name = "rsz-server", about = "RuSzyna dedicated server (headless)")]
pub struct Cli {
    /// Path to the TOML configuration file (created with defaults and comments if absent). Relative folders in it are looked for
    /// where the server is started.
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
    /// Session password, empty for none. Others on this computer can see a command line: the file is a better place for it.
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
    /// Authentication token for the localhost control port. As with the password, the file is a better place for it.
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
    /// Go on from a saved state: a file, or `latest` for the newest autosave.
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
    /// Any other value of the file, as `session.max_crew=3` (repeatable). It counts over all the rest.
    #[arg(long = "set", value_name = "SECTION.KEY=VALUE")]
    pub set: Vec<String>,
}

impl ServerConfig {
    /// Applies command-line overrides on top of the loaded file configuration.
    pub fn apply_cli(&mut self, cli: &Cli) -> Result<(), ConfigError> {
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
        self.set(&cli.set)
    }

    /// Sets values by their names in the file: `session.max_crew=3`. What isn't a value of TOML by itself is taken as a text.
    pub fn set(&mut self, assignments: &[String]) -> Result<(), ConfigError> {
        if assignments.is_empty() {
            return Ok(());
        }
        let invalid =
            |text: &str, why: &dyn std::fmt::Display| ConfigError::Invalid(format!("--set {text}: {why}"));
        let mut all = toml::Table::try_from(&*self).map_err(|error| invalid("", &error))?;
        for text in assignments {
            let (path, value) = text
                .split_once('=')
                .ok_or_else(|| invalid(text, &"expected section.key=value"))?;
            let (section, key) = path
                .trim()
                .split_once('.')
                .ok_or_else(|| invalid(text, &"expected section.key=value"))?;
            let value = value.trim();
            let value = toml::from_str::<toml::Table>(&format!("value = {value}"))
                .ok()
                .and_then(|mut table| table.remove("value"))
                .unwrap_or_else(|| toml::Value::String(value.to_owned()));
            all.get_mut(section)
                .and_then(toml::Value::as_table_mut)
                .ok_or_else(|| invalid(text, &"there is no such section"))?
                .insert(key.to_owned(), value);
        }
        *self = all
            .try_into()
            .map_err(|error| invalid(&assignments.join(" "), &error))?;
        Ok(())
    }
}
