// SPDX-License-Identifier: MPL-2.0
//! Console and control-port command parser and reply types.

use std::path::PathBuf;

use rsz_core::glam::DVec3;
use rsz_net::roles::Role;
use rsz_weather::Kind;

use crate::config::{ConfigRole, parse_hms_seconds};

/// Maximum accepted command line length \[bytes\].
pub const MAX_COMMAND_BYTES: usize = 64 * 1024;

/// Reply produced by executing one administrative command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandReply {
    /// Whether the command succeeded.
    pub ok: bool,
    /// Human-readable output lines (may be empty or multi-line).
    pub text: String,
}

impl CommandReply {
    /// Successful reply.
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            ok: true,
            text: text.into(),
        }
    }

    /// Error reply.
    pub fn err(text: impl Into<String>) -> Self {
        Self {
            ok: false,
            text: text.into(),
        }
    }
}

/// Subcommands of `time`.
#[derive(Clone, Debug, PartialEq)]
pub enum TimeCommand {
    /// Show the current simulation clock and speed.
    Show,
    /// Set time of day \[seconds since midnight\].
    SetSeconds(f64),
    /// Set simulation time multiplier (0..=60).
    Speed(f64),
    /// Pause the simulation clock.
    Pause,
    /// Resume the simulation clock.
    Resume,
}

/// Subcommands of `weather`.
#[derive(Clone, Debug, PartialEq)]
pub enum WeatherCommand {
    /// Show current weather summary.
    Show,
    /// Switch to a climate preset (`None` = random for the month) over `seconds`.
    Preset {
        /// Climate kind or random.
        kind: Option<Kind>,
        /// Transition time \[s\].
        seconds: f32,
    },
    /// Set overcast (0.0 clear .. 1.0 overcast .. 2.0 heavy precipitation).
    Overcast(f32),
    /// Set fog visibility range \[m\].
    Fog(f32),
    /// Set air temperature \[degrees C\].
    Temperature(f32),
    /// Apply a METAR report or weather section text.
    Text {
        /// Report or weather section text.
        text: String,
        /// Transition time \[s\].
        seconds: f32,
    },
}

/// Subcommands of `train`.
#[derive(Clone, Debug, PartialEq)]
pub enum TrainCommand {
    /// List active vehicles and trains.
    List,
    /// Spawn a trainset from a file path or inline scenery text.
    Put(String),
    /// Move a consist to a track (by name or id) at `offset` metres.
    Move {
        /// Vehicle name or numeric id.
        vehicle: String,
        /// Track name or numeric id.
        track: String,
        /// Distance from start of track \[m\].
        offset: f64,
    },
    /// Remove a consist containing `vehicle` (by name or numeric id).
    Remove {
        /// Vehicle name or numeric id.
        vehicle: String,
    },
}

/// Subcommands of `obstacle`.
#[derive(Clone, Debug, PartialEq)]
pub enum ObstacleCommand {
    /// The obstacles which are there, and the kinds to choose from.
    List,
    /// Puts one down.
    Put {
        /// Where.
        place: DVec3,
        /// A name of the scenery's list of obstacles, or the model as in a scenery (`node ... endmodel`).
        model: String,
    },
    /// Takes one away, by its number.
    Remove(u32),
}

/// Target of a `radio-stop` command.
#[derive(Clone, Debug, PartialEq)]
pub enum RadioStopTarget {
    /// Stop every train on the server.
    All,
    /// Emit radio-stop at a vehicle's position.
    Vehicle(String),
    /// Emit radio-stop at explicit world coordinates.
    Position(DVec3),
}

