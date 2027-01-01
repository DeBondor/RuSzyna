// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/drive.cpp, tests/unit/scenario.cpp
//! A train with a driver, who makes it ready and drives it as the program behind the original's tests does.

use std::sync::Arc;

use rsz_brakes::HandlePosition;
use rsz_core::End;
use rsz_physics::controllers::positions;
use rsz_physics::electrics::train_line::trainset_high_voltage;
use rsz_physics::types::{Operation, Relays, Scope};
use rsz_physics::{Settings, VehicleCommand as C, VehicleDefinition};
use rsz_vehicle_def::fiz::{EngineKind, Start, TrainKind};

use crate::train::{ALL_NOTCHES, FULL_COUPLING, FULL_LEVER, Train, always_stepped, real};

/// The wire of the Polish railways \[V\].
const WIRE: f64 = 3000.0;
const WHOLE: Scope = Scope::Consist;

/// A train with a driver in its first vehicle, who does what the original's program does.
pub struct Driven {
    pub train: Train,
    /// The vehicle he sits in.
    pub lead: usize,
    /// The vehicle with the engine he works.
    pub engine: usize,
    /// The one with the pantographs.
    pub pantographs: usize,
}

impl Driven {
    pub fn new(paths: &[&str], speed: f64) -> Option<Self> {
        Self::with(always_stepped(), paths, speed)
    }

    pub fn with(settings: Settings, paths: &[&str], speed: f64) -> Option<Self> {
        let mut train = Train::with(settings);
        train.rig.voltage = WIRE;
        for (index, path) in paths.iter().enumerate() {
            train.add(real(path)?, i32::from(index == 0), FULL_COUPLING, speed);
        }
        let first = |found: &dyn Fn(usize) -> bool| (0..paths.len()).find(|&index| found(index)).unwrap_or(0);
        let engine = first(&|index| {
            let definition = train.vehicle(index).definition();
            let drives = matches!(
                definition.engine(),
                EngineKind::ElectricSeriesMotor
                    | EngineKind::ElectricInductionMotor
                    | EngineKind::DieselEngine
                    | EngineKind::DieselElectric
            );
            definition.power() > 1.0 && drives
        });
        let pantographs = first(&|index| train.vehicle(index).definition().has_collectors());
        Some(Self {
            train,
            lead: 0,
            engine,
            pantographs,
        })
    }

    /// One vehicle with him in it.
    pub fn alone(definition: Arc<VehicleDefinition>) -> Self {
        let mut train = Train::new();
        train.add(definition, 1, FULL_COUPLING, 0.0);
        Self {
            train,
            lead: 0,
            engine: 0,
            pantographs: 0,
        }
    }

    pub fn cab(&mut self, command: C) -> bool {
        self.train.command(self.lead, command)
    }

    /// Goes on for so many seconds, with the driver attending to the vigilance device.
    pub fn drive(&mut self, seconds: u32) {
        for _ in 0..seconds {
            let security = &self.train.state(self.lead).security.protection.security;
            let cab_signal = security.is_cab_signal_lit() && security.config().separate_acknowledge;
            if cab_signal {
                self.cab(C::CabSignalReset);
            }
            if self
                .train
                .state(self.lead)
                .security
                .protection
                .security
                .is_blinking()
            {
                self.cab(C::SecuritySystemReset);
            }
            self.train.run(1.0);
        }
    }

    pub fn is_ready(&self) -> bool {
        let state = self.train.state(self.engine);
        let fiz = &self.train.vehicle(self.engine).definition().fiz;
        let air = fiz.air.main_reservoir_volume <= 0.0 || state.air.main_pipe.pressure >= 4.5;
        let converter = fiz.control.starts.converter != Start::Manual || state.electrics.converter.running;
        state.traction.main.line_breaker.closed && air && converter
    }

    pub fn raise_pantographs(&mut self) {
        let at = self.pantographs;
        let state = self.train.state(at);
        let air = &state.electrics.pantograph_air;
        let emu = self.train.vehicle(at).definition().train_kind() == TrainKind::Emu;
        if air.pressure < if emu { 2.6 } else { 3.6 } {
            if !self
                .train
                .vehicle(at)
                .definition()
                .fiz
                .control
                .starts
                .pantograph_auto_valve
            {
                self.train
                    .command(at, C::PantographsToMainReservoir { on: false });
            }
            self.train.command(at, C::PantographCompressorSwitch { on: true });
        } else if !air.connected_to_main || air.pressure <= state.air.main_pipe.pressure {
            self.train
                .command(at, C::PantographCompressorSwitch { on: false });
        }
        self.cab(C::OperatePantographsValve {
            operation: Operation::Enable,
            scope: WHOLE,
        });
        self.cab(C::OperatePantographValve {
            end: End::Rear,
            operation: Operation::Enable,
            scope: WHOLE,
        });
    }

    pub fn forward(&mut self) {
        for _ in 0..3 {
            if self.train.state(self.lead).controllers.direction <= 0 {
                self.cab(C::DirectionForward);
            }
        }
    }

