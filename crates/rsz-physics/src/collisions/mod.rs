// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp, physics/components/bufferstops.cpp
//! Collisions, derailments and buffer stops. **Part E.**
//!
//! `rsz_dynamics` has the models (`collision`, `derailment`, `bufferstop`); here they are given the vehicles and act on them.
//! What is to be ported into this directory:
//!
//! | C++ | what |
//! | --- | --- |
//! | `collisions.cpp`: hits | `CollisionDetect`, `legacyHitDamage`, `crush_hit`, `note_meeting`, `check_pushed_off`, `CrushEnd`, `EndGivesAt`, `crush_curve_at`, `buffer_height_at`, `collision_kind` |
//! | `collisions.cpp`: derailments | `Derail`, `derail`, `derail_in_collision`, `derail_forked`, `derail_at_switch`, `DerailFlank`, `pull_off`, `WreckOnRoad`, `RoadWreck`, `check_derailment`, `DerailmentState`, `centre_of_gravity`, `noteDerailment`, `leaves_track`, `tear_brake_hoses` |
//! | `bufferstops.cpp` | `buffer_stop_contact` with what it calls. The stop itself is lent to the vehicle for the frame: [`state::TrackEndState::installation`] |
//!
//! A hit which damages a coupler calls [`crate::couplers::damage::damage_coupler`]; the hit of couplers gone solid is
//! [`crate::couplers::force::stop_hit`]. Done already, in [`repair`]: a vehicle put back on the rails and repaired.

pub mod repair;
pub mod state;

use rsz_core::End;
use rsz_dynamics::derailment::Reason;

use crate::couplers::state::CouplerState;
use crate::input::{TrackShape, TrackSurface};
use crate::types::{DerailReason, pull_sign};
use crate::unported::unported;
use state::DerailmentState;

/// A vehicle on its rails.
pub(crate) fn initial() -> DerailmentState {
    DerailmentState::default()
}

/// The force pressing an end together \[N\], 0 for one which is pulled (`compression_at`).
pub fn compression_at(coupler: &CouplerState, end: End) -> f64 {
    (pull_sign(end) * coupler.force).max(0.0)
}

unported! {
    steps {
        /// The hit of an end whose springs went solid ([`CouplerState::collides`]): it changes the speeds and the accelerations
        /// of both vehicles, and may crush, break and derail.
        "collisions.cpp: CollisionDetect" fn collision_detect(end: End, dt: f64) -> () = ();
        /// The end met the neighbour from outside, so what they do inside each other is a hit.
        "collisions.cpp: note_meeting" fn note_meeting(end: End, dt: f64) -> () = ();
        /// The ends pressing on each other lift the wheels over the rail, in a step of a distance \[m\].
        "collisions.cpp: check_pushed_off" fn check_pushed_off(dt: f64, distance: f64) -> () = ();
        /// The criteria of the derailment on the track of this frame, over the distance since they were last checked \[m\].
        "collisions.cpp: check_derailment" fn check_derailment(shape: &TrackShape, track: &TrackSurface, distance: f64) -> () = ();
        /// The buffer stops ahead of the ends press back, crush and stop the vehicle.
        "bufferstops.cpp: buffer_stop_contact" fn buffer_stop_contact(dt: f64) -> () = ();
        /// The vehicle derails by the model of the original. Nothing for one which is derailed already.
        "collisions.cpp: Derail" fn derail(reason: DerailReason) -> () = ();
    }
    commands {
        /// [`crate::VehicleCommand::DerailFlank`].
        "collisions.cpp: DerailFlank" fn derail_flank(side: i32, acceleration: f64, why: &str);
        /// [`crate::VehicleCommand::DerailAtSwitch`].
        "collisions.cpp: derail_at_switch" fn derail_at_switch(side: i32, reason: Reason, why: &str);
        /// [`crate::VehicleCommand::DerailForked`].
        "collisions.cpp: derail_forked" fn derail_forked(side: i32, why: &str);
        /// [`crate::VehicleCommand::PullOff`].
        "collisions.cpp: pull_off" fn pull_off(side: i32, acceleration: f64, why: &str);
        /// [`crate::VehicleCommand::WreckOnRoad`].
        "collisions.cpp: WreckOnRoad" fn wreck_on_road(why: &str);
        /// [`crate::VehicleCommand::CrushEnd`].
        "collisions.cpp: CrushEnd" fn crush_end(end: End, depth: f64, why: &str);
    }
}