/// Parsed console or control-port command.
#[derive(Clone, Debug, PartialEq)]
pub enum AdminCommand {
    /// List connected and away players.
    Players,
    /// Kick a player (by numeric ID or name).
    Kick {
        /// Player ID or name.
        target: String,
        /// Optional reason.
        reason: String,
    },
    /// Ban a player (by numeric ID or name).
    Ban {
        /// Player ID or name.
        target: String,
        /// Optional reason.
        reason: String,
    },
    /// Unban by hex identity prefix or banned player name.
    Unban {
        /// Hex key prefix or name.
        target: String,
    },
    /// List active bans.
    Bans,
    /// Nobody hears or reads a player any more, or again.
    Mute {
        /// Player ID or name.
        target: String,
        /// Not heard.
        muted: bool,
    },
    /// Who waits to be let in.
    Requests,
    /// Lets somebody in who waits, or not.
    Answer {
        /// The number of the request, or the name.
        target: String,
        /// Let in.
        admit: bool,
    },
    /// Broadcast a server chat message to everybody.
    Say(String),
    /// Save the simulation state (optional target path).
    Save(Option<PathBuf>),
    /// Load a saved simulation state from `path`.
    Load(PathBuf),
    /// Inspect or control the simulation clock.
    Time(TimeCommand),
    /// Inspect or change the weather.
    Weather(WeatherCommand),
    /// Launch a scenery event by name or numeric id.
    Event(String),
    /// Train management (`put`, `move`, `remove`, `list`).
    Train(TrainCommand),
    /// Sets one lamp of a model of the scenery.
    Lamp {
        /// The name of the model.
        model: String,
        /// Which lamp, from 0.
        lamp: u8,
        /// 0 off, 1 on, 2 blinking.
        state: u8,
    },
    /// Obstacles on the tracks (`put`, `remove`, `list`).
    Obstacle(ObstacleCommand),
    /// Send a radio-stop signal.
    RadioStop(RadioStopTarget),
    /// Change a player's role.
    Role {
        /// Player ID or name.
        target: String,
        /// New role.
        role: Role,
    },
    /// Print server health, step timing, memory, and bandwidth metrics.
    Status,
    /// Shut down the server cleanly.
    Stop,
    /// Show help for all commands or one specific command.
    Help(Option<String>),
}

/// Parses a console or control-port line into an [`AdminCommand`].
/// Returns `Ok(None)` for empty/comment lines.
pub fn parse_command(line: &str) -> Result<Option<AdminCommand>, String> {
    if line.len() > MAX_COMMAND_BYTES {
        return Err(format!("command too long (max {MAX_COMMAND_BYTES} bytes)"));
    }
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return Ok(None);
    }
    let (cmd, rest) = split_first_word(trimmed);
    let cmd_lower = cmd.to_ascii_lowercase();
    match cmd_lower.as_str() {
        "players" | "who" => Ok(Some(AdminCommand::Players)),
        "bans" => Ok(Some(AdminCommand::Bans)),
        "requests" => Ok(Some(AdminCommand::Requests)),
        "mute" | "unmute" | "admit" | "deny" => {
            let target = unquote(rest);
            if target.is_empty() {
                return Err(format!("usage: {cmd_lower} <number-or-name>"));
            }
            Ok(Some(match cmd_lower.as_str() {
                "mute" | "unmute" => AdminCommand::Mute {
                    target,
                    muted: cmd_lower == "mute",
                },
                _ => AdminCommand::Answer {
                    target,
                    admit: cmd_lower == "admit",
                },
            }))
        }
        "status" | "stats" => Ok(Some(AdminCommand::Status)),
        "stop" | "quit" | "shutdown" => Ok(Some(AdminCommand::Stop)),
        "help" | "?" => {
            let topic = rest.trim();
            Ok(Some(AdminCommand::Help(
                (!topic.is_empty()).then(|| topic.to_ascii_lowercase()),
            )))
        }
        "say" => {
            let text = rest.trim();
            if text.is_empty() {
                return Err("usage: say <message>".into());
            }
            Ok(Some(AdminCommand::Say(text.to_owned())))
        }
        "kick" => {
            let (target, reason) = split_target_and_rest(rest)
                .ok_or_else(|| "usage: kick <player-id-or-name> [reason]".to_owned())?;
            Ok(Some(AdminCommand::Kick { target, reason }))
        }
        "ban" => {
            let (target, reason) = split_target_and_rest(rest)
                .ok_or_else(|| "usage: ban <player-id-or-name> [reason]".to_owned())?;
            Ok(Some(AdminCommand::Ban { target, reason }))
        }
        "unban" => {
            let target = unquote(rest.trim());
            if target.is_empty() {
                return Err("usage: unban <key-prefix-or-name>".into());
            }
            Ok(Some(AdminCommand::Unban { target }))
        }
        "save" => {
            let path = unquote(rest.trim());
            Ok(Some(AdminCommand::Save(
                (!path.is_empty()).then(|| PathBuf::from(path)),
            )))
        }
        "load" => {
            let path = unquote(rest.trim());
            if path.is_empty() {
                return Err("usage: load <path>".into());
            }
            Ok(Some(AdminCommand::Load(PathBuf::from(path))))
        }
        "time" => parse_time(rest).map(|t| Some(AdminCommand::Time(t))),
        "weather" => parse_weather(rest).map(|w| Some(AdminCommand::Weather(w))),
        "event" => {
            let name = unquote(rest.trim());
            if name.is_empty() {
                return Err("usage: event <name-or-id>".into());
            }
            Ok(Some(AdminCommand::Event(name)))
        }
        "train" => parse_train(rest).map(|t| Some(AdminCommand::Train(t))),
        "lamp" => parse_lamp(rest).map(Some),
        "obstacle" => parse_obstacle(rest).map(|o| Some(AdminCommand::Obstacle(o))),
        "radio-stop" | "radiostop" => parse_radio_stop(rest).map(|r| Some(AdminCommand::RadioStop(r))),
        "role" => {
            let tokens = tokenize(rest)?;
            if tokens.len() != 2 {
                return Err(
                    "usage: role <player-id-or-name> <passenger|driver|shunter|conductor|dispatcher|moderator>"
                        .into(),
                );
            }
            let role =
                ConfigRole::parse_name(&tokens[1]).ok_or_else(|| format!("unknown role '{}'", tokens[1]))?;
            Ok(Some(AdminCommand::Role {
                target: tokens[0].clone(),
                role: role.into(),
            }))
        }
        _ => Err(format!(
            "unknown command '{cmd}' (type 'help' for a list of commands)"
        )),
    }
}

