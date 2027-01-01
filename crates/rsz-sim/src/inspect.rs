// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/vehicleparams.cpp (render_contents, draw_mini) in the values
//! All there is to see of a vehicle at once, for the panel of an instructor.
//!
//! The machine which moves a vehicle works it out. In a session the others ask it for what it has, for they know only what is seen and
//! heard of the vehicle.

pub mod cells;
pub mod couplers;
pub mod events;

use rsz_core::{ByEnd, End, VehicleId};
use rsz_physics::couplers::state::CouplerState;
use rsz_physics::types::{Damage, Device, Faults, Horns, LampSet};
use rsz_physics::{VehicleState, body, traction};
use rsz_vehicle_def::fiz::{Couplings, EngineKind, Start, TrainKind};
use serde::{Deserialize, Serialize};

use crate::sim::Simulation;

/// What another machine told is shown for so many frames, five seconds; then the line is down, or it has other things to do.
const FRESH: u64 = 250;

/// How something of the equipment is, as the original marks it by a letter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    /// Off.
    #[default]
    Off,
    /// Its own switch in the vehicle is off.
    Blocked,
    /// Switched on, and doesn't work.
    Waiting,
    /// It works.
    Working,
    /// It is damaged.
    Damaged,
}

/// The devices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Devices {
    /// The battery is on.
    pub battery: bool,
    /// The line breaker is closed.
    pub line_breaker: bool,
    /// The overload relay of the motors tripped.
    pub fuse: bool,
    /// The pantographs: waiting is one raised without voltage.
    pub pantographs: ByEnd<Mark>,
    /// The pantographs are locked for want of air.
    pub pantograph_lock: bool,
    /// The switch by the pressure of their air is ready to trip.
    pub pantograph_switch: bool,
    /// The water pump.
    pub water_pump: Mark,
    /// The water heater.
    pub water_heater: Mark,
    /// The fuel pump.
    pub fuel_pump: Mark,
    /// The oil pump.
    pub oil_pump: Mark,
    /// The converter.
    pub converter: Mark,
    /// Its relay tripped.
    pub converter_overload: bool,
    /// The compressor.
    pub compressor: Mark,
    /// The governor of the compressor holds it.
    pub compressor_governor: bool,
}

/// The current through a coupler, for the traction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transfer {
    /// \[V\]
    pub voltage: f64,
    /// \[A\]
    pub current: f64,
    /// It is of this vehicle, not handed on.
    pub local: bool,
}

/// An end of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EndState {
    /// What it is joined by.
    pub couplings: Couplings,
    /// The coupler is torn.
    pub broken: bool,
    /// The force in the coupler \[N\].
    pub force: f64,
    /// How far the frame is pushed in \[m\].
    pub crush: f64,
    /// The current for the traction.
    pub transfer: Transfer,
    /// The lamps lit.
    pub lamps: LampSet,
}

/// The controllers, the engine and what turns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EngineState {
    /// The master controller, and where it really is.
    pub main: [i32; 2],
    /// The second controller, and where it really is.
    pub second: [i32; 2],
    /// The analog controller of a diesel engine in its shunting mode.
    pub shunting: Option<f64>,
    /// The power \[kW\].
    pub power: f64,
    /// \[A\]
    pub current: f64,
    /// Of the engine \[1/min\].
    pub revolutions: f64,
    /// Of the motors \[1/min\].
    pub motors: f64,
    /// Of the fans of the resistors \[1/min\].
    pub fans: f64,
    /// Of the blowers of the front and the rear motors.
    pub blowers: [f64; 2],
    /// Of the fans of the two water circuits.
    pub coolers: [f64; 2],
    /// Of a diesel engine only.
    pub diesel: Option<DieselState>,
}

/// What only a diesel engine has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DieselState {
    /// The pressure of the oil \[MPa\], as the gauges of the original show it.
    pub oil_pressure: f64,
    /// \[degrees C\]
    pub engine: f64,
    /// \[degrees C\]
    pub oil: f64,
    /// The two water circuits \[degrees C\].
    pub water: [f64; 2],
    /// The valve between the two is open.
    pub water_linked: bool,
    /// The fuel burnt so far \[l\].
    pub fuel_used: f64,
}

