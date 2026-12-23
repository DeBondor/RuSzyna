// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driverhints.cpp
//! What each step does, and which other steps it takes back.

use rsz_brakes::HandlePosition;
use rsz_core::End;
use rsz_physics::VehicleCommand as C;
use rsz_physics::controllers::connectors;
use rsz_physics::types::{
    HAND_BRAKE_NOTCHES, Horns, INDEPENDENT_BRAKE_STEPS, LampSet, Operation, Relays, Scope, Side,
};
use rsz_vehicle::lights::{END_OF_TRAIN, HEAD_OF_TRAIN};
use rsz_vehicle_def::fiz::{BrakeSystem, Couplings, DoorControl};

use super::Hint;
use super::done::{branches_on, may_turn_reverser, motors_on};
use crate::driver::Driver;
use crate::orders::Orders;
use crate::scene::Scene;

/// The lamps of a train on the wrong track, Pc2.
pub(crate) const WRONG_TRACK: LampSet = LampSet::RED_LEFT
    .with(LampSet::HEADLIGHT_RIGHT)
    .with(LampSet::HEADLIGHT_UPPER);
/// No more power than this is given to press the buffers \[N\].
const PRESS_LIMIT: f64 = 50_000.0;

const ALL: Scope = Scope::Consist;

/// The end of a number a step has: 0 the front.
pub(super) fn end_of(parameter: f32) -> End {
    if parameter < 0.5 { End::Front } else { End::Rear }
}

