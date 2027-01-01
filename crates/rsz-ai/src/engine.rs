// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/engine.cpp
//! Starting the vehicle, step by step, and shutting it down.

use rsz_brakes::{HandleKind, HandlePosition};
use rsz_core::End;
use rsz_vehicle_def::fiz::{EngineKind, LocalBrakeKind, Start};

use crate::controls::{CUT_OFF, FILLING, RUNNING};
use crate::driver::Driver;
use crate::hints::Hint;
use crate::orders::Orders;
use crate::power_stall::{self, Stall};
use crate::scene::Scene;
use crate::state::{Action, NO_MOVEMENT, PREPARE_TIME, REACTION_TIME, StopReason};
use crate::told::Told;

/// The air a locomotive and a multiple unit need to raise the pantographs, with some to spare \[bar\].
const PANTOGRAPH_PRESSURE: f64 = 3.5 + 0.1;
const PANTOGRAPH_PRESSURE_OF_UNIT: f64 = 2.5 + 0.1;
/// The least pressure in the main pipe to go with \[bar\].
const LEAST_MAIN_PIPE: f64 = 4.5;
/// A heater which works goes on for so much longer \[deg C\].
const HEATS_ON: f32 = 5.0;

impl Driver {
    /// Closes the line breaker, or starts the engine, the relays reset first (`close_line_breaker`).
    fn close_line_breaker(&mut self, scene: &mut Scene<'_, '_>) {
        self.cue(scene, Hint::ControllerToZero, 0.0);
        self.cue(scene, Hint::GroundRelayReset, 0.0);
        self.cue(scene, Hint::MotorRelayReset, 0.0);
        let burns = scene
            .body(self.vehicle)
            .is_some_and(|own| own.definition.engine() == EngineKind::DieselEngine);
        if burns {
            // or an SN61 would stop at once
            self.cue(scene, Hint::ControllerToIdle, 0.0);
        }
        self.cue(scene, Hint::LineBreakerClose, 0.0);
    }

    /// Switches everything on, one step after another; whether the vehicle is ready to go (`PrepareEngine`).
    pub(crate) fn prepare_engine(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(own) = scene.body(self.vehicle) else {
            return false;
        };
        let speed = own.speed();
        if speed < 1.0 && self.timers.action < 0.0 {
            // a person may be about to take his place. With the engine on nobody asks again, and the computer given the controls
            // back at a stand would be left without a direction, taking its speed for none (pull request 1413)
            if self.power.engine_active && self.assignment.direction == 0 {
                self.prepare_direction(scene);
            }
            return false;
        }
        self.timers.reaction = 0.0;
        self.character.reaction_time = if speed < 5.0 { PREPARE_TIME } else { REACTION_TIME };
        self.cue(scene, Hint::BatteryOn, 0.0);
        self.cue(scene, Hint::CabActivate, 0.0);
        self.cue(scene, Hint::RadioFuseOn, 0.0);
        self.cue(scene, Hint::RadioOn, 0.0);
        if self.has_diesel_engine(scene) {
            self.cue(scene, Hint::OilPumpOn, 0.0);
            self.prepare_heating(scene);
            let hint = if self.power.too_cold {
                Hint::WaitTemperature
            } else {
                Hint::FuelPumpOn
            };
            self.cue(scene, hint, 0.0);
        }
        let breaker_first = scene.body(self.controlling).is_some_and(|motors| {
            motors
                .definition
                .fiz
                .control
                .starts
                .pantographs_require_line_breaker
        });
        if breaker_first && self.train.line_breaker_open {
            // they rise only through the closed breaker, which closes without their voltage
            self.prepare_direction(scene);
            self.close_line_breaker(scene);
        }
        if !self.power.genset.keeps_pantographs_down() {
            self.prepare_pantographs(scene);
        }

        // from the wire, or from the generator set of a dual-mode vehicle
        let (voltage, least) = self.traction_voltage(scene);
        let powered = scene
            .body(self.controlling)
            .is_none_or(|motors| !motors.definition.has_collectors() || voltage > least);
        let stall = self.power_stall(scene, powered);
        self.report_power_stall(scene, stall);
        self.control_genset(scene, stall);
        let ready = !self.power.too_cold && powered && self.switch_on(scene);
        if ready {
            self.action = Action::Awake;
            if self.stop_reason == StopReason::Asleep {
                self.stop_reason = StopReason::None;
            }
            self.flags.active = true;
        }
        self.power.engine_active = ready;
        ready
    }

    fn pantograph_pressure(&self, scene: &Scene<'_, '_>) -> f64 {
        if self.is_emu(scene) {
            PANTOGRAPH_PRESSURE_OF_UNIT
        } else {
            PANTOGRAPH_PRESSURE
        }
    }

