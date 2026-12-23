// SPDX-License-Identifier: MPL-2.0
//! Playing with friends: what is compared before two games play together, looking at a session before going there, the
//! invitation of one's own session, and a list of servers. Nothing here asks a service of ours: there is none.

mod announce;
mod content;
mod peek;
mod servers;

pub use announce::{Announcement, announce, announcement, withdraw};
pub use content::{AddonLabel, answer, offer, scenery_of};
pub use peek::{Comparison, Seen, compare, peek};
pub use servers::{Server, Servers, fetch, read_list, write_list};

use rsz_net::Invitation;

use crate::text::{Message, Result};

/// Reads a code or a `ruszyna://` link and gives it back as a link.
pub fn read_invitation(text: &str) -> Result<Invitation> {
    Ok(Invitation::parse(text).map_err(|error| Message::from(error.sentence()))?)
}

#[cfg(test)]
mod tests;
