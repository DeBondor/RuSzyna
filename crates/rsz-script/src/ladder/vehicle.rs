// SPDX-License-Identifier: MPL-2.0
//! A ladder program at work in a vehicle.
//!
//! The original runs the controller of every vehicle, but never loads a program and joins its elements with nothing, so which
//! names mean what is ours. An element whose name begins with `in.` is a value of the vehicle, and one with `out.` a switch:
//!
//! ```text
//! ld  in.battery            // on while the battery is
//! and in.brakepipe>4.8      // numbers are compared: < > <= >= =
//! ani in.linebreaker
//! out t1 k2000
//! ld  t1
//! out out.compressor        // the switch of the compressor, for the whole train as from the cab
//! out out.fuelpump.local    // only in this vehicle
//! ```
//!
//! Every other name is the program's own. A switch is worked when its element goes on or off, and not before: a program doesn't
//! switch off what somebody else switched on, until it has switched it on itself.
//!
//! A program runs before the steps of the vehicles: [`Ladders::step`]. It does its work through [`Fleet::command`], as the driver
//! does, so that a command goes along the whole train.

use std::collections::BTreeMap;

use rsz_core::{End, VehicleId};
use rsz_physics::types::{Horns, Operation, Relays, Scope, Side};
use rsz_physics::{Fleet, VehicleCommand, VehicleDefinition, VehicleState};
use serde::{Deserialize, Serialize};

use super::{BadState, Controller, ControllerState, ElementId, Fault, LoadError};

type Reader = fn(&VehicleDefinition, &VehicleState) -> f64;
type Switch = fn(bool, Scope) -> VehicleCommand;

fn truth(is_on: bool) -> f64 {
    f64::from(u8::from(is_on))
}

macro_rules! readings {
    ($($name:literal $meaning:literal |$definition:ident, $state:ident| $value:expr;)*) => {
        /// What a program can read of its vehicle: the name after `in.`, and what it is.
        pub const READINGS: &[(&str, &str)] = &[$(($name, $meaning)),*];
        const READERS: &[Reader] = &[$(|$definition, $state| $value),*];
    };
}

