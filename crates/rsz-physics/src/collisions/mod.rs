// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp, physics/components/bufferstops.cpp
//! Collisions, derailments and buffer stops. **Part E.**
//!
//! `rsz_dynamics` has the models (`collision`, `derailment`, `bufferstop`); here they are given the vehicles and act on them.
//! - [`hit`]: the hit of two vehicles as the original has it, and its damage,
//! - [`crush_hit`]: the hit past the buffers with `physics.collisions new`,
//! - [`crush`]: how the ends of a vehicle crush,
//! - [`struck`]: the same at one end only, hit by a vehicle another machine moves,
//! - [`pushed`]: a vehicle pushed off the track by the force at its ends,
//! - [`derail`]: the ways a vehicle leaves the rails,
//! - [`bufferstops`]: the buffer stops. The stop itself is lent to the vehicle for the frame:
//!   [`state::TrackEndState::installation`],
//! - [`repair`]: a vehicle put back on the rails and repaired.
//!
//! A hit which damages a coupler calls [`crate::couplers::damage::damage_coupler`]; the hit of couplers gone solid is
//! [`crate::couplers::force::stop_hit`].
//!
//! The commands of the derailments get a sentence of the caller about why. The original writes it into its log; a
//! [`crate::event::Message`] has no place for it, so whoever knows it writes it there.

pub mod bufferstops;
pub mod crush;
pub mod crush_hit;
pub mod derail;
pub mod hit;
pub mod pushed;
pub mod repair;
pub mod state;
pub mod struck;

use rsz_core::End;

use crate::couplers::state::CouplerState;
use crate::types::pull_sign;
use state::DerailmentState;

pub use bufferstops::buffer_stop_contact;
pub use crush::{buffer_height_at, collision_kind, crush_curve_at, crush_end, end_gives_at};
pub use crush_hit::note_meeting;
pub use derail::{
    centre_of_gravity, check_derailment, derail, derail_at_switch, derail_flank, derail_forked,
    derailment_state, is_road_wreck, leaves_track, pull_off, wreck_on_road,
};
pub use hit::collision_detect;
pub use pushed::check_pushed_off;
pub use struck::{Blow, struck};

/// A vehicle on its rails.
pub(crate) fn initial() -> DerailmentState {
    DerailmentState::default()
}

/// The force pressing an end together \[N\], 0 for one which is pulled (`compression_at`).
pub fn compression_at(coupler: &CouplerState, end: End) -> f64 {
    (pull_sign(end) * coupler.force).max(0.0)
}
