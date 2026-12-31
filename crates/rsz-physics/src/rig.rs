// SPDX-License-Identifier: MPL-2.0
//! A straight line with vehicles on it, for tests and experiments without a world.
//!
//! It does what the caller of a [`Fleet`] does in the game: gives every vehicle the track under it, the voltage of the wire
//! and its neighbours before a frame, and moves it after. The whole line has one track, one weather, one wire.
//!
//! ```
//! use rsz_physics::rig::Rig;
//! use rsz_vehicle_def::fiz::Couplings;
//!
//! let mut rig = Rig::new();
//! let (first, second) = (rig.wagon("first"), rig.wagon("second"));
//! rig.fleet.join_line(&[first, second], Couplings::COUPLER);
//! rig.push(10.0);
//! rig.run(5.0);
//! assert!(rig.position(first) > 49.0);
//! ```

use std::sync::Arc;

use glam::DVec3;
use rsz_core::{ByEnd, End, PHYSICS_DT, VehicleId};
use rsz_vehicle_def::fiz::{CouplerKind, Couplings, FizDef};

use crate::couplers::coupling::{Joining, distance_between};
use crate::definition::{DefinitionError, VehicleDefinition};
use crate::fleet::{Fleet, FrameTime, Movement};
use crate::input::{Neighbour, TrackShape, TrackSurface, VehicleInput, Weather};
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::vehicle::{Placement, Vehicle};

/// How a vehicle stands on the line.
#[derive(Clone, Copy, Debug)]
struct Place {
    vehicle: VehicleId,
    /// Of the middle of the vehicle \[m\], growing forwards.
    position: f64,
    /// Its front looks backwards.
    turned: bool,
}

impl Place {
    /// The end which looks forwards or backwards along the line.
    fn end(&self, forwards: bool) -> End {
        if forwards == self.turned {
            End::Rear
        } else {
            End::Front
        }
    }

    fn heading(&self) -> f64 {
        if self.turned { -1.0 } else { 1.0 }
    }
}

/// Vehicles on a straight line, one behind another.
#[derive(Clone, Debug)]
pub struct Rig {
    /// The vehicles.
    pub fleet: Fleet,
    /// The geometry of the track, for a vehicle which faces forwards. The curve is only felt, not seen.
    pub shape: TrackShape,
    /// The track. Its category is that of each vehicle.
    pub track: TrackSurface,
    /// The weather, with the wind along the line.
    pub weather: Weather,
    /// The pressure of the air \[hPa\], where the weather tells one.
    pub air_pressure: Option<f64>,
    /// The voltage of the wire \[V\].
    pub voltage: f64,
    /// The first of them is the one furthest ahead.
    places: Vec<Place>,
}

impl Default for Rig {
    fn default() -> Self {
        Self::new()
    }
}

impl Rig {
    /// An empty line with the settings of the original.
    pub fn new() -> Self {
        Self::with(Settings::default(), 1)
    }

    /// An empty line.
    pub fn with(settings: Settings, seed: u64) -> Self {
        Self {
            fleet: Fleet::new(settings, seed),
            shape: TrackShape::default(),
            track: TrackSurface::default(),
            weather: Weather::default(),
            air_pressure: None,
            voltage: 0.0,
            places: Vec::new(),
        }
    }

    /// Puts a vehicle down behind the last one, so many metres from it.
    pub fn add(
        &mut self,
        name: &str,
        definition: Arc<VehicleDefinition>,
        placement: &Placement,
        gap: f64,
        turned: bool,
    ) -> VehicleId {
        let position = self.places.last().map_or(0.0, |last| {
            let ahead = self
                .fleet
                .vehicle(last.vehicle)
                .map_or(0.0, |vehicle| vehicle.definition().length());
            last.position - 0.5 * (ahead + definition.length()) - gap
        });
        let placement = Placement {
            position: world(position),
            ..placement.clone()
        };
        let vehicle = self.fleet.add(name, definition, &placement);
        self.places.push(Place {
            vehicle,
            position,
            turned,
        });
        vehicle
    }

    /// Puts [`wagon`] down against the last vehicle, with its brakes released.
    pub fn wagon(&mut self, name: &str) -> VehicleId {
        self.add_with(name, |_| {})
    }

