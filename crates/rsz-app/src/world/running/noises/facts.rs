// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/sounds.cpp in what of the state is heard, physics/components/couplers.cpp (GetTrainsetHighVoltage)
//! What of the state of a vehicle is heard, as numbers. The rules which make volumes and pitches of them are in
//! [`crate::sound::trains`], on the thread the sounds are played on.

use std::sync::Arc;

use rsz_core::{ByEnd, End, VehicleId};
use rsz_physics::Fleet;
use rsz_physics::body::braking::force_at_ratio;
use rsz_physics::cab::driving::horns_supplied;
use rsz_physics::couplers::state::{Coupled, PowerLine};
use rsz_physics::diesel::rows;
use rsz_physics::types::{BySide, Damage, Horns, LoadExchange, Side};
use rsz_physics::{VehicleDefinition, VehicleState};
use rsz_scenery::{Surroundings, TrackKind};
use rsz_sim::Simulation;
use rsz_vehicle::world::network::Heard;
use rsz_vehicle::world::{Stock, WorldVehicle};
use rsz_vehicle_def::fiz::Couplings;

/// The blocks press and grind from this force \[N\] and this speed \[km/h\].
const GRINDING: (f64, f64) = (10.0, 0.05);

/// The voltage of a train is looked for no farther than so many vehicles.
const MOST_WIRED: usize = 64;

/// What is heard of a vehicle now.
#[derive(Clone, Debug)]
pub struct VehicleNoise {
    /// Its kind: the sounds it has, and the definition their rules go by.
    pub stock: Arc<Stock>,
    /// It is in the train whose cab the player is in.
    pub own_train: bool,
    /// How it runs.
    pub run: Run,
    /// Its engine and its motors.
    pub power: Power,
    /// What works beside them.
    pub devices: Devices,
    /// Its brakes.
    pub brakes: Brakes,
    /// The doors by their sides.
    pub doors: BySide<Doors>,
    /// The doors are locked.
    pub locked: bool,
    /// The signal of departure sounds at the doors.
    pub departure: bool,
    /// The horns which have what they need to sound.
    pub horns: Horns,
    /// The load is taken off, and put on.
    pub exchange: [bool; 2],
}

/// How a vehicle runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Run {
    /// Without a direction \[km/h\] (`Vel`).
    pub speed: f64,
    /// Towards its front \[m/s\] (`V`).
    pub velocity: f64,
    /// From the change of the speed \[m/s2\] (`AccSVBased`).
    pub acceleration: f64,
    /// Across the axis \[m/s2\] (`AccN`).
    pub lateral: f64,
    /// Of the curve \[m\], 0 on a straight track (`ts.R`).
    pub radius: f64,
    /// Of the wheels, without a direction \[1/s\] (`nrot`).
    pub wheels: f64,
    /// The flats on them \[mm\].
    pub flat: f64,
    /// They slip or slide.
    pub slipping: bool,
    /// The quality of the track.
    pub quality: i32,
    /// It is in a tunnel or on a bridge.
    pub surroundings: Surroundings,
    /// It is on a switch.
    pub on_switch: bool,
    /// It scrapes over the ground beside its track.
    pub scrapes: bool,
}

/// The engine and the motors of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Power {
    /// The line breaker is closed; of a diesel, the engine runs.
    pub is_on: bool,
    /// Of the motors, or of the diesel engine, below 0 turning backwards \[1/s\] (`enrot`).
    pub revolutions: f64,
    /// \[kW\] (`EnginePower`).
    pub power: f64,
    /// Of a motor \[N m\] (`Mm`).
    pub moment: f64,
    /// Against the highest revolutions of a diesel, 0 to 1 (`EngineRPMRatio`).
    pub share: f64,
    /// Of a diesel running idle \[1/min\] (`EngineIdleRPM`).
    pub idle: f64,
    /// The highest of a diesel \[1/min\] (`EngineMaxRPM`).
    pub highest: f64,
    /// The fuel given, 0 to 1 (`diesel.fill`).
    pub fill: f64,
    /// How hard the clutch is pressed, and the difference of the speeds of its plates \[rad/s\].
    pub clutch: [f64; 2],
    /// Of induction motors: the share of the force, and the frequency of the inverters \[Hz\].
    pub induction: Option<[f64; 2]>,
    /// The revolutions of the blowers of the motors \[1/min\].
    pub blowers: ByEnd<f64>,
    /// Which of them are switched on; the others run down.
    pub blowers_on: ByEnd<bool>,
    /// Those of the fans of the resistors \[1/s\] (`RventRot`).
    pub resistor_fan: f64,
    /// Those of the fans of both radiators \[1/min\] (`rpmw`, `rpmw2`).
    pub radiator_fans: [f64; 2],
    /// The master controller, and the rows its contactors and those of the shunts are at.
    pub positions: [i32; 3],
    /// The pumps of oil, fuel and water, and the heater of the water work.
    pub pumps: [bool; 4],
    /// The retarder: how full it is, its revolutions \[1/min\], and whether its clutch is in.
    pub retarder: (f64, f64, bool),
    /// The motors brake.
    pub brakes: bool,
    /// The generator set of a vehicle which has one besides its pantographs.
    pub genset: Genset,
    /// What is heard of a steam locomotive with the figures of its engine.
    pub steam: Option<Steam>,
}

