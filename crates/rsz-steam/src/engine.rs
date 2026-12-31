// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/engine.h, physics/steam/engine.cpp
//! The engine of a two-cylinder simple-expansion steam locomotive, followed round the crank: the regulator, the steam side
//! of the superheater, the steam chests, the four ends of the cylinders, the exhaust passages and the blast pipe.
//!
//! Every space holding steam is a control volume of a mass and an internal energy, in equilibrium; the valves open the
//! ports as the valve gear moves them, so the indicator diagram, the steam used and the torque swinging with the cranks are
//! results, not assumptions. Units: SI, pressures absolute, temperatures in K, angles in rad.

use std::f64::consts::{FRAC_PI_4, PI, TAU};
use std::sync::Arc;

use crate::math::Math;
use crate::parameters::{Ambient, ParameterError, Parameters, usable_step};
use crate::properties::{
    BAR, Orifice, SteamTables, TECHNICAL_ATMOSPHERE, Upstream, isentropic_exponent, orifice_flow,
};
use crate::state::{ControlVolume, EngineState};
use crate::valve_gear::{
    GearSolution, PortOpenings, ValveGear, ValvePosition, mid_gear, radians, weighshaft_angle,
};

const REGULATOR_DISCHARGE: f64 = 0.9;
/// How much of the pressure difference a flow between two spaces may level in a substep.
const PORT_EQUALISING: f64 = 1.25;
/// m^2, of the superheater's snifting valve.
const SNIFTING_VALVE_AREA: f64 = 3.0e-3;
/// Pa under the atmosphere.
const SNIFTING_VALVE_OPENING: f64 = 2000.0;
/// m^3/kg, what the snifting valve lets in is taken for steam of the atmosphere.
const AMBIENT_STEAM_VOLUME: f64 = 1.673;
const AMBIENT_STEAM_ENTHALPY: f64 = 2676.0e3;
/// m^2, of a cylinder relief valve.
const RELIEF_VALVE_AREA: f64 = 8.0e-4;
const ATMOSPHERE_DISCHARGE: f64 = 0.7;
/// Of the steam of a space that may leave it in a substep.
const OUTFLOW_SHARE: f64 = 0.3;
/// W/(m^2 K), steam condensing on a wall colder than itself.
const CONDENSATION: f64 = 6000.0;
/// m^2/s, cast iron.
const WALL_DIFFUSIVITY: f64 = 1.2e-5;
/// J/(m^3 K).
const WALL_VOLUMETRIC_HEAT: f64 = 7200.0 * 540.0;
/// W/(m K).
const WALL_CONDUCTIVITY: f64 = 50.0;
/// m^2, past the piston rings.
const RING_LEAK_AREA: f64 = 3.0e-6;
/// m^2, of the pressure equaliser joining the ends of a cylinder.
const EQUALISER_AREA: f64 = 6.0e-3;
/// Of the steam chests, under which the equaliser opens.
const EQUALISER_PRESSURE: f64 = 1.5 * BAR;
const LEAK_DISCHARGE: f64 = 0.7;
const NOZZLE_DISCHARGE: f64 = 0.95;
/// rad/s.
const STANDSTILL: f64 = 1.0e-3;

/// What the engine is given for a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineInput {
    /// The handle, 0..1; the pilot valve alone on the first part of its way.
    pub regulator: f64,
    /// The nut of the reverser, -1 full reverse gear .. 1 full forward gear.
    pub reverser: f64,
    /// Whether the cylinder cocks are open.
    pub cylinder_cocks: bool,
    /// Pa.
    pub boiler_pressure: f64,
    /// Specific, of the steam the regulator takes.
    pub steam_volume: f64,
    /// Of the steam the regulator takes.
    pub steam_enthalpy: f64,
    /// Of the metal of the superheater.
    pub superheater_temperature: f64,
    /// Pa.
    pub smokebox_pressure: f64,
}

