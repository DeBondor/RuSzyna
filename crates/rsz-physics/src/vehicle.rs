// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/setup.cpp, physics/components/body.cpp (Vehicle::Vehicle), vehicle/dynamic/lifecycle.cpp
//! A vehicle: a definition and a state, and how the state begins.

use std::sync::Arc;

use glam::DVec3;
use rsz_brakes::distributors::InitialState;
use rsz_brakes::{BrakeDelays, HandlePosition, OperatingModes};
use rsz_core::{ByEnd, End, Rng, VehicleId};
use rsz_vehicle_def::fiz::{Couplings, HandleKind, LocalBrakeKind, Start};
use serde::{Deserialize, Serialize};

use crate::air::controls::table_pressure;
use crate::air::state::{BrakeState, PipeKind};
use crate::air::{levers, load_setting};
use crate::body::mass;
use crate::cab::plc::{Plc, PlcSlot};
use crate::commands::PendingCommand;
use crate::couplers::state::CouplerState;
use crate::definition::VehicleDefinition;
use crate::event::Outbox;
use crate::fleet::Own;
use crate::input::{Catenary, VehicleInput};
use crate::settings::Settings;
use crate::state::{Detail, VehicleState};
use crate::types::HAND_BRAKE_NOTCHES;
use crate::{
    air, cab, collisions, controllers, diesel, doors, electrics, load, offtrack, road, security, traction,
};

/// Two vehicles of one kind differ in this: drawn once, as they are put down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Individual {
    /// What the delays of the brake (`BrakeDelay1` and the others) are multiplied by, about a sixth less than they say. The
    /// first one isn't used.
    pub brake_delay_factors: [f64; 4],
    /// The pressure of the released brake pipe \[bar\]: of the definition, or about 5 (`PipeHighPressure`).
    pub pipe_high_pressure: f64,
    /// The pressure of the full service brake \[bar\] (`PipeLowPressure`).
    pub pipe_low_pressure: f64,
    /// The ratio of the levers of the brake rigging with the load setting on empty and on loaded (`BrakeCylMult[1]`, `[2]`):
    /// of the definition, unless the scenery puts a wagon down with worn ones.
    pub lever_ratios: [f64; 2],
}

impl Individual {
    fn new(definition: &VehicleDefinition, rng: &mut Rng) -> Self {
        let brakes = &definition.fiz.brakes;
        // both are drawn whether the definition gives the pressure or not
        let first = rng.range(0.0, 10.0);
        let drawn = 5.0 + 0.001 * (rng.range(0.0, 10.0) - first);
        let mut factor = || (2.5 + rng.range(0.0, 0.2)) / 3.0;
        Self {
            brake_delay_factors: [1.0, factor(), factor(), factor()],
            pipe_high_pressure: if brakes.pipe_pressure_given {
                brakes.pipe_high_pressure
            } else {
                drawn
            },
            pipe_low_pressure: brakes.pipe_low_pressure,
            lever_ratios: [brakes.cylinders.lever_ratio[1], brakes.cylinders.lever_ratio[2]],
        }
    }

    /// A delay of the brake of this vehicle \[s\], 1 to 3 (`BrakeDelay[]`).
    pub fn brake_delay(&self, definition: &VehicleDefinition, index: usize) -> f64 {
        let delay = definition
            .fiz
            .brakes
            .delays
            .get(index)
            .copied()
            .unwrap_or_default();
        delay * self.brake_delay_factors.get(index).copied().unwrap_or(1.0)
    }

    /// The difference between the released pipe and the full service brake \[bar\] (`pipePressureRange`).
    pub fn pipe_pressure_range(&self) -> f64 {
        self.pipe_high_pressure - self.pipe_low_pressure
    }
}