impl Hint {
    /// The steps it takes back: what can't be wanted at the same time.
    fn takes_back(self) -> &'static [Self] {
        use Hint::*;
        const TRAIN_BRAKE: &[Hint] = &[
            TrainBrakeUnlockPipe,
            TrainBrakeRelease,
            TrainBrakeApply,
            BrakeLess,
            BrakeMore,
            BrakesRelease,
            BrakeLap,
        ];
        const CONTROLLER: &[Hint] = &[
            ControllerToIdle,
            ControllerToSeries,
            ControllerToZero,
            ControllerUnlockReverser,
            PowerLess,
            PowerMore,
            BuffersCompress,
        ];
        const CONTROLLER_AND_BRAKES: &[Hint] = &[
            ControllerToIdle,
            ControllerToSeries,
            ControllerToZero,
            ControllerUnlockReverser,
            PowerLess,
            PowerMore,
            BuffersCompress,
            BrakeMore,
            IndependentBrakeApply,
        ];
        const REVERSER: &[Hint] = &[DirectionForward, DirectionBackward, DirectionOther, DirectionNone];
        match self {
            TrainBrakeUnlockPipe | TrainBrakeRelease | TrainBrakeApply | BrakeLess | BrakeMore
            | BrakesRelease | BrakeLap => TRAIN_BRAKE,
            ControllerToIdle
            | ControllerToSeries
            | ControllerToZero
            | ControllerUnlockReverser
            | PowerLess
            | BuffersCompress
            | SecondControllerToZero => CONTROLLER,
            PowerMore => CONTROLLER_AND_BRAKES,
            DirectionForward | DirectionBackward | DirectionOther | DirectionNone => REVERSER,
            BatteryOn => &[BatteryOff],
            BatteryOff => &[BatteryOn],
            CabActivate => &[CabDeactivate],
            CabDeactivate => &[CabActivate],
            RadioOn => &[RadioOff],
            RadioOff => &[RadioOn],
            OilPumpOn => &[OilPumpOff],
            OilPumpOff => &[OilPumpOn],
            FuelPumpOn => &[FuelPumpOff],
            FuelPumpOff => &[FuelPumpOn],
            PantographAirFromMain => &[PantographAirFromCompressor],
            // not the step to the main reservoir, but the compressor: so it is in the original
            PantographAirFromCompressor => &[PantographCompressorOn],
            PantographCompressorOn => &[PantographCompressorOff],
            PantographCompressorOff => &[PantographCompressorOn],
            PantographsValveOn => &[PantographsValveOff],
            FrontPantographUp => &[FrontPantographDown],
            FrontPantographDown => &[FrontPantographUp],
            RearPantographUp => &[RearPantographDown],
            RearPantographDown => &[RearPantographUp],
            ConverterOn => &[ConverterOff],
            ConverterOff => &[ConverterOn],
            LineBreakerClose => &[LineBreakerOpen],
            LineBreakerOpen => &[LineBreakerClose],
            CompressorOn => &[CompressorOff],
            CompressorOff => &[CompressorOn],
            FrontBlowersOn => &[FrontBlowersOff],
            RearBlowersOn => &[RearBlowersOff],
            SpringBrakeOn => &[SpringBrakeOff],
            SpringBrakeOff => &[SpringBrakeOn],
            HandBrakeOn => &[HandBrakeOff],
            HandBrakeOff => &[HandBrakeOn],
            WaterPumpOn => &[WaterPumpOff],
            WaterPumpOff => &[WaterPumpOn],
            WaterPumpBreakerOn => &[WaterPumpBreakerOff],
            WaterPumpBreakerOff => &[WaterPumpBreakerOn],
            WaterHeaterOn => &[WaterHeaterOff],
            WaterHeaterOff => &[WaterHeaterOn],
            WaterHeaterBreakerOn => &[WaterHeaterBreakerOff],
            WaterHeaterBreakerOff => &[WaterHeaterBreakerOn],
            WaterCircuitsLinkOn => &[WaterCircuitsLinkOff],
            WaterCircuitsLinkOff => &[WaterCircuitsLinkOn],
            IndependentBrakeApply => &[IndependentBrakeRelease],
            IndependentBrakeRelease => &[IndependentBrakeApply],
            SandOn => &[SandOff],
            SandOff => &[SandOn],
            HornOn => &[HornOff],
            DepartureSignalOn => &[DepartureSignalOff],
            DepartureSignalOff => &[DepartureSignalOn],
            RightDoorsOpen => &[RightDoorsClose],
            RightDoorsClose => &[RightDoorsOpen],
            LeftDoorsOpen => &[LeftDoorsClose],
            LeftDoorsClose => &[LeftDoorsOpen],
            RightDoorsPermit => &[RightDoorsForbid],
            RightDoorsForbid => &[RightDoorsPermit],
            LeftDoorsPermit => &[LeftDoorsForbid],
            LeftDoorsForbid => &[LeftDoorsPermit],
            DoorStepsOn => &[DoorStepsOff],
            DoorStepsOff => &[DoorStepsOn],
            TrainLightsOn => &[TrainLightsOff],
            TrainLightsOff => &[TrainLightsOn],
            TrainHeatingOn => &[TrainHeatingOff],
            TrainHeatingOff => &[TrainHeatingOn],
            HeadLampsPc1 => &[HeadLampsPc2, ShuntLampsTb1, LampsOff],
            HeadLampsPc2 => &[HeadLampsPc1, ShuntLampsTb1, LampsOff],
            ShuntLampsTb1 => &[HeadLampsPc1, HeadLampsPc2, TailLampsPc5, LampsOff],
            TailLampsPc5 => &[ShuntLampsTb1, LampsOff],
            LampsOff => &[HeadLampsPc1, HeadLampsPc2, TailLampsPc5, ShuntLampsTb1],
            ReleaserOn => &[ReleaserOff],
            ReleaserOff => &[ReleaserOn],
            _ => &[],
        }
    }

    /// Whether the original knows what to do with it. It never asks for the three others.
    pub(super) fn has_cue(self) -> bool {
        !matches!(
            self,
            Self::PantographsValveOff | Self::FrontBlowersOff | Self::RearBlowersOff
        )
    }
}

