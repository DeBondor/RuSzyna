// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/drive.cpp, tests/unit/scenario.cpp, tests/unit/dieselelectric.h
//! A train with a driver in its first vehicle, who makes it ready and drives it as the program behind the tests of the original
//! does.

use std::sync::Arc;

use rsz_brakes::HandlePosition;
use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::{Couplings, EngineKind, Start, TrainKind};

use crate::commands::VehicleCommand as C;
use crate::controllers::{positions, rows};
use crate::definition::VehicleDefinition;
use crate::electrics::train_line::trainset_high_voltage;
use crate::fleet::{FrameTime, Turn};
use crate::rig::Rig;
use crate::state::{Driver, VehicleState};
use crate::types::{HAND_BRAKE_NOTCHES, Operation, Relays, Scope};
use crate::vehicle::Placement;

/// The voltage of the wire \[V\].
pub const WIRE: f64 = 3000.0;
/// Everything a coupling can have, as within a unit.
pub const FULL_COUPLING: Couplings = Couplings::COUPLER
    .with(Couplings::BRAKE_HOSE)
    .with(Couplings::MAIN_HOSE)
    .with(Couplings::CONTROL)
    .with(Couplings::GANGWAY)
    .with(Couplings::HEATING)
    .with(Couplings::PERMANENT)
    .with(Couplings::POWER_110V)
    .with(Couplings::POWER_24V)
    .with(Couplings::HIGH_VOLTAGE);

const WHOLE: Scope = Scope::Consist;
/// The step of a run at a speed held \[s\].
const STEP: f64 = 0.01;

/// Vehicles joined on a level track.
pub struct Train {
    pub rig: Rig,
    pub ids: Vec<VehicleId>,
    /// The vehicle whose engine the driver works.
    engine: usize,
    /// The one with the pantographs.
    pantographs: usize,
    /// The game blends the brakes of a train of induction motor vehicles in every frame; most tests of the original step them
    /// without it.
    pub blended: bool,
}

impl Train {
    /// The vehicles one behind another, at a speed \[km/h\].
    pub fn new(definitions: &[Arc<VehicleDefinition>], speed: f64) -> Self {
        let mut rig = Rig::new();
        rig.track.friction = 0.15;
        rig.voltage = WIRE;
        let mut ids = Vec::new();
        for (index, definition) in definitions.iter().enumerate() {
            let placement = Placement {
                velocity: speed / 3.6,
                cab: i32::from(index == 0),
                ready: speed != 0.0,
                ..Placement::default()
            };
            ids.push(rig.add(
                &format!("vehicle {index}"),
                Arc::clone(definition),
                &placement,
                0.0,
                false,
            ));
            assert!(
                index == 0 || rig.join_last(FULL_COUPLING),
                "the vehicles are joined"
            );
        }
        // the integrated controller is worked in the vehicle of the driver
        rig.vehicle_mut(ids[0]).state.driver = Some(Driver {
            person: true,
            primary: true,
        });
        let first = |found: &dyn Fn(&VehicleDefinition) -> bool| {
            definitions
                .iter()
                .position(|definition| found(definition))
                .unwrap_or(0)
        };
        Self {
            engine: first(&|definition| {
                let drives = !matches!(definition.engine(), EngineKind::None | EngineKind::Dumb);
                definition.power() > 1.0 && drives
            }),
            pantographs: first(&VehicleDefinition::has_collectors),
            blended: true,
            rig,
            ids,
        }
    }

    /// One standing vehicle, with the driver in it.
    pub fn alone(definition: &Arc<VehicleDefinition>) -> Self {
        Self::new(&[Arc::clone(definition)], 0.0)
    }

    /// The vehicle whose engine the driver works.
    pub fn engine(&self) -> &VehicleState {
        self.rig.state(self.ids[self.engine])
    }

    pub fn engine_mut(&mut self) -> &mut VehicleState {
        &mut self.rig.vehicle_mut(self.ids[self.engine]).state
    }

    pub fn definition(&self) -> &VehicleDefinition {
        self.rig
            .fleet
            .vehicle(self.ids[self.engine])
            .expect("the engine")
            .definition()
    }