/// What is heard of a steam locomotive, in the units its sounds have their formulas for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Steam {
    /// How often its exhaust beat so far.
    pub beats: u32,
    /// How sharp the last beat was \[bar\].
    pub beat: f64,
    /// Out of the blast pipe \[100 m/s\].
    pub blast: f64,
    /// Out of the safety valves \[kg/s\].
    pub safety_valves: f64,
    /// Out of the blower, of what it gives wide open at the working pressure.
    pub blower: f64,
    /// Out of the cylinder cocks \[kg/s\].
    pub cocks: f64,
    /// Of the water through the injectors, of what both of them give.
    pub injectors: f64,
}

/// A generator set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Genset {
    /// It runs.
    pub is_on: bool,
    /// Its starter turns it.
    pub cranks: bool,
    /// \[1/s\]
    pub revolutions: f64,
    /// Of its volume, by the load and the revolutions.
    pub share: f64,
}

/// What works in a vehicle beside its motors.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Devices {
    /// The converter runs, on the voltage of the line \[V\].
    pub converter: Option<f64>,
    /// The compressor runs, and presses.
    pub compressor: Option<bool>,
    /// The compressor of the pantographs runs.
    pub small_compressor: bool,
    /// The fans of the braking resistors run.
    pub braking_fans: bool,
    /// The train is heated.
    pub heating: bool,
    /// The battery is switched on.
    pub battery: bool,
    /// The low voltage is there.
    pub voltage: bool,
    /// Sand is strewn.
    pub sand: bool,
}

/// The brakes of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Brakes {
    /// In the cylinders \[bar\].
    pub cylinder: f64,
    /// In the brake pipe \[bar\].
    pub pipe: f64,
    /// Of a block \[N\] (`UnitBrakeForce`).
    pub force: f64,
    /// That against the most there could be at this speed, 0 to 1. 0 unless the blocks grind.
    pub grinding: f64,
    /// The air which leaves by the emergency valve.
    pub emergency_flow: f64,
    /// The releaser is open.
    pub releaser: bool,
    /// The spring brake is on.
    pub spring: bool,
    /// The electropneumatic brake: the pressure of the independent valve \[bar\], what is asked for, 0 to 1, and the pressure the
    /// train brake asks the motors for \[bar\].
    pub electric: Option<[f64; 3]>,
}

/// The doors of a side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Doors {
    /// They open.
    pub opening: bool,
    /// They close.
    pub closing: bool,
    /// How far open they are, in the units of the definition.
    pub position: f32,
    /// The step goes out.
    pub unfolding: bool,
    /// The step goes in.
    pub folding: bool,
    /// How far it is out.
    pub step: f32,
}

/// The cables which bring high voltage to a vehicle.
fn cables(state: &VehicleState) -> Couplings {
    if state.electrics.heating.allowed {
        Couplings::HIGH_VOLTAGE.with(Couplings::HEATING)
    } else {
        Couplings::HIGH_VOLTAGE
    }
}

/// The vehicle an end is joined to by some of these cables, and the end of that one.
fn wired(
    definition: &VehicleDefinition,
    state: &VehicleState,
    end: End,
    cables: Couplings,
) -> Option<Coupled> {
    let coupler = &state.couplers[end];
    let own = &definition.fiz.couplers[end];
    let joined = if coupler.couplings.has(own.power_coupling) {
        coupler.couplings.with(own.power)
    } else {
        coupler.couplings
    };
    coupler.coupled.filter(|_| joined.0 & cables.0 != 0)
}

