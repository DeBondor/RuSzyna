// SPDX-License-Identifier: MPL-2.0
//! Ways for the state of other crates, whose bytes nobody here looks into: animals, scripts, the traffic on the roads, events,
//! memory cells, and whatever the game adds.
//!
//! A channel has a number and a version, and three ways of telling:
//! - **notes** come surely and in their order, also in the order of everything else (`HostSession::tell`): for changes, each of
//!   which counts;
//! - **pieces** are the newest of something, by a number of the game (`HostSession::show`): an older one is worth nothing once a
//!   newer one is there. They go as datagrams, the near ones first and more often, within the same limit as the trains, and the
//!   last word on each always arrives. For what changes all the time, such as cars;
//! - **sections** of the state of the world, for whoever joins ([`crate::state`]).
//!
//! The host says which versions it speaks. Where a client has another one, the bytes are dropped; of a channel a session can't do
//! without, the client leaves.

use crate::bounded::Bytes;
use crate::roles::Permission;
use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

/// The most channels of a session.
pub const MAX_CHANNELS: usize = 64;
/// The most bytes of a note. More of it is for a section, or for several notes.
pub const MAX_NOTE: usize = 32 * 1024;
/// The most bytes of a piece: it has to fit into a datagram beside others.
pub const MAX_PIECE: usize = 512;

/// The bytes of a note.
pub type Note = Bytes<MAX_NOTE>;

/// The number of a channel. Those below 32 have their meaning here, the others are for the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ChannelId(pub u8);

impl ChannelId {
    /// Whatever has no channel of its own: only as a section of the state.
    pub const WORLD: Self = Self(0);
    /// Animals at the line: `Change` and `Snapshot` of `rsz-wildlife`.
    pub const ANIMALS: Self = Self(1);
    /// Scripts of a scenery.
    pub const SCRIPTS: Self = Self(2);
    /// Cars on the roads.
    pub const TRAFFIC: Self = Self(3);
    /// The events which wait for their time.
    pub const EVENTS: Self = Self(4);
    /// The memory cells.
    pub const CELLS: Self = Self(5);
    /// The tracks: switches, damage.
    pub const TRACKS: Self = Self(6);
    /// The vehicles.
    pub const VEHICLES: Self = Self(7);
    /// The first number for the game's own.
    pub const FIRST_OWN: Self = Self(32);
}

/// Which players may send notes of a channel to the host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Senders {
    /// Only the host tells.
    #[default]
    HostOnly,
    Everybody,
    With(Permission),
}

/// How a channel is used by this build of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelRule {
    pub id: ChannelId,
    /// Raised with every change of what the bytes mean.
    pub version: u16,
    /// The machines wouldn't agree without it.
    pub needed: bool,
    pub senders: Senders,
}

impl ChannelRule {
    /// A channel on which only the host tells, and without which nobody plays.
    pub fn new(id: ChannelId, version: u16) -> Self {
        Self {
            id,
            version,
            needed: true,
            senders: Senders::HostOnly,
        }
    }

    /// The channels a session has if the game says nothing else, all of version 1.
    pub fn usual() -> Vec<Self> {
        (ChannelId::ANIMALS.0..=ChannelId::VEHICLES.0)
            .map(|id| Self::new(ChannelId(id), 1))
            .collect()
    }
}

/// The version of a channel, as it's told.
pub type Versions = crate::bounded::List<(ChannelId, u16), MAX_CHANNELS>;

pub(crate) fn versions(rules: &[ChannelRule]) -> Versions {
    Versions::first(rules.iter().map(|rule| (rule.id, rule.version)).collect())
}

pub(crate) fn rule(rules: &[ChannelRule], id: ChannelId) -> Option<&ChannelRule> {
    rules.iter().find(|rule| rule.id == id)
}

/// The first channel this machine can't do without and which the host speaks otherwise, or not at all.
pub(crate) fn misfit(rules: &[ChannelRule], host: &[(ChannelId, u16)]) -> Option<ChannelId> {
    rules
        .iter()
        .filter(|rule| rule.needed && !host.contains(&(rule.id, rule.version)))
        .map(|rule| rule.id)
        .next()
}

/// The newest of something, for a snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub channel: ChannelId,
    /// Which one of the channel: a number of the game.
    pub key: u32,
    /// Grows with every change.
    pub count: u32,
    /// None: it isn't there any more.
    pub data: Option<Bytes<MAX_PIECE>>,
}

/// How often a piece is told by how far away it is, s. `place`: None for one which concerns everybody.
pub(crate) fn piece_interval(place: Option<DVec3>, distance: f64) -> f64 {
    match distance {
        _ if place.is_none() => 0.25,
        d if d <= 300.0 => 0.1,
        d if d <= 1000.0 => 0.25,
        d if d <= 3000.0 => 1.0,
        _ => 3.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared() {
        let rules = ChannelRule::usual();
        let host = versions(&rules);
        assert_eq!(misfit(&rules, &host), None);
        let mut other = rules.clone();
        other[2].version = 2;
        assert_eq!(misfit(&other, &host), Some(ChannelId::TRAFFIC));
        other[2].needed = false;
        assert_eq!(misfit(&other, &host), None);
        // one more at the host harms nobody
        assert_eq!(misfit(&rules[1..], &host), None);
        assert_eq!(misfit(&rules, &host[1..]), Some(ChannelId::ANIMALS));
    }
}