fn parse_time(rest: &str) -> Result<TimeCommand, String> {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return Ok(TimeCommand::Show);
    }
    let (sub, tail) = split_first_word(trimmed);
    match sub.to_ascii_lowercase().as_str() {
        "pause" => Ok(TimeCommand::Pause),
        "resume" | "unpause" | "play" => Ok(TimeCommand::Resume),
        "speed" => {
            let speed: f64 = tail
                .trim()
                .parse()
                .map_err(|_| "usage: time speed <factor>".to_owned())?;
            if !speed.is_finite() || !(0.0..=60.0).contains(&speed) {
                return Err("time speed must be between 0 and 60".into());
            }
            Ok(TimeCommand::Speed(speed))
        }
        _ => {
            let secs = parse_hms_seconds(trimmed)
                .ok_or_else(|| "usage: time [HH:MM[:SS] | speed <factor> | pause | resume]".to_owned())?;
            Ok(TimeCommand::SetSeconds(secs))
        }
    }
}

fn parse_weather(rest: &str) -> Result<WeatherCommand, String> {
    let trimmed = rest.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("status") {
        return Ok(WeatherCommand::Show);
    }
    let (sub, tail) = split_first_word(trimmed);
    match sub.to_ascii_lowercase().as_str() {
        "preset" => {
            let tokens = tokenize(tail)?;
            if tokens.is_empty() || tokens.len() > 2 {
                return Err("usage: weather preset <kind|random> [seconds]".into());
            }
            let kind = if tokens[0].eq_ignore_ascii_case("random") {
                None
            } else {
                Some(Kind::from_name(&tokens[0]).ok_or_else(|| {
                    let names: Vec<&str> = Kind::ALL.iter().map(|k| k.name()).collect();
                    format!(
                        "unknown preset '{}'; choices: random, {}",
                        tokens[0],
                        names.join(", ")
                    )
                })?)
            };
            let seconds = if let Some(sec) = tokens.get(1) {
                let parsed: f32 = sec
                    .parse()
                    .map_err(|_| "transition seconds must be a number".to_owned())?;
                if !parsed.is_finite() || parsed < 0.0 {
                    return Err("transition seconds must be non-negative".into());
                }
                parsed
            } else {
                0.0
            };
            Ok(WeatherCommand::Preset { kind, seconds })
        }
        "overcast" => {
            let value: f32 = tail
                .trim()
                .parse()
                .map_err(|_| "usage: weather overcast <0.0..2.0>".to_owned())?;
            if !value.is_finite() || !(0.0..=2.0).contains(&value) {
                return Err("overcast must be between 0.0 and 2.0".into());
            }
            Ok(WeatherCommand::Overcast(value))
        }
        "fog" => {
            let value: f32 = tail
                .trim()
                .parse()
                .map_err(|_| "usage: weather fog <metres>".to_owned())?;
            if !value.is_finite() || !(10.0..=25_000.0).contains(&value) {
                return Err("fog range must be between 10 and 25000 metres".into());
            }
            Ok(WeatherCommand::Fog(value))
        }
        "temp" | "temperature" => {
            let value: f32 = tail
                .trim()
                .parse()
                .map_err(|_| "usage: weather temp <celsius>".to_owned())?;
            if !value.is_finite() || !(-90.0..=60.0).contains(&value) {
                return Err("temperature must be between -90 and 60 C".into());
            }
            Ok(WeatherCommand::Temperature(value))
        }
        "metar" | "text" => {
            let text = tail.trim();
            if text.is_empty() {
                return Err("usage: weather metar <report-or-weather-text>".into());
            }
            Ok(WeatherCommand::Text {
                text: text.to_owned(),
                seconds: 0.0,
            })
        }
        other => {
            if let Some(kind) = Kind::from_name(other) {
                Ok(WeatherCommand::Preset {
                    kind: Some(kind),
                    seconds: 0.0,
                })
            } else {
                Err("usage: weather [status | preset <kind|random> [seconds] | overcast <0..2> | fog <m> | temp <C> | metar <text>]".into())
            }
        }
    }
}