/// The high voltage the train gives through its cables \[V\], the higher of both ends (`GetTrainsetHighVoltage`).
fn train_voltage(fleet: &Fleet, definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let at = |end: End| {
        let next = wired(definition, state, end, cables(state)).and_then(|next| {
            let state = &fleet.vehicle(next.vehicle)?.state;
            Some(state.couplers[next.end].power.line(PowerLine::High))
        });
        next.filter(|power| power.live).map_or(0.0, |power| power.voltage)
    };
    at(End::Front).max(at(End::Rear))
}

/// The same for a train another machine moves, whose cables carry nothing here: the highest voltage a vehicle of it gets from the wire.
fn shown_train_voltage(fleet: &Fleet, definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let cables = cables(state);
    let mut highest = 0.0_f64;
    for end in End::BOTH {
        let mut next = wired(definition, state, end, cables);
        // a train coupled into a ring ends too
        for _ in 0..MOST_WIRED {
            let Some(other) = next.and_then(|next| Some((next.end, fleet.vehicle(next.vehicle)?))) else {
                break;
            };
            let (end, vehicle) = other;
            highest = highest.max(vehicle.state.electrics.pantograph_circuit.supply_voltage);
            next = wired(vehicle.definition(), &vehicle.state, end.other(), cables);
        }
    }
    highest
}

fn run_of(simulation: &Simulation, vehicle: &WorldVehicle, state: &VehicleState) -> Run {
    let network = simulation.network();
    let track = vehicle.track().and_then(|track| network.track(track));
    let body = &state.body;
    let off = &state.off_track;
    Run {
        speed: body.speed,
        velocity: body.velocity,
        acceleration: body.smooth_acceleration,
        lateral: body.lateral,
        radius: body.shape.radius,
        wheels: body.wheels.revolutions.abs(),
        flat: body.wheels.flat,
        slipping: body.wheels.slipping,
        quality: track.map_or(20, |track| track.quality),
        surroundings: track.map_or_else(Default::default, |track| track.surroundings),
        on_switch: track.is_some_and(|track| track.kind == TrackKind::Switch),
        scrapes: off.active && !off.is_at_rest(),
    }
}

fn power_of(definition: &VehicleDefinition, state: &VehicleState, heard: &Heard) -> Power {
    let (traction, diesel) = (&state.traction, &state.diesel);
    let genset = &state.electrics.genset;
    let blowers = &traction.blowers;
    Power {
        is_on: traction.main.line_breaker.closed,
        revolutions: traction.revolutions,
        power: traction.engine_power,
        moment: traction.motor_moment,
        share: rows::engine_rpm_ratio(definition, state),
        idle: rows::engine_idle_rpm(definition, state),
        highest: rows::engine_max_rpm(definition, state),
        fill: diesel.engine.fill,
        clutch: [diesel.engine.clutch_pressure, diesel.engine.clutch_slip],
        induction: traction.induction.is_some().then_some(heard.induction),
        blowers: ByEnd::new(
            f64::from(blowers[End::Front].revolutions),
            f64::from(blowers[End::Rear].revolutions),
        ),
        blowers_on: ByEnd::new(blowers[End::Front].active, blowers[End::Rear].active),
        resistor_fan: traction.resistor_fan_revolutions,
        radiator_fans: [diesel.heat.fan, diesel.heat.auxiliary_fan].map(f64::from),
        positions: [
            state.controllers.main,
            state.controllers.main_actual,
            state.controllers.second_actual,
        ],
        pumps: [
            diesel.oil_pump.active,
            diesel.fuel_pump.active,
            diesel.water_pump.active,
            diesel.water_heater.active,
        ],
        retarder: (
            diesel.retarder.fill,
            diesel.retarder.revolutions,
            diesel.retarder.clutch,
        ),
        brakes: state.air.brakes.electrodynamic.on,
        genset: Genset {
            is_on: genset.active,
            cranks: genset.cranking,
            revolutions: genset.revolutions,
            share: definition
                .fiz
                .power
                .genset
                .as_ref()
                .map_or(0.0, |own| genset.sound_share(own)),
        },
        steam: steam_of(definition, state),
    }
}