/// The brakes and the air \[bar\].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AirState {
    /// The handle of the driver's valve.
    pub handle: f64,
    /// The one of the independent brake, 0 to 1.
    pub independent: f64,
    /// The number of the operating mode.
    pub mode: u8,
    /// The setting (G, P, R, Mg) as the bits of [`rsz_brakes::BrakeDelays`].
    pub delay: u8,
    /// The setting for the load.
    pub load_setting: i32,
    /// The brake cylinders.
    pub cylinder: f64,
    /// The cylinders by the independent brake.
    pub independent_cylinder: f64,
    /// What the distributor does, as the bits of [`rsz_brakes::BrakeStatus`].
    pub status: u8,
    /// The brake pipe.
    pub brake_pipe: f64,
    /// The cap of the driver's valve.
    pub cap: f64,
    /// The main pipe.
    pub main_pipe: f64,
    /// The control reservoir of the driver's valve.
    pub control_pipe: f64,
    /// The auxiliary reservoir.
    pub auxiliary: f64,
    /// The main reservoir. None: the vehicle has none.
    pub main_reservoir: Option<f64>,
    /// The control reservoir of the distributor.
    pub control: f64,
    /// The air of the pantographs, and whether it comes from the main reservoir. Only of a vehicle with some.
    pub pantograph: Option<(f64, bool)>,
    /// The emergency brake is pulled.
    pub alarm_chain: bool,
}

/// How the vehicle moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MotionState {
    /// The force of the motors \[kN\], towards the front of the cab which is switched on.
    pub traction: f64,
    /// Of the brakes \[kN\].
    pub braking: f64,
    /// The adhesion of the wheels, as a share of the weight.
    pub adhesion: f64,
    /// They slip.
    pub slips: bool,
    /// Along the track \[m/s2\].
    pub acceleration: f64,
    /// Across it \[m/s2\].
    pub lateral: f64,
    /// The radius of the track \[m\]. None: it is as good as straight.
    pub radius: Option<f64>,
    /// \[km/h\]
    pub speed: f64,
    /// Travelled \[km\].
    pub distance: f64,
    /// In the world \[m\].
    pub position: [f64; 3],
    /// The mass \[kg\].
    pub mass: f64,
}

/// What the vehicle carries and stores.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stores {
    /// The name of the load. Empty for none.
    pub load: String,
    /// How much, and the most of it.
    pub amount: [f32; 2],
    /// The unit it is counted in. Empty for tonnes.
    pub unit: String,
    /// The sand \[kg\]. None: there are no boxes.
    pub sand: Option<f64>,
    /// The fuel of the generator set, and the size of its tank \[l\].
    pub fuel: Option<[f64; 2]>,
}

/// A vehicle, looked over.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Inspection {
    /// The devices.
    pub devices: Devices,
    /// The two ends.
    pub ends: ByEnd<EndState>,
    /// It stands in its train the same way as the train goes.
    pub along: bool,
    /// The engine. None: a vehicle without one.
    pub engine: Option<EngineState>,
    /// The brakes.
    pub air: AirState,
    /// The motion.
    pub motion: MotionState,
    /// The load and what else is aboard.
    pub stores: Stores,
    /// What is damaged.
    pub damage: Damage,
    /// What of the equipment has failed.
    pub faults: Faults,
    /// The horns which sound.
    pub horns: Horns,
    /// Its releaser is pulled.
    pub releaser: bool,
}

/// What somebody looks at whom this machine shows a panel, and what another one told of it.
#[derive(Debug, Default)]
pub(crate) struct Looks {
    pub at: Option<VehicleId>,
    heard: Option<(VehicleId, u64, Inspection)>,
}

fn device(device: &Device) -> Mark {
    match (device.active, device.enabled) {
        (true, _) => Mark::Working,
        (false, true) => Mark::Waiting,
        (false, false) => Mark::Off,
    }
}

/// `is_on`: what the switch in the vehicle itself allows.
fn switched(working: bool, is_on: bool, is_wanted: bool) -> Mark {
    match (working, is_on, is_wanted) {
        (true, ..) => Mark::Working,
        (false, false, _) => Mark::Blocked,
        (false, true, true) => Mark::Waiting,
        (false, true, false) => Mark::Off,
    }
}

