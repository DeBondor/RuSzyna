// SPDX-License-Identifier: MPL-2.0
//! The servers a player knows. Such a list comes from a friend as a file, or from an address the player gives; the launcher
//! knows none itself and asks nobody by itself.
//!
//! It is a text: one server in a line, its code or its link and then its name. A line with `#` is a comment.

use std::io::Read;
use std::time::Duration;

use rsz_net::Invitation;
use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use crate::store::{read_or_set_aside, write_json};
use crate::text::{Notice, Result, say};

const FILE: &str = "servers.json";
/// The largest list.
const LIMIT: u64 = 1 << 20;
/// The most servers in a list.
const MOST: usize = 1000;
const LONGEST_NAME: usize = 80;

/// A server.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    /// Its name.
    pub name: String,
    /// Its code or its `ruszyna://` link.
    pub invitation: String,
}

/// The list of the player.
#[derive(Clone, Debug)]
pub struct Servers {
    dir: UserDir,
}

/// Which place an invitation leads to, however it is written.
fn place(invitation: &str) -> Option<String> {
    Some(Invitation::parse(invitation).ok()?.link().to_lowercase())
}

fn clean(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|letter| !letter.is_control())
        .take(LONGEST_NAME)
        .collect();
    name.trim().to_owned()
}

impl Servers {
    /// The list in the folder of the profile.
    pub fn open(dir: UserDir) -> Self {
        Self { dir }
    }

    /// All of them, with a word on it if the file was damaged.
    pub fn list(&self) -> Result<(Vec<Server>, Option<Notice>)> {
        read_or_set_aside(&self.dir, FILE, |text| {
            serde_json::from_str(text).map_err(|error| error.to_string())
        })
    }

    /// Adds servers, or gives those which are known new names. Says how many are new.
    pub fn add(&self, servers: &[Server]) -> Result<usize> {
        let (mut all, _) = self.list()?;
        let before = all.len();
        for server in servers {
            let place_of = place(&server.invitation);
            if place_of.is_none() {
                super::read_invitation(&server.invitation)?;
            }
            let name = clean(&server.name);
            let full = all.len() >= MOST;
            match all.iter_mut().find(|known| place(&known.invitation) == place_of) {
                Some(known) if name.is_empty() => known.invitation = server.invitation.trim().to_owned(),
                Some(known) => known.name = name,
                None if full => return Err(say!("servers.too_many", most = MOST).into()),
                None => all.push(Server {
                    name,
                    invitation: server.invitation.trim().to_owned(),
                }),
            }
        }
        write_json(&self.dir, FILE, &all)?;
        Ok(all.len() - before)
    }

    /// Takes one out of the list.
    pub fn remove(&self, invitation: &str) -> Result<()> {
        let (all, _) = self.list()?;
        let gone = place(invitation);
        let is_it = |server: &Server| {
            server.invitation == invitation || (gone.is_some() && place(&server.invitation) == gone)
        };
        let left: Vec<&Server> = all.iter().filter(|server| !is_it(server)).collect();
        if left.len() == all.len() {
            return Err(say!("servers.unknown").into());
        }
        write_json(&self.dir, FILE, &left)
    }
}

/// Reads a list. Lines which lead nowhere are named by their numbers.
pub fn read_list(text: &str) -> (Vec<Server>, Vec<usize>) {
    let mut servers = Vec::new();
    let mut wrong = Vec::new();
    for (number, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if servers.len() >= MOST {
            break;
        }
        // a code may have spaces in it when it is written in groups, so the longest beginning which is one counts
        let ends = line
            .char_indices()
            .filter(|(_, letter)| letter.is_whitespace())
            .map(|(at, _)| at)
            .take(8);
        let ends: Vec<usize> = ends.chain([line.len()]).collect();
        let found = ends.iter().rev().find_map(|end| {
            let (invitation, name) = line.split_at_checked(*end)?;
            place(invitation).map(|_| Server {
                name: clean(name),
                invitation: invitation.trim().to_owned(),
            })
        });
        match found {
            Some(server) => servers.push(server),
            None => wrong.push(number + 1),
        }
    }
    (servers, wrong)
}

/// A list to give to others.
pub fn write_list(servers: &[Server]) -> String {
    servers
        .iter()
        .map(|server| format!("{} {}\n", server.invitation, clean(&server.name)).replace(" \n", "\n"))
        .collect()
}

/// Gets a list from a file, or from an address beginning with `https://` or `http://`.
pub fn fetch(source: &str) -> Result<String> {
    let source = source.trim();
    let bad = |reason: String| say!("servers.no_list", from = source, reason = reason);
    let lower = source.to_lowercase();
    let mut bytes = Vec::new();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .max_redirects(5)
            // no more is told than that it is this program
            .user_agent("RuSzyna")
            .build()
            .into();
        let mut answer = agent.get(source).call().map_err(|error| bad(error.to_string()))?;
        let mut body = answer.body_mut().as_reader().take(LIMIT + 1);
        body.read_to_end(&mut bytes)
            .map_err(|error| bad(error.to_string()))?;
    } else {
        let file = std::fs::File::open(source).map_err(|error| bad(error.to_string()))?;
        file.take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| bad(error.to_string()))?;
    }
    if bytes.len() as u64 > LIMIT {
        return Err(say!(
            "servers.too_large",
            from = source,
            size = crate::system::size(LIMIT)
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