    pub fn close_line_breaker(&mut self) {
        for _ in 0..200 {
            if !self.train.command(self.engine, C::DecMainCtrl { speed: 2 }) {
                break;
            }
        }
        self.train.command(self.engine, C::DecScndCtrl { speed: 2 });
        self.cab(C::RelayReset {
            relays: Relays(Relays::MAIN_GROUND.0 | Relays::MOTOR_OVERLOAD.0 | Relays::CONVERTER_PRIMARY.0),
            scope: WHOLE,
        });
        self.cab(C::MainSwitch {
            on: true,
            scope: WHOLE,
        });
    }

    /// Makes the train ready to run, an action a second, for ten minutes at most.
    pub fn start_up(&mut self) {
        let collector = self.train.vehicle(self.pantographs).definition().has_collectors();
        let mut auxiliaries = false;
        for _ in 0..600 {
            self.cab(C::BatterySwitch {
                on: true,
                scope: WHOLE,
            });
            self.cab(C::CabActivisation { enforce: false });
            let blocked = self
                .train
                .vehicle(self.engine)
                .definition()
                .fiz
                .control
                .starts
                .pantographs_require_line_breaker;
            if blocked && !self.train.state(self.engine).traction.main.line_breaker.closed {
                // they rise only through the closed line breaker, which closes without their voltage
                self.forward();
                self.close_line_breaker();
            }
            if collector {
                self.raise_pantographs();
            }
            let least = self
                .train
                .vehicle(self.engine)
                .definition()
                .fiz
                .power
                .engine
                .collector();
            let least = least.map_or(0.0, |collector| collector.min_voltage);
            let own = self
                .train
                .state(self.engine)
                .electrics
                .pantograph_circuit
                .supply_voltage;
            let supply = self
                .train
                .turn(self.engine, |turn| trainset_high_voltage(turn))
                .max(own);
            if !collector || supply > least {
                self.forward();
                if self.train.state(self.engine).traction.main.line_breaker.closed {
                    self.cab(C::ConverterSwitch {
                        on: true,
                        scope: WHOLE,
                    });
                    self.cab(C::CompressorSwitch {
                        on: true,
                        scope: WHOLE,
                    });
                    auxiliaries = true;
                } else {
                    self.close_line_breaker();
                }
            }
            self.drive(1);
            if auxiliaries && self.is_ready() {
                return;
            }
        }
        let main = &self.train.state(self.engine).traction.main;
        panic!(
            "it didn't get ready: {main:?} {:#?} pipe {}",
            self.train.state(self.pantographs).electrics,
            self.train.air(self.engine).main_pipe.pressure
        );
    }

    /// Lets every brake go the driver has a hand on, and those of the vehicles behind him.
    pub fn release_brakes(&mut self) {
        self.train.handle_to(self.lead, HandlePosition::Running);
        self.cab(C::DecLocalBrakeLevel { speed: FULL_LEVER });
        self.cab(C::DecManualBrakeLevel { speed: ALL_NOTCHES });
        self.cab(C::SpringBrakeActivate { on: false });
        for index in (0..self.train.ids.len()).filter(|&index| index != self.lead) {
            self.train.release_hand_brake(index);
            self.train.vehicle_mut(index).state.air.brakes.spring.activate = false;
        }
    }

    /// A train made ready, its brakes released and its reverser forward.
    pub fn ready(paths: &[&str], speed: f64) -> Option<Self> {
        let mut driven = Self::new(paths, speed)?;
        driven.start_up();
        driven.release_brakes();
        driven.drive(60);
        driven.forward();
        driven.drive(2);
        Some(driven)
    }

    /// The master controller up to its last position, a notch a second once the first has closed the contactors.
    pub fn full_power(&mut self) {
        let up = || C::IncMainCtrl { speed: 1 };
        self.train.command(self.engine, up());
        for _ in 0..90 {
            if self.train.state(self.engine).traction.main.contactors.closed {
                break;
            }
            self.drive(1);
        }
        for _ in 0..60 {
            let engine = self.train.vehicle(self.engine);
            if positions::is_max_power(engine.definition(), &engine.state) {
                break;
            }
            self.train.command(self.engine, up());
            self.drive(1);
        }
    }

    /// The controllers back to zero, a notch in half a second.
    pub fn notch_down(&mut self) {
        while self.train.command(self.engine, C::DecMainCtrl { speed: 1 }) {
            self.train.run(0.5);
        }
        self.train.command(self.engine, C::DecScndCtrl { speed: 2 });
    }

    /// The driver's valve in a position for so many seconds.
    pub fn brake(&mut self, position: HandlePosition, seconds: u32) {
        self.train.handle_to(0, position);
        self.drive(seconds);
    }

    /// The pressure in the cylinders of a vehicle.
    pub fn cylinder(&self, index: usize) -> f64 {
        self.train.cylinder(index)
    }

    /// Whether nobody brakes.
    pub fn is_released(&self) -> bool {
        (0..self.train.ids.len()).all(|index| self.cylinder(index) <= 0.1)
    }

    pub fn has_stopped(&self) -> bool {
        (0..self.train.ids.len()).all(|index| self.train.state(index).body.speed <= 0.1)
    }

    /// The pipe charged again after an emergency brake: with the releaser held and the handle at running.
    pub fn recharge(&mut self) {
        self.train.handle_to(0, HandlePosition::Running);
        self.cab(C::BrakeReleaser { on: true });
        self.drive(30);
        self.cab(C::BrakeReleaser { on: false });
        self.drive(30);
    }
}
