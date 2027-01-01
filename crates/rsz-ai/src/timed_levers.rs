// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/controls.cpp (SetTimeControllers, CheckTimeControllers)
//! The levers which work by the time they are held: pressed at the end of a look, let go at the next one.

use rsz_brakes::{HandleKind, HandlePosition, UniversalButtons};
use rsz_physics::VehicleCommand as C;
use rsz_physics::controllers::{positions, rows};
use rsz_vehicle_def::fiz::{BrakeSystem, EimController, EngineKind};

use crate::controls::{CUT_OFF, FILLING, RUNNING};
use crate::driver::Driver;
use crate::scene::Scene;
use crate::state::least_speed;

/// A brake under this is off \[positions\].
const NO_BRAKE: f64 = 0.1;

impl Driver {
    /// The master controller of the vehicle he controls to a position, a notch at a time.
    fn step_controller(&self, scene: &mut Scene<'_, '_>, position: i32) {
        let main = |scene: &Scene<'_, '_>| {
            scene
                .body(self.controlling)
                .map_or(0, |motors| motors.state.controllers.main)
        };
        while main(scene) > position && scene.command(self.controlling, C::DecMainCtrl { speed: 1 }) {}
        while main(scene) < position && scene.command(self.controlling, C::IncMainCtrl { speed: 1 }) {}
    }

    /// The driver's valve where the position of a universal controller has it, lest it should disturb that.
    fn valve_by_controller(&self, scene: &mut Scene<'_, '_>) {
        let mode = scene
            .body(self.controlling)
            .map(|motors| rows::universal(motors.definition, motors.state.controllers.main).mode);
        if let Some(mode) = mode {
            let position = f64::from(mode);
            scene.command(self.vehicle, C::BrakeLevelSet { position });
        }
    }

    /// The levers which work by the time they are held, pressed (`SetTimeControllers`).
    pub(crate) fn set_time_controllers(&mut self, scene: &mut Scene<'_, '_>) {
        let active = scene
            .body(self.vehicle)
            .is_some_and(|own| own.state.cab.active != 0);
        if self.person || !active {
            return;
        }
        if self.braking.system == BrakeSystem::Pneumatic || self.braking.force_air {
            self.set_valve(scene);
        }
        let braked_by_lever = scene.body(self.vehicle).is_some_and(|own| {
            own.definition.fiz.control.universal.integrated_local_brake
                && own.state.air.brakes.levers.independent > 0.95
        });
        if braked_by_lever {
            while self.inc_brake_eim(scene) {}
        }
        self.set_speed_buttons(scene);
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let by_list = motors.definition.fiz.control.eim_controller == EimController::List;
        let highest = motors.definition.fiz.body.max_speed;
        match motors.definition.engine() {
            EngineKind::DieselEngine if by_list => self.set_demand(scene),
            EngineKind::DieselEngine if highest > 30.0 => self.set_fill(scene),
            EngineKind::DieselElectric if by_list => self.set_electric_demand(scene),
            _ => {}
        }
        self.press_brake_buttons(scene);
    }

    /// The driver's valve for the position he has in mind.
    fn set_valve(&mut self, scene: &mut Scene<'_, '_>) {
        let handle = self.braking.handle;
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let valve = &own.state.air.brakes.handle;
        let at = |position| Some(valve.position(position));
        let pressure = own.state.individual.pipe_high_pressure
            - handle * 0.25 * own.state.individual.pipe_pressure_range();
        let over = valve.control_pressure() - pressure;
        let kind = own.definition.brakes.handle;
        let by_position = if handle == RUNNING {
            at(HandlePosition::Running)
        } else if handle == FILLING {
            at(HandlePosition::FillingStroke)
        } else if handle == CUT_OFF {
            at(HandlePosition::CutOff)
        } else {
            None
        };
        let timed = if handle > 0.0 && over > 0.05 {
            at(HandlePosition::FullService)
        } else if handle > 0.0 && over < -0.05 {
            at(HandlePosition::Running)
        } else {
            by_position
        };
        let wanted = match kind {
            HandleKind::FV4a => Some(handle),
            HandleKind::MHZ_K8P | HandleKind::MHZ_EN57 => by_position.or(Some(if handle > 4.5 {
                10.0
            } else if handle > 3.70 {
                9.0
            } else {
                ((handle * 0.4 - 0.1) / 0.15).round()
            })),
            _ if valve.base().timed => timed,
            _ => None,
        };
        if let Some(position) = wanted {
            scene.command(self.vehicle, C::BrakeLevelSet { position });
        }
    }

