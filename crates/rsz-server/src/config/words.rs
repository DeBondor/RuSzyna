// SPDX-License-Identifier: MPL-2.0
//! The words of the configuration: what may be chosen from a list.

use clap::ValueEnum;
use rsz_net::net::Reach;
use rsz_net::roles::Role;
use rsz_sim::Difficulty;
use serde::{Deserialize, Serialize};

/// What happens to a train whose human driver leaves or disconnects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum DriverLeavePolicy {
    /// Bring the train to a stand and leave it braked.
    #[default]
    Brake,
    /// Hand the train over to the computer driver.
    Ai,
    /// Remove the train, once nobody has been in it for as long as a lost player's place is kept.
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
    #[default]
    Local,
    /// Internet over iroh with hole punching, relays, and session codes.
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

/// In which language the server speaks to the players in the chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// English.
    En,
    /// Polish.
    Pl,
    /// Both, one after the other.
    #[default]
    Both,
}
