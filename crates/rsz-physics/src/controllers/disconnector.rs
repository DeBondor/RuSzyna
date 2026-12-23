// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/motordisconnector.h
//! A diesel-electric run on a part of its motors, as with the switch OS of the SM31: fewer powered axles, and the positions
//! of the controller take the rows of `WWListEmergency`.
//!
//! The rows which list lacks were taken from `WWList` as the definition was read.

use rsz_vehicle_def::fiz::{GeneratorPosition, ShuntModeGenerator};

use super::state::MotorDisconnector;
use crate::definition::VehicleDefinition;

/// How many positions the tables have at the most, as in the original.
const POSITIONS: i32 = 33;
/// How near two rows have to be to be the same one, in 1/min and in kW.
const SAME_ROW: f64 = 0.5;

static NO_ROW: GeneratorPosition = GeneratorPosition {
    rpm: 0.0,
    power: 0.0,
    max_voltage: 0.0,
    max_current: 0.0,
    shunt_mode: ShuntModeGenerator {
        min_voltage: 0.0,
        max_voltage: 0.0,
        min_power: 0.0,
        max_power: 0.0,
    },
};

fn row(rows: &[GeneratorPosition], position: i32) -> &GeneratorPosition {
    usize::try_from(position.clamp(0, POSITIONS - 1))
        .ok()
        .and_then(|position| rows.get(position))
        .unwrap_or(&NO_ROW)
}

/// Whether the vehicle can run on a part of its motors (`IsAvailable`).
pub fn is_available(definition: &VehicleDefinition) -> bool {
    definition.fiz.diesel_electric.emergency_axles > 0
}

/// Whether the positions have rows of their own then (`HasRows`).
pub fn has_rows(definition: &VehicleDefinition) -> bool {
    !definition.fiz.diesel_electric.emergency_positions.is_empty()
}

/// The row of `WWList` of a position, whatever the vehicle runs on (`NormalRow`).
pub fn normal_row(definition: &VehicleDefinition, position: i32) -> &GeneratorPosition {
    row(&definition.fiz.diesel_electric.positions, position)
}

impl MotorDisconnector {
    /// Switches it, if the vehicle has it, and with it the powered axles (`Switch`). Whether it may be switched now, which it
    /// is only with the controller at 0, is for the caller to know.
    pub fn switch(&mut self, definition: &VehicleDefinition, on: bool) {
        self.on = on && is_available(definition);
        let all = definition.fiz.wheels.powered_axles;
        self.powered_axles = if self.on {
            definition.fiz.diesel_electric.emergency_axles.min(all)
        } else {
            all
        };
    }

    /// What a position of the controller gives now (`RowOf`): the row of `WWListEmergency` with the switch on, if the
    /// definition has that list, or else the one of `WWList`.
    pub fn row<'a>(&self, definition: &'a VehicleDefinition, position: i32) -> &'a GeneratorPosition {
        if self.on && has_rows(definition) {
            row(&definition.fiz.diesel_electric.emergency_positions, position)
        } else {
            normal_row(definition, position)
        }
    }

    /// The position whose curve of the generator (`DEGenUI`) a position takes (`GeneratorPosition`): with the switch on the one
    /// of `WWList` with the same revolutions and the same power as in `WWListEmergency`, or else its own.
    pub fn generator_position(&self, definition: &VehicleDefinition, position: i32) -> i32 {
        if !self.on || !has_rows(definition) {
            return position;
        }
        let position = position.clamp(0, POSITIONS - 1);
        let last = definition.fiz.control.main_positions.clamp(0, POSITIONS - 1);
        if position > last {
            return position;
        }
        let taken = self.row(definition, position);
        (0..=last)
            .find(|other| {
                let normal = normal_row(definition, *other);
                (normal.rpm - taken.rpm).abs() < SAME_ROW && (normal.power - taken.power).abs() < SAME_ROW
            })
            .unwrap_or(position)
    }
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::fiz::FizDef;

    use super::*;
    use crate::rig::wagon;

    fn rows(rows: &[(f64, f64)]) -> Vec<GeneratorPosition> {
        rows.iter()
            .map(|(rpm, power)| GeneratorPosition {
                rpm: *rpm,
                power: *power,
                ..GeneratorPosition::default()
            })
            .collect()
    }

    fn engine(change: impl FnOnce(&mut FizDef)) -> std::sync::Arc<VehicleDefinition> {
        let mut fiz = wagon();
        fiz.wheels.powered_axles = 6;
        fiz.control.main_positions = 3;
        fiz.diesel_electric.positions = rows(&[(500.0, 0.0), (500.0, 100.0), (600.0, 200.0), (750.0, 400.0)]);
        change(&mut fiz);
        VehicleDefinition::new("engine", fiz).unwrap()
    }

    #[test]
    fn an_engine_without_it_stays_on_all_its_motors() {
        let definition = engine(|_| {});
        let mut switch = MotorDisconnector::default();
        switch.switch(&definition, true);
        assert!(!switch.on && !is_available(&definition));
        assert_eq!(switch.powered_axles, 6);
        assert_eq!(switch.row(&definition, 3).power, 400.0);
        assert_eq!(switch.row(&definition, 40).power, 0.0);
    }

    #[test]
    fn on_four_motors_the_positions_take_their_own_rows() {
        let definition = engine(|fiz| {
            fiz.diesel_electric.emergency_axles = 4;
            fiz.diesel_electric.emergency_positions =
                rows(&[(500.0, 0.0), (500.0, 100.0), (500.4, 99.6), (600.0, 200.0)]);
        });
        let mut switch = MotorDisconnector::default();
        assert_eq!(switch.generator_position(&definition, 3), 3);
        switch.switch(&definition, true);
        assert!(switch.on);
        assert_eq!(switch.powered_axles, 4);
        assert_eq!(switch.row(&definition, 3).power, 200.0);
        // the curve of the same row of the main list
        assert_eq!(switch.generator_position(&definition, 3), 2);
        assert_eq!(switch.generator_position(&definition, 2), 1);
        assert_eq!(switch.generator_position(&definition, 0), 0);
        switch.switch(&definition, false);
        assert_eq!(
            (switch.powered_axles, switch.row(&definition, 3).power),
            (6, 400.0)
        );
    }

    #[test]
    fn without_rows_of_their_own_the_positions_keep_theirs() {
        let definition = engine(|fiz| fiz.diesel_electric.emergency_axles = 8);
        let mut switch = MotorDisconnector::default();
        switch.switch(&definition, true);
        // no more axles than there are
        assert!(switch.on && switch.powered_axles == 6);
        assert_eq!(switch.row(&definition, 3).power, 400.0);
        assert_eq!(switch.generator_position(&definition, 3), 3);
    }
}