readings! {
    "battery" "the 24 V are there" |_d, s| truth(s.electrics.low_voltage.power_24v);
    "power110" "the 110 V are there" |_d, s| truth(s.electrics.low_voltage.power_110v);
    "batteryvoltage" "V" |_d, s| s.electrics.low_voltage.battery_voltage;
    "linebreaker" "the line breaker is closed" |_d, s| truth(s.traction.main.line_breaker.closed);
    "contactors" "the line contactors are closed" |_d, s| truth(s.traction.main.contactors.closed);
    "fuse" "the overload relay tripped" |_d, s| truth(s.traction.fuse_blown);
    "converter" "the converter runs" |_d, s| truth(s.electrics.converter.running);
    "converteroverload" "its overload relay tripped" |_d, s| truth(s.electrics.converter.overloaded);
    "heating" "the heating of the train is on" |_d, s| truth(s.electrics.heating.on);
    "genset" "the generator set runs" |_d, s| truth(s.electrics.genset.active);
    "pantographfront" "the front pantograph has the air to be up" |_d, s| truth(s.electrics.pantographs[End::Front].active);
    "pantographrear" "the rear one" |_d, s| truth(s.electrics.pantographs[End::Rear].active);
    "pantographpressure" "bar" |_d, s| s.electrics.pantograph_air.pressure;
    "linevoltage" "V" |_d, s| s.electrics.pantograph_circuit.supply_voltage.abs();
    "motorcurrent" "of a motor, A" |_d, s| s.traction.motor_current.abs();
    "motorvoltage" "V" |_d, s| s.traction.engine_voltage.abs();
    "force" "the tractive force, kN" |_d, s| s.traction.force.abs() * 0.001;
    "enginespeed" "of the diesel engine or the motors, 1/min" |_d, s| s.traction.revolutions.abs() * 60.0;
    "fuelpump" "it runs" |_d, s| truth(s.diesel.fuel_pump.active);
    "oilpump" "it runs" |_d, s| truth(s.diesel.oil_pump.active);
    "waterpump" "it runs" |_d, s| truth(s.diesel.water_pump.active);
    "waterheater" "it burns" |_d, s| truth(s.diesel.water_heater.active);
    "oilpressure" "MPa" |_d, s| f64::from(s.diesel.oil_pump.pressure);
    "oiltemperature" "degrees Celsius" |_d, s| f64::from(s.diesel.heat.oil_temperature);
    "watertemperature" "degrees Celsius" |_d, s| f64::from(s.diesel.heat.water_temperature);
    "compressor" "it runs" |_d, s| truth(s.air.supply.compressor.running);
    "mainreservoir" "bar" |_d, s| s.air.supply.main_reservoir_pressure;
    "mainpipe" "bar" |_d, s| s.air.main_pipe.pressure;
    "brakepipe" "bar" |_d, s| s.air.brake_pipe.pressure;
    "brakecylinder" "bar" |_d, s| s.air.brakes.cylinder_pressure;
    "springbrake" "it holds" |_d, s| truth(s.air.brakes.spring.active);
    "handbrake" "how far it is turned on" |_d, s| f64::from(s.air.brakes.levers.hand_brake);
    "trainbrake" "the position of its handle" |_d, s| s.air.brakes.levers.handle_smooth;
    "independentbrake" "the position of its handle, 0 to 1" |_d, s| s.air.brakes.levers.independent;
    "emergencybrake" "its chain was pulled" |_d, s| truth(s.air.brakes.alarm_chain);
    "epfuse" "the fuse of the electropneumatic brake is in" |_d, s| truth(s.air.brakes.ep_fuse);
    "speed" "km/h" |_d, s| s.body.speed.abs();
    "slipping" "the wheels slip" |_d, s| truth(s.body.wheels.slipping);
    "sanding" "sand is strewn" |_d, s| truth(s.body.sand.dosing);
    "direction" "the reverser: 1, 0 or -1" |_d, s| f64::from(s.controllers.direction);
    "mastercontroller" "its position" |_d, s| f64::from(s.controllers.main);
    "secondcontroller" "its position" |_d, s| f64::from(s.controllers.second);
    "notch" "the position the starter has reached" |_d, s| f64::from(s.controllers.main_actual);
    "lastnotch" "the last position of the master controller" |d, _s| f64::from(d.fiz.control.main_positions);
    "shuntnotch" "the stage of the field weakening" |_d, s| f64::from(s.controllers.second_actual);
    "speedcontrol" "it holds the speed" |_d, s| truth(s.controllers.speed_control.active);
    "cab" "the active one: 1 front, -1 rear, 0 none" |_d, s| f64::from(s.cab.active);
    "occupied" "the cab somebody is in: 1, -1 or 0" |_d, s| f64::from(s.cab.occupied);
    "radio" "it is on" |_d, s| truth(s.cab.radio);
    "vigilance" "the lamp of the vigilance device blinks" |_d, s| {
        truth(s.security.protection.security.is_vigilance_blinking())
    };
    "cabsignal" "the lamp of the cab signal is lit" |_d, s| truth(s.security.protection.security.is_cab_signal_lit());
    "doorleft" "a left door isn't shut" |_d, s| truth(!s.doors.sides[Side::Left].closed);
    "doorright" "a right one" |_d, s| truth(!s.doors.sides[Side::Right].closed);
    "doorpermitleft" "the left doors may be opened" |_d, s| truth(s.doors.sides[Side::Left].open_permit);
    "doorpermitright" "the right ones" |_d, s| truth(s.doors.sides[Side::Right].open_permit);
    "load" "how much of it there is" |_d, s| f64::from(s.load.amount);
}

#[derive(Clone, Copy, Debug)]
enum Work {
    /// Goes on with the element, and off with it.
    Switch(Switch),
    /// A push button: only the going on counts.
    Press(fn(Scope) -> VehicleCommand),
    /// One of the horns, which are blown by one command.
    Horn(Horns),
}

macro_rules! switches {
    ($($name:literal $meaning:literal $work:expr;)*) => {
        /// What a program can switch in its vehicle: the name after `out.`, and what it is.
        pub const SWITCHES: &[(&str, &str)] = &[$(($name, $meaning)),*];
        const WORKS: &[Work] = &[$($work),*];
    };
}

use VehicleCommand as C;
use Work::{Horn, Press, Switch as On};

fn pantograph(end: End, on: bool, scope: Scope) -> VehicleCommand {
    let operation = if on { Operation::Enable } else { Operation::Disable };
    C::OperatePantographValve {
        end,
        operation,
        scope,
    }
}