/// What a step gave: the flows, heats and torques are averages over the step, the pressures those at its end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EngineOutput {
    /// N m on the driving axle, mechanism friction taken off, + forwards.
    pub torque: f64,
    /// N m.
    pub friction_torque: f64,
    /// N at the rims of the coupled wheels.
    pub rim_force: f64,
    /// W.
    pub indicated_power: f64,
    /// kg/s out of the boiler.
    pub regulator_flow: f64,
    /// kg/s from the steam chests into the cylinders.
    pub cylinder_flow: f64,
    /// kg/s out of the blast pipe.
    pub nozzle_flow: f64,
    /// m/s, of the steam leaving the blast pipe.
    pub nozzle_velocity: f64,
    /// W.
    pub nozzle_enthalpy_flow: f64,
    /// kg/s through the cylinder cocks and relief valves.
    pub cocks_flow: f64,
    /// kg/s drawn in through the snifting valve, drifting.
    pub snifting_flow: f64,
    /// W taken from the metal of the superheater.
    pub superheater_heat: f64,
    /// W lost by the steam to the cylinder walls.
    pub wall_heat: f64,
    /// Pa.
    pub chest_pressure: f64,
    /// K.
    pub chest_temperature: f64,
    /// Pa.
    pub exhaust_pressure: f64,
    /// K.
    pub exhaust_temperature: f64,
    /// Of the exhaust steam.
    pub exhaust_dryness: f64,
    /// Specific, of the exhaust steam.
    pub exhaust_volume: f64,
    /// Pa: right front, right back, left front, left back.
    pub chamber_pressures: [f64; 4],
    /// The angle of the right crank.
    pub crank: f64,
    /// The angle of the lifting arm.
    pub weighshaft: f64,
    /// The valve gears of the right and of the left side, as the last substep solved them.
    pub gears: [ValvePosition; 2],
    /// How many times a cylinder let its steam out, and the last of them.
    pub beats: Beats,
}

/// The beats of the exhaust in a step: a port to the exhaust opening on steam of a higher pressure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beats {
    /// How many there were.
    pub count: u32,
    /// When the last of them came, s from the start of the step.
    pub delay: f64,
    /// How much over the pressure of the exhaust the steam let out by the last of them was, Pa.
    pub pressure: f64,
}

/// The engine of a locomotive: its dimensions and its state.
#[derive(Clone, Debug)]
pub struct Engine {
    parameters: Arc<Parameters>,
    tables: Arc<SteamTables>,
    ambient: Ambient,
    gear: ValveGear,
    mid_gear: f64,
    /// Of the piston less its rod, at the front end and at the back end.
    front_area: f64,
    back_area: f64,
    /// m^3.
    clearance: f64,
    /// rad.
    crank_offset: f64,
    /// m^2, the steam side.
    superheater_surface: f64,
    /// Everything that changes.
    pub state: EngineState,
}

/// What doesn't change within a step.
struct Stepping {
    step: f64,
    omega: f64,
    weighshaft: f64,
    regulator_area: f64,
    /// m^2, of the open cylinder cocks of one end of a cylinder.
    cocks_area: f64,
    /// m the heat wave of a revolution gets into the wall.
    penetration: f64,
    /// m/s, mean.
    piston_speed: f64,
}

/// The rates of change of the steam spaces within a substep.
#[derive(Default)]
struct Rates {
    mass: [f64; 4],
    energy: [f64; 4],
    chest_mass: f64,
    chest_energy: f64,
    exhaust_mass: f64,
    exhaust_energy: f64,
}

/// What a step adds up.
#[derive(Default)]
struct Tally {
    torque: f64,
    friction: f64,
    work: f64,
    regulator: f64,
    cylinders: f64,
    nozzle: f64,
    momentum: f64,
    nozzle_enthalpy: f64,
    cocks: f64,
    snifting: f64,
    superheater_heat: f64,
    wall_heat: f64,
    beats: Beats,
}

/// A cylinder at a moment.
struct CylinderMoment {
    /// 0 the right one, 1 the left one.
    cylinder: usize,
    crank: f64,
    piston: f64,
    piston_rate: f64,
    ports: PortOpenings,
}

#[derive(Clone, Copy, PartialEq)]
enum CylinderEnd {
    Front,
    Back,
}

impl CylinderMoment {
    /// The place of an end among the four chambers.
    fn chamber(&self, end: CylinderEnd) -> usize {
        2 * self.cylinder + usize::from(end == CylinderEnd::Back)
    }
}

/// The flow from one space to another, + from the first to the second, and the enthalpy it carries.
struct Transfer {
    flow: f64,
    enthalpy: f64,
}

