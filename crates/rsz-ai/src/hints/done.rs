// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driverhints.cpp
//! When each step is done, and the number it waits with.

use rsz_brakes::HandlePosition;
use rsz_core::End;
use rsz_dynamics::coupler::CouplerType;
use rsz_physics::controllers::{positions, rows};
use rsz_physics::couplers;
use rsz_physics::types::{BySide, Device, HAND_BRAKE_NOTCHES, INDEPENDENT_BRAKE_STEPS, LampSet, Side};
use rsz_vehicle::lights::{shows_head, shows_head_on_wrong_track, shows_tail};
use rsz_vehicle_def::fiz::{AntiSlipBrake, EimController, LocalBrakeKind, Start};

use super::Hint;
use super::cues::end_of;
use crate::driver::Driver;
use crate::orders::Orders;
use crate::scene::{Body, Scene};
use crate::service::Conductor;
use crate::state::{MOVEMENT, NO_ACCELERATION};

/// A force above which the buffers are pressed enough \[N\].
const PRESSED: f64 = 30.0;

fn is_off_by_hand(start: Start, device: &Device) -> bool {
    start != Start::Manual || (!device.enabled && !device.active)
}

/// The doors of a side of the train, or none.
fn on(side: Side, state: &BySide<bool>) -> bool {
    state[side]
}

