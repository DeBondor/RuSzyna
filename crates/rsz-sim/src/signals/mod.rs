// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): docs/signalling.md in what a signal means and which follows which, widgets/map.cpp in the tools of an instructor
//! The signals of a scenery as signals: what each means now, what lies ahead of it, which route leads from one to another, and routes a
//! dispatcher sets.
//!
//! - [`Signals`] is what never changes: the signals found among the events, where they stand, and how the scenery itself throws its
//!   switches and sets its routes.
//! - [`Simulation::signal_shown`], [`Simulation::signal_ahead`] and [`Simulation::signals_ahead_of`] say how they are now.
//! - [`Simulation::way_between`] is the way from one to another, and [`Action::Route`](crate::Action::Route) sets one: the switches are thrown and
//!   locked, the signal is cleared, and behind the train all is let go again ([`SetRoute`]).
//! - A scenery asks for a route by a memory cell of the name [`ASKING_CELL`].
//! - [`Instruction`] is what an instructor does: an obstacle, a signal of a train, a command, a lamp.
//!
//! The events of the scenery stay the truth. A signal is cleared by its own event and a switch is thrown by the scenery's own one where it
//! has any, so that its cells know of it. A route which the scenery's own conditions hold back isn't set, and one the scenery throws a switch
//! out of is given up. Where nobody sets a route nothing here does anything.

mod asked;
#[cfg(feature = "net")]
mod beside;
mod line;
mod meaning;
mod routes;
#[cfg(test)]
mod tests;
mod tools;
mod way;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId, VehicleId};
use rsz_events::signalling::switches_thrown;
use serde::{Deserialize, Serialize};

use crate::sim::Simulation;

pub use asked::ASKING_CELL;
#[cfg(feature = "net")]
pub use beside::DispatchNews;
pub use line::{SignalPlace, Signals};
pub use meaning::Ahead;
pub use routes::{Dispatch, RouteNews, SetRoute, Stage};
pub use tools::{COMMANDS, OBSTACLE_BANK, Obstacle, next_lamp_state, obstacle_bank};
pub use way::{Element, Leg, Way};

/// What a route is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RouteKind {
    /// A train: all of the way has to be free.
    Train,
    /// Shunting: vehicles may stand on the way, but not on its switches.
    Shunting,
}

/// Where a route leads. A signal is meant by the memory cell drivers read it from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RouteGoal {
    /// To a signal for the same way.
    Signal(MemCellId),
    /// To the end of a track, where no signal stands.
    Track(TrackId),
}

/// What a dispatcher orders.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RouteOrder {
    /// To set a route. Signals between are cleared as well, one after another.
    Set {
        /// For what.
        kind: RouteKind,
        /// The signal it begins at.
        from: MemCellId,
        /// Where it leads.
        to: RouteGoal,
        /// A track it has to go over, where there is more than one way.
        via: Option<TrackId>,
    },
    /// To take a route back, by its number.
    Cancel(u32),
}

/// A signal a train shows by order of an instructor. The original only keeps in mind what was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrainSignal {
    /// The lights as they belong to the train.
    Usual,
    /// Pc6.
    Pc6,
    /// A1.
    A1,
}

/// What an instructor does from the map. Only whoever leads the session may.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Instruction {
    /// Puts an obstacle down.
    Obstacle {
        /// What it is called on the map.
        name: String,
        /// The model as in a scenery: `node -1 0 none model 0 0 0 0 file.t3d none endmodel`.
        model: String,
        /// Where.
        position: DVec3,
    },
    /// Takes an obstacle away, by its number.
    Clear(u32),
    /// Has the driver of a train show a signal.
    TrainSignal {
        /// A vehicle of the train.
        vehicle: VehicleId,
        /// Which.
        signal: TrainSignal,
    },
    /// Gives the driver of a train a command by its name, see [`COMMANDS`].
    Command {
        /// The vehicle he is in.
        vehicle: VehicleId,
        /// The command.
        text: String,
        /// Its numbers.
        values: [f64; 2],
    },
    /// Sets one lamp of a model. Drivers go by the memory cell and aren't told.
    Lamp {
        /// The model.
        model: InstanceId,
        /// Which lamp, from 0.
        lamp: u8,
        /// 0 off, 1 on, 2 blinking.
        state: u8,
    },
}

impl Instruction {
    /// The vehicle it is for, where the machine which moves it has to carry it out.
    pub fn vehicle(&self) -> Option<VehicleId> {
        match self {
            Self::TrainSignal { vehicle, .. } | Self::Command { vehicle, .. } => Some(*vehicle),
            _ => None,
        }
    }
}

impl Simulation {
    /// What a dispatcher and an instructor have set goes on by a frame, once the events of the scenery have run.
    pub(crate) fn step_dispatch(&mut self) {
        self.hear_scenery();
        self.step_routes();
        self.step_obstacles();
    }

    /// Whether an event would throw a switch out of a route which is set. Players are kept from that; the scenery itself isn't.
    pub(crate) fn is_against_routes(&self, event: EventId) -> bool {
        if self.dispatch.routes().is_empty() {
            return false;
        }
        let mut thrown = switches_thrown(&self.content.program, event).into_iter();
        thrown.any(|(track, path)| {
            let mut held = self.dispatch.holds(track).into_iter().flat_map(SetRoute::locked);
            held.any(|element| element.track == track && element.path != path)
        })
    }
}
