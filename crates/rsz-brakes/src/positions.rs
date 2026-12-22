// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.h, physics/brakes.cpp
//! The positions of the driver's valves by what they are for, and the tables of what the valves do in them.

use serde::{Deserialize, Serialize};

/// A position of the handle by its purpose. A valve says which one it is with a [`PositionTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HandlePosition {
    /// The lowest one.
    Min = 0,
    /// The highest one.
    Max = 1,
    /// The filling stroke; the running position when the valve has none.
    FillingStroke = 2,
    /// Running.
    Running = 3,
    /// Cut off, for double heading.
    CutOff = 4,
    /// The first step of braking, or holding a step.
    FirstStep = 5,
    /// The full service brake.
    FullService = 6,
    /// The emergency brake.
    Emergency = 7,
    /// The electropneumatic brake releasing, fully with one worked by the angle.
    EpRelease = 8,
    /// The electropneumatic brake holding; the same as the releasing one when a button works that brake.
    EpHold = 9,
    /// The electropneumatic brake applying, fully with one worked by the angle.
    EpBrake = 10,
}

impl HandlePosition {
    /// All of them, in the order of [`PositionTable`].
    pub const ALL: [Self; 11] = [
        Self::Min,
        Self::Max,
        Self::FillingStroke,
        Self::Running,
        Self::CutOff,
        Self::FirstStep,
        Self::FullService,
        Self::Emergency,
        Self::EpRelease,
        Self::EpHold,
        Self::EpBrake,
    ];
}

/// Where the handle of a valve stands for each purpose, in the order of [`HandlePosition::ALL`] (`pos_table`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionTable(pub [f64; 11]);

impl PositionTable {
    /// The position for this purpose.
    pub const fn get(&self, position: HandlePosition) -> f64 {
        self.0[position as usize]
    }
}

/// What a valve does with the brake pipe in a position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PipeTarget {
    /// How far it opens.
    pub speed: f64,
    /// The pressure it drives the pipe to, bar.
    pub pressure: f64,
}

const fn target(speed: f64, pressure: f64) -> PipeTarget {
    PipeTarget { speed, pressure }
}

/// The table of the FV4a, positions -2 to 6 (`BPT`).
pub const FV4A_TARGETS: [PipeTarget; 9] = [
    target(0.0, 5.0),
    target(7.0, 5.0),
    target(2.0, 5.0),
    target(4.5, 4.6),
    target(4.5, 4.2),
    target(4.5, 3.8),
    target(4.5, 3.4),
    target(4.5, 2.8),
    target(8.0, 2.8),
];

/// The table of the Matrosov 394, positions -1 to 5 (`BPT_394`).
pub const M394_TARGETS: [PipeTarget; 7] = [
    target(13.0, 10.0),
    target(5.0, 5.0),
    target(0.0, -1.0),
    target(5.0, -1.0),
    target(5.0, 0.0),
    target(5.0, 0.0),
    target(18.0, 0.0),
];

/// The row of a table which starts at position `first`. The original reads past the table for a position out of it; here
/// it is the nearest row.
pub fn target_at(table: &[PipeTarget], first: i32, position: i32) -> PipeTarget {
    let last = table.len().saturating_sub(1);
    let index = usize::try_from(position.saturating_sub(first))
        .unwrap_or(0)
        .min(last);
    table.get(index).copied().unwrap_or(target(0.0, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purposes_are_indices() {
        for (index, position) in HandlePosition::ALL.into_iter().enumerate() {
            assert_eq!(position as usize, index);
        }
        let table = PositionTable([-2.0, 6.0, -1.0, 0.0, -2.0, 1.0, 4.0, 6.0, 0.0, 0.0, 0.0]); // the FV4a/M
        assert_eq!(table.get(HandlePosition::Emergency), 6.0);
        assert_eq!(table.get(HandlePosition::FirstStep), 1.0);
    }

    #[test]
    fn rows() {
        assert_eq!(target_at(&FV4A_TARGETS, -2, -1), target(7.0, 5.0));
        assert_eq!(target_at(&FV4A_TARGETS, -2, 6), target(8.0, 2.8));
        assert_eq!(target_at(&M394_TARGETS, -1, 5), target(18.0, 0.0));
        assert_eq!(target_at(&FV4A_TARGETS, -2, i32::MAX), target(8.0, 2.8));
        assert_eq!(target_at(&FV4A_TARGETS, -2, i32::MIN), target(0.0, 5.0));
    }
}
