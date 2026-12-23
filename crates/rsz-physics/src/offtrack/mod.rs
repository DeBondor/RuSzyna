// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/derailmotion.h, vehicle/derailmotion.cpp
//! A vehicle on the ground beside the track. **Part E.**
//!
//! - [`body`]: the motion of the body, whose numbers are in [`state`],
//! - [`departure`]: how it leaves the track, the scatter between one vehicle and the next, how far it slides,
//! - [`contact`]: the contacts of two bodies, by their buffers and by their sides,
//! - [`ground`]: the ground as a mesh of triangles, and the bed of a track.
//!
//! The scenery side of it (`vehicle/dynamic/offtrack.cpp`: which triangles, which neighbours) belongs to `rsz-vehicle`, which
//! gives the ground as a [`Ground`] and calls [`begin`] and [`step`] through [`crate::Fleet::with_turn`], [`step`] once a frame
//! after the vehicles moved.

pub mod body;
pub mod contact;
pub mod departure;
pub mod ground;
pub mod state;
mod vector;

use glam::DVec3;
use rsz_core::End;

use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::unported::unported;
pub use state::LeavingCause;
use state::{BodyShape, OffTrackState, Scatter};

/// Where a vehicle can find the ground (`derail_motion::ground`).
pub trait Ground {
    /// The height of the ground at a place \[m\]: of the highest surface there at or under the ceiling. None where there is
    /// none.
    fn height(&self, x: f64, z: f64, ceiling: f64) -> Option<f64>;

    /// Whether the ground is firm, as the surface of a road which tyres slide over; into soft ground their rims dig, and trip
    /// the vehicle over.
    fn is_firm(&self, _x: f64, _z: f64) -> bool {
        true
    }
}

/// A ground level everywhere, at a height \[m\] (`flat_ground`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlatGround(pub f64);

impl Ground for FlatGround {
    fn height(&self, _x: f64, _z: f64, _ceiling: f64) -> Option<f64> {
        Some(self.0)
    }
}

/// How a vehicle left the rails (`derail_motion::start`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    /// Where it was, at the height of the rails \[m\].
    pub position: DVec3,
    /// The way its front faces.
    pub front: DVec3,
    /// The direction of the track there, which the offset across it is measured by.
    pub line: DVec3,
    /// Its speed along its front \[m/s\].
    pub speed: f64,
    /// How it leaves the track.
    pub reason: LeavingCause,
    /// The outer side of the curve under it: 1 to the left of its front, -1 to the right, 0 straight.
    pub outward: i32,
    /// The lateral acceleration of its body then, out of the curve \[m/s2\].
    pub acceleration: f64,
}

/// A vehicle on its track.
pub(crate) fn initial() -> OffTrackState {
    OffTrackState::default()
}

/// The friction along the way it goes, of its weight, for [`crate::step::compute_total_force`]. Only asked of a vehicle off its
/// track.
pub fn friction(turn: &mut Turn<'_, '_>) -> f64 {
    turn.state().off_track.friction()
}

/// The vehicle leaves the rails ([`OffTrackState::begin`]), with the ends it crushed already.
pub fn begin(
    turn: &mut Turn<'_, '_>,
    start: &Start,
    shape: &BodyShape,
    ground: &dyn Ground,
    scatter: &Scatter,
) {
    let state = turn.state_mut();
    state.off_track.begin(start, shape, ground, scatter);
    show_crush(state);
}

/// The step of a vehicle on the ground: it went a distance \[m\] along the way it goes and has the speed \[m/s\] at the end
/// ([`OffTrackState::step`]). The forces of its couplings are given before by [`OffTrackState::load_ends`].
pub fn step(turn: &mut Turn<'_, '_>, dt: f64, distance: f64, speed: f64, ground: &dyn Ground) {
    turn.state_mut().off_track.step(dt, distance, speed, ground);
}

/// The body is as much shorter as its ends are crushed.
pub(crate) fn show_crush(state: &mut VehicleState) {
    let crush = |end| state.couplers[end].crush;
    let (front, rear) = (crush(End::Front), crush(End::Rear));
    state.off_track.set_crushed(front, rear);
}

unported! {
    steps {}
    commands {}
}

#[cfg(test)]
mod ground_tests;
#[cfg(test)]
mod meeting_tests;
#[cfg(test)]
mod motion_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_ground_is_level_and_firm() {
        let ground = FlatGround(2.5);
        assert_eq!(ground.height(1000.0, -5.0, 0.0), Some(2.5));
        assert!(ground.is_firm(0.0, 0.0));
    }
}
