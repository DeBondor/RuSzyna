// SPDX-License-Identifier: MPL-2.0
//! Looking at a session: which scenery it is and whether this computer has the same, before a game is started for it.

use std::time::{Duration, Instant};

use rsz_net::content::{Difference, Differences, Manifest};
use rsz_net::message::Presence;
use rsz_net::{Client, ClientEvent, Invitation, JoinConfig, NetConfig};
use rsz_vfs::Vfs;
use serde::{Deserialize, Serialize};

use super::content::{AddonLabel, answer, scenery_of};
use crate::text::{Language, Message, Result, say};

/// How long to look for the host.
const PATIENCE: Duration = Duration::from_secs(40);
/// How long to wait for the host to let the player in.
const PATIENCE_ASKED: Duration = Duration::from_secs(180);
/// How long to wait, once let in, to be told who is there: what is played is known already.
const PATIENCE_PLAYERS: Duration = Duration::from_millis(1500);
const PAUSE: Duration = Duration::from_millis(50);

/// What was seen of a session.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    /// The file of its scenery.
    pub scenery: String,
    /// The version of the game of the host.
    pub build: String,
    /// What it needs.
    pub content: Manifest,
    /// Who plays there, the host first. Empty when the host didn't say it in time.
    pub players: Vec<String>,
    /// How long it has been going on, s.
    pub seconds: u32,
}

/// What this computer has of what a session needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comparison {
    /// The file of the scenery of the session.
    pub scenery: String,
    /// The version of the game of the host.
    pub build: String,
    /// Who plays there, the host first.
    #[serde(default)]
    pub players: Vec<String>,
    /// How long it has been going on, s.
    #[serde(default)]
    pub seconds: u32,
    /// All is there: the player can go in.
    pub same: bool,
    /// What differs, the first ones.
    pub differences: Vec<Message>,
    /// How many differences there are.
    pub count: u32,
    /// What isn't there at all: names of add-ons, of the scenery and of vehicles, to look for.
    pub missing: Vec<String>,
}

/// Goes to a session as far as the door, asks what is played there, and leaves. The host sees the player come and go, and when it
/// wants to be asked, it is asked. `go_on` is asked all the time and is told whether the host is being asked right now.
pub fn peek(
    invitation: Invitation,
    name: &str,
    password: Option<String>,
    net: NetConfig,
    go_on: &mut dyn FnMut(bool) -> bool,
) -> Result<Seen> {
    let config = JoinConfig {
        password,
        net,
        ..JoinConfig::new(invitation, name)
    };
    let build = config.build.clone();
    let client =
        Client::join(config).map_err(|error| say!("session.no_network", reason = error.to_string()))?;
    let mut until = Instant::now() + PATIENCE;
    let mut asking = false;
    let mut found = None;
    loop {
        let event = client.lock().next_event();
        match event {
            Some(ClientEvent::Welcome(welcome)) => {
                let seen = Seen {
                    scenery: scenery_of(&welcome.scenario).to_owned(),
                    build: welcome.build.to_string(),
                    content: welcome.content,
                    players: Vec::new(),
                    seconds: welcome.time.clamp(0.0, f64::from(u32::MAX)) as u32,
                };
                found = Some((seen, welcome.player));
                until = Instant::now() + PATIENCE_PLAYERS;
            }
            Some(ClientEvent::Players) => {
                if let Some((mut seen, own)) = found {
                    let client = client.lock();
                    let others = client.players().iter();
                    let others = others.filter(|one| one.id != own && one.presence != Presence::Away);
                    seen.players = others.map(|one| one.name.to_string()).collect();
                    return Ok(seen);
                }
            }
            // what was asked for is known, whatever comes now
            Some(ClientEvent::Ended(_)) if let Some((seen, _)) = found => return Ok(seen),
            Some(ClientEvent::Asking) => {
                asking = true;
                until = Instant::now() + PATIENCE_ASKED;
            }
            Some(ClientEvent::Ended(ended)) => {
                // the sentence holds words in one language, so it is made once for each
                let sentence = |language| ended.sentence(&build, language).map(Message::from);
                let (Some(pl), Some(en)) = (
                    sentence(rsz_net::Language::Polish),
                    sentence(rsz_net::Language::English),
                ) else {
                    return Err(say!("error.cancelled").into());
                };
                return Err(Message { pl: pl.pl, ..en }.into());
            }
            Some(_) => {}
            None => {
                if !go_on(asking) {
                    return Err(say!("error.cancelled").into());
                }
                if Instant::now() > until {
                    if let Some((seen, _)) = found {
                        return Ok(seen);
                    }
                    return Err(say!("session.too_long").into());
                }
                std::thread::sleep(PAUSE);
            }
        }
    }
}

/// Compares a session with the game and the add-ons here.
pub fn compare(seen: &Seen, vfs: &Vfs, version: &str, addons: &[AddonLabel]) -> Comparison {
    let own = answer(&seen.content, vfs, version, addons);
    let differences = Differences::between(&seen.content, &own);
    let missing = differences.first.iter().filter_map(|one| match one {
        Difference::Missing { name, .. } => Some(name.to_string()),
        _ => None,
    });
    Comparison {
        scenery: seen.scenery.clone(),
        build: seen.build.clone(),
        players: seen.players.clone(),
        seconds: seen.seconds,
        same: differences.is_empty(),
        missing: missing.collect(),
        differences: differences
            .first
            .iter()
            .map(|one| one.sentence().into())
            .collect(),
        count: differences.count,
    }
}

impl Comparison {
    /// The outcome in a sentence.
    pub fn message(&self) -> Message {
        if self.same {
            say!("session.same", scenery = &self.scenery)
        } else {
            say!("session.different", scenery = &self.scenery, count = self.count)
        }
    }

    /// Everything in lines.
    pub fn lines(&self, language: Language) -> Vec<String> {
        let first = self.message().text(language).to_owned();
        std::iter::once(first)
            .chain(self.differences.iter().map(|one| one.text(language).to_owned()))
            .collect()
    }
}