    /// Air for the pantographs, and up with them.
    fn prepare_pantographs(&mut self, scene: &mut Scene<'_, '_>) {
        let needed = self.pantograph_pressure(scene);
        let Some(roof) = scene.body(self.pantographs) else {
            return;
        };
        if !roof
            .definition
            .collector()
            .is_some_and(|collector| collector.count > 0)
        {
            return;
        }
        let auto_valve = roof.definition.fiz.control.starts.pantograph_auto_valve;
        let air = &roof.state.electrics.pantograph_air;
        let from_compressor = !air.connected_to_main || air.pressure <= roof.state.air.main_pipe.pressure;
        if air.pressure < needed {
            if !auto_valve {
                // the main reservoir is too large for the small compressor
                self.cue(scene, Hint::PantographAirFromCompressor, 0.0);
            }
            self.cue(scene, Hint::PantographCompressorOn, 0.0);
            let works = scene
                .body(self.pantographs)
                .is_some_and(|roof| roof.state.electrics.pantograph_air.compressor_running);
            if works {
                self.cue(scene, Hint::WaitPantographPressure, 0.0);
            }
        } else if from_compressor {
            self.cue(scene, Hint::PantographCompressorOff, 0.0);
        }
        let overhead = self.power.overhead;
        if overhead.mode == -1.0 && !overhead.track_without_pantographs {
            let forwards = self.assignment.direction >= 0;
            // the one ahead is forgotten once it goes at 5 km/h
            let (front, rear) = if forwards { (5.0, 0.0) } else { (0.0, 5.0) };
            self.cue(scene, Hint::PantographsValveOn, 0.0);
            self.cue(scene, Hint::FrontPantographUp, front);
            self.cue(scene, Hint::RearPantographUp, rear);
        }
    }