    /// The buttons of a speed control which count by the time they are held, 10 km/h at a time.
    fn set_speed_buttons(&mut self, scene: &mut Scene<'_, '_>) {
        let speeds = &self.speeds;
        let speed = if speeds.distance > f64::max(50.0, self.margins.farthest) {
            speeds.desired
        } else {
            least_speed(speeds.desired, speeds.next)
        };
        let speed = 10.0 * (speed * 0.1).floor();
        let Some(new_speed) = self.speed_by_time(scene) else {
            return;
        };
        if new_speed + 0.1 < speed {
            scene.command(self.vehicle, C::SetScndCtrlPos { position: 3 });
        }
        if new_speed - 0.1 > speed {
            scene.command(self.vehicle, C::SetScndCtrlPos { position: 1 });
        }
    }

    /// The speed chosen on such a speed control with its four positions, nothing for any other.
    fn speed_by_time(&self, scene: &Scene<'_, '_>) -> Option<f64> {
        let own = scene.body(self.vehicle)?;
        let control = &own.definition.fiz.control;
        let has = own.definition.engine() == EngineKind::ElectricInductionMotor
            && control.speed_control.by_time
            && control.second_positions == 4;
        has.then_some(own.state.controllers.speed_control.new_speed)
    }

    /// The demand of a diesel unit in per cent for the speed it has.
    fn set_demand(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let fiz = &motors.definition.fiz;
        let (speed, highest) = (motors.speed(), fiz.body.max_speed);
        let desired = self.speeds.desired;
        let percent = self.power.diesel_percent;
        let lockup = fiz
            .diesel
            .torque_converter
            .as_ref()
            .map_or(1.0, |converter| converter.lockup_speed);
        let config = &fiz.control.speed_control;
        let wanted = if config.present && motors.state.controllers.second > 0 {
            // the last position starts it
            if speed < 1.0 + config.start_velocity && percent > 0 {
                101
            } else {
                percent
            }
        } else if desired > lockup.min(highest / 6.0) {
            let factor = 10.0 * highest / (highest + 3.0 * speed);
            let mut share = if desired > speed {
                (desired - speed) / factor
            } else {
                0.0
            }
            .clamp(0.0, 1.0);
            if desired < 0.5 * highest && desired - speed < 10.0 {
                share = share.min(0.75);
            }
            (share * f64::from(percent)).round() as i32
        } else {
            // slowly in shunting
            percent.min(i32::from(speed < 0.99 * desired))
        };
        self.power.diesel_percent_for_speed = wanted;
        let actual = demand_percent(motors.state.controllers.integrated.effective);
        if wanted != actual {
            let up = fiz.control.main_positions;
            let lowers = |position: &i32| {
                let row = rows::universal(motors.definition, *position);
                row.target <= 0.0 && row.speed_down > 0.01
            };
            let mut down = (0..=up).rev().find(lowers).unwrap_or(0);
            if down > 0 && (actual - wanted > 50 || (wanted == 0 && actual > 10)) {
                // the one before it lowers it faster
                down -= 1;
            }
            self.step_controller(scene, if wanted > actual { up } else { down });
        }
        if self.braking.handle < NO_BRAKE {
            self.valve_by_controller(scene);
        }
    }

    /// The fill of a diesel engine on the positions which drive.
    fn set_fill(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let last = motors.definition.fiz.control.main_positions;
        let drives = |position: i32| rows::resistors(motors.definition, position).motors > 0;
        let mut first = last;
        for position in (2..=last).rev().take_while(|position| drives(*position)) {
            first = position;
        }
        let main = motors.state.controllers.main;
        if last <= first || main <= 0 || self.speeds.acceleration <= 0.0 || motors.state.body.wheels.slipping
        {
            return;
        }
        let (speed, highest) = (motors.speed(), motors.definition.fiz.body.max_speed);
        let factor = 5.0 * highest / (highest + speed);
        let lacks = (self.speeds.desired - speed).max(0.0) / factor;
        let position = (f64::from(first) + f64::from(last - first) * lacks) as i32;
        let position = position.min(last).max(first);
        let fast = speed > motors.definition.fiz.diesel.full_engage_velocity;
        if main > position || fast {
            self.step_controller(scene, position);
        }
    }