/// The flow through the section between two spaces, held back so that an explicit step doesn't overshoot the levelling of
/// their pressures.
fn flow_between(orifice: Orifice, first: &ControlVolume, second: &ControlVolume, step: f64) -> Transfer {
    if orifice.area <= 0.0 {
        return Transfer {
            flow: 0.0,
            enthalpy: first.steam.enthalpy,
        };
    }
    let forwards = first.steam.pressure >= second.steam.pressure;
    let (from, to) = if forwards {
        (first, second)
    } else {
        (second, first)
    };
    let free = orifice_flow(orifice, from.upstream(), to.steam.pressure);
    let levelling = (from.steam.pressure - to.steam.pressure)
        / (PORT_EQUALISING * from.steam.pressure / from.mass + PORT_EQUALISING * to.steam.pressure / to.mass);
    let flow = free.min(0.5 * levelling / step);
    Transfer {
        flow: if forwards { flow } else { -flow },
        enthalpy: from.steam.enthalpy,
    }
}

impl Engine {
    /// A cold engine, its steam spaces holding steam of the pressure of the air. An error with figures the model can't
    /// work with, among them a valve gear whose rods don't meet.
    pub fn new(parameters: Arc<Parameters>, tables: Arc<SteamTables>) -> Result<Self, ParameterError> {
        parameters.validate()?;
        let cylinders = &parameters.cylinders;
        let gear = ValveGear::new(&parameters.valve_gear, cylinders);
        let mid_gear = mid_gear(&gear);
        for reverser in [-1.0, 0.0, 1.0] {
            let weighshaft = weighshaft_angle(&parameters.valve_gear, mid_gear, reverser);
            if let Some(crank) = gear.gap(weighshaft) {
                return Err(ParameterError::ValveGear { reverser, crank });
            }
        }
        let ambient = parameters.ambient;
        let space = |volume: f64, temperature: f64| {
            ControlVolume::filled(&tables, volume, ambient.pressure, temperature)
        };
        let mut engine = Self {
            ambient,
            gear,
            mid_gear,
            front_area: FRAC_PI_4
                * (cylinders.bore * cylinders.bore - cylinders.front_rod * cylinders.front_rod),
            back_area: FRAC_PI_4
                * (cylinders.bore * cylinders.bore - cylinders.back_rod * cylinders.back_rod),
            clearance: cylinders.clearance * FRAC_PI_4 * cylinders.bore * cylinders.bore * cylinders.stroke,
            crank_offset: radians(cylinders.crank_angle),
            superheater_surface: f64::from(parameters.superheater.elements)
                * PI
                * parameters.superheater.pipe_bore
                * parameters.superheater.steam_path,
            state: EngineState {
                crank: 0.3,
                chest: space(
                    parameters.superheater.steam_volume + 2.0 * parameters.regulator.steam_chest_volume,
                    400.0,
                ),
                exhaust: space(parameters.draught.exhaust_volume, 380.0),
                // the volumes come with the place of the pistons
                chambers: [space(1.0, 380.0); 4],
                wall_temperature: [380.0; 4],
                block_temperature: [380.0; 2],
                gear_solutions: Default::default(),
                gears: Default::default(),
                exhausting: [false; 4],
            },
            parameters,
            tables,
        };
        for (chamber, volume) in engine.volumes().into_iter().enumerate() {
            engine.state.chambers[chamber] =
                ControlVolume::filled(&engine.tables, volume, ambient.pressure, 380.0);
        }
        Ok(engine)
    }

    /// Warms the cylinder walls to the given temperature.
    pub fn warm_up(&mut self, walls: f64) {
        self.state.wall_temperature = [walls; 4];
        self.state.block_temperature = [walls; 2];
    }

    /// Fills the steam chests with steam of the given pressure and temperature.
    pub fn fill_chests(&mut self, pressure: f64, temperature: f64) {
        self.state.chest.fill(&self.tables, pressure, temperature, 1.0);
    }

    /// The air the engine works in, from the weather.
    pub fn set_ambient(&mut self, ambient: Ambient) {
        self.ambient = ambient;
    }

    /// The valve gear of a side.
    pub fn valve_gear(&self) -> &ValveGear {
        &self.gear
    }

    /// The angle of the lifting arm in mid gear.
    pub fn mid_gear(&self) -> f64 {
        self.mid_gear
    }