impl Driver {
    /// The number a step waits with, from the one it was asked for with.
    pub(crate) fn kept_parameter(&self, scene: &Scene<'_, '_>, hint: Hint, parameter: f32) -> f32 {
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return 0.0;
        };
        let (pull, brake) = (
            motors.state.traction.force.abs(),
            motors.state.body.forces.braking.abs(),
        );
        match hint {
            // the original forgets the end of an adapter, and then looks at the front coupler for both
            Hint::RadioChannel
            | Hint::WaitConductor
            | Hint::FrontPantographUp
            | Hint::RearPantographUp
            | Hint::AdapterAttach
            | Hint::AdapterRemove => parameter,
            Hint::ControllerUnlockReverser => {
                motors.definition.fiz.control.max_direction_change_position as f32
            }
            // never above 0, whatever the force is: such a step waits until there is none. The original means a twentieth less
            Hint::PowerLess => (0.95 * pull).max(pull - 5.0).min(0.0) as f32,
            Hint::BrakeLess => (0.95 * brake).min(0.0) as f32,
            Hint::BrakeMore => (1.05 * brake).max(brake + 5.0).max(0.0) as f32,
            Hint::IndependentBrakeApply => {
                let steps = INDEPENDENT_BRAKE_STEPS - i32::from(own.definition.fiz.control.eim_emergency);
                (f64::from(steps) / f64::from(INDEPENDENT_BRAKE_STEPS)) as f32
            }
            _ => 0.0,
        }
    }

    /// Whether a step is done. None for one which nobody has to wait for.
    pub(crate) fn is_done(&self, scene: &Scene<'_, '_>, hint: Hint, parameter: f32) -> Option<bool> {
        use Hint::*;
        if !hint.has_cue() || matches!(hint, HornOff) {
            return None;
        }
        let (Some(own), Some(motors), Some(roof)) = (
            scene.body(self.vehicle),
            scene.body(self.controlling),
            scene.body(self.pantographs),
        ) else {
            return Some(true);
        };
        let (fiz, state) = (&own.definition.fiz, own.state);
        let starts = &fiz.control.starts;
        let (electrics, brakes) = (&state.electrics, &state.air.brakes);
        let security = &state.security.protection.security;
        let (train, doors) = (&self.train, &fiz.doors);
        let limit = f64::from(parameter);
        let handle_at =
            |position| (brakes.levers.handle_smooth - brakes.handle.position(position)).abs() < 0.2;
        let hand_brake_at = |notch| {
            fiz.brakes.local != LocalBrakeKind::Manual
                || !fiz.brakes.hand_brake
                || brakes.levers.hand_brake == notch
        };
        let blowers_on = |end| {
            let blower = &state.traction.blowers[end];
            starts.motor_blowers != Start::Manual || (blower.enabled && !blower.disabled)
        };
        let raised = |end| {
            roof.state.electrics.pantographs[end].valve.active || (parameter > 0.0 && own.speed() > limit)
        };
        let signal_by_itself = !doors.has_warning || doors.has_auto_warning;
        let compartments = &electrics.lights.compartments;
        let light = scene.around.brightness * train.shade;
        let head = scene
            .vehicle(train.ends[End::Front])
            .zip(scene.body(train.ends[End::Front]));
        let tail = scene
            .vehicle(train.ends[End::Rear])
            .zip(scene.body(train.ends[End::Rear]));
        let motor_state = &motors.state.diesel;
        let water = &motors.definition.fiz.control.starts.water_pump;
        Some(match hint {
            BatteryOn => starts.battery != Start::Manual || electrics.low_voltage.power_24v,
            BatteryOff => starts.battery != Start::Manual || !electrics.low_voltage.power_24v,
            CabActivate => state.cab.automatic_activation || rsz_physics::cab::driving::is_cab_master(state),
            CabDeactivate => state.cab.automatic_activation || (!state.cab.master && state.cab.active == 0),
            RadioOn => state.cab.radio,
            RadioOff => !state.cab.radio,
            RadioFuseOn => state.cab.radio_fuse,
            RadioChannel => self.service.radio_channel == parameter as i32,
            OilPumpOn => {
                let pump = &state.diesel.oil_pump;
                starts.oil_pump != Start::Manual
                    || pump.enabled
                    || pump.active
                    || state.traction.main.line_breaker.closed
            }
            OilPumpOff => {
                let pump = &state.diesel.oil_pump;
                starts.oil_pump != Start::Manual || (!pump.enabled && !pump.active)
            }
            FuelPumpOn => {
                let pump = &state.diesel.fuel_pump;
                starts.fuel_pump != Start::Manual || pump.enabled || pump.active
            }
            FuelPumpOff => is_off_by_hand(starts.fuel_pump, &state.diesel.fuel_pump),
            PantographAirFromMain => roof.state.electrics.pantograph_air.connected_to_main,
            PantographAirFromCompressor => !roof.state.electrics.pantograph_air.connected_to_main,
            PantographCompressorOn => roof.state.electrics.pantograph_air.compressor_running,
            PantographCompressorOff => !roof.state.electrics.pantograph_air.compressor_running,
            PantographsValveOn => roof.state.electrics.pantograph_air.valve.active,
            FrontPantographUp => raised(End::Front),
            RearPantographUp => raised(End::Rear),
            FrontPantographDown => !roof.state.electrics.pantographs[End::Front].valve.active,
            RearPantographDown => !roof.state.electrics.pantographs[End::Rear].valve.active,
            ConverterOn => train.converter.on,
            ConverterOff => !train.converter.on_by_hand,
            ConverterRelayReset => {
                starts.converter_overload_relay != Start::Manual || !electrics.converter.overloaded
            }
            GroundRelayReset => {
                starts.ground_relay != Start::Manual || state.traction.main.relays.ground_holds
            }
            MotorRelayReset => !state.traction.fuse_blown,
            LineBreakerClose => !train.line_breaker_open,
            LineBreakerOpen => !motors.state.traction.main.line_breaker.closed,
            CompressorOn => train.compressor.on,
            CompressorOff => !train.compressor.on_by_hand,
            FrontBlowersOn => blowers_on(End::Front),
            RearBlowersOn => blowers_on(End::Rear),
            SpringBrakeOn => brakes.spring.activate,
            SpringBrakeOff => !brakes.spring.activate,
            HandBrakeOn => hand_brake_at(HAND_BRAKE_NOTCHES),
            HandBrakeOff => hand_brake_at(0),
            ControllerToIdle => motors_on(&motors) > 0,
            ControllerToSeries => branches_on(&motors) < 2,
            ControllerToZero => {
                positions::is_no_power(motors.definition, motors.state)
                    // the cut-off of a steam engine gives nothing with the regulator shut
                    && (motors.definition.steam.is_some()
                        || positions::is_second_no_power(motors.definition, motors.state))
            }
            ControllerUnlockReverser => may_turn_reverser(&motors),
            PowerLess => motors.state.traction.force.abs() <= limit,
            PowerMore => {
                self.speeds.acceleration <= NO_ACCELERATION
                    || (!train.ready && !state.controllers.shunt_mode)
                    || self.speeds.acceleration - train.acceleration <= 0.05
                    || if fiz.control.eim_controller == EimController::Direct {
                        positions::is_second_max_power(motors.definition, motors.state)
                            && positions::is_max_power(motors.definition, motors.state)
                    } else {
                        motors.state.controllers.integrated.effective >= 1.0
                    }
            }
            BuffersCompress => {
                motors.state.traction.force.abs() > PRESSED
                    || !self.assignment.list.current().any(Orders::DISCONNECT)
            }
            SecondControllerToZero => positions::is_second_no_power(motors.definition, motors.state),
            WaterPumpOn => {
                let pump = &motor_state.water_pump;
                *water != Start::Manual || (pump.enabled && !pump.disabled) || pump.active
            }
            WaterPumpOff => is_off_by_hand(*water, &motor_state.water_pump),
            WaterPumpBreakerOn => motor_state.water_pump_breaker,
            WaterPumpBreakerOff => !motor_state.water_pump_breaker,
            WaterHeaterOn => motor_state.water_heater.enabled,
            WaterHeaterOff => !motor_state.water_heater.enabled,
            WaterHeaterBreakerOn => motor_state.water_heater.breaker,
            WaterHeaterBreakerOff => !motor_state.water_heater.breaker,
            WaterCircuitsLinkOn => !has_two_circuits(&motors) || motor_state.water_circuits_link,
            WaterCircuitsLinkOff => !has_two_circuits(&motors) || !motor_state.water_circuits_link,
            WaitTemperature => !self.power.too_cold,
            WaitPressure => {
                motors.state.air.main_pipe.pressure > 4.5
                    || motors.definition.fiz.air.main_reservoir_volume == 0.0
            }
            WaitPantographPressure => {
                let air = &roof.state.electrics.pantograph_air;
                let required = match (self.is_emu(scene), air.pressure_lock) {
                    (false, _) => 4.2,
                    (true, true) => 4.6,
                    (true, false) => 2.6,
                };
                air.pressure >= required
            }
            WaitBrakeCharge => train.charged,
            WaitLoadExchange => self.service.exchange_time <= 0.0,
            WaitDepartureTime => !self.service.at_stop,
            WaitConductor => {
                let row = parameter as usize;
                let waits = |conductor: Conductor| conductor.signal.is_none_or(|signal| signal < row);
                !self.conductor.is_some_and(waits) || own.speed() > MOVEMENT
            }
            TrainBrakeUnlockPipe => self
                .pipe_unlock_position(scene)
                .is_none_or(|unlock| self.braking.handle == unlock),
            TrainBrakeRelease => {
                handle_at(HandlePosition::Running)
                    || (brakes.handle.base().timed
                        && brakes.handle.control_pressure() > state.individual.pipe_high_pressure - 0.05)
            }
            TrainBrakeApply => train.braked,
            BrakeLess => motors.state.body.forces.braking.abs() <= limit,
            BrakeMore => {
                motors.state.body.forces.braking.abs() > limit || handle_at(HandlePosition::Emergency)
            }
            BrakesRelease => train.ready && train.brake_pressure < 0.4 && handle_at(HandlePosition::Running),
            IndependentBrakeApply => brakes.levers.independent >= limit,
            IndependentBrakeRelease => brakes.levers.independent < 0.05,
            DirectionForward => state.controllers.direction * state.cab.active > 0,
            DirectionBackward => state.controllers.direction * state.cab.active < 0,
            DirectionOther => self.assignment.direction == self.assignment.wanted_direction,
            DirectionNone => state.controllers.direction == 0,
            SandOn => {
                let body = &motors.state.body;
                body.sand.amount == 0.0 || body.sand.dosing || !body.wheels.slipping
            }
            SandOff => motors.state.body.sand.amount == 0.0 || !motors.state.body.sand.dosing,
            AntiSlip => {
                motors.definition.fiz.brakes.anti_slip != AntiSlipBrake::Manual
                    || motors
                        .state
                        .air
                        .brakes
                        .distributor
                        .base()
                        .status
                        .contains(rsz_brakes::BrakeStatus::ANTI_SLIP_HOLD)
                    || !motors.state.body.wheels.slipping
            }
            // a person has a little longer for it
            HornOn => self.timers.warning + 5.0 < 0.05 || !state.cab.horns.is_none(),
            DoorLocksOn => !doors.has_lock || state.doors.lock_enabled,
            DepartureSignalOn => signal_by_itself || state.cab.departure_signal || own.speed() > 5.0,
            DepartureSignalOff => signal_by_itself || !state.cab.departure_signal,
            RightDoorsOpen => on(Side::Right, &train.doors_open),
            RightDoorsClose => !on(Side::Right, &train.doors_open),
            LeftDoorsOpen => on(Side::Left, &train.doors_open),
            LeftDoorsClose => !on(Side::Left, &train.doors_open),
            RightDoorsPermit => on(Side::Right, &train.doors_permitted),
            RightDoorsForbid => !on(Side::Right, &train.doors_permitted),
            LeftDoorsPermit => on(Side::Left, &train.doors_permitted),
            LeftDoorsForbid => !on(Side::Left, &train.doors_permitted),
            DoorStepsOn => state.doors.step_enabled,
            DoorStepsOff => !state.doors.step_enabled,
            TrainLightsOn => {
                light > 0.40
                    || starts.compartment_lights != Start::Manual
                    || (compartments.enabled && !compartments.disabled)
                    || compartments.active
            }
            TrainLightsOff => light < 0.35 || is_off_by_hand(starts.compartment_lights, compartments),
            TrainHeatingOn => electrics.heating.allowed,
            TrainHeatingOff => !electrics.heating.allowed,
            AcknowledgeAlerter => !security.is_vigilance_blinking(),
            AcknowledgeCabSignal => !security.is_cab_signal_lit(),
            AdapterAttach => head.is_none_or(|(_, body)| {
                let end = end_of(parameter);
                couplers::kind(body.definition, &body.state.couplers[end], end) == CouplerType::Automatic
            }),
            AdapterRemove => {
                head.is_none_or(|(_, body)| body.state.couplers[end_of(parameter)].adapter.is_none())
            }
            HeadLampsPc1 | HeadLampsPc2 => head.is_none_or(|(vehicle, body)| {
                let end = vehicle.rearward().other();
                let (has, lit) = (
                    vehicle.stock.look.lamps(end),
                    body.state.electrics.lights.lit[end],
                );
                if hint == HeadLampsPc1 {
                    shows_head(has, lit)
                } else {
                    shows_head_on_wrong_track(has, lit)
                }
            }),
            TailLampsPc5 => tail.is_none_or(|(vehicle, body)| {
                let end = vehicle.rearward();
                shows_tail(
                    vehicle.stock.look.lamps(end),
                    body.state.electrics.lights.lit[end],
                )
            }),
            ShuntLampsTb1 => self.are_lit(scene, &own, LampSet::HEADLIGHT_RIGHT, LampSet::HEADLIGHT_LEFT),
            LampsOff => self.are_lit(scene, &own, LampSet::NONE, LampSet::NONE),
            ReleaserOn => brakes.distributor.base().releaser(),
            ReleaserOff => !brakes.distributor.base().releaser(),
            BrakeLap => self.holds_ep_brake(&own),
            HornOff | PantographsValveOff | FrontBlowersOff | RearBlowersOff => return None,
        })
    }

    /// Whether the force of the electropneumatic brake is kept as it is, by the handle in the position which holds it (`isEpBrakeHeld`,
    /// pull request 1398). It is asked for in ordinary driving as well, where there is nothing to hold.
    fn holds_ep_brake(&self, own: &Body<'_>) -> bool {
        let brakes = &own.state.air.brakes;
        let at = |position| brakes.handle.position(position);
        let hold = at(HandlePosition::EpHold);
        if !brakes.handle.base().timed_ep || (at(HandlePosition::EpRelease) - hold).abs() < 0.1 {
            // the force is set by the angle of the handle, or held with a button
            return true;
        }
        if brakes.levers.handle_smooth >= at(HandlePosition::FirstStep) - 0.5 {
            // the train is braked with the pipe: the position which holds that brake would fill it and let the brake go
            return true;
        }
        let brakes_now = self.train.braked || brakes.ep_force > 0.0;
        !brakes_now || (brakes.levers.handle_smooth - hold).abs() < 0.2
    }

    /// Whether the ends of the train show these lamps (`hasSignalsOn`).
    fn are_lit(&self, scene: &Scene<'_, '_>, own: &Body<'_>, at_head: LampSet, at_tail: LampSet) -> bool {
        let lamps_end = if own.state.cab.active >= 0 {
            End::Front
        } else {
            End::Rear
        };
        let head = if own.state.controllers.direction >= 0 {
            End::Front
        } else {
            End::Rear
        };
        let shows = |id, end: End, lamps: LampSet| {
            let Some((vehicle, body)) = scene.vehicle(id).zip(scene.body(id)) else {
                return true;
            };
            body.state.electrics.lights.lit[end] == LampSet(lamps.0 & vehicle.stock.look.lamps(end).0)
        };
        shows(self.train.ends[head], lamps_end, at_head)
            && shows(self.train.ends[head.other()], lamps_end.other(), at_tail)
    }
}

/// The motors on the row of the resistors of the controller (`RList[].Mn`).
pub(crate) fn motors_on(body: &Body<'_>) -> i32 {
    rows::resistors(body.definition, body.state.controllers.main).motors
}

/// The branches of motors there (`RList[].Bn`).
pub(super) fn branches_on(body: &Body<'_>) -> i32 {
    rows::resistors(body.definition, body.state.controllers.main).branches
}

pub(super) fn may_turn_reverser(body: &Body<'_>) -> bool {
    rsz_physics::cab::driving::direction_change_allowed(body.definition, body.state)
}

fn has_two_circuits(body: &Body<'_>) -> bool {
    body.definition.fiz.diesel.heat.auxiliary_circuit
}