    /// Puts [`wagon`] down with changes to its definition.
    ///
    /// # Panics
    ///
    /// With changes the definition can't have.
    pub fn add_with(&mut self, name: &str, change: impl FnOnce(&mut FizDef)) -> VehicleId {
        let mut fiz = wagon();
        change(&mut fiz);
        let definition = match VehicleDefinition::new(name, fiz) {
            Ok(definition) => definition,
            Err(error) => panic!("{error}"),
        };
        self.add(
            name,
            definition,
            &Placement {
                ready: true,
                ..Placement::default()
            },
            0.0,
            false,
        )
    }

    /// Joins all vehicles which stand next to each other. Returns how many pairs were joined.
    pub fn join_all(&mut self, couplings: Couplings) -> usize {
        (1..self.places.len())
            .filter(|behind| self.join_at(*behind, couplings))
            .count()
    }

    /// Joins the last vehicle with the one before it.
    pub fn join_last(&mut self, couplings: Couplings) -> bool {
        self.join_at(self.places.len().saturating_sub(1), couplings)
    }

    /// Joins the vehicle at a place of the line with the one ahead of it.
    fn join_at(&mut self, behind: usize, couplings: Couplings) -> bool {
        let ahead = behind.checked_sub(1).and_then(|ahead| self.places.get(ahead));
        let (Some(ahead), Some(behind)) = (ahead, self.places.get(behind)) else {
            return false;
        };
        let joining = Joining {
            end: ahead.end(false),
            other: behind.vehicle,
            other_end: behind.end(true),
            couplings,
            enforce: true,
            audible: false,
        };
        self.fleet.join(ahead.vehicle, &joining)
    }

    /// Gives all vehicles a speed forwards \[m/s\].
    pub fn push(&mut self, speed: f64) {
        for place in self.places.clone() {
            let velocity = speed * place.heading();
            self.vehicle_mut(place.vehicle).state.body.velocity = velocity;
        }
    }

    /// A vehicle, to change it at will.
    ///
    /// # Panics
    ///
    /// Without such a vehicle.
    pub fn vehicle_mut(&mut self, id: VehicleId) -> &mut Vehicle {
        self.fleet
            .vehicle_mut(id)
            .unwrap_or_else(|| panic!("no vehicle {id:?}"))
    }

    /// The state of a vehicle.
    ///
    /// # Panics
    ///
    /// Without such a vehicle.
    pub fn state(&self, id: VehicleId) -> &VehicleState {
        self.fleet
            .vehicle(id)
            .map_or_else(|| panic!("no vehicle {id:?}"), |vehicle| &vehicle.state)
    }

    /// Where the middle of a vehicle is \[m\], growing forwards. The first one starts at 0.
    pub fn position(&self, id: VehicleId) -> f64 {
        self.places
            .iter()
            .find(|place| place.vehicle == id)
            .map_or(f64::NAN, |place| place.position)
    }

    /// Goes on for a time \[s\], in frames of one step.
    pub fn run(&mut self, seconds: f64) {
        let frames = (seconds / PHYSICS_DT).round() as u64;
        for _ in 0..frames {
            self.step(FrameTime::of_steps(1));
        }
    }

    /// One frame.
    pub fn step(&mut self, frame: FrameTime) {
        self.look_around();
        let moves = self.fleet.step(frame);
        self.carry(&moves);
    }

    /// One frame in the order of tools/cpp-reference, for comparisons with it: that of the original without
    /// `physics.parallelupdate` ([`Fleet::finish_frame_in_turn`]), with the voltage of the wire taken after the short steps. The
    /// game, and [`Rig::step`], look at the wire before them.
    pub fn step_in_turn(&mut self, frame: FrameTime) {
        self.look_around();
        for id in self.fleet.ids() {
            let vehicle = self.vehicle_mut(id);
            vehicle.input.pantograph_voltage = vehicle.state.electrics.pantograph_circuit.voltage;
        }
        self.fleet.begin_frame();
        self.fleet.run_steps(frame);
        let volts = self.voltage;
        for id in self.fleet.ids() {
            let state = &mut self.vehicle_mut(id).state;
            if !state.body.awake {
                continue;
            }
            let electrics = &mut state.electrics;
            electrics.pantograph_circuit.voltage = ByEnd(
                electrics
                    .pantographs
                    .0
                    .each_ref()
                    .map(|one| if one.active { volts } else { 0.0 }),
            );
        }
        let moves = self.fleet.finish_frame_in_turn(frame);
        self.carry(&moves);
    }