fn parse_train(rest: &str) -> Result<TrainCommand, String> {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return Err(
            "usage: train <list | put <file-or-text> | move <vehicle> <track> <offset> | remove <vehicle>>"
                .into(),
        );
    }
    let (sub, tail) = split_first_word(trimmed);
    match sub.to_ascii_lowercase().as_str() {
        "list" => Ok(TrainCommand::List),
        "put" | "spawn" => {
            let spec = tail.trim();
            if spec.is_empty() {
                return Err("usage: train put <file-path | inline trainset text>".into());
            }
            Ok(TrainCommand::Put(spec.to_owned()))
        }
        "move" => {
            let tokens = tokenize(tail)?;
            if tokens.len() != 3 {
                return Err("usage: train move <vehicle> <track> <offset>".into());
            }
            let offset: f64 = tokens[2]
                .parse()
                .map_err(|_| "offset must be a finite number in metres".to_owned())?;
            if !offset.is_finite() || offset.abs() > 1e6 {
                return Err("offset must be finite and within +/-1e6 m".into());
            }
            Ok(TrainCommand::Move {
                vehicle: tokens[0].clone(),
                track: tokens[1].clone(),
                offset,
            })
        }
        "remove" | "delete" | "rm" => {
            let vehicle = unquote(tail.trim());
            if vehicle.is_empty() {
                return Err("usage: train remove <vehicle>".into());
            }
            Ok(TrainCommand::Remove { vehicle })
        }
        _ => Err(format!(
            "unknown train subcommand '{sub}'; expected list, put, move, or remove"
        )),
    }
}

fn parse_lamp(rest: &str) -> Result<AdminCommand, String> {
    let usage = || "usage: lamp <model> <0..7> <off|on|blink>".to_owned();
    let tokens = tokenize(rest)?;
    let [model, lamp, state] = tokens.as_slice() else {
        return Err(usage());
    };
    let lamp = lamp.parse().ok().filter(|lamp| *lamp < 8).ok_or_else(usage)?;
    let state = match state.to_ascii_lowercase().as_str() {
        "off" | "0" => 0,
        "on" | "1" => 1,
        "blink" | "2" => 2,
        _ => return Err(usage()),
    };
    Ok(AdminCommand::Lamp {
        model: model.clone(),
        lamp,
        state,
    })
}

