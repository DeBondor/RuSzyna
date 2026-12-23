// SPDX-License-Identifier: MPL-2.0
//! What stands beside the line and speaks to a train: the points of the train protection (SHP, ETCS) and the track side of the ETCS.
//!
//! - [`TrackPoint`] is what a scenery says of a point, [`TrackPoints`] has them on their tracks.
//! - [`Antennas`] go along the tracks with a vehicle and tell the points they passed over.
//! - [`Trackside`] makes what a point tells: a [`rsz_protection::Telegram`] for the unit on board.
//! - [`balise`] is the data of a balise group, [`route`] the authority made of the route ahead.

pub mod antenna;
pub mod balise;
pub mod point;
pub mod route;
mod table;
mod walk;

#[cfg(test)]
mod tests;

use rsz_scenery::Entry;
use rsz_text::Diagnostics;

pub use antenna::{Antennas, Broadcast, Radio};
pub use point::{Facing, PointModel, TrackPoint};
pub use route::{Ask, RouteEvent, RouteFacts, RouteSign};
pub use table::{ModelStand, Pass, PlacedPoint, REACH, TrackPoints};
pub use walk::{NoSigns, RouteNearest, RoutePlace, RouteStretch, Signs, Told, Trackside, route_length};

use crate::words::{Described, describe};

/// The points of the train protection of a scenery, as it describes them.
pub fn track_points<'a>(
    entries: impl IntoIterator<Item = &'a Entry>,
    diagnostics: &Diagnostics,
) -> Vec<Described<TrackPoint>> {
    (entries.into_iter())
        .filter_map(|entry| {
            describe(entry, diagnostics, |kind, words, offset| {
                (kind == "trackpoint").then(|| TrackPoint::read_words(words, offset))
            })
        })
        .collect()
}