    /// Where the rods of the right and of the left side are with the right crank at an angle and the nut of the reverser at a
    /// place, whatever the engine does itself: for moving them in a model between its steps, or on a machine which only shows it.
    /// `last` is kept by who asks, from one call to the next.
    pub fn rods_at(&self, last: &mut [GearSolution; 2], crank: f64, reverser: f64) -> [ValvePosition; 2] {
        let weighshaft = weighshaft_angle(&self.parameters.valve_gear, self.mid_gear, reverser);
        let [right, left] = last;
        [
            self.gear.follow(right, crank, weighshaft),
            self.gear.follow(left, crank - self.crank_offset, weighshaft),
        ]
    }

    /// The volumes of the four ends of the cylinders with the crank where it is.
    fn volumes(&self) -> [f64; 4] {
        let mut volumes = [0.0; 4];
        for (side, ends) in volumes.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let piston = self
                .gear
                .piston(self.state.crank - side as f64 * self.crank_offset);
            ends[0] = self.clearance + self.front_area * piston;
            ends[1] = self.clearance + self.back_area * (self.parameters.cylinders.stroke - piston);
        }
        volumes
    }

    /// The flow section of the regulator with the steam pipe and the superheater behind it, m^2.
    pub fn regulator_area(&self, handle: f64) -> f64 {
        if handle <= 0.0 {
            return 0.0;
        }
        let regulator = &self.parameters.regulator;
        let superheater = &self.parameters.superheater;
        // the pilot valve first, taking the load off the main one
        let mut area = FRAC_PI_4
            * regulator.pilot_valve
            * regulator.pilot_valve
            * (handle / regulator.pilot_travel).min(1.0);
        if handle > regulator.pilot_travel {
            let lift = (handle - regulator.pilot_travel) / (1.0 - regulator.pilot_travel) * regulator.lift;
            area += (PI * regulator.main_valve * lift)
                .min(FRAC_PI_4 * regulator.main_valve * regulator.main_valve);
        }
        // in a row with it the steam pipe and the pipes of the superheater, with their friction and bends
        let pipe = FRAC_PI_4 * regulator.steam_pipe * regulator.steam_pipe;
        let superheater_loss = 0.02 * superheater.steam_path / superheater.pipe_bore + 4.0;
        1.0 / (1.0 / (area * area)
            + 1.0 / (pipe * pipe)
            + (1.0 + superheater_loss) / (superheater.steam_section * superheater.steam_section))
            .sqrt()
    }

    /// The steam through the regulator, heated in the superheater on its way to the steam chests.
    fn admit(&self, stepping: &Stepping, input: &EngineInput, rates: &mut Rates, tally: &mut Tally) {
        const STILL_CONVECTION: f64 = 12.0; // W/(m^2 K), with no steam flowing
        const STEAM_HEAT: f64 = 2300.0; // J/(kg K)
        const STEAM_VISCOSITY: f64 = 2.0e-5;
        const STEAM_CONDUCTIVITY: f64 = 0.045;
        let superheater = &self.parameters.superheater;
        let chest = &self.state.chest.steam;
        let flow = if input.boiler_pressure > chest.pressure {
            orifice_flow(
                Orifice {
                    area: stepping.regulator_area,
                    discharge: REGULATOR_DISCHARGE,
                },
                Upstream {
                    pressure: input.boiler_pressure,
                    volume: input.steam_volume,
                    dryness: 1.0,
                },
                chest.pressure,
            )
        } else {
            0.0
        };
        let mut heat =
            STILL_CONVECTION * self.superheater_surface * (input.superheater_temperature - chest.temperature);
        if flow > 1.0e-6 {
            let elements = f64::from(superheater.elements);
            let reynolds = (flow / elements) * superheater.pipe_bore
                / (superheater.steam_section / elements * STEAM_VISCOSITY);
            let coefficient = 0.023 * reynolds.to_power(0.8) * STEAM_CONDUCTIVITY / superheater.pipe_bore;
            heat += flow
                * STEAM_HEAT
                * (input.superheater_temperature - self.tables.saturation_temperature(input.boiler_pressure))
                * (1.0 - (-coefficient * self.superheater_surface / (flow * STEAM_HEAT)).exponential());
        }
        rates.chest_mass += flow;
        rates.chest_energy += flow * input.steam_enthalpy + heat;
        // drifting, the pistons pump the steam chests out and the snifting valve lets the atmosphere in
        let ambient = self.ambient.pressure;
        if chest.pressure < ambient - SNIFTING_VALVE_OPENING {
            let drawn = orifice_flow(
                Orifice {
                    area: SNIFTING_VALVE_AREA,
                    discharge: ATMOSPHERE_DISCHARGE,
                },
                Upstream {
                    pressure: ambient,
                    volume: AMBIENT_STEAM_VOLUME,
                    dryness: 1.0,
                },
                chest.pressure,
            );
            rates.chest_mass += drawn;
            rates.chest_energy += drawn * AMBIENT_STEAM_ENTHALPY;
            tally.snifting += drawn * stepping.step;
        }
        tally.regulator += flow * stepping.step;
        tally.superheater_heat += heat * stepping.step;
    }

    /// The steam into and out of one end of a cylinder: through its port from the steam chest and to the exhaust, and to
    /// the atmosphere through the cylinder cock and the relief valve.
    fn chamber_flows(
        &self,
        stepping: &Stepping,
        cylinder: &CylinderMoment,
        end: CylinderEnd,
        rates: &mut Rates,
        tally: &mut Tally,
    ) {
        let index = cylinder.chamber(end);
        let chamber = &self.state.chambers[index];
        let gear = &self.parameters.valve_gear;
        let (admission_opening, exhaust_opening) = match end {
            CylinderEnd::Front => (cylinder.ports.front_admission, cylinder.ports.front_exhaust),
            CylinderEnd::Back => (cylinder.ports.back_admission, cylinder.ports.back_exhaust),
        };
        let port = |opening: f64| Orifice {
            area: gear.port_discharge * gear.port_length * opening,
            discharge: 1.0,
        };
        // either way: steam compressed over the chest pressure goes back into the chest
        let admitted = flow_between(port(admission_opening), &self.state.chest, chamber, stepping.step);
        rates.mass[index] += admitted.flow;
        rates.energy[index] += admitted.flow * admitted.enthalpy;
        rates.chest_mass -= admitted.flow;
        rates.chest_energy -= admitted.flow * admitted.enthalpy;
        tally.cylinders += admitted.flow * stepping.step;
        let released = flow_between(port(exhaust_opening), chamber, &self.state.exhaust, stepping.step);
        rates.mass[index] -= released.flow;
        rates.energy[index] -= released.flow * released.enthalpy;
        rates.exhaust_mass += released.flow;
        rates.exhaust_energy += released.flow * released.enthalpy;
        let ambient = self.ambient.pressure;
        let relief = if chamber.steam.pressure > self.parameters.cylinders.relief_pressure + ambient {
            RELIEF_VALVE_AREA
        } else {
            0.0
        };
        let open = stepping.cocks_area + relief;
        if open > 0.0 && chamber.steam.pressure > ambient {
            let blown = orifice_flow(
                Orifice {
                    area: open,
                    discharge: ATMOSPHERE_DISCHARGE,
                },
                chamber.upstream(),
                ambient,
            )
            .min(OUTFLOW_SHARE * chamber.mass / stepping.step);
            rates.mass[index] -= blown;
            rates.energy[index] -= blown * chamber.steam.enthalpy;
            tally.cocks += blown * stepping.step;
        }
    }

    /// The heat between the steam of one end of a cylinder and its wall: a skin as deep as the heat wave of a revolution
    /// gets, on the casting behind it.
    fn wall_exchange(
        &mut self,
        stepping: &Stepping,
        cylinder: &CylinderMoment,
        end: CylinderEnd,
        rates: &mut Rates,
        tally: &mut Tally,
    ) {
        const COVERS_AND_PASSAGES: f64 = 0.25; // m^2
        const BLOCK_LOSS: f64 = 8.0 * 2.5 / 2.0; // W/K, of half a cylinder casting to the air
        let index = cylinder.chamber(end);
        let steam = self.state.chambers[index].steam;
        let cylinders = &self.parameters.cylinders;
        let barrel = match end {
            CylinderEnd::Front => cylinder.piston,
            CylinderEnd::Back => cylinders.stroke - cylinder.piston,
        };
        let surface = 2.0 * FRAC_PI_4 * cylinders.bore * cylinders.bore
            + COVERS_AND_PASSAGES
            + PI * cylinders.bore * barrel;
        let wall = &mut self.state.wall_temperature[index];
        let block = &mut self.state.block_temperature[cylinder.cylinder];
        // steam condenses on a wall colder than itself; otherwise the convection after Eichelberg
        let coefficient = if *wall < self.tables.saturation_temperature(steam.pressure) - 0.5 {
            CONDENSATION
        } else {
            2.44 * stepping.piston_speed.max(0.3).cube_root()
                * (steam.pressure / TECHNICAL_ATMOSPHERE * steam.temperature).sqrt()
        };
        let heat = coefficient * surface * (*wall - steam.temperature);
        rates.energy[index] += heat;
        tally.wall_heat -= heat * stepping.step;
        // the skin is stiffly tied to the casting, so its step is implicit
        let skin_heat = WALL_VOLUMETRIC_HEAT * stepping.penetration * surface;
        let conductance = WALL_CONDUCTIVITY * surface / stepping.penetration;
        let block_before = *block;
        *wall = (*wall + stepping.step / skin_heat * (conductance * block_before - heat))
            / (1.0 + stepping.step / skin_heat * conductance);
        *block += stepping.step / (cylinders.wall_mass * cylinders.wall_heat)
            * (conductance * (*wall - block_before) - BLOCK_LOSS * (block_before - self.ambient.temperature));
    }

    /// Hears the exhaust port of an end open on steam it lets out.
    fn listen(&mut self, chamber: usize, exhaust_opening: f64, elapsed: f64, tally: &mut Tally) {
        let open = exhaust_opening > 0.0;
        let was_open = std::mem::replace(&mut self.state.exhausting[chamber], open);
        let pressure = self.state.chambers[chamber].steam.pressure - self.state.exhaust.steam.pressure;
        if open && !was_open && pressure > 0.0 {
            tally.beats = Beats {
                count: tally.beats.count + 1,
                delay: elapsed,
                pressure,
            };
        }
    }

    /// One cylinder in a substep: the flows of both its ends, the leak past the piston, the forces and the work. Gives the
    /// torque of the steam and the masses, and that of the friction.
    fn cylinder(
        &mut self,
        stepping: &Stepping,
        cylinder: &CylinderMoment,
        rates: &mut Rates,
        tally: &mut Tally,
    ) -> (f64, f64) {
        const RING_FRICTION: f64 = 600.0; // N, of the piston rings and glands
        const GLAND_FRICTION: f64 = 0.03; // of the steam force
        const SLIDE_FRICTION: f64 = 0.06; // of the force on the crosshead guides
        // m: the coefficient by the radii of the crank pin and of the axle journals
        const JOURNAL_FRICTION: f64 = 0.03 * (0.09 + 0.11);
        const VALVE_GEAR_DRIVE: f64 = 60.0; // N m
        for end in [CylinderEnd::Front, CylinderEnd::Back] {
            self.chamber_flows(stepping, cylinder, end, rates, tally);
            self.wall_exchange(stepping, cylinder, end, rates, tally);
        }
        let front = cylinder.chamber(CylinderEnd::Front);
        let back = cylinder.chamber(CylinderEnd::Back);
        // past the piston rings, and through the pressure equaliser with the regulator shut
        let leak_area = RING_LEAK_AREA
            + if self.state.chest.steam.pressure < EQUALISER_PRESSURE {
                EQUALISER_AREA
            } else {
                0.0
            };
        let leak = flow_between(
            Orifice {
                area: leak_area,
                discharge: LEAK_DISCHARGE,
            },
            &self.state.chambers[front],
            &self.state.chambers[back],
            stepping.step,
        );
        rates.mass[front] -= leak.flow;
        rates.energy[front] -= leak.flow * leak.enthalpy;
        rates.mass[back] += leak.flow;
        rates.energy[back] += leak.flow * leak.enthalpy;
        // the piston's way is counted from the front dead centre, so the steam of the front end pushes it along it
        let cylinders = &self.parameters.cylinders;
        let ambient = self.ambient.pressure;
        let front_pressure = self.state.chambers[front].steam.pressure;
        let back_pressure = self.state.chambers[back].steam.pressure;
        let steam_force =
            (front_pressure - ambient) * self.front_area - (back_pressure - ambient) * self.back_area;
        tally.work += steam_force * cylinder.piston_rate * stepping.omega * stepping.step;
        // the inertia of the reciprocating masses, by the first two harmonics of the piston's acceleration
        let acceleration = cylinders.crank * cylinder.crank.cosine()
            + cylinders.crank * cylinders.crank * (2.0 * cylinder.crank).cosine() / cylinders.connecting_rod;
        let rod_force =
            steam_force - cylinders.reciprocating_mass * acceleration * stepping.omega * stepping.omega;
        let obliquity = cylinders.crank * cylinder.crank.sine() / cylinders.connecting_rod;
        let guide_force = rod_force.abs() * obliquity / (1.0 - obliquity * obliquity).sqrt();
        let sliding = RING_FRICTION + GLAND_FRICTION * steam_force.abs() + SLIDE_FRICTION * guide_force.abs();
        // the work of the steam on the piston
        rates.energy[front] -= front_pressure * self.front_area * cylinder.piston_rate * stepping.omega;
        rates.energy[back] += back_pressure * self.back_area * cylinder.piston_rate * stepping.omega;
        (
            rod_force * cylinder.piston_rate,
            sliding * cylinder.piston_rate.abs() + JOURNAL_FRICTION * rod_force.abs() + VALVE_GEAR_DRIVE,
        )
    }

    /// The exhaust steam out of the blast pipe into the smokebox.
    fn blast(&self, stepping: &Stepping, smokebox_pressure: f64, rates: &mut Rates, tally: &mut Tally) {
        let exhaust = &self.state.exhaust;
        let steam = &exhaust.steam;
        let free = orifice_flow(
            Orifice {
                area: self.parameters.draught.nozzle_area,
                discharge: NOZZLE_DISCHARGE,
            },
            exhaust.upstream(),
            smokebox_pressure,
        );
        let exponent = isentropic_exponent(steam.dryness);
        let critical = (2.0 / (exponent + 1.0)).to_power(exponent / (exponent - 1.0));
        let ratio = if steam.pressure > smokebox_pressure {
            (smokebox_pressure / steam.pressure).max(critical)
        } else {
            1.0
        };
        let velocity = (2.0 * exponent / (exponent - 1.0)
            * steam.pressure
            * exhaust.specific_volume
            * (1.0 - ratio.to_power((exponent - 1.0) / exponent)))
        .max(0.0)
        .sqrt();
        let flow = free.min(OUTFLOW_SHARE * exhaust.mass / stepping.step);
        rates.exhaust_mass -= flow;
        rates.exhaust_energy -= flow * steam.enthalpy;
        tally.nozzle += flow * stepping.step;
        tally.momentum += flow * velocity * stepping.step;
        tally.nozzle_enthalpy += flow * steam.enthalpy * stepping.step;
    }

    /// Explicit Euler, the substep being short.
    fn integrate(&mut self, stepping: &Stepping, rates: &Rates) {
        const LEAST_MASS: f64 = 1.0e-6;
        let state = &mut self.state;
        state.chest.mass += rates.chest_mass * stepping.step;
        state.chest.energy += rates.chest_energy * stepping.step;
        state.exhaust.mass += rates.exhaust_mass * stepping.step;
        state.exhaust.energy += rates.exhaust_energy * stepping.step;
        state.crank += stepping.omega * stepping.step;
        let volumes = self.volumes();
        for (index, chamber) in self.state.chambers.iter_mut().enumerate() {
            chamber.volume = volumes[index];
            chamber.mass = (chamber.mass + rates.mass[index] * stepping.step).max(LEAST_MASS);
            chamber.energy += rates.energy[index] * stepping.step;
            chamber.update(&self.tables);
        }
        self.state.chest.update(&self.tables);
        self.state.exhaust.update(&self.tables);
    }

    fn substep(&mut self, stepping: &Stepping, input: &EngineInput, elapsed: f64, tally: &mut Tally) {
        let mut rates = Rates::default();
        self.admit(stepping, input, &mut rates, tally);
        let mut gas = 0.0;
        let mut friction = 0.0;
        for side in 0..2 {
            let crank = self.state.crank - side as f64 * self.crank_offset;
            let position = self
                .gear
                .follow(&mut self.state.gear_solutions[side], crank, stepping.weighshaft);
            self.state.gears[side] = position;
            let moment = CylinderMoment {
                cylinder: side,
                crank,
                piston: self.gear.piston(crank),
                piston_rate: self.gear.piston_rate(crank),
                ports: self.gear.openings(position.valve),
            };
            self.listen(2 * side, moment.ports.front_exhaust, elapsed, tally);
            self.listen(2 * side + 1, moment.ports.back_exhaust, elapsed, tally);
            let part = self.cylinder(stepping, &moment, &mut rates, tally);
            gas += part.0;
            friction += part.1;
        }
        self.blast(stepping, input.smokebox_pressure, &mut rates, tally);
        self.integrate(stepping, &rates);
        // the friction of the mechanism works against the turning; standing, it is left out
        let turning = stepping.omega.abs() > STANDSTILL;
        let direction = if stepping.omega >= 0.0 { 1.0 } else { -1.0 };
        let torque = if turning { gas - direction * friction } else { gas };
        tally.torque += torque * stepping.step;
        tally.friction += friction * stepping.step;
    }

    /// Advances the engine by the time step at the given angular velocity of the driving wheels (+ forwards), in substeps
    /// of half a degree of the crank and 0.3 ms at most.
    ///
    /// A second of the step at most is taken, and the wheels no faster than any locomotive turns them, so the work of a
    /// call is bounded whatever it is given; with a step that isn't a positive number, or a velocity that isn't a number,
    /// the engine stays as it is and gives no force.
    pub fn step(&mut self, dt: f64, omega: f64, input: &EngineInput) -> EngineOutput {
        const CRANK_STRIDE: f64 = 0.5 * PI / 180.0;
        const TIME_STRIDE: f64 = 3.0e-4;
        const SLOWEST: f64 = 2.0; // rad/s, for the depth the heat gets into the walls
        const FASTEST: f64 = 150.0; // rad/s, some 500 km/h on the wheels of the Pt31: no locomotive turns them faster
        let weighshaft = weighshaft_angle(&self.parameters.valve_gear, self.mid_gear, input.reverser);
        // no time to take, or no velocity to turn the wheels at: the engine as it is, giving no force. Dividing by such a
        // step would leave no number in the state for good
        let time = usable_step(dt);
        if time <= 0.0 || !omega.is_finite() {
            return self.report(&Tally::default(), 1.0, weighshaft);
        }
        let omega = omega.clamp(-FASTEST, FASTEST);
        let substeps = ((omega.abs() * time / CRANK_STRIDE).max(time / TIME_STRIDE).ceil() as u32).max(1);
        let cylinders = &self.parameters.cylinders;
        let plan = Stepping {
            step: time / f64::from(substeps),
            omega,
            weighshaft,
            regulator_area: self.regulator_area(input.regulator),
            cocks_area: if input.cylinder_cocks {
                FRAC_PI_4 * cylinders.drain_cock * cylinders.drain_cock
            } else {
                0.0
            },
            penetration: (2.0 * WALL_DIFFUSIVITY / omega.abs().max(SLOWEST)).sqrt(),
            piston_speed: 2.0 * cylinders.stroke * omega.abs() / TAU,
        };
        let mut sums = Tally::default();
        for index in 0..substeps {
            self.substep(&plan, input, f64::from(index) * plan.step, &mut sums);
        }
        self.state.crank = (self.state.crank % TAU + TAU) % TAU;
        self.report(&sums, time, weighshaft)
    }

    /// The figures of a step: what it added up over the time it took, and the state it left.
    fn report(&self, sums: &Tally, time: f64, weighshaft: f64) -> EngineOutput {
        let state = &self.state;
        let torque = sums.torque / time;
        EngineOutput {
            torque,
            friction_torque: sums.friction / time,
            rim_force: torque / (self.parameters.wheel_diameter / 2.0),
            indicated_power: sums.work / time,
            regulator_flow: sums.regulator / time,
            cylinder_flow: sums.cylinders / time,
            nozzle_flow: sums.nozzle / time,
            nozzle_velocity: if sums.nozzle > 1.0e-9 * time {
                sums.momentum / sums.nozzle
            } else {
                0.0
            },
            nozzle_enthalpy_flow: sums.nozzle_enthalpy / time,
            cocks_flow: sums.cocks / time,
            snifting_flow: sums.snifting / time,
            superheater_heat: sums.superheater_heat / time,
            wall_heat: sums.wall_heat / time,
            chest_pressure: state.chest.steam.pressure,
            chest_temperature: state.chest.steam.temperature,
            exhaust_pressure: state.exhaust.steam.pressure,
            exhaust_temperature: state.exhaust.steam.temperature,
            exhaust_dryness: state.exhaust.steam.dryness,
            exhaust_volume: state.exhaust.specific_volume,
            chamber_pressures: state.chambers.map(|chamber| chamber.steam.pressure),
            crank: state.crank,
            weighshaft,
            gears: state.gears,
            beats: sums.beats,
        }
    }
}