    /// Works on the vehicle with the engine as in its turn of a step.
    pub fn turn<R>(&mut self, work: impl FnOnce(&mut Turn<'_, '_>) -> R) -> R {
        self.rig
            .fleet
            .with_turn(self.ids[self.engine], work)
            .expect("the engine")
    }

    fn command_to(&mut self, index: usize, command: C) -> bool {
        self.rig
            .fleet
            .command(self.ids[index], command)
            .expect("a command which can be done")
    }

    /// Works a control of the cab; returns whether it changed anything.
    pub fn cab(&mut self, command: C) -> bool {
        self.command_to(0, command)
    }

    /// Works a control of the vehicle with the engine.
    pub fn command(&mut self, command: C) -> bool {
        self.command_to(self.engine, command)
    }

    pub fn notch_up(&mut self) -> bool {
        self.command(C::IncMainCtrl { speed: 1 })
    }

    pub fn notch_down(&mut self) -> bool {
        self.command(C::DecMainCtrl { speed: 1 })
    }

    /// How far over the last position without power the master controller is.
    pub fn power_position(&self) -> i32 {
        positions::power_position(self.definition(), self.engine())
    }

    pub fn is_max_power(&self) -> bool {
        positions::is_max_power(self.definition(), self.engine())
    }

    pub fn attend(&mut self) {
        let security = &self.rig.state(self.ids[0]).security.protection.security;
        if security.is_cab_signal_lit() && security.config().separate_acknowledge {
            self.cab(C::CabSignalReset);
        }
        if self
            .rig
            .state(self.ids[0])
            .security
            .protection
            .security
            .is_blinking()
        {
            self.cab(C::SecuritySystemReset);
        }
    }

    /// Goes on for whole seconds, the driver attending to the vigilance.
    pub fn wait(&mut self, seconds: u32) {
        self.wait_with(seconds, |_| {});
    }

    /// The pumps and the heater of the water of a diesel engine.
    fn prepare_diesel(&mut self) {
        self.cab(C::OilPumpSwitch {
            on: true,
            scope: WHOLE,
        });
        for command in [
            C::WaterPumpBreakerSwitch {
                on: true,
                scope: WHOLE,
            },
            C::WaterPumpSwitch {
                on: true,
                scope: WHOLE,
            },
            C::WaterHeaterBreakerSwitch {
                on: true,
                scope: WHOLE,
            },
            C::WaterHeaterSwitch {
                on: true,
                scope: WHOLE,
            },
        ] {
            self.command(command);
        }
        self.cab(C::FuelPumpSwitch {
            on: true,
            scope: WHOLE,
        });
    }

    fn raise_pantographs(&mut self) {
        let at = self.pantographs;
        let vehicle = self.rig.fleet.vehicle(self.ids[at]).expect("the pantographs");
        let auto_valve = vehicle.definition().fiz.control.starts.pantograph_auto_valve;
        let enough = if vehicle.definition().train_kind() == TrainKind::Emu {
            2.6
        } else {
            3.6
        };
        let air = &vehicle.state.electrics.pantograph_air;
        if air.pressure < enough {
            if !auto_valve {
                self.command_to(at, C::PantographsToMainReservoir { on: false });
            }
            self.command_to(at, C::PantographCompressorSwitch { on: true });
        } else if !air.connected_to_main || air.pressure <= vehicle.state.air.main_pipe.pressure {
            self.command_to(at, C::PantographCompressorSwitch { on: false });
        }
        let operation = Operation::Enable;
        self.cab(C::OperatePantographsValve {
            operation,
            scope: WHOLE,
        });
        self.cab(C::OperatePantographValve {
            end: End::Rear,
            operation,
            scope: WHOLE,
        });
    }

    pub fn forward(&mut self) {
        for _ in 0..3 {
            if self.rig.state(self.ids[0]).controllers.direction <= 0 {
                self.cab(C::DirectionForward);
            }
        }
    }

