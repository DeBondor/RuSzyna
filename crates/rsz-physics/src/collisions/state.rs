// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h (derailment_monitor, TrackEnds)
//! Derailments, collisions and buffer stops: what the vehicle keeps of them.

use rsz_core::TrackId;
use rsz_dynamics::bufferstop::{Installation, StopNotice, StopOutcome};
use rsz_dynamics::collision::PushedMonitor;
use rsz_dynamics::derailment::{Monitor, Outcome, Reason};

use crate::offtrack::LeavingCause;
use crate::types::DerailReason;
use crate::types::state_macro::state;

state! {
    /// How the vehicle left the rails, and how near it is to that.
    pub struct DerailmentState {
        /// How long the criteria have held (`derailment_monitor`).
        pub monitor: Monitor,
        /// How long the push of the ends has held the wheels over the climbing limit (`pushed_off_monitor`).
        pub pushed_off: PushedMonitor,
        /// The distance since the criteria were last checked \[m\] (`DerailmentDistance`).
        pub distance: f64,
        /// The track the criteria were last reported on with `physics.derailment monitor`; the outer none, on no track yet
        /// (`derailment_reported`).
        pub reported_track: Option<Option<TrackId>>,
        /// How many reports there were (`derailment_reports`).
        pub reports: i32,
        /// How many crushes were reported with `physics.collisions monitor` (`crush_reports`).
        pub crush_reports: i32,
        /// Upright, on its side, or not by the physical criteria (`Derailed`).
        pub outcome: Outcome,
        /// What derailed it, by any model (`DerailedBy`).
        pub reason: Reason = Reason::None,
        /// How fast it went then \[km/h\] (`DerailVelocity`).
        pub speed: f64,
        /// The way it leaves the track (`DerailCause`).
        pub cause: LeavingCause,
        /// The lateral acceleration of its body out of the curve then \[m/s2\] (`DerailAcceleration`).
        pub acceleration: f64,
        /// The side it was pulled off to: 1 the left of its front, -1 the right, 0 the one the acceleration throws it to
        /// (`DerailSide`).
        pub side: i32,
        /// Overriding or pushed off, if a collision derailed it (`CollisionDerail`).
        pub collision: DerailReason,
    }

    /// The buffer stop ahead of an end, with nothing in between (`track_end_contact`).
    pub struct TrackEndState {
        /// Which of the stops of [`crate::Fleet::buffer_stops`] it is.
        pub stop: Option<usize>,
        /// The stop itself. The fleet lends it to the vehicle for the frame and takes it back after, so that two groups of
        /// vehicles stepped side by side never share one.
        pub installation: Option<Box<Installation>>,
        /// How far the buffers are from it along the track \[m\] at the start of the frame.
        pub gap: f64 = 10_000.0,
        /// The hit is under way.
        pub touching: bool,
        /// The speed at the first touch \[km/h\].
        pub speed: f64,
        /// The worst it came to.
        pub worst: StopOutcome,
        /// The crush of the end in it \[m\].
        pub vehicle_crush: f64,
        /// It was told of already.
        pub reported: bool,
        /// What the scenery is still to be told.
        pub pending: Option<StopNotice>,
    }
}