fn devices(state: &VehicleState, compressor_starts: Start) -> Devices {
    let (electrics, diesel, air) = (&state.electrics, &state.diesel, &state.air.supply.compressor);
    let converter = &electrics.converter;
    Devices {
        battery: electrics.low_voltage.battery_on,
        line_breaker: state.traction.main.line_breaker.closed,
        fuse: state.traction.fuse_blown,
        pantographs: ByEnd(End::BOTH.map(|end| {
            let has_voltage = electrics.pantograph_circuit.voltage[end] > 0.0;
            match (electrics.pantographs[end].active, has_voltage) {
                (true, true) => Mark::Working,
                (true, false) => Mark::Waiting,
                (false, _) => Mark::Off,
            }
        })),
        pantograph_lock: electrics.pantograph_air.pressure_lock,
        pantograph_switch: electrics.pantograph_air.pressure_switch,
        water_pump: switched(
            diesel.water_pump.active,
            diesel.water_pump_breaker,
            diesel.water_pump.enabled,
        ),
        water_heater: if diesel.water_heater.damaged {
            Mark::Damaged
        } else {
            let heater = &diesel.water_heater;
            switched(heater.active, heater.breaker, heater.enabled)
        },
        fuel_pump: device(&diesel.fuel_pump),
        oil_pump: match (diesel.oil_pump.active, diesel.oil_pump.enabled) {
            (true, _) => Mark::Working,
            (false, true) => Mark::Waiting,
            (false, false) => Mark::Off,
        },
        // the original asks for the switch first here
        converter: match (converter.allowed_locally, converter.allowed) {
            (false, _) => Mark::Blocked,
            (true, false) => Mark::Off,
            (true, true) if converter.running => Mark::Working,
            (true, true) => Mark::Waiting,
        },
        converter_overload: converter.overloaded,
        compressor: switched(
            air.running,
            air.allowed_locally,
            air.allowed || compressor_starts == Start::Automatic,
        ),
        compressor_governor: air.governor_locked,
    }
}

fn end_state(coupler: &CouplerState, lamps: LampSet) -> EndState {
    let power = &coupler.power.high;
    EndState {
        couplings: coupler.couplings,
        broken: coupler.broken,
        force: coupler.force,
        crush: coupler.crush,
        transfer: Transfer {
            voltage: power.voltage,
            current: power.current,
            local: power.local,
        },
        lamps,
    }
}

impl Simulation {
    /// Which vehicle somebody looks at here: in a session the machine which moves it is asked for what [`Simulation::inspect`] gives.
    pub fn look_at(&mut self, vehicle: Option<VehicleId>) {
        if self.looks.at != vehicle {
            self.looks = Looks {
                at: vehicle,
                heard: None,
            };
        }
    }

    /// What the machine which moves a vehicle told of it.
    #[cfg(feature = "net")]
    pub(crate) fn hear_inspection(&mut self, vehicle: VehicleId, inspection: Inspection) {
        if self.looks.at == Some(vehicle) {
            self.looks.heard = Some((vehicle, self.frame, inspection));
        }
    }

    /// All there is to see of a vehicle. None: there is no such vehicle, or it moves elsewhere and nothing was heard of it lately.
    pub fn inspect(&mut self, id: VehicleId) -> Option<Inspection> {
        if self.rail.vehicles.vehicle(id)?.is_replica() {
            let (vehicle, frame, heard) = self.looks.heard.as_ref()?;
            return (*vehicle == id && self.frame.saturating_sub(*frame) < FRESH).then(|| heard.clone());
        }
        self.look_over_own(id)
    }

    /// Another machine leads the session this simulation is of: here the world is only shown.
    pub fn is_guest(&self) -> bool {
        !self.rail.leads
    }

    /// The current a panel shows for a vehicle \[A\]: a unit shows that of whichever of its vehicles has motors.
    pub fn shown_current(&mut self, id: VehicleId) -> Option<f64> {
        let fleet = self.rail.vehicles.fleet_mut();
        let vehicle = fleet.vehicle(id)?;
        let own = vehicle.state.traction.motor_current;
        let of_unit = if vehicle.definition().train_kind() == TrainKind::Emu {
            fleet.with_turn(id, |turn| traction::gauges::show_current(turn, 0))
        } else {
            None
        };
        Some(of_unit.unwrap_or(own).abs())
    }

    /// The cab whose front the force of the motors is told towards: 1, -1, or 0 when the driver has none switched on.
    pub fn cab_of(&self, id: VehicleId, own: i32) -> i32 {
        if own != 0 {
            return own;
        }
        let owner = self
            .rail
            .vehicles
            .vehicle(id)
            .and_then(|vehicle| vehicle.state.owner);
        let driver = owner.and_then(|owner| self.rail.drivers.get(owner));
        driver
            .and_then(|driver| self.rail.vehicles.fleet().vehicle(driver.controlling))
            .map_or(1, |body| body.state.cab.active)
    }

