// SPDX-License-Identifier: MPL-2.0
//! Tracks which events have hidden.

use rsz_core::TrackId;

use super::Look;

impl Look {
    /// Leaves tracks out of every chunk: their rails, what the rails lie on, and their buffer stops. Those beside them stay as they are.
    /// To be called after [`Look::refresh`], which no longer finds the chunks of a track which was left out.
    pub fn leave_out(&mut self, is_hidden: impl Fn(TrackId) -> bool) {
        let rails = &self.world.rails;
        for plan in &mut self.chunks {
            plan.stretches.retain(|(track, _)| !is_hidden(rails[*track].id));
        }
    }
}