fn parse_obstacle(rest: &str) -> Result<ObstacleCommand, String> {
    let usage = || "usage: obstacle <list | put <x> <y> <z> <name-or-model> | remove <number>>".to_owned();
    let (sub, tail) = split_first_word(rest);
    match sub.to_ascii_lowercase().as_str() {
        "" | "list" => Ok(ObstacleCommand::List),
        "put" => {
            let (x, tail) = split_first_word(tail);
            let (y, tail) = split_first_word(tail);
            let (z, model) = split_first_word(tail);
            let number = |text: &str| text.parse().ok().filter(|number: &f64| number.abs() < 1e7);
            let (Some(x), Some(y), Some(z)) = (number(x), number(y), number(z)) else {
                return Err(usage());
            };
            let model = unquote(model);
            if model.is_empty() {
                return Err(usage());
            }
            Ok(ObstacleCommand::Put {
                place: DVec3::new(x, y, z),
                model,
            })
        }
        "remove" | "delete" | "rm" => {
            let number = tail.trim().trim_start_matches('#').parse();
            number.map(ObstacleCommand::Remove).map_err(|_| usage())
        }
        _ => Err(usage()),
    }
}

fn parse_radio_stop(rest: &str) -> Result<RadioStopTarget, String> {
    let trimmed = rest.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        return Ok(RadioStopTarget::All);
    }
    let tokens = tokenize(trimmed)?;
    if tokens.len() == 3
        && let (Ok(x), Ok(y), Ok(z)) = (
            tokens[0].parse::<f64>(),
            tokens[1].parse::<f64>(),
            tokens[2].parse::<f64>(),
        )
    {
        let pos = DVec3::new(x, y, z);
        if !pos.is_finite() {
            return Err("coordinates must be finite".into());
        }
        return Ok(RadioStopTarget::Position(pos));
    }
    if tokens.len() == 1 {
        return Ok(RadioStopTarget::Vehicle(tokens[0].clone()));
    }
    Err("usage: radio-stop [all | <vehicle> | <x> <y> <z>]".into())
}