/// How a vehicle is put down.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// The middle of it in the world \[m\], y up.
    pub position: DVec3,
    /// Its speed towards its front \[m/s\].
    pub velocity: f64,
    /// Where the crew is: 1 the front cab, -1 the rear one, 0 nowhere.
    pub cab: i32,
    /// Ready to depart, with its brakes released and its pipes full; otherwise braked. The original does that for one which
    /// has a speed.
    pub ready: bool,
    /// What it carries, one of the kinds the definition accepts; empty for nothing.
    pub load: String,
    /// How much of it, in tonnes or pieces.
    pub amount: f32,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            position: DVec3::ZERO,
            velocity: 0.0,
            cab: 0,
            ready: false,
            load: String::new(),
            amount: 0.0,
        }
    }
}

/// A vehicle.
#[derive(Clone, Debug, PartialEq)]
pub struct Vehicle {
    id: VehicleId,
    name: String,
    definition: Arc<VehicleDefinition>,
    /// Everything that changes.
    pub state: VehicleState,
    /// What the world gave it last. It isn't a part of the state: it comes anew before every frame.
    pub(crate) input: VehicleInput,
    /// The overhead line as its pantographs give it in this frame. Likewise.
    pub(crate) supply: Catenary,
    /// It has its movement of the last step of the frame still to do.
    pub(crate) prepared: bool,
    /// The program of its controller, which few have. It isn't a part of the state: a snapshot doesn't have it.
    plc: PlcSlot,
}

impl Vehicle {
    /// A vehicle standing alone (`CheckLocomotiveParameters`). The name decides the dice it throws and the scatter of its
    /// couplers, so two vehicles need two names, as in a scenery.
    pub fn new(
        id: VehicleId,
        name: impl Into<String>,
        definition: Arc<VehicleDefinition>,
        placement: &Placement,
        settings: &Settings,
        seed: u64,
    ) -> Self {
        let name = name.into();
        let mut rng = Rng::named(seed, &name);
        let individual = Individual::new(&definition, &mut rng);
        let state = put_down(&name, &definition, placement, settings, individual, rng);
        Self {
            id,
            name,
            definition,
            state,
            input: VehicleInput {
                position: placement.position,
                ..VehicleInput::default()
            },
            supply: Catenary::default(),
            prepared: false,
            plc: PlcSlot::default(),
        }
    }

    /// Puts the vehicle down anew as a given individual of its kind: a wagon with worn levers, or the one another program drew
    /// other numbers for. What it was joined with is forgotten here, but not there: this is for a vehicle just put down.
    pub fn renew(&mut self, individual: Individual, placement: &Placement, settings: &Settings) {
        let rng = self.state.rng.clone();
        self.state = put_down(&self.name, &self.definition, placement, settings, individual, rng);
        self.input = VehicleInput {
            position: placement.position,
            ..VehicleInput::default()
        };
    }

    /// The id it has in its [`crate::Fleet`].
    pub fn id(&self) -> VehicleId {
        self.id
    }

    /// Its name in the scenery.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The definition it shares with the others of its kind.
    pub fn definition(&self) -> &Arc<VehicleDefinition> {
        &self.definition
    }

    /// The air let out of the distributor and out of the pipes, as a scenery puts down a wagon which stood for long
    /// (`E` of its brake settings); with `reservoirs` that of the main reservoir and of the pantographs too (`Q`).
    pub fn drain(&mut self, reservoirs: bool) {
        self.state.air.brakes.distributor.empty();
        for pipe in [PipeKind::Brake, PipeKind::Main] {
            let pipe = self.state.air.pipe_mut(pipe);
            pipe.reservoir.fill(0.0);
            if reservoirs {
                pipe.pressure = 0.0;
            }
        }
        if reservoirs {
            let pantographs = &mut self.state.electrics.pantograph_air;
            pantographs.volume = 0.1;
            pantographs.pressure = 0.0;
            self.state.air.supply.compressed_volume = 0.0;
        }
    }

    /// Gives the vehicle a program to run in every step, or takes it away.
    pub fn set_plc(&mut self, plc: Option<Box<dyn Plc>>) {
        self.plc = PlcSlot(plc);
    }

    /// Whether it runs a program.
    pub fn has_plc(&self) -> bool {
        self.plc.0.is_some()
    }

    /// One cycle of its program.
    pub(crate) fn run_plc(&mut self, settings: &Settings, dt: f64) {
        if let Some(plc) = &mut self.plc.0 {
            let own = Own {
                definition: &self.definition,
                state: &mut self.state,
                settings,
            };
            plc.update(own, dt);
        }
    }