switches! {
    "battery" "the battery" On(|on, scope| C::BatterySwitch { on, scope });
    "linebreaker" "the line breaker" On(|on, scope| C::MainSwitch { on, scope });
    "converter" "the converter" On(|on, scope| C::ConverterSwitch { on, scope });
    "compressor" "the compressor" On(|on, scope| C::CompressorSwitch { on, scope });
    "heating" "the heating of the train" On(|on, scope| C::HeatingSwitch { on, scope });
    "genset" "the generator set" On(|on, scope| C::GensetSwitch { on, scope });
    "pantographfront" "the front pantograph up, or down" On(|on, scope| pantograph(End::Front, on, scope));
    "pantographrear" "the rear one" On(|on, scope| pantograph(End::Rear, on, scope));
    "pantographcompressor" "the small compressor" On(|on, _| C::PantographCompressorSwitch { on });
    "fuelpump" "the fuel pump" On(|on, scope| C::FuelPumpSwitch { on, scope });
    "oilpump" "the oil pump" On(|on, scope| C::OilPumpSwitch { on, scope });
    "waterpump" "the water pump" On(|on, scope| C::WaterPumpSwitch { on, scope });
    "waterpumpbreaker" "its breaker" On(|on, scope| C::WaterPumpBreakerSwitch { on, scope });
    "waterheater" "the water heater" On(|on, scope| C::WaterHeaterSwitch { on, scope });
    "waterheaterbreaker" "its breaker" On(|on, scope| C::WaterHeaterBreakerSwitch { on, scope });
    "watercircuitslink" "the circuits of the cooling water joined" On(|on, scope| C::WaterCircuitsLinkSwitch { on, scope });
    "motorblowersfront" "the front blowers of the motors" On(|on, scope| C::MotorBlowersSwitch { on, end: End::Front, scope });
    "motorblowersrear" "the rear ones" On(|on, scope| C::MotorBlowersSwitch { on, end: End::Rear, scope });
    "contactorsopen" "the line contactors held open" On(|on, _| C::ForceLineContactorsOpen { on });
    "highcurrent" "the high threshold of the overload relay" On(|on, scope| C::MaxCurrentSwitch { on, scope });
    "automaticstart" "the automatic start" On(|on, _| C::AutoRelaySwitch { on });
    "shuntmode" "the shunting mode" On(|on, _| C::ShuntMode { on });
    "speedcontrol" "the speed control" On(|on, _| C::SpeedCtrlSwitch { on });
    "dynamicbrake" "the electrodynamic brake" On(|on, _| C::DynamicBrakeSwitch { on });
    "masterup" "the master controller up a notch" Press(|_| C::IncMainCtrl { speed: 1 });
    "masterdown" "down a notch" Press(|_| C::DecMainCtrl { speed: 1 });
    "secondup" "the second controller up a notch" Press(|_| C::IncScndCtrl { speed: 1 });
    "seconddown" "down a notch" Press(|_| C::DecScndCtrl { speed: 1 });
    "forward" "the reverser a step forward" Press(|_| C::DirectionForward);
    "backward" "a step backward" Press(|_| C::DirectionBackward);
    "fusereset" "the overload relay in again" Press(|scope| C::FuseOn { scope });
    "converterreset" "that of the converter" Press(|scope| C::RelayReset {
        relays: Relays::CONVERTER_PRIMARY.with(Relays::CONVERTER_SECONDARY),
        scope,
    });
    "releaser" "the releaser of the brake" On(|on, _| C::BrakeReleaser { on });
    "emergencybrake" "the chain of the emergency brake" On(|on, _| C::AlarmChainSwitch { on });
    "springbrake" "the spring brake" On(|on, _| C::SpringBrakeActivate { on });
    "epbrake" "the electropneumatic brake" On(|on, _| C::SwitchEpBrake { on });
    "antislip" "the button against the slip" Press(|_| C::AntiSlippingButton);
    "sand" "the sand" On(|on, scope| C::Sandbox { on, scope });
    "doorpermitleft" "the left doors may be opened" On(|on, scope| C::PermitDoors { side: Side::Left, on, scope });
    "doorpermitright" "the right ones" On(|on, scope| C::PermitDoors { side: Side::Right, on, scope });
    "doorleft" "the left doors open, or shut" On(|open, scope| C::OperateDoors { side: Side::Left, open, scope });
    "doorright" "the right ones" On(|open, scope| C::OperateDoors { side: Side::Right, open, scope });
    "doorstep" "the steps under the doors" On(|on, scope| C::PermitDoorStep { on, scope });
    "doorlock" "the doors locked" On(|on, scope| C::LockDoors { on, scope });
    "departuresignal" "the signal of departure" On(|on, scope| C::SignalDeparture { on, scope });
    "compartmentlights" "the lights of the compartments" On(|on, scope| C::CompartmentLightsSwitch { on, scope });
    "radio" "the radio" On(|on, _| C::SetRadio { on });
    "hornlow" "the low horn" Horn(Horns::LOW);
    "hornhigh" "the high horn" Horn(Horns::HIGH);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparison {
    Less,
    More,
    NotMore,
    NotLess,
    Same,
}

#[derive(Clone, Copy, Debug)]
struct Input {
    element: ElementId,
    reader: Reader,
    /// Nothing: whether it is anything but 0.
    limit: Option<(Comparison, f64)>,
}

#[derive(Clone, Copy, Debug)]
struct Output {
    element: ElementId,
    work: Work,
    scope: Scope,
    is_on: bool,
}

/// Why a program can't run in a vehicle.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BindError {
    /// The program itself is wrong.
    #[error(transparent)]
    Program(#[from] LoadError),
    /// The vehicle has nothing of this name.
    #[error(
        "\"{0}\": a vehicle has no such value; expected one of the names of `ladder::vehicle::READINGS`, perhaps compared with a number"
    )]
    UnknownReading(String),
    /// Nor a switch.
    #[error(
        "\"{0}\": a vehicle has no such switch; expected one of the names of `ladder::vehicle::SWITCHES`, perhaps with `.local`"
    )]
    UnknownSwitch(String),
}