/// Returns help text for all commands or a single command.
pub fn help_text(topic: Option<&str>) -> String {
    match topic {
        Some("players") => "players - list connected and away players with ID, role, presence, ping, and cab".into(),
        Some("kick") => "kick <player-id-or-name> [reason] - disconnect a player (they may rejoin)".into(),
        Some("ban") => "ban <player-id-or-name> [reason] - ban a player by public key and persist bans".into(),
        Some("unban") => "unban <key-prefix-or-name> - remove matching entries from the ban list; a prefix has 8 characters or more".into(),
        Some("bans") => "bans - list all banned public keys and reasons".into(),
        Some("mute" | "unmute") => "mute <player-id-or-name>, unmute <player-id-or-name> - nobody hears or reads the player any more, or again".into(),
        Some("requests" | "admit" | "deny") => "requests, admit <number-or-name>, deny <number-or-name> - who waits to be let in, with session.ask_to_join".into(),
        Some("say") => "say <message> - broadcast a server chat message to all players".into(),
        Some("save") => "save [name-or-path] - save the state to a .rszsave file; a name alone is one in the folder of the autosaves".into(),
        Some("load") => "load <name-or-path|latest> - go on from a .rszsave file; players are sent out and can come back by the same code".into(),
        Some("time") => "time [HH:MM[:SS] | speed <0..60> | pause | resume] - inspect or control simulation time".into(),
        Some("weather") => "weather [status | preset <kind|random> [sec] | overcast <0..2> | fog <m> | temp <C> | metar <text>]".into(),
        Some("event") => "event <name-or-id> - launch a scenery event".into(),
        Some("train") => "train <list | put <file|trainset-text> | move <vehicle> <track> <offset> | remove <vehicle>>".into(),
        Some("lamp") => "lamp <model> <0..7> <off|on|blink> - set one lamp of a model of the scenery; drivers go by the signal's memory cell and aren't told".into(),
        Some("obstacle") => "obstacle <list | put <x> <y> <z> <name-or-model> | remove <number>> - a name is one of obstaclebank.txt, a model is written as in a scenery".into(),
        Some("radio-stop") => "radio-stop [all | <vehicle> | <x> <y> <z>] - trigger radio-stop globally or near a place".into(),
        Some("role") => "role <player-id-or-name> <passenger|driver|shunter|conductor|dispatcher|moderator> - set role".into(),
        Some("status") => "status - show uptime, frame count, simulation time, step timing, memory, and bandwidth".into(),
        Some("stop") => "stop - save (if autosave is enabled), notify players, and shut down cleanly (under systemd with Restart=always use systemctl stop)".into(),
        _ => [
            "Commands:",
            "  players                          List players",
            "  kick <player> [reason]           Kick a player",
            "  ban <player> [reason]            Ban a player",
            "  unban <key-prefix-or-name>       Unban a player",
            "  bans                             List active bans",
            "  mute|unmute <player>             Silence a player, or not",
            "  requests, admit, deny <who>      Who waits to be let in",
            "  say <message>                    Broadcast chat message",
            "  save [path]                      Save simulation state",
            "  load <path|latest>               Load simulation state",
            "  time [HH:MM|speed N|pause|resume] Inspect or set clock",
            "  weather [status|preset|overcast|fog|temp|metar] Inspect or set weather",
            "  event <name-or-id>               Launch a scenery event",
            "  train <list|put|move|remove>     Manage trains",
            "  lamp <model> <n> <off|on|blink>  Set a lamp of a model",
            "  obstacle <list|put|remove>       Manage obstacles",
            "  radio-stop [all|vehicle|x y z]   Send radio-stop",
            "  role <player> <role>             Change player role",
            "  status                           Server health and metrics",
            "  stop                             Save and stop cleanly",
            "  help [command]                   Show this help",
        ]
        .join("\n"),
    }
}

fn split_first_word(input: &str) -> (&str, &str) {
    let trimmed = input.trim_start();
    match trimmed.find(char::is_whitespace) {
        Some(idx) => (&trimmed[..idx], trimmed[idx..].trim_start()),
        None => (trimmed, ""),
    }
}

/// Splits a possibly quoted target token and returns `(target, remaining_text)`.
fn split_target_and_rest(input: &str) -> Option<(String, String)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(after_quote) = trimmed.strip_prefix('"') {
        let end = after_quote.find('"')?;
        let target = after_quote[..end].to_owned();
        let rest = after_quote[end + 1..].trim().to_owned();
        if target.is_empty() {
            return None;
        }
        return Some((target, rest));
    }
    let (first, rest) = split_first_word(trimmed);
    if first.is_empty() {
        None
    } else {
        Some((first.to_owned(), rest.to_owned()))
    }
}

