// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/drivingaid.h, vehicle/drivingaid.cpp, tests/unit/test_drivingaid.cpp
//! The numbers of the throttle and of the brakes a panel beside the picture shows.

use rsz_physics::types::INDEPENDENT_BRAKE_STEPS;
use rsz_physics::{Fleet, VehicleDefinition, VehicleState};
use rsz_vehicle_def::cab::Control;
use rsz_vehicle_def::fiz::{EimController, EngineKind};

use crate::cab::Cab;

/// What the panel has to know.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AidInput {
    /// The vehicle has one demand for the drive and the brake.
    pub has_demand: bool,
    /// Its controller sets that demand.
    pub has_joint_controller: bool,
    /// The electrodynamic brake has a lever of its own.
    pub has_split_brake: bool,
    /// The handle of the brake sets the demand of the electrodynamic brake.
    pub has_integrated_brake: bool,
    /// The demand, -1 to 1, under 0 braking.
    pub demand: f64,
    /// The lever of the electrodynamic brake, 0 to 1.
    pub dynamic_brake: f64,
    /// The positions of that lever.
    pub dynamic_brake_positions: i32,
    /// The master controller.
    pub main: i32,
    /// The second controller.
    pub second: i32,
    /// The handle of the train brake.
    pub train_brake: f64,
    /// The independent brake, 0 to 1.
    pub independent_brake: f64,
    /// The cab has a lever for the independent brake.
    pub has_independent_lever: bool,
    /// The cab has a joint controller, which brakes in its lower half.
    pub has_joint_lever: bool,
}

/// What the panel shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aid {
    /// The two numbers of the throttle.
    pub throttle: [i32; 2],
    /// The first number of the brakes: the handle, or percents of the electrodynamic brake.
    pub brake: f64,
    /// The independent brake, 0 to 10; none in a cab without a control of it.
    pub independent_brake: Option<f64>,
    /// How hard the electrodynamic brake is asked to brake \[%\], while it is.
    pub dynamic_brake: Option<i32>,
}

impl AidInput {
    fn throttle(&self) -> i32 {
        if self.has_split_brake && self.dynamic_brake > 0.0 {
            // the steps below zero the joint controller stands at
            return -(self.dynamic_brake * f64::from(self.dynamic_brake_positions)).round() as i32;
        }
        if self.has_joint_controller {
            return ((100.4 * self.demand) as i32).max(0);
        }
        self.main
    }

    /// The numbers of the panel.
    pub fn compute(&self) -> Aid {
        let braking = (-100.0 * self.demand).max(0.0);
        let has_control = self.has_independent_lever || (self.has_joint_lever && !self.has_split_brake);
        let independent = self.independent_brake * f64::from(INDEPENDENT_BRAKE_STEPS);
        let percent = braking.round() as i32;
        Aid {
            throttle: [
                self.throttle(),
                if self.has_joint_controller {
                    self.main
                } else {
                    self.second
                },
            ],
            brake: if self.has_integrated_brake {
                braking
            } else {
                self.train_brake
            },
            // left out without a control, unless it is applied all the same, by the program or by a key
            independent_brake: (has_control || self.independent_brake > 0.0).then_some(independent),
            dynamic_brake: (self.has_demand && !self.has_integrated_brake && percent > 0).then_some(percent),
        }
    }

    /// Of the vehicle the driver sits in and the one whose controllers he moves.
    fn of(
        occupied: (&VehicleDefinition, &VehicleState),
        controlled: (&VehicleDefinition, &VehicleState),
    ) -> Self {
        let has_joint_controller = occupied.0.fiz.control.eim_controller != EimController::Direct;
        let dynamic = &controlled.0.fiz.brakes.dynamic;
        Self {
            has_demand: has_joint_controller || occupied.0.engine() == EngineKind::ElectricInductionMotor,
            has_joint_controller,
            has_split_brake: dynamic.split_from_pneumatic,
            has_integrated_brake: occupied.0.fiz.control.universal.integrated_brake,
            demand: occupied.1.controllers.integrated.effective,
            dynamic_brake: controlled.1.air.brakes.electrodynamic.controller,
            dynamic_brake_positions: dynamic.controller_positions,
            main: controlled.1.controllers.main,
            second: controlled.1.controllers.second,
            train_brake: occupied.1.air.brakes.levers.handle_smooth,
            independent_brake: occupied.1.air.brakes.levers.independent,
            has_independent_lever: true,
            has_joint_lever: false,
        }
    }
}

impl Cab {
    /// The numbers of the throttle and of the brakes. None without the vehicle.
    pub fn driving_aid(&self, fleet: &Fleet) -> Option<Aid> {
        let find = |id| {
            let vehicle = fleet.vehicle(id)?;
            Some((&**vehicle.definition(), &vehicle.state))
        };
        let input = AidInput {
            has_independent_lever: self.panel.has(Control::LocalBrake),
            has_joint_lever: self.panel.has(Control::JointCtrl),
            ..AidInput::of(find(self.units.occupied)?, find(self.units.controlled)?)
        };
        Some(input.compute())
    }
}

#[cfg(test)]
mod tests;
