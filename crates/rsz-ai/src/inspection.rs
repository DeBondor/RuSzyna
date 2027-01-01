// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/consist.cpp (AutoRewident, reinspect_brakes)
//! The inspector of the train: sets its brakes, and reckons what they give.

use rsz_brakes::{BrakeDelays, BrakeSystem, OperatingModes};
use rsz_core::{End, VehicleId};
use rsz_physics::VehicleCommand as C;
use rsz_physics::body::braking::force_at_ratio;
use rsz_physics::types::HAND_BRAKE_NOTCHES;
use rsz_vehicle_def::fiz::{Couplings, EngineKind};

use crate::brake_setting::{self, TrainSetting};
use crate::driver::Driver;
use crate::orders::Orders;
use crate::scene::{Body, Scene};
use crate::state::{BRAKE_TABLE_ROWS, BrakeTable};

/// The modes of the brake, one after another.
const MODES: [OperatingModes; 4] = [
    OperatingModes::PS,
    OperatingModes::PN,
    OperatingModes::EP,
    OperatingModes::MED,
];
/// With this and more in the first position of the handle a goods train is a heavy one \[m/s2\].
const HEAVY_BRAKE: f64 = 0.4;
/// And with this mass of a vehicle \[kg\].
const HEAVY_VEHICLE: f64 = 50_000.0;

impl Driver {
    /// Sets the brakes of the train and reckons what they give (`AutoRewident`).
    pub(crate) fn auto_rewident(&mut self, scene: &mut Scene<'_, '_>) {
        let orders = self.assignment.list.current();
        let vehicles = scene.from_head(self.train.ends[End::Front]);
        let is_passenger = self.set_brakes(scene, &vehicles);
        if !self.person {
            for mode in MODES {
                let has = scene
                    .body(self.vehicle)
                    .is_some_and(|own| own.definition.brakes.available_modes.contains(mode));
                if has {
                    scene.command(self.vehicle, C::SetBrakeOperatingMode { mode });
                }
            }
        }
        // the row of the speed of now stays until the next look
        let braking = &mut self.braking;
        let (first, quarter) = (braking.table.first[0], braking.table.quarter[0]);
        braking.table = BrakeTable::default();
        (braking.table.first[0], braking.table.quarter[0]) = (first, quarter);

        let inductive = scene
            .body(self.controlling)
            .is_some_and(|motors| motors.definition.engine() == EngineKind::ElectricInductionMotor);
        if orders.any(Orders::SHUNTING) {
            self.braking.threshold = self.usual_threshold(scene);
            if self.is_emu(scene) && inductive {
                // they have to begin a bit sooner than those with series motors
                self.braking.threshold += 0.10;
            }
            self.braking.nominal_threshold = self.braking.threshold;
        }
        self.braking.system = self.brake_system(scene);
        if !self.person {
            let on = self.braking.system == rsz_vehicle_def::fiz::BrakeSystem::ElectroPneumatic;
            scene.command(self.vehicle, C::EpFuseSwitch { on });
        }
        if brake_setting::runs_as_train(orders) {
            self.reckon_brakes(scene, &vehicles, is_passenger, inductive);
        }
    }

    /// Gives each vehicle its setting, and lets the hand brakes and the spring brakes go. Whether the train counts as one for
    /// passengers; a light engine does.
    fn set_brakes(&mut self, scene: &mut Scene<'_, '_>, vehicles: &[VehicleId]) -> bool {
        let described: Vec<brake_setting::Vehicle> = vehicles
            .iter()
            .filter_map(|id| {
                let driven = *id == self.vehicle;
                // a person drives by the cab even while another one leads
                let crew = scene.others.get(id);
                let crew_drives =
                    crew.is_some_and(|crew| crew.flags.primary || crew.flags.banks || crew.person);
                let controlled = (scene.around.vehicles).are_connected(*id, self.vehicle, Couplings::CONTROL);
                let working = brake_setting::works(driven, crew_drives, controlled);
                Some(brake_setting::describe(&scene.body(*id)?, driven, working))
            })
            .collect();
        let as_train = brake_setting::runs_as_train(self.assignment.list.current());
        let choices = if scene.around.settings.brakes_by_the_rules {
            brake_setting::choose(&described, as_train)
        } else {
            brake_setting::choose_as_before(&described)
        };
        let standstill = scene
            .body(self.vehicle)
            .is_some_and(|own| brake_setting::at_standstill(own.speed()));
        let mut left = false;
        for (id, choice) in vehicles.iter().zip(choices) {
            if self.person && *id == self.vehicle {
                // his own he sets himself
                continue;
            }
            left |= brake_setting::apply(scene, *id, choice, standstill);
            let speed = HAND_BRAKE_NOTCHES;
            scene.command(*id, C::DecManualBrakeLevel { speed });
            scene.command(*id, C::ReleaseSpringBrake);
        }
        self.braking.reinspect = left;
        TrainSetting::by_rules(&described).is_passenger()
    }