/// A program in a vehicle.
#[derive(Clone, Debug)]
pub struct VehicleLadder {
    controller: Controller,
    inputs: Vec<Input>,
    outputs: Vec<Output>,
}

/// The state of a program in a vehicle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LadderState {
    controller: ControllerState,
    /// The names of the switches which are on.
    on: Vec<String>,
}

fn input(element: ElementId, name: &str) -> Option<Input> {
    let (signal, limit) = match name.find(['<', '>', '=']) {
        None => (name, None),
        Some(at) => {
            let (signal, rest) = name.split_at(at);
            let marks = rest.len() - rest.trim_start_matches(['<', '>', '=']).len();
            let (mark, number) = rest.split_at(marks);
            let comparison = match mark {
                "<" => Comparison::Less,
                ">" => Comparison::More,
                "<=" => Comparison::NotMore,
                ">=" => Comparison::NotLess,
                "=" => Comparison::Same,
                _ => return None,
            };
            let number: f64 = number.parse().ok().filter(|number: &f64| number.is_finite())?;
            (signal, Some((comparison, number)))
        }
    };
    let place = READINGS.iter().position(|(name, _)| *name == signal)?;
    Some(Input {
        element,
        reader: *READERS.get(place)?,
        limit,
    })
}

fn output(element: ElementId, name: &str) -> Option<Output> {
    let (switch, scope) = match name.strip_suffix(".local") {
        Some(switch) => (switch, Scope::Local),
        None => (name, Scope::Consist),
    };
    let place = SWITCHES.iter().position(|(name, _)| *name == switch)?;
    Some(Output {
        element,
        work: *WORKS.get(place)?,
        scope,
        is_on: false,
    })
}

impl VehicleLadder {
    /// A program made ready for a vehicle, with the lines of it which are passed over.
    pub fn new(program: &str) -> Result<(Self, Vec<Fault>), BindError> {
        let mut controller = Controller::default();
        let faults = controller.load(program)?;
        let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
        for name in controller.names() {
            let Some(element) = controller.find(name) else {
                continue;
            };
            if let Some(reading) = name.strip_prefix("in.") {
                inputs
                    .push(input(element, reading).ok_or_else(|| BindError::UnknownReading(name.to_owned()))?);
            } else if let Some(switch) = name.strip_prefix("out.") {
                outputs
                    .push(output(element, switch).ok_or_else(|| BindError::UnknownSwitch(name.to_owned()))?);
            }
        }
        let ladder = Self {
            controller,
            inputs,
            outputs,
        };
        Ok((ladder, faults))
    }

    /// The controller, to look at its elements.
    pub fn controller(&self) -> &Controller {
        &self.controller
    }