    /// The definition and the state at once.
    pub fn parts(&mut self) -> (&VehicleDefinition, &mut VehicleState) {
        (&self.definition, &mut self.state)
    }
}

/// The state of a vehicle put down (`CheckLocomotiveParameters`).
fn put_down(
    name: &str,
    definition: &VehicleDefinition,
    placement: &Placement,
    settings: &Settings,
    individual: Individual,
    rng: Rng,
) -> VehicleState {
    let mut state = VehicleState {
        individual,
        detail: Detail::Full,
        attended: false,
        driver: None,
        body: crate::body::initial(definition, placement, settings),
        couplers: ByEnd::new(
            coupler(definition, name, End::Front),
            coupler(definition, name, End::Rear),
        ),
        neighbours: ByEnd::default(),
        track_ends: ByEnd::default(),
        derailment: collisions::initial(),
        controllers: controllers::initial(definition),
        traction: traction::initial(definition),
        electrics: electrics::initial(definition),
        diesel: diesel::initial(definition, settings),
        air: air::initial(definition),
        doors: doors::initial(definition),
        cab: cab::initial(definition, placement),
        security: security::initial(definition),
        load: load::initial(definition),
        road: road::initial(definition),
        off_track: offtrack::initial(),
        pending_command: PendingCommand::default(),
        outbox: Outbox::default(),
        rng,
    };
    load::fill(definition, &mut state, &placement.load, placement.amount);
    mass::compute_mass(definition, &mut state, settings);
    prepare_air(definition, &mut state, placement);
    mass::compute_constants(definition, &mut state, None);
    load_setting::by_load(definition, &mut state);
    prepare_distributor(definition, &mut state);
    place_handle(definition, &mut state.air.brakes);
    // the driver of the original lets the independent brake go as the vehicle is put down
    state.air.brakes.levers.independent = 0.0;
    state
}

/// The handle of the driver's valve comes to where it was put, within its positions, as the original ends putting a vehicle down
/// (`BrakeLevelSet`).
fn place_handle(definition: &VehicleDefinition, brakes: &mut BrakeState) {
    let wanted = f64::from(brakes.levers.handle);
    if brakes.levers.handle_smooth == wanted {
        return;
    }
    let limits = [HandlePosition::Min, HandlePosition::Max].map(|limit| brakes.handle.position(limit));
    let placed = if wanted < limits[0] {
        limits[0]
    } else {
        wanted.min(limits[1])
    };
    let levers = &mut brakes.levers;
    levers.handle_smooth = placed;
    levers.handle_real = placed;
    levers.handle = placed.floor() as i32;
    levers.table_pressure = table_pressure(definition, levers.handle);
}

fn coupler(definition: &VehicleDefinition, name: &str, end: End) -> CouplerState {
    CouplerState {
        parameters: definition.couplers[end].parameters(name, end),
        automatic_allowed: true,
        ..CouplerState::default()
    }
}

/// The pressure of the main reservoir pipe at the start \[bar\]: of the main reservoir, or `from_hose` fed through a hose, or
/// none (`InitialScndPipePress`).
fn initial_main_pipe_pressure(definition: &VehicleDefinition, state: &VehicleState, from_hose: f64) -> f64 {
    let volume = definition.fiz.air.main_reservoir_volume;
    if volume > 0.0 {
        return state.air.supply.compressed_volume / volume;
    }
    let couplers = &definition.fiz.couplers;
    let fed = [End::Front, End::Rear]
        .into_iter()
        .any(|end| couplers[end].allowed.has(Couplings::MAIN_HOSE));
    if fed { from_hose } else { 0.0 }
}