fn steam_of(definition: &VehicleDefinition, state: &VehicleState) -> Option<Steam> {
    let figures = definition.steam.as_ref()?.parameters();
    let readings = &state.diesel.steam.as_ref()?.readings;
    Some(Steam {
        beats: readings.beats,
        beat: readings.beat_pressure,
        blast: readings.blast * 0.01,
        safety_valves: readings.safety_valves,
        blower: readings.blower / figures.draught.blower_flow,
        cocks: readings.cocks,
        injectors: readings.injectors / figures.auxiliaries.injector_flow.iter().sum::<f64>(),
    })
}

fn brakes_of(definition: &VehicleDefinition, state: &VehicleState, heard: &Heard) -> Brakes {
    let (fiz, brakes) = (&definition.fiz, &state.air.brakes);
    let speed = state.body.speed;
    let grinding = if brakes.unit_force > GRINDING.0 && speed > GRINDING.1 {
        let blocks = f64::from(fiz.wheels.axles) * f64::from(fiz.brakes.blocks_per_axle.max(1));
        let most = force_at_ratio(definition, state, 1.0, speed) / blocks;
        let ratio = brakes.unit_force / most.max(1.0);
        if ratio.is_nan() {
            0.0
        } else {
            ratio.clamp(0.0, 1.0)
        }
    } else {
        0.0
    };
    let electric = fiz.brakes.system == rsz_vehicle_def::fiz::BrakeSystem::ElectroPneumatic;
    Brakes {
        cylinder: brakes.cylinder_pressure,
        pipe: state.air.brake_pipe.pressure,
        force: brakes.unit_force,
        grinding,
        emergency_flow: brakes.emergency_valve.flow,
        releaser: heard.releaser,
        spring: brakes.spring.activate,
        electric: electric.then_some([
            heard.independent,
            brakes.levers.independent_eim,
            heard.electrodynamic,
        ]),
    }
}

/// What is heard of a vehicle. None without its physics.
pub(super) fn of(simulation: &Simulation, id: VehicleId, own_train: bool) -> Option<VehicleNoise> {
    let world = simulation.vehicles();
    let vehicle = world.vehicle(id)?;
    let fleet = world.fleet();
    let body = fleet.vehicle(id)?;
    let (definition, state) = (&**body.definition(), &body.state);
    let heard = world.heard(id)?;
    let (electrics, supply) = (&state.electrics, &state.air.supply);
    let voltage = electrics.low_voltage.power_24v || electrics.low_voltage.power_110v;
    let has_compressor = definition.fiz.air.compressor.speed > 0.0;
    let converter = electrics.converter.running.then(|| {
        let of_train = if vehicle.is_replica() {
            shown_train_voltage(fleet, definition, state)
        } else {
            train_voltage(fleet, definition, state)
        };
        of_train.max(electrics.pantograph_circuit.supply_voltage)
    });
    let mut horns = state.cab.horns;
    if state.body.speed > 0.5 && state.air.brakes.alarm_chain {
        // the emergency brake of a moving vehicle blows them too
        horns.insert(state.cab.emergency_horns);
    }
    let doors = Side::BOTH.map(|side| {
        let door = &state.doors.sides[side];
        Doors {
            opening: door.opening,
            closing: door.closing,
            position: door.position,
            unfolding: door.step_unfolding,
            folding: door.step_folding,
            step: door.step_position,
        }
    });
    Some(VehicleNoise {
        stock: Arc::clone(&vehicle.stock),
        own_train,
        run: run_of(simulation, vehicle, state),
        power: power_of(definition, state, &heard),
        devices: Devices {
            converter,
            compressor: (has_compressor && supply.compressor.running)
                .then_some(!supply.compressor.governor_locked),
            small_compressor: electrics.pantograph_air.compressor_running,
            braking_fans: state.air.brakes.electrodynamic.resistor_fans,
            heating: electrics.heating.on,
            battery: electrics.low_voltage.battery_on,
            voltage,
            sand: state.body.sand.dosing,
        },
        brakes: brakes_of(definition, state, &heard),
        doors: BySide(doors),
        locked: state.doors.locked,
        departure: definition.fiz.doors.has_warning && state.cab.departure_signal && voltage,
        horns: horns_supplied(definition, state, horns),
        exchange: [LoadExchange::UNLOADING, LoadExchange::LOADING].map(|kind| state.load.exchange.has(kind)),
    })
}

/// It has left the rails.
pub(super) fn is_derailed(simulation: &Simulation, id: VehicleId) -> bool {
    let body = simulation.vehicles().fleet().vehicle(id);
    body.is_some_and(|body| body.state.body.damage.has(Damage::DERAILED))
}
