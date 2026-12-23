// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/signalcell.h, signalling/signalcell.cpp
//! The memory cell of a signal: the words in which the sceneries of today tell drivers what a signal shows.

use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

use super::indication::{Authority, Expectation, Indication, Shunting, SignalKind, SpeedLimit};

/// The value of a cell for the speed of the line, and for what the signal doesn't tell.
pub(super) const NO_LIMIT: f64 = -1.0;

/// What the memory cell of a signal (`<name>_sem_mem`) holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SignalCell {
    /// The command a driver reads.
    pub command: Name,
    /// Its values.
    pub values: [f64; 2],
}

impl SignalCell {
    /// Of the command and its values.
    pub fn new(command: &str, first: f64, second: f64) -> Self {
        Self {
            command: command.into(),
            values: [first, second],
        }
    }
}

/// What a template writes and lights otherwise than the system does for an aspect.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AspectOverride {
    /// The cell.
    pub cell: Option<SignalCell>,
    /// The lamps as the lights event writes them. Empty: as the system lights them.
    pub lights: Vec<i32>,
}

/// The values of the cell which the indication doesn't give.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellContext {
    /// The speed of the shunting given by the one who set the signal, km/h, where the signal itself gives none.
    pub shunting_speed: i32,
    /// From a warning disc to what it warns of, metres.
    pub distance: f64,
}

impl Default for CellContext {
    fn default() -> Self {
        Self {
            shunting_speed: 25,
            distance: 500.0,
        }
    }
}

fn speed_value(speed: Option<SpeedLimit>) -> f64 {
    match speed {
        Some(SpeedLimit::Kmh(speed)) => f64::from(speed),
        Some(SpeedLimit::Line) | None => NO_LIMIT,
    }
}

fn ahead_value(ahead: Expectation) -> f64 {
    match ahead {
        Expectation::Stop => 0.0,
        Expectation::Speed(speed) => f64::from(speed),
        // S3 of the automatic block tells of two free blocks, for which the templates write 100
        Expectation::BlocksFree(_) => 100.0,
        Expectation::LineSpeed | Expectation::Proceed | Expectation::Unknown => NO_LIMIT,
    }
}

/// The cell which tells what a signal of the kind shows. A repeater has none, nor a cancelled signal.
pub fn cell_of(told: &Indication, kind: SignalKind, context: CellContext) -> Option<SignalCell> {
    let crossing = told.crossing_speed.map_or(NO_LIMIT, f64::from);
    let (command, first, second) = match kind {
        SignalKind::Repeater => return None,
        SignalKind::Distant => (
            "SetProximityVelocity",
            context.distance,
            ahead_value(told.ahead),
        ),
        SignalKind::Crossing => ("PointVelocity", crossing, context.distance),
        // the trains and the shunting share the one command of the cell
        _ => match told.train {
            Authority::Stop | Authority::None if told.shunting == Shunting::Permitted => {
                let speed = told.shunting_speed.unwrap_or(context.shunting_speed);
                ("ShuntVelocity", f64::from(speed), 0.0)
            }
            Authority::None if told.shunting == Shunting::Forbidden => ("ShuntVelocity", 0.0, 0.0),
            Authority::None => return None,
            Authority::Stop => ("SetVelocity", 0.0, 0.0),
            // the driver goes on at 20 km/h
            Authority::StopThenOnSight => ("SetVelocity", 0.0, 20.0),
            // the last signal of the automatic block gives no speed when it is dark: that of one at stop
            Authority::OnSight if told.speed.is_none() => ("SetVelocity", 20.0, 0.0),
            Authority::OnSight => ("SetVelocity", speed_value(told.speed), 0.0),
            Authority::Proceed => ("SetVelocity", speed_value(told.speed), ahead_value(told.ahead)),
        },
    };
    Some(SignalCell::new(command, first, second))
}
