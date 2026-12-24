// SPDX-License-Identifier: MPL-2.0
//! The plain tracks the search left out of the table, in case an event closes one of them.
//!
//! The original marks a track which a `switch` event names (`iAction 0x100`) as it loads the scenery, and always has it in the
//! table. Here [`Signs::changes_speed`](crate::Signs::changes_speed) knows the tracks of `trackvel` events only, so the others are
//! kept beside the table and come into it when they are closed: a derailer put onto the line stops the train before it.

use rsz_core::TrackId;
use rsz_track::Network;
use serde::{Deserialize, Serialize};

use super::scan::length_as_set;
use super::{PointFlags, SpeedPoint, SpeedTable};

/// A plain track which said nothing of the speed when the search came by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Watched {
    /// The track.
    pub track: TrackId,
    /// How far ahead of the head its nearer end is \[m\].
    pub distance: f64,
    /// The train goes along to its end.
    pub forwards: bool,
}

impl SpeedTable {
    /// The train went on by `moved` metres. Tracks closed meanwhile come into the table, before its last place; those the train of
    /// this length has left are forgotten.
    pub(crate) fn watch(&mut self, network: &Network, moved: f64, train_length: f64) {
        let mut closed = Vec::new();
        self.watched.retain_mut(|watched| {
            watched.distance -= moved;
            if network.state(watched.track).damage & 128 != 0 {
                closed.push(*watched);
                return false;
            }
            // without a limit a track stops counting once the head is on it, as those of the table do
            let end = watched.distance + length_as_set(network, watched.track, 0);
            watched.distance >= 0.0 || (network.velocity(watched.track) >= 0.0 && end >= -train_length)
        });
        let Some(last) = self.last().filter(|_| !closed.is_empty()) else {
            return;
        };
        for watched in &closed {
            let flags = if watched.forwards {
                PointFlags::ENABLED
            } else {
                PointFlags::ENABLED.with(PointFlags::REVERSE)
            };
            let point = SpeedPoint::of_track(network, Some(watched.track), watched.distance, flags);
            self.points.insert(last, point);
        }
        // a signal at stop can be the last place: it moved on by the new ones
        for signal in [&mut self.next_signal, &mut self.next_stop_signal]
            .into_iter()
            .flatten()
        {
            if *signal >= last {
                *signal += closed.len();
            }
        }
        self.sort();
    }

    /// The way beyond this distance is searched for anew.
    pub(crate) fn forget_watched_from(&mut self, distance: f64) {
        self.watched.retain(|watched| watched.distance < distance);
    }
}
