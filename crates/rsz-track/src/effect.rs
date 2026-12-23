// SPDX-License-Identifier: MPL-2.0
//! What the tracks ask of the rest of the simulation. The tracks themselves run no events and touch no vehicles.

use rsz_core::{EventId, TrackId, VehicleId};
use serde::{Deserialize, Serialize};

use crate::section::SectionId;

/// Something to be done by who moves the simulation on, in the order given.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Effect {
    /// An event to be queued.
    Event {
        /// The event.
        event: EventId,
        /// Who set it off.
        vehicle: Option<VehicleId>,
        /// If this one still waits in the queue, the event goes after it.
        behind: Option<EventId>,
    },
    /// A section was taken or left. The second value of its memory cell becomes `value | 1`, or `value & !0xff`; as whole
    /// numbers.
    Section {
        /// The section.
        section: SectionId,
        /// Whether it is taken.
        busy: bool,
    },
    /// A vehicle ran onto a track with something to say about the current: [`crate::Track::overhead`].
    Overhead {
        /// The vehicle.
        vehicle: VehicleId,
        /// The value of the track.
        value: f32,
    },
    /// A vehicle ran through a switch set the other way, and the switch is damaged. See [`crate::fork`].
    RunThrough {
        /// The switch.
        track: TrackId,
        /// The vehicle.
        vehicle: VehicleId,
    },
    /// A vehicle derails: it ran through a switch with a movable nose, which its wheels can't push over.
    Derailed {
        /// The switch.
        track: TrackId,
        /// The vehicle.
        vehicle: VehicleId,
    },
    /// The path of a track moved: a turntable turned, or the heat bent it. What stands on it has to be placed again, and it has
    /// to be drawn anew.
    Moved {
        /// The track.
        track: TrackId,
    },
}