fn unquote(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Tokenizes whitespace-separated arguments supporting `"quoted strings"`.
fn tokenize(input: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
            }
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if in_quotes {
        return Err("unclosed quote in command".into());
    }
    if !current.is_empty() {
        out.push(current);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn parses_every_required_command() {
        assert_eq!(parse_command("players").unwrap(), Some(AdminCommand::Players));
        assert_eq!(
            parse_command("kick \"Player 1\" speeding").unwrap(),
            Some(AdminCommand::Kick {
                target: "Player 1".into(),
                reason: "speeding".into(),
            })
        );
        assert_eq!(
            parse_command("ban 3 SPAD").unwrap(),
            Some(AdminCommand::Ban {
                target: "3".into(),
                reason: "SPAD".into(),
            })
        );
        assert_eq!(
            parse_command("unban abcd1234").unwrap(),
            Some(AdminCommand::Unban {
                target: "abcd1234".into(),
            })
        );
        assert_eq!(
            parse_command("say Hello drivers!").unwrap(),
            Some(AdminCommand::Say("Hello drivers!".into()))
        );
        assert_eq!(parse_command("save").unwrap(), Some(AdminCommand::Save(None)));
        assert_eq!(
            parse_command("save backup.rszsave").unwrap(),
            Some(AdminCommand::Save(Some(PathBuf::from("backup.rszsave"))))
        );
        assert_eq!(
            parse_command("load backup.rszsave").unwrap(),
            Some(AdminCommand::Load(PathBuf::from("backup.rszsave")))
        );
        assert_eq!(
            parse_command("time 14:30").unwrap(),
            Some(AdminCommand::Time(TimeCommand::SetSeconds(14.5 * 3600.0)))
        );
        assert_eq!(
            parse_command("time speed 2.5").unwrap(),
            Some(AdminCommand::Time(TimeCommand::Speed(2.5)))
        );
        assert_eq!(
            parse_command("weather preset storm 120").unwrap(),
            Some(AdminCommand::Weather(WeatherCommand::Preset {
                kind: Some(Kind::Storm),
                seconds: 120.0,
            }))
        );
        assert_eq!(
            parse_command("event zw1+").unwrap(),
            Some(AdminCommand::Event("zw1+".into()))
        );
        assert_eq!(
            parse_command("train move TEK4-007 te_b_t1_100 50.5").unwrap(),
            Some(AdminCommand::Train(TrainCommand::Move {
                vehicle: "TEK4-007".into(),
                track: "te_b_t1_100".into(),
                offset: 50.5,
            }))
        );
        assert_eq!(
            parse_command("train remove TEK4-007").unwrap(),
            Some(AdminCommand::Train(TrainCommand::Remove {
                vehicle: "TEK4-007".into(),
            }))
        );
        assert_eq!(
            parse_command("radio-stop 10 20 30").unwrap(),
            Some(AdminCommand::RadioStop(RadioStopTarget::Position(DVec3::new(
                10.0, 20.0, 30.0
            ))))
        );
        assert_eq!(
            parse_command("role 2 dispatcher").unwrap(),
            Some(AdminCommand::Role {
                target: "2".into(),
                role: Role::Dispatcher,
            })
        );
        assert_eq!(
            parse_command("deny \"Player 1\"").unwrap(),
            Some(AdminCommand::Answer {
                target: "Player 1".into(),
                admit: false,
            })
        );
        assert_eq!(
            parse_command("mute 4").unwrap(),
            Some(AdminCommand::Mute {
                target: "4".into(),
                muted: true,
            })
        );
        assert_eq!(
            parse_command("lamp \"Semafor A\" 2 blink").unwrap(),
            Some(AdminCommand::Lamp {
                model: "Semafor A".into(),
                lamp: 2,
                state: 2,
            })
        );
        assert!(parse_command("lamp a 8 on").is_err() && parse_command("lamp a 1 dim").is_err());
        assert_eq!(
            parse_command("obstacle put 1 2.5 -3 node -1 0 none model 0 0 0 0 a.t3d none endmodel").unwrap(),
            Some(AdminCommand::Obstacle(ObstacleCommand::Put {
                place: DVec3::new(1.0, 2.5, -3.0),
                model: "node -1 0 none model 0 0 0 0 a.t3d none endmodel".into(),
            }))
        );
        assert_eq!(
            parse_command("obstacle remove #4").unwrap(),
            Some(AdminCommand::Obstacle(ObstacleCommand::Remove(4)))
        );
        assert!(
            parse_command("obstacle put 1 nan 3 tree").is_err()
                && parse_command("obstacle put 1 2 3").is_err()
        );
        assert!(parse_command("admit").is_err());
        assert_eq!(parse_command("stop").unwrap(), Some(AdminCommand::Stop));
        assert_eq!(parse_command("help").unwrap(), Some(AdminCommand::Help(None)));
    }

    proptest! {
        #[test]
        fn hostile_command_lines_never_panic(
            word in "(|kick|ban|time|weather|weather metar|train put|train move|lamp|obstacle put|radio-stop|role|save|help) ?",
            line in ".*"
        ) {
            let _ = parse_command(&format!("{word}{line}"));
        }
    }
}