/// The air, the brakes and the battery of a vehicle ready to depart (`SetReadyToDepart`) or braked (`SetBraked`).
fn prepare_air(definition: &VehicleDefinition, state: &mut VehicleState, placement: &Placement) {
    let ready = placement.ready;
    let fiz = &definition.fiz;
    let volume = fiz.air.main_reservoir_volume;
    let loaded = fiz.brakes.max_cylinder_pressure.loaded;
    let high = state.individual.pipe_high_pressure;
    let low = state.individual.pipe_low_pressure;
    state.air.brakes.control_reservoir_pressure = high;
    let (filled, from_hose, pipe) = if ready {
        (volume * fiz.air.compressor.min_pressure * 9.8 / 10.0, 5.0, high)
    } else {
        (volume * fiz.air.compressor.min_pressure * 0.55, 5.1, low)
    };
    state.air.supply.compressed_volume = filled;
    let main_pipe = initial_main_pipe_pressure(definition, state, from_hose);
    let handle_position =
        |state: &VehicleState, position| state.air.brakes.handle.position(position).floor() as i32;
    if ready {
        // no cab is active yet: the one the crew was put into decides, as in `TDynamicObject::Init`
        let position = if placement.cab == 0 {
            HandlePosition::CutOff
        } else {
            HandlePosition::Running
        };
        state.air.brakes.levers.handle = handle_position(state, position);
        // the reverser is set apart; the line breaker and the pantographs are left up to the driver
        state.controllers.direction = 0;
        state.controllers.direction_absolute = 0;
        state.electrics.low_voltage.battery_on = fiz.control.starts.battery != Start::Disabled;
    } else {
        let brakes = &mut state.air.brakes;
        brakes.reservoir_air = fiz.brakes.valve_volume * loaded;
        brakes.pipe_cylinder_pressure = loaded * 0.5;
        brakes.cylinder_pressure = loaded * 0.5;
        state.air.brakes.levers.handle = handle_position(state, HandlePosition::CutOff);
        if fiz.brakes.local == LocalBrakeKind::Manual || fiz.brakes.hand_brake {
            levers::turn_hand_brake(state, HAND_BRAKE_NOTCHES);
        }
        if fiz.brakes.spring.max_force > 0.0 {
            state.air.brakes.spring.activate = true;
        }
    }
    let air = &mut state.air;
    // of the unit, so that a car without a main reservoir has it too
    let least = fiz.air.compressor.min_pressure;
    let springs = if least > 0.0 {
        least * if ready { 9.8 / 10.0 } else { 0.55 }
    } else {
        main_pipe
    };
    air.suspension_air = fiz.air.suspension.volume * springs;
    air.main_pipe.pressure = main_pipe;
    air.brake_pipe.pressure = pipe;
    let brakes = &mut air.brakes;
    brakes.pipe_limiter_pressure = pipe;
    brakes.stabiliser_speed = 0.0;
    brakes.levers.handle_real = f64::from(brakes.levers.handle);
    brakes.levers.independent = if fiz.brakes.independent_handle == HandleKind::Knorr {
        0.5
    } else {
        0.0
    };
    for train_pipe in [&mut air.brake_pipe, &mut air.main_pipe] {
        train_pipe.reservoir.fill(train_pipe.pressure);
        train_pipe.reservoir.act();
    }
    brakes.equivalent_pipe_pressure = pipe;
    brakes.handle.init(pipe);
}

/// The setting of the brake and the distributor filled for it. The last part of `CheckLocomotiveParameters`.
fn prepare_distributor(definition: &VehicleDefinition, state: &mut VehicleState) {
    let available = definition.brakes.available_delays;
    let goods = available.contains(BrakeDelays::G);
    let rapid = available.contains(BrakeDelays::R);
    let brakes = &mut state.air.brakes;
    brakes.delay_setting = match (goods, rapid) {
        (true, false) => BrakeDelays::G,
        (false, true) => BrakeDelays::R,
        _ => BrakeDelays::P,
    };
    // the test mode isn't a default: it is used in specific situations only
    brakes.operating_mode = OperatingModes::PN;
    brakes.distributor.init(&InitialState {
        pipe: state.air.brake_pipe.pressure,
        pipe_high: state.individual.pipe_high_pressure,
        pipe_low: state.individual.pipe_low_pressure,
        cylinder: brakes.cylinder_pressure,
        delay: brakes.delay_setting,
    });
}