impl Driver {
    /// A step to be done (`cue_action`): the computer does it now, a person is told. It takes the ones back which can't be wanted
    /// with it, and waits until it is done.
    pub(crate) fn cue(&mut self, scene: &mut Scene<'_, '_>, hint: Hint, parameter: f32) {
        if !hint.has_cue() {
            return;
        }
        if !self.person || self.is_done_for_person(scene, hint) {
            self.do_step(scene, hint, parameter);
        }
        for back in hint.takes_back() {
            self.hints.remove(*back);
        }
        let parameter = self.kept_parameter(scene, hint, parameter);
        if self.is_done(scene, hint, parameter) == Some(false) {
            self.hints.add(hint, parameter);
        }
    }

    /// Takes the steps out which are done (`update_hints`).
    pub(crate) fn update_hints(&mut self, scene: &Scene<'_, '_>) {
        let mut hints = std::mem::take(&mut self.hints);
        hints.keep(|waiting| self.is_done(scene, waiting.hint, waiting.parameter) == Some(false));
        self.hints = hints;
    }

    /// Whether somebody does the step for a person too: the conductor with his doors, the assistant with the adapters and the
    /// lamps of the end of the train.
    fn is_done_for_person(&self, scene: &Scene<'_, '_>, hint: Hint) -> bool {
        match hint {
            Hint::RightDoorsOpen | Hint::RightDoorsClose | Hint::LeftDoorsOpen | Hint::LeftDoorsClose => {
                scene
                    .body(self.vehicle)
                    .is_some_and(|body| body.definition.fiz.doors.open_control == DoorControl::Conductor)
            }
            Hint::AdapterRemove => scene.around.settings.trainman,
            Hint::TailLampsPc5 => {
                let tail = self.train.ends[End::Rear];
                scene.around.settings.trainman
                    && !scene
                        .around
                        .vehicles
                        .are_connected(tail, self.vehicle, Couplings::CONTROL)
            }
            _ => false,
        }
    }