    /// Gives every vehicle what the world gives it before a frame.
    pub fn look_around(&mut self) {
        for (at, place) in self.places.iter().enumerate() {
            let Some(vehicle) = self.fleet.vehicle(place.vehicle) else {
                continue;
            };
            let ahead = at.checked_sub(1).and_then(|before| self.places.get(before));
            let behind = self.places.get(at + 1);
            let mut neighbours = ByEnd::default();
            neighbours[place.end(true)] =
                ahead.and_then(|other| self.seen(vehicle, place.end(true), other, false));
            neighbours[place.end(false)] =
                behind.and_then(|other| self.seen(vehicle, place.end(false), other, true));
            let input = self.input_of(vehicle, place);
            self.fleet.set_input(place.vehicle, input);
            self.fleet.set_neighbours(place.vehicle, neighbours);
        }
    }

    /// Moves the vehicles as far as they went.
    pub fn carry(&mut self, moves: &[Movement]) {
        for movement in moves {
            if let Some(place) = self
                .places
                .iter_mut()
                .find(|place| place.vehicle == movement.vehicle)
            {
                place.position += place.heading() * movement.distance;
            }
        }
    }

    fn input_of(&self, vehicle: &Vehicle, place: &Place) -> VehicleInput {
        let heading = place.heading();
        let raised = |end| {
            if vehicle.state.electrics.pantographs[end].active {
                self.voltage
            } else {
                0.0
            }
        };
        VehicleInput {
            position: world(place.position),
            shape: TrackShape {
                radius: self.shape.radius * heading,
                slope: self.shape.slope * heading,
                superelevation: self.shape.superelevation * heading,
                ..self.shape
            },
            track: TrackSurface {
                category: u8::try_from(vehicle.definition().category_flag())
                    .unwrap_or(self.track.category)
                    .max(1),
                ..self.track
            },
            pantograph_voltage: ByEnd::new(raised(End::Front), raised(End::Rear)),
            weather: Weather {
                wind_along: self.weather.wind_along * heading,
                wind_across: self.weather.wind_across.abs(),
                ..self.weather
            },
            air_pressure: self.air_pressure,
        }
    }

    /// Another vehicle as the original finds it from an end: the one joined with it, or one near enough to run into.
    fn seen(&self, vehicle: &Vehicle, end: End, other: &Place, forwards: bool) -> Option<Neighbour> {
        let there = self.fleet.vehicle(other.vehicle)?;
        let distance = distance_between(vehicle, there, self.fleet.settings());
        let state = &vehicle.state;
        let far = distance > state.body.velocity.abs().max(10.0) + 40.0;
        if state.couplers[end].coupled.is_none() && far {
            return None;
        }
        Some(Neighbour::along(
            other.vehicle,
            other.end(forwards),
            distance as f32,
        ))
    }
}

/// The place of the line in the world.
fn world(position: f64) -> DVec3 {
    DVec3::new(0.0, 0.0, position)
}

/// The definition of [`wagon`] ready to use.
pub fn wagon_definition(name: &str) -> Result<Arc<VehicleDefinition>, DefinitionError> {
    VehicleDefinition::new(name, wagon())
}

/// A wagon of nobody: 20 t, two bogies, roller bearings, screw couplers, a hand brake, no air brake.
pub fn wagon() -> FizDef {
    let mut fiz = FizDef::default();
    fiz.body.category = rsz_vehicle_def::fiz::Category::Train;
    fiz.body.empty_mass = 20_000.0;
    fiz.body.rotating_mass = 1_200.0;
    fiz.body.length = 14.0;
    fiz.body.width = 2.9;
    fiz.body.height = 4.0;
    fiz.body.drag = 0.8;
    fiz.body.max_speed = 100.0;
    fiz.wheels.diameter = 0.92;
    fiz.wheels.axles = 4;
    fiz.wheels.inertia = 500.0;
    fiz.wheels.bogie_axle_distance = 1.8;
    fiz.wheels.bogie_distance = 8.0;
    fiz.brakes.hand_brake = true;
    fiz.brakes.pipe_section = 0.507; // the narrow pipe a definition has which gives none
    for coupler in &mut fiz.couplers.0 {
        coupler.kind = CouplerKind::Screw;
        coupler.buffer_stiffness = 11.0e6;
        coupler.buffer_travel = 0.105;
        coupler.buffer_force = 1.0e6;
        coupler.draw_stiffness = 11.0e6;
        coupler.draw_travel = 0.08;
        coupler.draw_force = 850.0e3;
        coupler.beta = 0.5;
        coupler.allowed = Couplings::from_number(255);
    }
    fiz
}
