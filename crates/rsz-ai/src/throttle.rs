// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/controls.cpp (IncSpeed, DecSpeed, ZeroSpeed, IncSpeedEIM, DecSpeedEIM, SpeedSet, SpeedCntrl), vehicle/ai/speed.cpp (ESMVelocity)
//! The hands on the controllers of the drive, for every kind of engine.

use rsz_core::math;
use rsz_physics::VehicleCommand as C;
use rsz_physics::body::adhesion::adhesive;
use rsz_physics::commands::WireCommand;
use rsz_physics::controllers::field_shunting::{Attempt, ButtonStep, ShuntButton, button_step};
use rsz_physics::controllers::speed_control::{is_engaged, is_separate};
use rsz_physics::controllers::{connectors, positions, rows};
use rsz_physics::electrics::sources::{collector_max_voltage, collector_min_voltage};
use rsz_physics::traction::cut;
use rsz_physics::traction::series::momentum_excited;
use rsz_vehicle_def::fiz::{Couplings, EimController, EngineKind, SourceKind, TrainKind};

use crate::driver::Driver;
use crate::hints::Hint;
use crate::math::lerp;
use crate::notching::Step;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::state::least_speed;
use crate::universal_positions;

/// So long he holds the controller of a multiple unit after each position \[s\].
const HOLDS: f64 = 5.0;
/// Under this resistance a position is one to run on \[ohm\].
const NO_RESISTANCE: f64 = 0.01;
/// The share of the setting of the overload relay he goes up to.
const CURRENT_SHARE: f64 = 0.9;
/// The share of the grip of the wheels he counts on.
const GRIP_SHARE: f64 = 0.85;

/// What he goes by with the resistors and the shunts of series motors (`increaseSpeedSeriesMotor`).
struct SeriesPlan {
    /// The overload relay is to have its high setting.
    high_threshold: bool,
    /// He shunts the field, else he goes on with the master controller.
    shunts: bool,
    /// The least voltage of the vehicle, and that under which the motors stay in series \[V\].
    least_voltage: f64,
    series_voltage: f64,
}

impl Driver {
    /// A command for the vehicle whose engine he controls.
    fn drive(&self, scene: &mut Scene<'_, '_>, command: C) -> bool {
        scene.command(self.controlling, command)
    }

    /// The speed at which the current of the next position falls to what the motors and the rails take \[km/h\] (`ESMVelocity`).
    /// `main`: of the master controller, else of the second one.
    fn speed_for_next_position(&self, scene: &Scene<'_, '_>, main: bool) -> f64 {
        let Some(motors) = scene.body(self.controlling) else {
            return f64::MAX;
        };
        let (definition, state) = (motors.definition, motors.state);
        let mut position = state.controllers.main_actual;
        let mut stage = state.controllers.second_actual;
        if main {
            position += 1;
        } else {
            stage += 1;
        }
        let row = rows::resistors(definition, position);
        if row.shunt_stage < 255 && state.controllers.second_actual == 0 {
            stage = row.shunt_stage;
        }
        let settings = scene.around.vehicles.fleet().settings();
        let grip = adhesive(definition, state, settings, state.body.track.friction);
        let most_force = definition.fiz.body.empty_mass * 9.81 * grip * GRIP_SHARE;
        let limit = f64::from(state.traction.max_current);
        let ratio = definition.fiz.engine.transmission.ratio;
        let mut current = limit;
        for _ in 0..5 {
            let moment = momentum_excited(definition, current, current, stage);
            let force = moment * f64::from(row.branches) * f64::from(row.motors) * 2.0
                / definition.wheel_diameter()
                * ratio;
            if force == 0.0 {
                current = f64::MAX;
                break;
            }
            current = 0.5 * current * (1.0 + most_force / force);
        }
        let current = current.min(limit * CURRENT_SHARE);
        let series = &definition.fiz.series;
        let resistance =
            row.resistance + series.circuit_resistance + f64::from(row.motors) * series.winding_resistance;
        let curve = rows::motor(definition, stage);
        let pole = curve.fi * (current.abs() / (current.abs() + curve.isat) - curve.fi0).max(0.0);
        let voltage = state.traction.engine_voltage.abs() - current * resistance;
        let revolutions = (voltage / (pole * f64::from(row.motors))).max(0.0);
        revolutions * definition.wheel_diameter() * std::f64::consts::PI * 3.6 / ratio
    }