    /// The line breaker closes only with the controller at zero, after its relays were reset.
    fn close_line_breaker(&mut self) {
        while self.command(C::DecMainCtrl { speed: 2 }) {}
        self.command(C::DecScndCtrl { speed: 2 });
        let relays = Relays::MAIN_GROUND
            .with(Relays::MOTOR_OVERLOAD)
            .with(Relays::CONVERTER_PRIMARY);
        self.cab(C::RelayReset { relays, scope: WHOLE });
        if self.definition().engine() == EngineKind::DieselEngine {
            // a mechanical diesel starts at idle, the first position giving the engine fuel
            while rows::resistors(self.definition(), self.engine().controllers.main).motors == 0
                && self.notch_up()
            {}
        }
        self.cab(C::MainSwitch {
            on: true,
            scope: WHOLE,
        });
    }

    fn switch_auxiliaries_on(&mut self) {
        self.cab(C::ConverterSwitch {
            on: true,
            scope: WHOLE,
        });
        self.cab(C::CompressorSwitch {
            on: true,
            scope: WHOLE,
        });
        self.switch_blowers(true);
    }

    /// The blowers of the motors, where there are any.
    pub fn switch_blowers(&mut self, on: bool) {
        let cab = self.rig.fleet.vehicle(self.ids[0]).expect("the cab");
        if cab.definition().fiz.engine.motor_blowers.speed == 0.0 {
            return;
        }
        for end in End::BOTH {
            self.cab(C::MotorBlowersSwitchOff {
                on: !on,
                end,
                scope: WHOLE,
            });
            self.cab(C::MotorBlowersSwitch {
                on,
                end,
                scope: WHOLE,
            });
        }
    }

    fn is_ready(&self) -> bool {
        let (fiz, state) = (&self.definition().fiz, self.engine());
        let air = fiz.air.main_reservoir_volume <= 0.0 || state.air.main_pipe.pressure >= 4.5;
        let converter = fiz.control.starts.converter != Start::Manual || state.electrics.converter.running;
        state.traction.main.line_breaker.closed && air && converter
    }

    /// Goes on for whole seconds as well; `each` sees the train after every step.
    pub fn wait_with(&mut self, seconds: u32, mut each: impl FnMut(&Self)) {
        for step in 0..seconds * 100 {
            if step % 100 == 0 {
                self.attend();
            }
            self.rig.step(FrameTime::of_steps(1));
            if !self.blended {
                // what the blending asks of the motors in the next step
                for id in &self.ids {
                    self.rig.vehicle_mut(*id).state.controllers.analog = 0.0;
                }
            }
            each(self);
        }
    }

    /// Makes the train ready to run.
    pub fn start_up(&mut self) {
        assert!(self.try_start_up(), "the train didn't get ready");
    }

    /// The same, a round of actions a second. Returns whether it got ready.
    pub fn try_start_up(&mut self) -> bool {
        let collector = self
            .rig
            .fleet
            .vehicle(self.ids[self.pantographs])
            .is_some_and(|vehicle| vehicle.definition().has_collectors());
        let diesel = matches!(
            self.definition().engine(),
            EngineKind::DieselEngine | EngineKind::DieselElectric
        );
        let first_breaker = self
            .definition()
            .fiz
            .control
            .starts
            .pantographs_require_line_breaker;
        let least = self
            .definition()
            .fiz
            .power
            .engine
            .collector()
            .map_or(0.0, |wire| wire.min_voltage);
        let mut auxiliaries = false;
        for _ in 0..300 {
            self.cab(C::BatterySwitch {
                on: true,
                scope: WHOLE,
            });
            self.cab(C::CabActivisation { enforce: false });
            if diesel {
                self.prepare_diesel();
            }
            if first_breaker && !self.engine().traction.main.line_breaker.closed {
                self.forward();
                self.close_line_breaker();
            }
            if collector {
                self.raise_pantographs();
            }
            let own = self.engine().electrics.pantograph_circuit.supply_voltage;
            if !collector || self.turn(|turn| trainset_high_voltage(turn)).max(own) > least {
                self.forward();
                if self.engine().traction.main.line_breaker.closed {
                    self.switch_auxiliaries_on();
                    auxiliaries = true;
                } else {
                    self.close_line_breaker();
                }
            }
            self.wait(1);
            if auxiliaries && self.is_ready() {
                return true;
            }
        }
        false
    }