    /// The universal controller of a diesel-electric: up, held or down by the acceleration he wants.
    fn set_electric_demand(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let wanted = self.speeds.acceleration;
        if wanted < 0.0 || !motors.state.traction.main.contactors.closed {
            return;
        }
        let up = motors.definition.fiz.control.main_positions;
        let (mut keep, mut down) = (0, 0);
        for position in (0..=up).rev() {
            let row = rows::universal(motors.definition, position);
            if row.target > 0.0 {
                continue;
            }
            if row.speed_down == 0.0 {
                keep = position;
            }
            if row.speed_down > 0.01 {
                down = position;
                break;
            }
        }
        let actual = self.train.acceleration;
        let position = if wanted > actual + 0.05 {
            up
        } else if wanted < actual - 0.05 {
            down
        } else {
            keep
        };
        self.step_controller(scene, position);
    }

    /// The universal buttons of the brake, by what the definition lets each do.
    fn press_brake_buttons(&mut self, scene: &mut Scene<'_, '_>) {
        let filling = (UniversalButtons::HIGH_PRESSURE | UniversalButtons::OVERLOAD).bits();
        if (self.braking.handle - FILLING).abs() < 0.5 {
            self.braking.buttons |= filling;
        } else {
            self.braking.buttons &= !filling;
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let actions = own.definition.fiz.brakes.universal_buttons;
        for (button, action) in (0_u8..).zip(actions) {
            let on = self.braking.buttons & action.cast_unsigned() != 0;
            scene.command(self.vehicle, C::UniversalBrakeButton { button, on });
        }
    }

    /// Those levers let go (`CheckTimeControllers`).
    pub(crate) fn check_time_controllers(&mut self, scene: &mut Scene<'_, '_>) {
        let active = scene
            .body(self.controlling)
            .is_some_and(|motors| motors.state.cab.active != 0);
        if self.person || !active {
            return;
        }
        self.release_valve(scene);
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let (main, demand) = (
            own.state.controllers.main,
            own.state.controllers.integrated.demand,
        );
        // the position which holds would keep the power of before, with the cruise control drawing from it
        let holds_off = self.holds_power_off(scene);
        let emergency = positions::emergency_positions(own.definition);
        let position = match own.definition.fiz.control.eim_controller {
            EimController::Pace if main > 3 => Some(if holds_off { 3 } else { 5 }),
            EimController::Pace if main < 3 => Some(1),
            EimController::Elf if demand > 0.0 => Some(if holds_off { 2 } else { 3 } + emergency),
            EimController::Elf if demand < 0.0 => Some(2 + emergency),
            _ => None,
        };
        if let Some(position) = position {
            scene.command(self.vehicle, C::SetMainCtrlPos { position });
        }
        if self.speed_by_time(scene).is_some() {
            scene.command(self.vehicle, C::SetScndCtrlPos { position: 2 });
        }
        self.release_demand(scene);
    }

    fn release_valve(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let valve = &own.state.air.brakes.handle;
        let electric = self.braking.system == BrakeSystem::ElectroPneumatic && !self.braking.force_air;
        let wanted = if electric {
            valve.base().timed_ep.then_some(HandlePosition::EpHold)
        } else {
            // the other branch of the original takes only the air brake
            let by_air = self.braking.system == BrakeSystem::Pneumatic || self.braking.force_air;
            (by_air && valve.base().timed).then_some(if self.braking.handle > 0.0 {
                HandlePosition::FirstStep
            } else {
                HandlePosition::Running
            })
        };
        if let Some(position) = wanted.map(|position| valve.position(position)) {
            scene.command(self.vehicle, C::BrakeLevelSet { position });
        }
    }

    /// The universal controller of a diesel unit back to where it keeps the demand it has.
    fn release_demand(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let control = &motors.definition.fiz.control;
        if motors.definition.engine() != EngineKind::DieselEngine
            || control.eim_controller != EimController::List
            || self.braking.handle >= NO_BRAKE
        {
            return;
        }
        let last = control.main_positions;
        let keeps = |position: &i32| {
            let row = rows::universal(motors.definition, *position);
            row.target <= 0.0 && row.speed_down < 0.01
        };
        let neutral = (0..=last).rev().find(keeps).unwrap_or(last - 1);
        let actual = demand_percent(motors.state.controllers.integrated.effective);
        let wanted = self.power.diesel_percent_for_speed;
        let main = motors.state.controllers.main;
        if (actual >= wanted && main > neutral) || (actual <= wanted && main < neutral) {
            self.step_controller(scene, neutral);
        }
        self.valve_by_controller(scene);
    }
}

/// The demand of an integrated controller in per cent, as the original cuts it off.
fn demand_percent(effective: f64) -> i32 {
    (100.4 * effective) as i32
}