    /// The deceleration the brakes of the train give by the speed, and what he goes by with them.
    fn reckon_brakes(
        &mut self,
        scene: &Scene<'_, '_>,
        vehicles: &[VehicleId],
        is_passenger: bool,
        inductive: bool,
    ) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let speed_step = own.definition.fiz.body.max_speed * 0.5 / BRAKE_TABLE_ROWS as f64;
        let row_speed = |row: usize| speed_step * (1 + 2 * row) as f64;
        // one whose brake is cut out adds its mass only
        let brakes =
            |body: &Body<'_>| !scene.around.settings.brakes_by_the_rules || !brake_setting::is_cut_out(body);
        let mut table = BrakeTable {
            first: [0.0; BRAKE_TABLE_ROWS + 1],
            quarter: [0.0; BRAKE_TABLE_ROWS + 1],
        };
        for body in vehicles.iter().filter_map(|id| scene.body(*id)).filter(brakes) {
            for row in 0..BRAKE_TABLE_ROWS {
                let force = |ratio| force_at_ratio(body.definition, body.state, ratio, row_speed(row));
                table.first[row + 1] += force(0.25);
                table.quarter[row + 1] += force(1.0);
            }
        }
        let mass = self.train.mass;
        for row in 0..BRAKE_TABLE_ROWS {
            table.quarter[row + 1] -= table.first[row + 1];
            table.first[row + 1] /= mass;
            table.first[row + 1] += 0.001 * row_speed(row);
            table.quarter[row + 1] /= 12.0 * mass;
        }
        (table.first[0], table.quarter[0]) = (self.braking.table.first[0], self.braking.table.quarter[0]);
        self.braking.table = table;

        let on_g = own.state.air.brakes.delay_setting.contains(BrakeDelays::G);
        let (is_train, is_emu, is_dmu) = (self.is_train(scene), self.is_emu(scene), self.is_dmu(scene));
        let count = f64::from(self.train.vehicles);
        let train = &mut self.train;
        train.passenger = is_train && !is_emu && !is_dmu && !on_g;
        train.cargo = is_train && on_g;
        train.heavy_cargo = train.cargo
            && table.first[1] > HEAVY_BRAKE
            && train.vehicles > train.engines
            && mass / count > HEAVY_VEHICLE;

        let (first, quarter) = (table.first[BRAKE_TABLE_ROWS], table.quarter[BRAKE_TABLE_ROWS]);
        let with = |quarters: f64| -first - quarters * quarter;
        let length = train.length;
        let electric = self.braking.system == rsz_vehicle_def::fiz::BrakeSystem::ElectroPneumatic;
        let (threshold, reaction) = if is_emu {
            let most = if inductive { -0.60 } else { -0.75 };
            (f64::max(most, with(if electric { 8.0 } else { 4.0 })), 0.25)
        } else if is_dmu {
            (f64::max(-0.75, with(8.0)), 0.25)
        } else if is_passenger {
            (with(4.0), 1.00 + length * 0.004)
        } else {
            (with(1.0), 1.00 + length * 0.005)
        };
        let braking = &mut self.braking;
        braking.initial_level = if self.train.cargo { 1.25 } else { 1.00 };
        braking.level_step = 0.25;
        braking.nominal_threshold = threshold;
        braking.threshold = threshold;
        braking.reaction = reaction;
    }

    /// Looks at the brakes again once the train stands, if one was left to be cut out (`reinspect_brakes`). A train formed by
    /// coupling is looked at as the buffers meet, faster than a standstill.
    pub(crate) fn reinspect_brakes(&mut self, scene: &mut Scene<'_, '_>) {
        if !self.braking.reinspect {
            return;
        }
        if !brake_setting::runs_as_train(self.assignment.list.current()) {
            self.braking.reinspect = false;
            return;
        }
        let speed = scene.body(self.vehicle).map_or(0.0, |own| own.speed());
        if brake_setting::at_standstill(speed) {
            self.auto_rewident(scene);
        }
    }

    /// Whether the brake of a vehicle is a working one, of a train (`hasWorkingTrainBrake`).
    pub(crate) fn has_working_train_brake(body: &Body<'_>) -> bool {
        body.definition.brakes.system != BrakeSystem::Individual
            && body.definition.fiz.brakes.max_cylinder_pressure.loaded > 0.0
            && !brake_setting::is_cut_out(body)
    }
}
