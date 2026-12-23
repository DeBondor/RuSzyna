// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h (RList, UniCtrlList, motor_param)
//! The rows of the tables of the definition by the position of a controller or of a camshaft.
//!
//! The original has tables of a fixed size filled with zeros. A row which the definition doesn't give, or which lies outside
//! of the table, is all zeros here too.

use rsz_vehicle_def::fiz::{MotorCurve, ResistorPosition, UniversalPosition};

use crate::definition::VehicleDefinition;
use crate::types::MOTOR_ROWS;

static NO_RESISTORS: ResistorPosition = ResistorPosition {
    relay: 0,
    resistance: 0.0,
    branches: 0,
    motors: 0,
    auto_switch: false,
    shunt_stage: 0,
};

static NO_MOTOR: MotorCurve = MotorCurve {
    mfi: 0.0,
    m_isat: 0.0,
    mfi0: 0.0,
    fi: 0.0,
    isat: 0.0,
    fi0: 0.0,
    auto_switch: false,
};

static NO_POSITION: UniversalPosition = UniversalPosition {
    mode: 0,
    min: 0.0,
    max: 0.0,
    target: 0.0,
    speed_up: 0.0,
    speed_down: 0.0,
    return_position: 0,
    next_fast: 0,
    previous_fast: 0,
};

fn row<T>(table: &[T], position: i32) -> Option<&T> {
    table.get(usize::try_from(position).ok()?)
}

/// What a position of the camshaft does (`RList`).
pub fn resistors(definition: &VehicleDefinition, position: i32) -> &ResistorPosition {
    row(&definition.fiz.series.resistors, position).unwrap_or(&NO_RESISTORS)
}

/// The curves of the motors at a stage of the field shunting, or a gear (`motor_param`). A stage past the table is taken as
/// its last one.
pub fn motor(definition: &VehicleDefinition, stage: i32) -> &MotorCurve {
    let last = i32::try_from(MOTOR_ROWS).unwrap_or(i32::MAX);
    row(&definition.fiz.series.motor, stage.clamp(0, last)).unwrap_or(&NO_MOTOR)
}

/// What a position of the universal controller does (`UniCtrlList`).
pub fn universal(definition: &VehicleDefinition, position: i32) -> &UniversalPosition {
    row(&definition.fiz.control.universal.positions, position).unwrap_or(&NO_POSITION)
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::fiz::{MotorCurve, ResistorPosition};

    use super::*;
    use crate::rig::wagon;

    #[test]
    fn a_row_which_isnt_there_is_empty() {
        let mut fiz = wagon();
        fiz.series.resistors = vec![ResistorPosition {
            resistance: 7.0,
            ..ResistorPosition::default()
        }];
        let definition = VehicleDefinition::new("engine", fiz).unwrap();
        assert_eq!(resistors(&definition, 0).resistance, 7.0);
        for position in [-1, 1, 64, 65, i32::MAX, i32::MIN] {
            assert_eq!(resistors(&definition, position), &ResistorPosition::default());
        }
        assert_eq!(universal(&definition, 3).speed_up, 0.0);
    }

    #[test]
    fn a_stage_of_the_field_stays_in_the_table() {
        // tests/unit/test_motor_param_bounds.cpp: the table has eleven rows, the stage is kept within them
        let mut fiz = wagon();
        fiz.series.motor = (0..11)
            .map(|stage| MotorCurve {
                fi: f64::from(stage) + 100.0,
                ..MotorCurve::default()
            })
            .collect();
        let definition = VehicleDefinition::new("engine", fiz).unwrap();
        for (stage, fi) in [
            (0, 100.0),
            (4, 104.0),
            (10, 110.0),
            (11, 110.0),
            (99, 110.0),
            (-1, 100.0),
        ] {
            assert_eq!(motor(&definition, stage).fi, fi, "stage {stage}");
        }
    }
}