    /// The main circuit or the engine, and then the devices and the brakes. Whether all of it is on.
    fn switch_on(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        self.prepare_direction(scene);
        if self.train.converter_overloaded {
            self.cue(scene, Hint::CompressorOff, 0.0);
            self.cue(scene, Hint::ConverterOff, 0.0);
            self.cue(scene, Hint::ConverterRelayReset, 0.0);
        }
        if self.train.line_breaker_open {
            self.close_line_breaker(scene);
        } else {
            self.switch_devices_on(scene);
        }
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return false;
        };
        let train = &self.train;
        !train.converter_overloaded
            && own.state.controllers.direction != 0
            && !train.line_breaker_open
            && (!train.converter.present || train.converter.on)
            && (!train.compressor.present || train.compressor.on)
            && (motors.state.air.main_pipe.pressure > LEAST_MAIN_PIPE
                || motors.definition.fiz.air.main_reservoir_volume == 0.0)
    }

    fn switch_devices_on(&mut self, scene: &mut Scene<'_, '_>) {
        if !self.train.converter_overloaded {
            if self.train.converter.present {
                self.cue(scene, Hint::ConverterOn, 0.0);
            }
            if self.train.compressor.present && self.train.converter.on {
                self.cue(scene, Hint::CompressorOn, 0.0);
            }
            let waits = scene.body(self.controlling).is_some_and(|motors| {
                motors.state.air.main_pipe.pressure < LEAST_MAIN_PIPE
                    && motors.definition.fiz.air.main_reservoir_volume > 0.0
            });
            if waits {
                self.cue(scene, Hint::WaitPressure, 0.0);
            }
            // the original asks for the blowers of both bogies, whose definition is the same here
            let blowers = scene
                .body(self.vehicle)
                .is_some_and(|own| own.definition.fiz.engine.motor_blowers.speed != 0.0);
            if blowers {
                self.cue(scene, Hint::FrontBlowersOn, 0.0);
                self.cue(scene, Hint::RearBlowersOn, 0.0);
            }
        }
        self.control_field_shunting(scene);
        self.prepare_brakes(scene);
    }

    /// The handle he has in mind where the real one stands, and the brakes for a train which stands, or runs.
    fn prepare_brakes(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let brakes = &own.state.air.brakes;
        let at = |position| brakes.handle.position(position);
        let handle = brakes.levers.handle_smooth;
        let running = at(HandlePosition::Running);
        let released = handle == running
            || (brakes.handle.base().timed
                && brakes.handle.control_pressure() >= own.state.individual.pipe_high_pressure - 0.05);
        let known = [
            (running, RUNNING),
            (at(HandlePosition::CutOff), CUT_OFF),
            (at(HandlePosition::FillingStroke), FILLING),
        ];
        let known = known
            .into_iter()
            .find(|(position, _)| *position as i32 == handle as i32)
            .filter(|_| own.definition.brakes.handle != HandleKind::NoHandle);
        let stands = own.speed() < NO_MOVEMENT;
        let spring_brake = brakes.spring.activate;
        if let Some((_, position)) = known {
            self.brake_level_set(position);
        }
        if stands {
            self.secure_standing_train(scene);
        } else if !released && !(self.brakes_without_engine(scene) && self.speeds.acceleration < 0.0) {
            // not while he stops a train whose engine is off
            self.cue(scene, Hint::TrainBrakeRelease, 0.0);
        }
        // all vehicles as his own
        let hint = if spring_brake {
            Hint::SpringBrakeOn
        } else {
            Hint::SpringBrakeOff
        };
        self.cue(scene, hint, 0.0);
    }

    /// Whether he stands with the pantographs up and no voltage (`power_stall`).
    fn power_stall(&self, scene: &Scene<'_, '_>, powered: bool) -> Stall {
        let needed = self.pantograph_pressure(scene);
        let (Some(own), Some(motors), Some(roof)) = (
            scene.body(self.vehicle),
            scene.body(self.controlling),
            scene.body(self.pantographs),
        ) else {
            return Stall::None;
        };
        // on a set he may take, running or starting, the vehicle doesn't wait for the wire, unless an engine in multiple can't do
        // without it
        let on_genset = self.runs_on_genset(scene);
        let waits_for_wire = on_genset && !self.all_run_on_genset(scene);
        let set = &motors.state.electrics.genset;
        let runs_set = on_genset && !waits_for_wire && (set.active || set.cranking);
        let electrics = &roof.state.electrics;
        let is_up = |end| electrics.pantographs[end].active;
        let contacts = scene
            .vehicle(self.pantographs)
            .map_or(&[][..], |vehicle| &vehicle.state.contacts);
        power_stall::check(&power_stall::Situation {
            collector: motors.definition.has_collectors() && !runs_set,
            power: powered && !waits_for_wire,
            standing: own.speed() < NO_MOVEMENT,
            pantographs_up: electrics.pantograph_air.pressure >= needed && End::BOTH.into_iter().any(is_up),
            wire: End::BOTH
                .into_iter()
                .zip(contacts)
                .any(|(end, contact)| is_up(end) && contact.wire.is_some()),
        })
    }

    /// Tells of it once (`report_power_stall`).
    fn report_power_stall(&mut self, scene: &mut Scene<'_, '_>, stall: Stall) {
        // a person sees the voltmeters
        let stall = if self.person { Stall::Waiting } else { stall };
        if let Some(stall) = self.power.stall.update(stall, self.timers.elapsed) {
            let wire = stall == Stall::NoVoltage;
            scene.tell(self.vehicle, Told::PowerStall { wire });
        }
    }

    /// Switches everything off, once the train stands; whether it is done (`ReleaseEngine`).
    pub(crate) fn release_engine(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        if scene
            .body(self.vehicle)
            .is_none_or(|own| own.speed() > NO_MOVEMENT)
        {
            return false;
        }
        self.timers.reaction = 0.0;
        self.character.reaction_time = PREPARE_TIME;
        self.cue(scene, Hint::ReleaserOff, 0.0);
        if self.train.gravity.abs() < 0.01 {
            self.hold_by_independent_brake(scene);
        } else {
            self.cue(scene, Hint::TrainBrakeApply, 0.0);
        }
        for hint in [
            Hint::ControllerUnlockReverser,
            Hint::DirectionNone,
            Hint::RightDoorsClose,
            Hint::LeftDoorsClose,
            Hint::TrainHeatingOff,
            Hint::CompressorOff,
            Hint::ConverterOff,
            Hint::LineBreakerOpen,
        ] {
            self.cue(scene, hint, 0.0);
        }
        // off the set he runs on by his own choice: the selector turns once the line breaker is open
        if !self.person && self.power.genset.has_taken() {
            self.switch_traction_source(scene, false);
        }
        self.cue(scene, Hint::FrontPantographDown, 0.0);
        self.cue(scene, Hint::RearPantographDown, 0.0);
        let motors = self.controlling;
        let runs = |scene: &Scene<'_, '_>| {
            scene.body(motors).is_some_and(|motors| {
                // a boiler stays in steam: there is no breaker to open, and no engine to stop
                motors.state.traction.main.line_breaker.closed && motors.definition.steam.is_none()
            })
        };
        if !runs(scene) {
            self.switch_rest_off(scene);
        }
        let done = !runs(scene)
            && scene.body(self.vehicle).is_some_and(|own| {
                own.state.controllers.direction == 0 && !own.state.electrics.low_voltage.power_24v
            });
        if done {
            self.power.engine_active = false;
            self.stop_reason = StopReason::Asleep;
            self.action = Action::Asleep;
            self.order_next(scene, Orders::WAIT);
            self.flags.active = false;
            self.table.clear();
            self.speeds.signal_last = -1.0;
        }
        done
    }

    /// What is switched off only with the engine stopped.
    fn switch_rest_off(&mut self, scene: &mut Scene<'_, '_>) {
        if self.has_diesel_engine(scene) {
            self.cue(scene, Hint::WaterHeaterOff, 0.0);
            if !self.has_pump_with_battery(scene) {
                self.cue(scene, Hint::WaterPumpOff, 0.0);
            }
            self.cue(scene, Hint::FuelPumpOff, 0.0);
            self.cue(scene, Hint::OilPumpOff, 0.0);
        }
        self.cue(scene, Hint::LampsOff, 0.0);
        self.cue(scene, Hint::SpringBrakeOn, 0.0);
        let has_hand_brake = scene.body(self.vehicle).is_some_and(|own| {
            let brakes = &own.definition.fiz.brakes;
            brakes.local == LocalBrakeKind::Manual || brakes.hand_brake
        });
        if has_hand_brake {
            self.cue(scene, Hint::HandBrakeOn, 0.0);
        }
        self.cue(scene, Hint::RadioOff, 0.0);
        self.cue(scene, Hint::BatteryOff, 0.0);
    }

    /// The water pump works whenever the battery is on.
    fn has_pump_with_battery(&self, scene: &Scene<'_, '_>) -> bool {
        scene
            .body(self.controlling)
            .is_some_and(|motors| motors.definition.fiz.control.starts.water_pump == Start::Battery)
    }

    /// The heating of a cold diesel engine; whether it is too cold to run (`PrepareHeating`).
    fn prepare_heating(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let (config, state) = (&motors.definition.fiz.diesel, &motors.state.diesel);
        let margin = if state.water_heater.active { HEATS_ON } else { 0.0 };
        let is_cold = |least: f32, now: f32| least > 0.0 && now < least + margin;
        let cold = is_cold(config.heat.water.min, state.heat.gauge)
            || is_cold(config.heat.auxiliary_water.min, state.heat.auxiliary_gauge)
            || is_cold(config.heat.oil.min, state.heat.oil_temperature);
        // one with a highest temperature goes off by itself, and may always be on
        let heats = cold || config.heater_max_temperature > 0.0;
        let pumps = |scene: &Scene<'_, '_>| {
            scene
                .body(self.controlling)
                .is_some_and(|motors| motors.state.diesel.water_pump.active)
        };
        if heats {
            if !pumps(scene) {
                self.cue(scene, Hint::WaterPumpBreakerOn, 0.0);
                self.cue(scene, Hint::WaterPumpOn, 0.0);
            }
            let pumps = scene
                .body(self.controlling)
                .is_some_and(|motors| motors.state.diesel.water_pump.active);
            if pumps {
                self.cue(scene, Hint::WaterHeaterBreakerOn, 0.0);
                self.cue(scene, Hint::WaterHeaterOn, 0.0);
                self.cue(scene, Hint::WaterCircuitsLinkOn, 0.0);
            }
        } else {
            self.cue(scene, Hint::WaterCircuitsLinkOff, 0.0);
            self.cue(scene, Hint::WaterHeaterOff, 0.0);
            self.cue(scene, Hint::WaterHeaterBreakerOff, 0.0);
            if !self.has_pump_with_battery(scene) {
                self.cue(scene, Hint::WaterPumpOff, 0.0);
                self.cue(scene, Hint::WaterPumpBreakerOff, 0.0);
            }
        }
        self.power.too_cold = cold;
    }

    /// The reverser the way the train is to go, or goes (`PrepareDirection`).
    pub(crate) fn prepare_direction(&mut self, scene: &mut Scene<'_, '_>) {
        if self.assignment.direction == 0
            && let Some(own) = scene.body(self.vehicle)
        {
            self.assignment.direction = if own.speed() < NO_MOVEMENT {
                own.state.cab.active.signum() as i8
            } else if own.velocity() >= 0.0 {
                1
            } else {
                -1
            };
        }
        self.cue(scene, Hint::ControllerUnlockReverser, 0.0);
        let hint = if self.assignment.direction > 0 {
            Hint::DirectionForward
        } else {
            Hint::DirectionBackward
        };
        self.cue(scene, hint, 0.0);
    }
}
