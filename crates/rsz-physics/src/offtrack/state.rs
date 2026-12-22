// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/derailmotion.h (derail_motion::body)
//! A vehicle on the ground beside the track: what its motion keeps from step to step.

use glam::DVec3;
use rsz_core::ByEnd;
use serde::{Deserialize, Serialize};

use crate::types::state_macro::state;

/// How a vehicle left the rails, for the way it leaves the track (`derail_motion::cause`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LeavingCause {
    /// The flange climbed the rail.
    #[default]
    OffRails,
    /// It fell over out of the curve.
    Overturned,
    /// It ran off the end of the track: straight on.
    EndOfTrack,
    /// The coupling of a vehicle off the track pulled it off sideways.
    PulledOff,
    /// Overriding, or pushed off the track in a collision: straight on.
    Collision,
    /// A road vehicle wrecked in a road collision: off its lane on its tyres, as the hit threw it.
    Road,
}

state! {
    /// The size of the vehicle for its motion on the ground (`vehicle_shape`).
    pub struct BodyShape {
        /// Over the buffers \[m\].
        pub length: f64 = 20.0,
        /// Of the body \[m\].
        pub width: f64 = 3.0,
        /// Of the body over the rail \[m\].
        pub height: f64 = 4.0,
        /// Of its centre of gravity over the rail \[m\].
        pub centre_of_gravity: f64 = 1.5,
        /// Between the contacts of the wheels of a wheelset \[m\].
        pub contact_spacing: f64 = 1.5,
        /// Between the bogie pivots or the outer axles, which it rests on lengthwise \[m\].
        pub base: f64 = 10.0,
        /// How far the body leans on its suspension.
        pub flexibility: f64 = 0.4,
        /// The height it leans about \[m\].
        pub roll_centre: f64 = 0.5,
        /// The mass for the forces of the couplings on it \[kg\], 0: they don't move it.
        pub mass: f64,
    }

    /// What sets this vehicle apart from the others as it leaves the rails (`scatter`).
    pub struct Scatter {
        /// Added to the angle it leaves the track at \[rad\].
        pub departure: f64,
        /// The turn of its body off the way it travels \[rad\], to the left positive.
        pub yaw: f64,
        /// The kick of the leading wheels dropping off the rail \[rad/s\].
        pub yaw_rate: f64,
        /// The friction under the front half of its body, of the friction of the motion.
        pub friction_front: f64 = 1.0,
        /// Under the rear half.
        pub friction_rear: f64 = 1.0,
        /// How long after leaving the rails its leading end digs into the ballast \[s\], -1 never.
        pub dig_in: f64 = -1.0,
        /// For how long \[s\].
        pub dig_in_time: f64,
        /// The friction under the leading half then, of the friction of the motion.
        pub dig_in_friction: f64 = 1.0,
        /// The wheel which digs in: 1 the left one of the leading end, -1 the right one.
        pub dig_in_side: i32 = 1,
    }

    /// Where the body is, to draw it (`pose`).
    pub struct BodyPose {
        /// Of the middle of the vehicle, at the height of the rails under it as on a track \[m\].
        pub position: DVec3,
        /// The way its front faces.
        pub front: DVec3 = DVec3::Z,
        /// To its left.
        pub left: DVec3 = DVec3::X,
        /// Up out of its roof.
        pub up: DVec3 = DVec3::Y,
        /// How much shorter it is at its front \[m\].
        pub crushed_front: f64,
        /// How much shorter it is at its rear \[m\].
        pub crushed_rear: f64,
    }

    /// The push or pull of the coupling of an end through the step.
    pub struct EndLoad {
        /// The force \[N\].
        pub force: DVec3,
        /// Where it acts along the body \[m\].
        pub along: f64,
        /// Where it acts across the body \[m\].
        pub across: f64,
    }

    /// The motion off the track (`derail_motion::body`). The names are those of the original without the `m_`.
    pub struct OffTrackState {
        /// The vehicle is on the ground.
        pub active: bool,
        /// How it got there.
        pub reason: LeavingCause,
        /// Its size.
        pub shape: BodyShape,
        /// Half the spacing of the wheels, which it tips about \[m\].
        pub pivot: f64 = 0.75,
        /// The height the lateral force leans the body at \[m\].
        pub lever: f64 = 1.8,
        /// The distance of the centre of gravity from the wheels it tips about \[m\].
        pub reach: f64 = 1.9,
        /// The angle past which it tips over \[rad\].
        pub tip_angle: f64 = 0.4,
        /// The square of the radius of gyration about those wheels \[m2\].
        pub gyration: f64 = 5.0,
        /// The middle of the vehicle on the ground \[m\].
        pub position: DVec3,
        /// The way it goes, level (`m_front`).
        pub heading: DVec3 = DVec3::Z,
        /// The way the front of its body faces, level.
        pub axis: DVec3 = DVec3::Z,
        /// How fast it turns \[rad/s\].
        pub yaw_rate: f64,
        /// The square of the radius of gyration about the vertical \[m2\].
        pub yaw_gyration: f64 = 30.0,
        /// What sets it apart from the others.
        pub scatter: Scatter,
        /// How long since it left the rails \[s\].
        pub time: f64,
        /// How many times the heading was turned about.
        pub reversals: i32,
        /// The load across of the friction of a body going askew \[m/s2\].
        pub trip: f64,
        /// The couplings of the ends.
        pub ends: ByEnd<EndLoad>,
        /// Where it left the rails \[m\].
        pub origin: DVec3,
        /// The direction of the track there, level.
        pub line: DVec3 = DVec3::Z,
        /// How fast it falls \[m/s\], downwards negative.
        pub fall_speed: f64,
        /// On the ground, not falling.
        pub grounded: bool,
        /// The ground under it is firm.
        pub firm: bool = true,
        /// The speed sideways \[m/s\], to the left positive.
        pub lateral: f64,
        /// The rise of the ground along the heading, per metre.
        pub grade: f64,
        /// The rise along the body.
        pub pitch: f64,
        /// The rise across the body.
        pub cross: f64,
        /// The side it tips to: 1 left, -1 right, 0 upright.
        pub side: i32,
        /// How far it tipped \[rad\].
        pub tipping: f64,
        /// How fast it tips \[rad/s\].
        pub tip_rate: f64,
        /// Still on its outer wheels on the rail, tipping over out of the curve.
        pub guided: bool,
        /// The lateral acceleration of that curve \[m/s2\].
        pub guide_acceleration: f64,
        /// The speed it derailed at \[m/s\].
        pub guide_speed: f64,
        /// The side out of the curve.
        pub outward: i32,
        /// How long it has been tipping \[s\].
        pub guide_time: f64,
        /// The speed along the heading \[m/s\].
        pub speed: f64,
        /// The distance on the ground since it left the rails \[m\].
        pub travelled: f64,
        /// Where the body is.
        pub pose: BodyPose,
    }
}
