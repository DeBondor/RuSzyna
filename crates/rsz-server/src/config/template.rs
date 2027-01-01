// SPDX-License-Identifier: MPL-2.0
//! The file which is made on the first start.

use std::fs;
use std::path::Path;

use super::ConfigError;

/// Default TOML configuration file with comments explaining every setting.
pub const DEFAULT_CONFIG_TOML: &str = r#"# RuSzyna Dedicated Server configuration
# Generated automatically on first start. Edit the values below and restart the server.
# The command line counts over this file: `rsz-server --help`, and `--set section.key=value` for anything in it.
# Relative paths are looked for where the server is started. A name which isn't known here is an error.

[server]
# The name of this server: players are greeted with it as they come in.
name = "RuSzyna Dedicated Server"
# In which language the server speaks to the players: "en", "pl" or "both".
language = "both"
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
# Threads for the physics of the vehicles: 4 is the fastest for hundreds of them. With few vehicles, or on a computer which is
# busy with other things, 1 is better.
threads = 4
# Optional overrides for start time ("HH:MM"), date ("YYYY-MM-DD"), weather
# ("scenery", "climate", preset such as "fair"/"storm"/"blizzard", or METAR text),
# and temperature (degrees Celsius). Uncomment to override the scenery defaults:
# time = "10:30"
# date = "2026-06-21"
# weather = "fair"
# temperature = 18.0
# For very long lines: keep what the scenery says of tracks, wires and models ready only within some kilometres of trains and players,
# and the rest packed in memory. It saves memory; everything goes the same way as without it, and players notice nothing.
regions = false

[session]
# Optional password required to join. Leave commented out for an open server.
# password = "secret"
# Default role for newly joining players:
# "passenger", "driver", "shunter", "conductor", "dispatcher", "moderator".
default_role = "driver"
# Ask before a new player is let in: `requests`, `admit <name>` and `deny <name>` answer, within a minute.
# Those with a role of their own in [roles.by_key] come in without.
ask_to_join = false
# Maximum simultaneous players (2..=64).
max_players = 32
# Players need the same scenery files and vehicle definitions as the server; who has others is told what differs (true is recommended:
# with false they see other things than the server simulates).
same_files = true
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
# Who can reach the server: "localhost" (only this computer), "local" (the local network, and whoever knows the address;
# behind a router the UDP port has to be opened by hand), or "internet" (everybody by a code of twelve characters: the relays
# and the public directory of iroh are used then, so set a password or roles first).
reach = "local"
# Optional fixed UDP port for iroh (comment out to pick any free port).
# port = 48625
# Advertise on the local network (LAN discovery).
findable = false
# Optional custom session-code directory URL.
# directory = "https://example.invalid/pkarr"
# What happens to a train when its driver leaves or disconnects:
# "brake" (bring to a stop), "ai" (hand to computer driver),
# "remove" (take the train away once nobody has been in it for kept_for_seconds), or "player_choice" (honour clean leave, brake on disconnect).
on_driver_leave = "brake"
# Path to the server's 32-byte secret key (created once so the session code stays stable).
key_file = "data/server.key"
# Path to the persistent ban list.
bans_file = "data/bans.toml"

[roles]
# Roles of their own for some players, by the public key which `players` shows of them:
# [roles.by_key]
# "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" = "moderator"

[autosave]
# Saves the whole state now and then: it's written on another thread. The last one is written as the server stops.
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
# Offset from UTC in minutes (0 = UTC, 60 = CET, 120 = CEST). It doesn't follow summer time by itself.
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
# Authentication token, 16 characters at least. When commented out, a random 64-char token is generated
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