    fn look_over_own(&mut self, id: VehicleId) -> Option<Inspection> {
        let current = self.shown_current(id)?;
        let vehicle = self.rail.vehicles.vehicle(id)?;
        let fleet = self.rail.vehicles.fleet();
        let physics = fleet.vehicle(id)?;
        let (definition, state) = (physics.definition(), &physics.state);
        let (fiz, engine) = (&definition.fiz, definition.engine());
        let (motors, brakes) = (&state.traction, &state.air.brakes);
        let is_diesel = matches!(engine, EngineKind::DieselElectric | EngineKind::DieselEngine);
        let heat = &state.diesel.heat;
        let track = &state.body.track;
        let radius = state.body.shape.radius;
        let distributor = &brakes.distributor;
        let position = vehicle.state.frame.position;
        Some(Inspection {
            devices: devices(state, fiz.air.compressor.start),
            ends: ByEnd(
                End::BOTH.map(|end| end_state(&state.couplers[end], state.electrics.lights.lit[end])),
            ),
            along: vehicle.state.along,
            engine: (engine != EngineKind::None).then(|| EngineState {
                main: [state.controllers.main, state.controllers.main_actual],
                second: [state.controllers.second, state.controllers.second_actual],
                shunting: (state.controllers.shunt_mode && engine == EngineKind::DieselElectric)
                    .then_some(state.controllers.analog),
                power: motors.engine_power,
                current,
                revolutions: motors.revolutions.abs() * 60.0,
                motors: state.body.wheels.revolutions.abs() * fiz.engine.transmission.ratio * 60.0,
                fans: motors.resistor_fan_revolutions * 60.0,
                blowers: End::BOTH.map(|end| f64::from(motors.blowers[end].revolutions.abs())),
                coolers: [heat.fan, heat.auxiliary_fan].map(f64::from),
                diesel: is_diesel.then(|| DieselState {
                    oil_pressure: state.diesel.oil_pump.pressure.into(),
                    engine: heat.engine_temperature.into(),
                    oil: heat.oil_temperature.into(),
                    water: [heat.gauge, heat.auxiliary_gauge].map(f64::from),
                    water_linked: state.diesel.water_circuits_link,
                    fuel_used: state.diesel.engine.fuel_used,
                }),
            }),
            air: AirState {
                handle: brakes.levers.handle_smooth,
                independent: brakes.levers.independent,
                mode: brakes.operating_mode.bits(),
                delay: brakes.delay_setting.bits(),
                load_setting: brakes.load_setting,
                cylinder: brakes.cylinder_pressure,
                independent_cylinder: brakes.independent_cylinder_pressure,
                status: distributor.base().status.bits(),
                brake_pipe: state.air.brake_pipe.pressure,
                cap: brakes.levers.handle_cap,
                main_pipe: state.air.main_pipe.pressure,
                control_pipe: brakes.control_reservoir_pressure,
                auxiliary: distributor.base().auxiliary_pressure(),
                main_reservoir: (fiz.air.main_reservoir_volume > 0.0)
                    .then_some(state.air.supply.main_reservoir_pressure),
                control: distributor.control_pressure(),
                pantograph: definition.has_collectors().then_some((
                    state.electrics.pantograph_air.pressure,
                    state.electrics.pantograph_air.connected_to_main,
                )),
                alarm_chain: brakes.alarm_chain,
            },
            motion: MotionState {
                traction: motors.force * 0.001 * f64::from(self.cab_of(id, state.cab.active)),
                braking: state.body.forces.braking * 0.001,
                adhesion: body::adhesion::adhesive(definition, state, fleet.settings(), track.friction),
                slips: state.body.wheels.slipping,
                acceleration: state.body.smooth_acceleration,
                lateral: state.body.lateral,
                // the original has the radius of a straight track as 0 or as a huge one
                radius: (radius != 0.0 && radius.abs() <= 10_000.0).then_some(radius),
                speed: state.body.speed,
                distance: state.body.distance,
                position: position.to_array(),
                mass: state.body.mass.total,
            },
            stores: Stores {
                load: state
                    .load
                    .kind
                    .as_ref()
                    .map_or_else(String::new, |kind| kind.name.to_string()),
                amount: [state.load.amount, state.load.capacity],
                unit: fiz.load.quantity.clone(),
                sand: (fiz.body.sand_capacity > 0.0).then_some(state.body.sand.amount),
                fuel: self
                    .tank_of(id)
                    .map(|tank| [state.electrics.genset.fuel_level, tank]),
            },
            damage: state.body.damage,
            faults: state.body.faults,
            horns: state.cab.horns,
            releaser: distributor.base().releaser(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_marked_as_in_the_original() {
        let state = |active, enabled| Device {
            active,
            enabled,
            disabled: false,
        };
        assert_eq!(device(&state(true, false)), Mark::Working);
        assert_eq!(device(&state(false, true)), Mark::Waiting);
        assert_eq!(device(&state(false, false)), Mark::Off);
        assert_eq!(switched(true, false, false), Mark::Working);
        assert_eq!(switched(false, false, true), Mark::Blocked);
        assert_eq!(switched(false, true, true), Mark::Waiting);
        assert_eq!(switched(false, true, false), Mark::Off);
    }
}