    /// One cycle: reads the vehicle, runs the program, and gives what it wants done, in the order the program names the
    /// switches.
    pub fn cycle(
        &mut self,
        definition: &VehicleDefinition,
        state: &VehicleState,
        dt: f64,
    ) -> Vec<VehicleCommand> {
        for input in &self.inputs {
            let value = (input.reader)(definition, state);
            let is_on = match input.limit {
                None => value != 0.0,
                Some((Comparison::Less, limit)) => value < limit,
                Some((Comparison::More, limit)) => value > limit,
                Some((Comparison::NotMore, limit)) => value <= limit,
                Some((Comparison::NotLess, limit)) => value >= limit,
                Some((Comparison::Same, limit)) => value == limit,
            };
            self.controller.set_input(input.element, i32::from(is_on));
        }
        self.controller.update(dt);
        let mut commands = Vec::new();
        let mut horns_changed = false;
        for output in &mut self.outputs {
            let is_on = self.controller.output(output.element) != 0;
            if std::mem::replace(&mut output.is_on, is_on) == is_on {
                continue;
            }
            match output.work {
                On(command) => commands.push(command(is_on, output.scope)),
                Press(command) if is_on => commands.push(command(output.scope)),
                Press(_) => {}
                Horn(_) => horns_changed = true,
            }
        }
        if horns_changed {
            let mut horns = Horns::default();
            for output in &self.outputs {
                if let (Horn(horn), true) = (output.work, output.is_on) {
                    horns = horns.with(horn);
                }
            }
            commands.push(C::SetWarningSignal { horns });
        }
        commands
    }

    /// The operations found with nothing to work on, see [`Controller::take_faults`].
    pub fn take_faults(&mut self) -> Vec<Fault> {
        self.controller.take_faults()
    }

    /// All that changes as it runs.
    pub fn state(&self) -> LadderState {
        let names = self.controller.names();
        let is_on = |name: &&str| {
            let element = self.controller.find(name);
            self.outputs
                .iter()
                .any(|output| output.is_on && Some(output.element) == element)
        };
        LadderState {
            controller: self.controller.state(),
            on: names.into_iter().filter(is_on).map(str::to_owned).collect(),
        }
    }

    /// Goes on from a state of the same program.
    pub fn set_state(&mut self, state: &LadderState) -> Result<(), BadState> {
        self.controller.set_state(&state.controller)?;
        for output in &mut self.outputs {
            output.is_on = false;
        }
        for name in &state.on {
            let element = self.controller.find(name);
            for output in &mut self.outputs {
                output.is_on |= Some(output.element) == element;
            }
        }
        Ok(())
    }
}

/// The programs of all vehicles which have one.
#[derive(Clone, Debug, Default)]
pub struct Ladders(BTreeMap<VehicleId, VehicleLadder>);

/// The states of all programs, by their vehicles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LaddersState(Vec<(VehicleId, LadderState)>);

impl Ladders {
    /// Gives a vehicle a program, in place of the one it had.
    pub fn put(&mut self, vehicle: VehicleId, ladder: VehicleLadder) {
        self.0.insert(vehicle, ladder);
    }

    /// Takes the program of a vehicle away, as when the vehicle is.
    pub fn remove(&mut self, vehicle: VehicleId) -> Option<VehicleLadder> {
        self.0.remove(&vehicle)
    }

    /// The program of a vehicle.
    pub fn get(&self, vehicle: VehicleId) -> Option<&VehicleLadder> {
        self.0.get(&vehicle)
    }

    /// One cycle of every program, in the order of the vehicles, with its commands carried out at once. To be called once before
    /// every step of the fleet, or once in a frame with the time of it. Those of vehicles which are gone rest.
    ///
    /// A command a vehicle can't do is left; those which aren't written yet and the like come back.
    pub fn step(&mut self, fleet: &mut Fleet, dt: f64) -> Vec<(VehicleId, rsz_physics::CommandError)> {
        let mut problems = Vec::new();
        for (&id, ladder) in &mut self.0 {
            let Some(vehicle) = fleet.vehicle(id) else {
                continue;
            };
            for command in ladder.cycle(vehicle.definition(), &vehicle.state, dt) {
                if let Err(problem) = fleet.command(id, command) {
                    problems.push((id, problem));
                }
            }
        }
        problems
    }

    /// The states of all of them.
    pub fn state(&self) -> LaddersState {
        LaddersState(self.0.iter().map(|(&id, ladder)| (id, ladder.state())).collect())
    }

    /// Goes on from the states, once the vehicles have their programs again. One of a vehicle without a program is passed over.
    pub fn set_state(&mut self, state: &LaddersState) -> Result<(), BadState> {
        for (id, state) in &state.0 {
            if let Some(ladder) = self.0.get_mut(id) {
                ladder.set_state(state)?;
            }
        }
        Ok(())
    }
}