    /// More power; whether there was more (`IncSpeed`).
    pub(crate) fn inc_speed(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return false;
        };
        let engine = own.definition.engine();
        if self.holds_power_off(scene) {
            return false;
        }
        let presses = self.train.ready || self.flags.press;
        let overloaded = self.train.motors_overloaded;
        match engine {
            EngineKind::None => {
                if motors.definition.fiz.control.main_positions > 0 {
                    self.flags.power_on = true;
                }
                false
            }
            EngineKind::ElectricSeriesMotor => self.inc_series(scene),
            EngineKind::Dumb => !overloaded && presses && self.inc_any(scene),
            EngineKind::DieselElectric => {
                // on past the line contactors only with them closed, nor near the setting of the overcurrent relays
                let may = !motors.state.traction.main.relays.pressure_switch
                    && (connectors::is_under_line_contactors_position(motors.definition, motors.state)
                        || motors.state.traction.main.contactors.closed);
                !overloaded
                    && may
                    && presses
                    && self.power.ammeter.advice() == Step::Up
                    && self.overspeed_relay_advice(scene) == Step::Up
                    && (self.shunt_by_button(scene) || self.inc_any(scene))
            }
            EngineKind::ElectricInductionMotor => {
                let waits = self.drives_wait_for_zero(scene);
                let shunts = scene
                    .body(self.vehicle)
                    .is_some_and(|own| own.state.controllers.shunt_mode);
                if waits {
                    self.zero_speed(scene, false);
                    return false;
                }
                if overloaded || !(presses || shunts) {
                    return false;
                }
                let more = self.inc_speed_eim(scene);
                self.set_cruise(scene);
                more
            }
            EngineKind::WheelsDriven => {
                self.push_pedals(scene, true);
                false
            }
            EngineKind::DieselEngine => self.inc_diesel(scene),
            EngineKind::SteamEngine if motors.definition.steam.is_some() => {
                !overloaded && presses && self.inc_steam(scene)
            }
            EngineKind::SteamEngine | EngineKind::Main => false,
        }
    }

    /// The first lever which goes on.
    fn inc_any(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        self.inc_speed_eim(scene)
            || self.drive(scene, C::IncMainCtrl { speed: 1 })
            || self.drive(scene, C::IncScndCtrl { speed: 1 })
    }

    /// The field was shunted or not as he looks at it (`ShuntButton`): the relay may have taken back what he had shunted.
    pub(crate) fn look_at_shunt_button(&mut self, scene: &Scene<'_, '_>) {
        let motors = scene.body(self.controlling).filter(|_| !self.person);
        let Some(motors) = motors.filter(|motors| ShuntButton::of(motors.definition).is_some()) else {
            self.power.shunt_button = Attempt::default();
            return;
        };
        let closed = motors.state.traction.main.contactors.closed;
        let shunted = motors.state.controllers.second > 0;
        self.power.shunt_button.look(shunted, closed);
    }

    /// The field as he leaves the controls.
    pub(crate) fn leave_shunt_button(&mut self, scene: &Scene<'_, '_>) {
        if let Some(motors) = scene.body(self.controlling) {
            self.power.shunt_button.leave(motors.state.controllers.second > 0);
        }
    }

    /// The field shunted by the button of the driver, as on the SM42: the controller back to the last position the button works on,
    /// the button pressed at a later look, once the engine is down to the revolutions of that position, and up again from there.
    /// Whether this step was the button's (`shuntByButton`, pull request 1157).
    fn shunt_by_button(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        let attempt = self.power.shunt_button;
        match button_step(motors.definition, motors.state, attempt) {
            ButtonStep::NotchBack(last) => {
                let position = |scene: &Scene<'_, '_>| {
                    let motors = scene.body(self.controlling);
                    motors.map_or(0, |motors| motors.state.controllers.main)
                };
                while position(scene) > last && self.drive(scene, C::DecMainCtrl { speed: 1 }) {}
                self.power.shunt_button.begun = true;
                true
            }
            ButtonStep::Wait => true,
            ButtonStep::Press => {
                if self.drive(scene, C::IncScndCtrl { speed: 1 }) {
                    self.power.shunt_button.refused = false;
                }
                self.power.shunt_button.begun = false;
                true
            }
            ButtonStep::None => {
                self.power.shunt_button.begun = false;
                false
            }
        }
    }

    /// The hand on a rail bicycle, by where its crank is.
    fn push_pedals(&self, scene: &mut Scene<'_, '_>, faster: bool) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let (active, angle) = (motors.state.cab.active, motors.state.traction.crank_angle);
        if active == 0 {
            self.drive(scene, C::CabActivisation { enforce: false });
        }
        let speed = 3 + 3 * (0.5 + self.speeds.acceleration.abs()).floor() as i32;
        let ahead = if faster {
            math::sin(angle) > 0.0
        } else {
            math::sin(angle) < 0.0
        };
        self.drive(
            scene,
            if ahead {
                C::IncMainCtrl { speed }
            } else {
                C::DecMainCtrl { speed }
            },
        );
    }

    fn inc_series(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let from_wire = scene
            .body(self.pantographs)
            .is_some_and(|roof| roof.definition.has_collectors());
        if from_wire && self.runs_without_current() {
            // to be passed without current
            return false;
        }
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        if motors.definition.fiz.power.engine.kind == SourceKind::Accumulator {
            self.power.voltage = motors.state.electrics.low_voltage.battery_voltage;
        }
        let main = &motors.state.traction.main;
        let may = !self.train.motors_overloaded
            && !main.relays.pressure_switch
            && (positions::is_no_power(motors.definition, motors.state) || main.contactors.closed)
            && (self.train.ready || self.flags.press);
        if !may {
            return false;
        }
        let Some(plan) = self.plan_series(scene) else {
            return false;
        };
        self.set_overload_threshold(scene, plan.high_threshold);
        self.next_series_position(scene, &plan)
    }

    /// Whether the motors stay in series, the field is shunted, and the overload relay gets its high setting.
    fn plan_series(&self, scene: &Scene<'_, '_>) -> Option<SeriesPlan> {
        let speed = scene.body(self.vehicle)?.speed();
        let motors = scene.body(self.controlling)?;
        let (definition, state) = (motors.definition, motors.state);
        let (series, controllers) = (&definition.fiz.series, &state.controllers);
        let train = &self.train;
        let gravity = train.gravity;
        let engines = f64::from(train.engines);
        let row = rows::resistors(definition, controllers.main);
        let max_current = state.traction.max_current;
        let is_high =
            series.max_current_high > series.max_current_low && max_current > series.max_current_low;
        // the ET42 has something else in these figures
        let high_threshold = definition.train_kind() != TrainKind::Et42
            && series.max_current_high > series.max_current_low
            && speed < if is_high { 30.0 } else { 20.0 }
            && train.vehicles > train.engines
            && f64::from(max_current) * state.traction.engine_voltage * engines
                / (train.mass * if gravity == 0.025 { -0.01 } else { gravity - 0.025 })
                < -2.8;
        // in series with the relay set high, or the line heavily loaded, or with force enough to get to 30 or 40 km/h
        let strong =
            state.traction.force.abs() * engines > if train.heavy_cargo { 75_000.0 } else { 50_000.0 };
        let quick = train.acceleration
            >= if train.heavy_cargo {
                0.03
            } else if train.cargo {
                0.06
            } else {
                0.09
            };
        let shunted = controllers.second > 0;
        let (least_voltage, most_voltage) = scene.body(self.pantographs).map_or((0.0, 0.0), |roof| {
            (
                collector_min_voltage(roof.definition, roof.state),
                collector_max_voltage(roof.definition, roof.state),
            )
        });
        let share = if train.heavy_cargo { 0.35 } else { 0.40 };
        let series_voltage = lerp(least_voltage, most_voltage, share);
        let series_speed = if train.cargo { 40.0 } else { 30.0 }
            + if shunted && row.branches == 1 { 5.0 } else { 0.0 }
            - if gravity < -0.025 { 10.0 } else { 0.0 };
        let in_series = max_current > series.max_current_low
            || high_threshold
            || self.power.voltage < series_voltage
            || (quick && strong && speed <= series_speed);
        // in parallel on the first positions without resistors up to 50 or 60 km/h
        let parallel_speed =
            if train.cargo { 60.0 } else { 50.0 } + if shunted && row.branches > 1 { 5.0 } else { 0.0 };
        let right_row = if in_series {
            row.branches == 1
        } else if quick && strong && speed <= parallel_speed {
            row.branches > 1
        } else {
            controllers.main == definition.fiz.control.main_positions
        };
        let shunts = state.traction.main.contactors.closed
            && row.resistance < NO_RESISTANCE
            && !positions::is_second_locked(definition, state)
            && right_row;
        Some(SeriesPlan {
            high_threshold,
            shunts,
            least_voltage,
            series_voltage,
        })
    }

    /// The setting of the overload relay for a heavy start; it can only be made high with the motors in series.
    fn set_overload_threshold(&self, scene: &mut Scene<'_, '_>, high: bool) {
        let look = |scene: &Scene<'_, '_>| {
            let motors = scene.body(self.controlling)?;
            let (series, traction) = (&motors.definition.fiz.series, &motors.state.traction);
            Some((
                motors.definition.train_kind() == TrainKind::Et42,
                (series.max_current_low, series.max_current_high),
                traction.max_current,
                traction.motor_current,
            ))
        };
        let Some((other_use, (low, highest), setting, current)) = look(scene) else {
            return;
        };
        if other_use {
            return;
        }
        if !high {
            if highest > low && setting > low && current.abs() < f64::from(low) {
                self.drive(scene, C::CurrentSwitch { on: false });
            }
            return;
        }
        if setting >= highest {
            return;
        }
        let parallel = |scene: &Scene<'_, '_>| {
            scene.body(self.controlling).is_some_and(|motors| {
                rows::resistors(motors.definition, motors.state.controllers.main).branches > 1
            })
        };
        let state_of = |scene: &Scene<'_, '_>, what: fn(&_, &_) -> bool| {
            scene
                .body(self.controlling)
                .is_some_and(|motors| what(motors.definition, motors.state))
        };
        if parallel(scene) {
            if !state_of(scene, positions::is_second_no_power) {
                self.drive(scene, C::DecScndCtrl { speed: 2 });
            }
            while !state_of(scene, positions::is_no_power)
                && parallel(scene)
                && self.drive(scene, C::DecMainCtrl { speed: 1 })
            {}
        }
        self.drive(scene, C::CurrentSwitch { on: true });
    }

    /// The next position, once the current has fallen.
    fn next_series_position(&mut self, scene: &mut Scene<'_, '_>, plan: &SeriesPlan) -> bool {
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        let (definition, state) = (motors.definition, motors.state);
        let (control, controllers) = (&definition.fiz.control, &state.controllers);
        let has_next = if plan.shunts {
            controllers.second < control.second_positions
        } else {
            controllers.main < control.main_positions
        };
        let next_speed = if has_next {
            self.speed_for_next_position(scene, !plan.shunts)
        } else {
            99_999.0
        };
        // with a brake still on the current isn't driven so high
        let falls_to = if self.train.brake_pressure < 0.4 {
            state.traction.min_current
        } else {
            definition.fiz.series.min_current_low
        };
        if state.traction.motor_current.abs() >= f64::from(falls_to) && motors.speed() <= next_speed {
            return false;
        }
        let reserve = if self.train.heavy_cargo { 100.0 } else { 75.0 } * f64::from(self.train.engines);
        if plan.shunts {
            let enough = self.power.voltage - plan.series_voltage > reserve;
            return !enough || self.drive(scene, C::IncScndCtrl { speed: 1 });
        }
        if controllers.second != 0 {
            self.drive(scene, C::DecScndCtrl { speed: 2 });
        }
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        let main = motors.state.controllers.main;
        let last = motors.definition.fiz.control.main_positions;
        let next = rows::resistors(motors.definition, (main + 1).min(last));
        // so that the voltage doesn't fall back under what the motors in parallel need, nor open the breaker in series
        let kept = if next.branches == 1 {
            plan.least_voltage
        } else {
            plan.series_voltage
        };
        let may = self.power.voltage - kept > reserve && !motors.state.controllers.waits_on_first;
        let more = !may || self.drive(scene, C::IncMainCtrl { speed: 1 });
        if let Some(motors) = scene.body(self.controlling) {
            // on the first position he waits for the line contactors
            self.flags.power_on = motors.state.traction.main.contactors.closed;
            if motors.state.traction.motor_current == 0.0
                && positions::power_position(motors.definition, motors.state) > 1
            {
                // no current on the next one: a relay tripped, or the locomotive isn't switched on
                self.power.try_again = true;
            }
        }
        more
    }

    /// The speed for the speed control, or none for one it can't hold.
    fn set_cruise(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let config = &motors.definition.fiz.control.speed_control;
        if !config.present || !motors.state.traction.main.line_breaker.closed {
            return;
        }
        let couples = self.flags.connect && self.assignment.list.current().any(Orders::CONNECT);
        let speeds = &self.speeds;
        let far = speeds.distance > f64::max(50.0, self.margins.farthest);
        let speed = if far || couples {
            speeds.desired
        } else {
            least_speed(speeds.desired, speeds.next)
        };
        let over = speed - config.min_velocity;
        let step = config.velocity_step;
        if speed >= config.min_velocity && over == step * (over / step).round() {
            self.set_speed_control(scene, speed);
        } else if speed > 0.1 {
            self.set_speed_control(scene, 0.0);
            self.drive(scene, C::DecScndCtrl { speed: 2 });
        }
    }

    fn inc_diesel(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        self.set_cruise(scene);
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        let control = &motors.definition.fiz.control;
        let fast = motors.speed() > motors.definition.fiz.diesel.full_engage_velocity;
        if control.eim_controller != EimController::Direct {
            if self.train.ready {
                let cruises = control.speed_control.present && motors.state.controllers.second > 0;
                self.power.diesel_percent = if fast || cruises { 100 } else { 1 };
            }
            return false;
        }
        let drives = |scene: &Scene<'_, '_>| {
            scene.body(self.controlling).is_some_and(|motors| {
                rows::resistors(motors.definition, motors.state.controllers.main).motors > 0
            })
        };
        let mut more = false;
        if self.train.ready {
            if fast && drives(scene) {
                more = self.drive(scene, C::IncMainCtrl { speed: 1 });
            }
            if !drives(scene) {
                more = self.drive(scene, C::IncMainCtrl { speed: 1 });
            }
        }
        let runs = scene
            .body(self.controlling)
            .is_some_and(|motors| motors.state.traction.main.line_breaker.closed);
        if !runs {
            self.set_speed_control(scene, 0.0);
            self.drive(scene, C::DecScndCtrl { speed: 2 });
            self.cue(scene, Hint::LineBreakerClose, 0.0);
            self.cue(scene, Hint::ConverterOn, 0.0);
            self.cue(scene, Hint::CompressorOn, 0.0);
        }
        more
    }

    /// No power (`ZeroSpeed`).
    pub(crate) fn zero_speed(&mut self, scene: &mut Scene<'_, '_>, force: bool) {
        while self.dec_speed(scene, force) {}
    }

    /// The drives cut off by their speed come back only once he asks for no power; the shunting mode somebody left on is switched
    /// off on the way (`drives_wait_for_zero`). From the newer MaSzyna.
    fn drives_wait_for_zero(&self, scene: &mut Scene<'_, '_>) -> bool {
        let fleet = scene.around.vehicles.fleet_mut();
        fleet.with_turn(self.controlling, cut::drives_wait_for_zero) == Some(true)
    }

    /// The positions of power of the master controller.
    fn power_position(&self, scene: &Scene<'_, '_>) -> i32 {
        scene.body(self.controlling).map_or(0, |motors| {
            positions::power_position(motors.definition, motors.state)
        })
    }

    /// Less power, `force` for at once; whether there was any (`DecSpeed`).
    pub(crate) fn dec_speed(&mut self, scene: &mut Scene<'_, '_>, force: bool) -> bool {
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return false;
        };
        let engine = own.definition.engine();
        let has_controller = motors.definition.fiz.control.main_positions > 0;
        let power = self.power_position(scene);
        match engine {
            EngineKind::None => {
                self.flags.power_on = false;
                if force && has_controller {
                    self.step_down(scene, power.min(2));
                }
                false
            }
            EngineKind::ElectricSeriesMotor => {
                self.drive(scene, C::DecScndCtrl { speed: 2 })
                    || self.drive(scene, C::DecMainCtrl { speed: power.min(2) })
            }
            EngineKind::Dumb | EngineKind::DieselElectric => {
                let speed = power.min(2 + power / 2);
                self.drive(scene, C::DecScndCtrl { speed: 2 }) || self.step_down(scene, speed)
            }
            EngineKind::ElectricInductionMotor => self.dec_speed_eim(scene),
            EngineKind::WheelsDriven => {
                self.push_pedals(scene, false);
                false
            }
            EngineKind::DieselEngine => self.dec_diesel(scene, force),
            EngineKind::SteamEngine if motors.definition.steam.is_some() => self.dec_steam(scene, force),
            EngineKind::SteamEngine | EngineKind::Main => false,
        }
    }

    fn dec_diesel(&mut self, scene: &mut Scene<'_, '_>, force: bool) -> bool {
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        let control = &motors.definition.fiz.control;
        if control.eim_controller != EimController::Direct {
            self.power.diesel_percent = 0;
            let too_slow =
                self.speeds.desired > 0.1 && control.speed_control.min_velocity > self.speeds.desired;
            if force || too_slow {
                self.set_speed_control(scene, 0.0);
                self.drive(scene, C::DecScndCtrl { speed: 2 });
            }
            return false;
        }
        let fast = motors.speed() > motors.definition.fiz.diesel.full_engage_velocity;
        let drives = |scene: &Scene<'_, '_>| {
            scene.body(self.controlling).is_some_and(|motors| {
                rows::resistors(motors.definition, motors.state.controllers.main).motors > 0
            })
        };
        let mut more = false;
        if fast {
            if drives(scene) {
                more = self.drive(scene, C::DecMainCtrl { speed: 1 });
            }
        } else {
            while drives(scene) && self.power_position(scene) > 1 {
                more = self.drive(scene, C::DecMainCtrl { speed: 1 });
                if !more {
                    break;
                }
            }
        }
        if force {
            let speed = if self.power_position(scene) > 2 { 2 } else { 1 };
            more = self.drive(scene, C::DecMainCtrl { speed });
            self.set_speed_control(scene, 0.0);
            self.drive(scene, C::DecScndCtrl { speed: 2 });
        }
        more
    }

    /// More power by the one lever of a vehicle (`IncSpeedEIM`).
    fn inc_speed_eim(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        let main = motors.state.controllers.main;
        let position = match motors.definition.fiz.control.eim_controller {
            EimController::Direct => return self.drive(scene, C::IncMainCtrl { speed: 1 }),
            EimController::Pace => 6,
            EimController::Elf => 4 + positions::emergency_positions(motors.definition),
            EimController::List => return false,
        };
        main < position && {
            self.drive(scene, C::SetMainCtrlPos { position });
            true
        }
    }

    /// Less of it (`DecSpeedEIM`).
    fn dec_speed_eim(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(motors) = scene.body(self.controlling) else {
            return false;
        };
        let control = &motors.definition.fiz.control;
        let controllers = &motors.state.controllers;
        let main = controllers.main;
        let position = match control.eim_controller {
            EimController::Direct => return self.drive(scene, C::DecMainCtrl { speed: 1 }),
            EimController::Pace => 4,
            EimController::Elf => {
                let (config, cruise) = (&control.speed_control, &controllers.speed_control);
                if self.speeds.acceleration > 0.0
                    && cruise.active
                    && config.power_step > 0.0
                    && cruise.desired_power > config.min_power
                {
                    self.drive(scene, C::SpeedCtrlPowerDec);
                    return false;
                }
                2 + positions::emergency_positions(motors.definition)
            }
            EimController::List => return false,
        };
        main > position && self.drive(scene, C::SetMainCtrlPos { position })
    }

    /// The controller of a trailer, and the gears of a diesel engine (`SpeedSet`), at every look.
    pub(crate) fn speed_set(&mut self, scene: &mut Scene<'_, '_>) {
        if self.person {
            return;
        }
        let engine = scene.body(self.vehicle).map(|own| own.definition.engine());
        match engine {
            Some(EngineKind::None) => self.set_unit_controller(scene),
            Some(EngineKind::DieselEngine) => self.change_gear(scene),
            Some(EngineKind::SteamEngine) => self.mind_steam(scene),
            _ => {}
        }
    }

    /// The controller of a multiple unit driven from a trailer, as of the EN57: a position for each range of the speed.
    fn set_unit_controller(&mut self, scene: &mut Scene<'_, '_>) {
        let main = |scene: &Scene<'_, '_>| {
            scene
                .body(self.controlling)
                .map_or(0, |motors| motors.state.controllers.main)
        };
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return;
        };
        if motors.definition.fiz.control.main_positions <= 0 {
            return;
        }
        let off = universal_positions::power_off(motors.definition);
        if !self.flags.power_on {
            self.switch_power_off(scene);
            if self.timers.action >= 0.0 {
                self.timers.action = -HOLDS;
            }
            return;
        }
        if self.timers.action < 0.0 || !self.train.ready {
            return;
        }
        let forward = own.state.controllers.direction > 0;
        let contactors = motors.state.traction.main.contactors.closed;
        let shaft = motors.state.controllers.main_actual;
        if forward {
            // to the high start
            scene.command(self.vehicle, C::DirectionForward);
        }
        self.up_to_power_off(scene);
        let position = main(scene) - off;
        if position > 0 && !contactors {
            // back to 0, until the camshaft has turned
            self.step_down(scene, 2);
        } else if position > 0 || (position == 0 && shaft <= off) {
            let up = [
                (0, f64::NEG_INFINITY),
                (1, 20.0),
                (2, 50.0),
                (3, 80.0),
                (4, 90.0),
                (5, 100.0),
            ];
            for (_, from) in up.into_iter().skip_while(|(at, _)| *at < position) {
                if self.speeds.desired >= from {
                    self.drive(scene, C::IncMainCtrl { speed: 1 });
                }
            }
        }
        if main(scene) != off {
            self.timers.action = -HOLDS;
        }
    }

    /// The gears worked by hand: up over three quarters of the highest speed of one, down under its lowest.
    fn change_gear(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let controllers = &motors.state.controllers;
        let gear = rows::motor(motors.definition, controllers.second);
        if gear.auto_switch {
            return;
        }
        let ratio = if controllers.shunt_mode {
            controllers.analog
        } else {
            1.0
        };
        let speed = ratio * motors.speed();
        let has_next = controllers.second < motors.definition.fiz.control.second_positions;
        // a gear which gives nothing is passed
        let look = |scene: &Scene<'_, '_>| {
            scene.body(self.controlling).map_or((0, false), |motors| {
                let second = motors.state.controllers.second;
                (second, rows::motor(motors.definition, second).m_isat == 0.0)
            })
        };
        if speed > 0.75 * gear.mfi {
            if has_next {
                self.step_down(scene, 2);
                while self.drive(scene, C::IncScndCtrl { speed: 1 }) && look(scene).1 {}
            }
        } else if speed < gear.fi && controllers.second > 1 {
            self.step_down(scene, 2);
            while look(scene).0 > 1 && self.drive(scene, C::DecScndCtrl { speed: 1 }) && look(scene).1 {}
        }
    }

    /// The speed control to a speed \[km/h\], 0 for off (`SpeedCntrl`).
    pub(crate) fn set_speed_control(&mut self, scene: &mut Scene<'_, '_>, speed: f64) {
        let look = |scene: &Scene<'_, '_>| {
            scene
                .body(self.controlling)
                .map_or(0, |motors| motors.state.controllers.second)
        };
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return;
        };
        let definition = motors.definition;
        let control = &definition.fiz.control;
        let config = &control.speed_control;
        if !config.present {
            return;
        }
        let by_time = own.definition.fiz.control.speed_control.by_time;
        let (count, highest) = (control.second_positions, definition.fiz.body.max_speed);
        let (step, most_power) = (config.power_step, config.max_power);
        let hold = |speed| C::RunCommand {
            command: WireCommand::SpeedControl,
            value1: speed,
            value2: f64::from(motors.state.cab.active),
            couplings: Couplings::CONTROL,
            argument: String::new(),
        };
        let hold_or_none = if speed < 0.1 { hold(0.0) } else { hold(speed) };
        let hold = hold(speed);
        if is_separate(definition) {
            // a switch of its own, the second controller left to the field shunting
            self.drive(scene, C::SpeedCtrlSwitch { on: speed >= 0.1 });
            self.drive(scene, hold_or_none);
        } else if definition.engine() == EngineKind::DieselEngine {
            if speed < 0.1 {
                self.drive(scene, C::DecScndCtrl { speed: 2 });
            } else if look(scene) < 1 {
                self.drive(scene, C::IncScndCtrl { speed: 1 });
            }
            self.drive(scene, hold_or_none);
        } else if count == 1 {
            self.drive(scene, C::IncScndCtrl { speed: 1 });
            self.drive(scene, hold);
        } else if count > 1 && !by_time {
            let position = (1.0 + f64::from(count) * ((speed - 1.0) / highest)) as i32;
            while look(scene) > position && self.drive(scene, C::DecScndCtrl { speed: 1 }) {}
            while look(scene) < position && self.drive(scene, C::IncScndCtrl { speed: 1 }) {}
        }
        let lacks_power = |scene: &Scene<'_, '_>| {
            scene.body(self.controlling).is_some_and(|motors| {
                is_engaged(motors.definition, motors.state)
                    && motors.state.controllers.speed_control.desired_power < most_power
            })
        };
        if step > 0.0 {
            while lacks_power(scene) && self.drive(scene, C::SpeedCtrlPowerInc) {}
        }
    }
}