    /// Does a step.
    fn do_step(&mut self, scene: &mut Scene<'_, '_>, hint: Hint, parameter: f32) {
        use Hint::*;
        let (own, motors, pantographs) = (self.vehicle, self.controlling, self.pantographs);
        let scope = ALL;
        let head = self.train.ends[End::Front];
        let command = match hint {
            BatteryOn | BatteryOff => (
                own,
                C::BatterySwitch {
                    on: hint == BatteryOn,
                    scope,
                },
            ),
            CabActivate => {
                if scene
                    .body(own)
                    .is_some_and(|body| body.state.electrics.low_voltage.power_24v)
                {
                    scene.command(own, C::CabActivisation { enforce: false });
                    self.check_vehicles(scene, Orders::WAIT);
                }
                return;
            }
            CabDeactivate => (own, C::CabDeactivisation { enforce: false }),
            RadioOn | RadioOff => (own, C::SetRadio { on: hint == RadioOn }),
            RadioFuseOn => (own, C::SetRadioFuse { on: true }),
            RadioChannel => {
                self.service.radio_channel = parameter as i32;
                return;
            }
            OilPumpOn | OilPumpOff => (
                own,
                C::OilPumpSwitch {
                    on: hint == OilPumpOn,
                    scope,
                },
            ),
            FuelPumpOn | FuelPumpOff => (
                own,
                C::FuelPumpSwitch {
                    on: hint == FuelPumpOn,
                    scope,
                },
            ),
            PantographAirFromMain => (pantographs, C::PantographsToMainReservoir { on: true }),
            PantographAirFromCompressor => (pantographs, C::PantographsToMainReservoir { on: false }),
            PantographCompressorOn => (pantographs, C::PantographCompressorSwitch { on: true }),
            PantographCompressorOff => (pantographs, C::PantographCompressorSwitch { on: false }),
            PantographsValveOn => (
                own,
                C::OperatePantographsValve {
                    operation: Operation::Enable,
                    scope,
                },
            ),
            FrontPantographUp | FrontPantographDown | RearPantographUp | RearPantographDown => {
                let end = if matches!(hint, FrontPantographUp | FrontPantographDown) {
                    End::Front
                } else {
                    End::Rear
                };
                let up = matches!(hint, FrontPantographUp | RearPantographUp);
                let operation = if up { Operation::Enable } else { Operation::Disable };
                (
                    own,
                    C::OperatePantographValve {
                        end,
                        operation,
                        scope,
                    },
                )
            }
            ConverterOn => {
                scene.command(own, C::ConverterSwitch { on: true, scope });
                // a vehicle whose line contactors wait for its own converter would never take power with its local switch left off
                for (id, _) in scene.around.vehicles.train(own, End::Front, Couplings::CONTROL) {
                    let held = scene.body(id).is_some_and(|body| {
                        connectors::held_by_local_converter_switch(body.definition, body.state)
                    });
                    if held {
                        scene.command(id, C::ConverterLocalSwitch { on: true });
                    }
                }
                return;
            }
            ConverterOff => (own, C::ConverterSwitch { on: false, scope }),
            ConverterRelayReset => (
                own,
                C::RelayReset {
                    relays: Relays::CONVERTER_PRIMARY,
                    scope,
                },
            ),
            GroundRelayReset => (
                own,
                C::RelayReset {
                    relays: Relays::MAIN_GROUND,
                    scope,
                },
            ),
            MotorRelayReset => (
                own,
                C::RelayReset {
                    relays: Relays::MOTOR_OVERLOAD,
                    scope,
                },
            ),
            LineBreakerClose | LineBreakerOpen => (
                own,
                C::MainSwitch {
                    on: hint == LineBreakerClose,
                    scope,
                },
            ),
            CompressorOn | CompressorOff => (
                own,
                C::CompressorSwitch {
                    on: hint == CompressorOn,
                    scope,
                },
            ),
            FrontBlowersOn | RearBlowersOn => {
                let end = if hint == FrontBlowersOn {
                    End::Front
                } else {
                    End::Rear
                };
                scene.command(
                    own,
                    C::MotorBlowersSwitchOff {
                        on: false,
                        end,
                        scope,
                    },
                );
                (own, C::MotorBlowersSwitch { on: true, end, scope })
            }
            SpringBrakeOn | SpringBrakeOff => (
                own,
                C::SpringBrakeActivate {
                    on: hint == SpringBrakeOn,
                },
            ),
            HandBrakeOn => (
                own,
                C::IncManualBrakeLevel {
                    speed: HAND_BRAKE_NOTCHES,
                },
            ),
            HandBrakeOff => (
                own,
                C::DecManualBrakeLevel {
                    speed: HAND_BRAKE_NOTCHES,
                },
            ),
            ControllerToIdle => {
                while scene.body(motors).is_some_and(|body| motors_on(&body) == 0)
                    && scene.command(motors, C::IncMainCtrl { speed: 1 })
                {}
                return;
            }
            ControllerToSeries => {
                if !scene.body(motors).is_some_and(|body| branches_on(&body) > 1) {
                    return;
                }
                if scene
                    .body(motors)
                    .is_some_and(|body| body.state.controllers.second != 0)
                {
                    scene.command(motors, C::DecScndCtrl { speed: 2 });
                }
                while scene.body(motors).is_some_and(|body| branches_on(&body) > 1)
                    && scene.command(motors, C::DecMainCtrl { speed: 1 })
                {}
                return;
            }
            ControllerToZero => return self.zero_speed(scene, false),
            ControllerUnlockReverser => {
                while scene.body(motors).is_some_and(|body| !may_turn_reverser(&body))
                    && scene.command(motors, C::DecMainCtrl { speed: 1 })
                {}
                return;
            }
            PowerLess => {
                self.dec_speed(scene, false);
                return;
            }
            PowerMore => {
                self.inc_speed(scene);
                return;
            }
            BuffersCompress => {
                if scene
                    .body(motors)
                    .is_some_and(|body| body.state.traction.force.abs() < PRESS_LIMIT)
                {
                    self.inc_speed(scene);
                }
                return;
            }
            SecondControllerToZero => (motors, C::DecScndCtrl { speed: 2 }),
            WaterPumpOn | WaterPumpOff => (
                motors,
                C::WaterPumpSwitch {
                    on: hint == WaterPumpOn,
                    scope,
                },
            ),
            WaterPumpBreakerOn | WaterPumpBreakerOff => (
                motors,
                C::WaterPumpBreakerSwitch {
                    on: hint == WaterPumpBreakerOn,
                    scope,
                },
            ),
            WaterHeaterOn | WaterHeaterOff => (
                motors,
                C::WaterHeaterSwitch {
                    on: hint == WaterHeaterOn,
                    scope,
                },
            ),
            WaterHeaterBreakerOn | WaterHeaterBreakerOff => (
                motors,
                C::WaterHeaterBreakerSwitch {
                    on: hint == WaterHeaterBreakerOn,
                    scope,
                },
            ),
            WaterCircuitsLinkOn | WaterCircuitsLinkOff => (
                motors,
                C::WaterCircuitsLinkSwitch {
                    on: hint == WaterCircuitsLinkOn,
                    scope,
                },
            ),
            TrainBrakeUnlockPipe => {
                if let Some(unlock) = self.pipe_unlock_position(scene) {
                    while self.braking.handle >= unlock && self.brake_level_add(-1.0) {}
                }
                return;
            }
            TrainBrakeRelease => return self.brake_level_set(crate::controls::RUNNING),
            TrainBrakeApply => {
                if self.braking.system != BrakeSystem::ElectroPneumatic || self.braking.force_air {
                    // straight to it: the time since the handle moved goes on
                    self.braking.handle = 3.0;
                    return;
                }
                let Some(body) = scene.body(own) else { return };
                (
                    own,
                    C::BrakeLevelSet {
                        position: body.state.air.brakes.handle.position(HandlePosition::EpBrake),
                    },
                )
            }
            BrakeLess | BrakeMore => {
                let changed = if hint == BrakeLess {
                    self.dec_brake(scene)
                } else {
                    self.inc_brake(scene)
                };
                if changed && parameter > 0.0 {
                    self.timers.brake = f64::from(parameter);
                }
                return;
            }
            BrakesRelease => {
                while self.dec_brake(scene) {}
                return;
            }
            BrakeLap => return self.lap_brake(scene),
            IndependentBrakeApply => {
                let Some(body) = scene
                    .body(own)
                    .filter(|body| body.state.air.brakes.levers.independent < 1.0)
                else {
                    return;
                };
                let emergency = body.definition.fiz.control.eim_emergency;
                scene.command(
                    own,
                    C::IncLocalBrakeLevel {
                        speed: INDEPENDENT_BRAKE_STEPS as f32,
                    },
                );
                if emergency {
                    scene.command(own, C::DecLocalBrakeLevel { speed: 1.0 });
                }
                return;
            }
            IndependentBrakeRelease => return self.zero_local_brake(scene),
            DirectionForward => return self.order_direction_change(scene, 1),
            DirectionBackward => return self.order_direction_change(scene, -1),
            DirectionOther => {
                self.order_direction_change(scene, self.assignment.wanted_direction);
                return self.direction_change(scene);
            }
            DirectionNone => return self.zero_direction(scene),
            SandOn | SandOff => (
                motors,
                C::Sandbox {
                    on: hint == SandOn,
                    scope,
                },
            ),
            AntiSlip => (motors, C::AntiSlippingButton),
            HornOn => (
                own,
                C::SetWarningSignal {
                    horns: Horns(parameter as i32 as u8),
                },
            ),
            HornOff => (own, C::SetWarningSignal { horns: Horns::NONE }),
            DoorLocksOn => (own, C::LockDoors { on: true, scope }),
            DepartureSignalOn | DepartureSignalOff => (
                own,
                C::SignalDeparture {
                    on: hint == DepartureSignalOn,
                    scope,
                },
            ),
            RightDoorsOpen | RightDoorsClose => (
                own,
                C::OperateDoors {
                    side: Side::Right,
                    open: hint == RightDoorsOpen,
                    scope,
                },
            ),
            LeftDoorsOpen | LeftDoorsClose => (
                own,
                C::OperateDoors {
                    side: Side::Left,
                    open: hint == LeftDoorsOpen,
                    scope,
                },
            ),
            RightDoorsPermit | RightDoorsForbid => (
                own,
                C::PermitDoors {
                    side: Side::Right,
                    on: hint == RightDoorsPermit,
                    scope,
                },
            ),
            LeftDoorsPermit | LeftDoorsForbid => (
                own,
                C::PermitDoors {
                    side: Side::Left,
                    on: hint == LeftDoorsPermit,
                    scope,
                },
            ),
            DoorStepsOn | DoorStepsOff => (
                own,
                C::PermitDoorStep {
                    on: hint == DoorStepsOn,
                    scope,
                },
            ),
            TrainLightsOn | TrainLightsOff => {
                let on = hint == TrainLightsOn;
                scene.command(own, C::CompartmentLightsSwitch { on, scope });
                (own, C::CompartmentLightsSwitchOff { on: !on, scope })
            }
            TrainHeatingOn | TrainHeatingOff => (
                own,
                C::HeatingSwitch {
                    on: hint == TrainHeatingOn,
                    scope,
                },
            ),
            AcknowledgeAlerter => {
                if !scene
                    .body(own)
                    .is_some_and(|body| body.state.security.protection.security.is_blinking())
                {
                    return;
                }
                (own, C::SecuritySystemReset)
            }
            AcknowledgeCabSignal => {
                if !scene
                    .body(own)
                    .is_some_and(|body| body.state.security.protection.security.is_cab_signal_lit())
                {
                    return;
                }
                (own, C::CabSignalReset)
            }
            AdapterAttach => {
                // without room for it the step stays
                let _ = scene
                    .around
                    .vehicles
                    .attach_adapter(head, end_of(parameter), false);
                return;
            }
            AdapterRemove => {
                let _ = scene.around.vehicles.remove_adapter(head, end_of(parameter));
                return;
            }
            HeadLampsPc1 => return scene.around.vehicles.light_ends(head, Some(HEAD_OF_TRAIN), None),
            HeadLampsPc2 => return scene.around.vehicles.light_ends(head, Some(WRONG_TRACK), None),
            ShuntLampsTb1 => {
                // the head and the tail are by the way it goes, the lamps for shunting are not
                let forwards = scene
                    .body(own)
                    .is_none_or(|body| body.state.controllers.direction >= 0);
                let (left, right) = (LampSet::HEADLIGHT_LEFT, LampSet::HEADLIGHT_RIGHT);
                let (at_head, at_tail) = if forwards { (right, left) } else { (left, right) };
                return self.lights(scene, at_head, at_tail);
            }
            TailLampsPc5 => {
                return scene.around.vehicles.light_ends(
                    self.train.ends[End::Rear],
                    None,
                    Some(END_OF_TRAIN),
                );
            }
            LampsOff => return self.lights(scene, LampSet::NONE, LampSet::NONE),
            ReleaserOn | ReleaserOff => (
                own,
                C::BrakeReleaser {
                    on: hint == ReleaserOn,
                },
            ),
            // to wait there is nothing to do, and for the others nobody has written anything
            WaitTemperature
            | WaitPressure
            | WaitPantographPressure
            | WaitBrakeCharge
            | WaitLoadExchange
            | WaitDepartureTime
            | PantographsValveOff
            | FrontBlowersOff
            | RearBlowersOff => return,
        };
        scene.command(command.0, command.1);
    }

    /// The position of the driver's valve which unlocks the brake pipe, if the vehicle has one.
    pub(super) fn pipe_unlock_position(&self, scene: &Scene<'_, '_>) -> Option<f64> {
        let position = scene
            .body(self.vehicle)?
            .definition
            .fiz
            .brakes
            .pipe_lock
            .unlock_position;
        (position != -3.0).then_some(position)
    }
}
