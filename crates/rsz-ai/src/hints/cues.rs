// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driverhints.cpp
//! What each step does, which other steps it takes back, and when it is done.

use rsz_brakes::HandlePosition;
use rsz_core::End;
use rsz_dynamics::coupler::CouplerType;
use rsz_physics::controllers::{connectors, positions, rows};
use rsz_physics::types::{
    BySide, Device, HAND_BRAKE_NOTCHES, Horns, INDEPENDENT_BRAKE_STEPS, LampSet, Operation, Relays, Scope,
    Side,
};
use rsz_physics::{VehicleCommand as C, couplers};
use rsz_vehicle::lights::{END_OF_TRAIN, HEAD_OF_TRAIN, shows_head, shows_head_on_wrong_track, shows_tail};
use rsz_vehicle_def::fiz::{
    AntiSlipBrake, BrakeSystem, Couplings, DoorControl, EimController, LocalBrakeKind, Start,
};

use super::Hint;
use crate::driver::Driver;
use crate::orders::Orders;
use crate::scene::{Body, Scene};
use crate::state::NO_ACCELERATION;

/// The lamps of a train on the wrong track, Pc2.
pub(crate) const WRONG_TRACK: LampSet = LampSet::RED_LEFT
    .with(LampSet::HEADLIGHT_RIGHT)
    .with(LampSet::HEADLIGHT_UPPER);
/// A force above which the buffers are pressed enough, and one beyond which no more power is given for it \[N\].
const PRESSED: f64 = 30.0;
const PRESS_LIMIT: f64 = 50_000.0;

const ALL: Scope = Scope::Consist;

/// The end of a number a step has: 0 the front.
fn end_of(parameter: f32) -> End {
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
    fn has_cue(self) -> bool {
        !matches!(
            self,
            Self::PantographsValveOff | Self::FrontBlowersOff | Self::RearBlowersOff
        )
    }
}

fn is_off_by_hand(start: Start, device: &Device) -> bool {
    start != Start::Manual || (!device.enabled && !device.active)
}

/// The doors of a side of the train, or none.
fn on(side: Side, state: &BySide<bool>) -> bool {
    state[side]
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
                return scene
                    .around
                    .vehicles
                    .light_ends(self.train.ends[End::Rear], None, Some(END_OF_TRAIN));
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
    fn pipe_unlock_position(&self, scene: &Scene<'_, '_>) -> Option<f64> {
        let position = scene
            .body(self.vehicle)?
            .definition
            .fiz
            .brakes
            .pipe_lock
            .unlock_position;
        (position != -3.0).then_some(position)
    }

    /// The number a step waits with, from the one it was asked for with.
    fn kept_parameter(&self, scene: &Scene<'_, '_>, hint: Hint, parameter: f32) -> f32 {
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return 0.0;
        };
        let (pull, brake) = (
            motors.state.traction.force.abs(),
            motors.state.body.forces.braking.abs(),
        );
        match hint {
            Hint::RadioChannel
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
        if !hint.has_cue() || matches!(hint, BrakeLap | HornOff) {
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
                    && positions::is_second_no_power(motors.definition, motors.state)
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
            BrakeLap | HornOff | PantographsValveOff | FrontBlowersOff | RearBlowersOff => return None,
        })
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
fn motors_on(body: &Body<'_>) -> i32 {
    rows::resistors(body.definition, body.state.controllers.main).motors
}

/// The branches of motors there (`RList[].Bn`).
fn branches_on(body: &Body<'_>) -> i32 {
    rows::resistors(body.definition, body.state.controllers.main).branches
}

fn may_turn_reverser(body: &Body<'_>) -> bool {
    rsz_physics::cab::driving::direction_change_allowed(body.definition, body.state)
}

fn has_two_circuits(body: &Body<'_>) -> bool {
    body.definition.fiz.diesel.heat.auxiliary_circuit
}