    /// The driver's valve in a position of its own.
    pub fn handle_to(&mut self, position: HandlePosition) {
        let brakes = &self.rig.state(self.ids[0]).air.brakes;
        let position = brakes.handle.position(position);
        self.cab(C::BrakeLevelSet { position });
    }

    /// Every brake the driver has a hand on, and the hand and spring brakes of the others.
    pub fn release_brakes(&mut self) {
        self.handle_to(HandlePosition::Running);
        self.cab(C::DecLocalBrakeLevel { speed: 10.0 });
        self.cab(C::SpringBrakeActivate { on: false });
        for index in 0..self.ids.len() {
            self.command_to(
                index,
                C::DecManualBrakeLevel {
                    speed: HAND_BRAKE_NOTCHES,
                },
            );
            self.rig
                .vehicle_mut(self.ids[index])
                .state
                .air
                .brakes
                .spring
                .activate = false;
        }
    }

    /// Started, the brakes released, forward (`test::MakeReady`).
    pub fn make_ready(&mut self) {
        self.start_up();
        self.release_brakes();
        self.forward();
    }

    pub fn get_going(&mut self) {
        self.release_brakes();
        self.forward();
        self.wait(20);
    }

    /// Whether a pressure switch in the train still cuts the start off.
    fn is_start_cut_off(&self) -> bool {
        self.ids.iter().any(|id| {
            let relays = &self.rig.state(*id).traction.main.relays;
            !relays.pressure_switch
        })
    }

    /// The controller to its last position, a notch a second once the first one has closed the contactors.
    pub fn full_power(&mut self, seconds: u32) {
        for _ in 0..120 {
            if !self.is_start_cut_off() {
                break;
            }
            self.wait(1);
        }
        self.notch_up();
        for _ in 0..90 {
            if self.engine().traction.main.contactors.closed {
                break;
            }
            self.wait(1);
        }
        for _ in 0..60 {
            if self.is_max_power() {
                break;
            }
            self.notch_up();
            self.wait(1);
        }
        self.wait(seconds);
    }

    pub fn notch_back(&mut self, position: i32) {
        while self.engine().controllers.main > position && self.notch_down() {
            self.wait(1);
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        let around = std::f64::consts::PI * self.definition().wheel_diameter();
        let body = &mut self.engine_mut().body;
        body.velocity = speed / 3.6;
        body.speed = speed.abs();
        body.wheels.revolutions = body.velocity / around;
    }

    /// Goes on with the speed \[km/h\] held, as on a roller rig; `each` sees the train after every step (`test::HoldSpeed`).
    pub fn hold_with(&mut self, speed: f64, seconds: f64, mut each: impl FnMut(&Self)) {
        for step in 0..(seconds / STEP).round() as u32 {
            if step % 100 == 0 {
                self.attend();
            }
            self.set_speed(speed);
            self.rig.step(FrameTime::of_steps(1));
            each(self);
        }
    }

    pub fn hold(&mut self, speed: f64, seconds: f64) {
        self.hold_with(speed, seconds, |_| {});
    }

    /// The controller up to a position, two a second, with the speed held (`test::NotchUpHeld`).
    pub fn notch_up_held(&mut self, position: i32, speed: f64) {
        for _ in 0..200 {
            if self.power_position() >= position {
                break;
            }
            self.notch_up();
            self.hold(speed, 0.5);
        }
    }

    /// The mean of a value over the seconds of a run at a speed held (`test::MeanHeld`).
    pub fn mean_held(&mut self, speed: f64, seconds: f64, value: impl Fn(&VehicleState) -> f64) -> f64 {
        let (mut sum, mut count) = (0.0, 0.0);
        self.hold_with(speed, seconds, |train| {
            sum += value(train.engine());
            count += 1.0;
        });
        sum / count
    }

    /// The revolutions of the engine \[1/min\].
    pub fn rpm(&self) -> f64 {
        60.0 * self.engine().traction.revolutions
    }

    /// The tractive force \[N\] (`Ft`).
    pub fn force(&self) -> f64 {
        self.engine().traction.force
    }
}
