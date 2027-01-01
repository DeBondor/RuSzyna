// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/DynObj.h (TDynamicObject), vehicle/dynamic/visual.cpp, vehicle/dynamic/lights.cpp, vehicle/dynamic/consist.cpp, vehicle/dynamic/doors.cpp, world/Event.cpp (whois_event)
//! What the rest of the simulator asks of the vehicles: the events, the drivers, the cab, the renderer, the sounds, the people who
//! walk in them, the map.

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, Pose, TrackId, VehicleId};
use rsz_model::Motion;
use rsz_physics::cab::state::Odometer;
use rsz_physics::offtrack::contact::BUFFER_HEIGHT;
use rsz_physics::types::Side;
use rsz_physics::{VehicleDefinition, VehicleState};
use rsz_vehicle_def::fiz::Couplings;

use super::{VehicleWorld, WorldState, WorldVehicle};
use crate::animation::Part;
use crate::animation::doors::openness;
use crate::animation::look::{Shown, View};
use crate::destination::Showing;
use crate::driver_figure;
use crate::load;
use crate::odometer::{self, Day, Store};
use crate::smoke::{self, Exhaust, SpawnRate};
use crate::snow_wake::Wake;
use crate::steam::{self, Glow};

/// What an event asks of a vehicle.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts<'w> {
    /// Its name.
    pub name: &'w str,
    /// The name of its type.
    pub type_name: &'w str,
    /// What it carries, empty for nothing.
    pub load: &'w str,
    /// How much of it.
    pub load_amount: f32,
    /// How much of it there can be.
    pub load_limit: f32,
    /// Where it goes, empty if its board says nothing.
    pub destination: &'w str,
    /// It stands the way its train goes.
    pub along: bool,
    /// Of its motors \[kW\], 0 of a wagon.
    pub power: f64,
}

/// Where a vehicle is and how it moves, all in the world: for the people in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyMotion {
    /// Its middle at the height of the rails, and which way it is turned.
    pub pose: Pose,
    /// Of its middle \[m/s\].
    pub velocity: DVec3,
    /// \[rad/s\], around the axis it points along.
    pub angular_velocity: DVec3,
    /// Of its middle, with what a curve adds \[m/s2\].
    pub acceleration: DVec3,
}

/// The doors of a side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DoorsOpen {
    /// How far, from 0 shut to 1 open.
    pub openness: f64,
    /// How far their steps are out, from 0 to 1.
    pub step: f64,
    /// Somebody may open them, and nothing locks them.
    pub permitted: bool,
}

/// A whole train.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrainMeasures {
    /// How many vehicles it has.
    pub vehicles: usize,
    /// Over its buffers \[m\].
    pub length: f64,
    /// With what it carries \[kg\].
    pub mass: f64,
    /// Of all its motors \[kW\].
    pub power: f64,
    /// The least one of its vehicles \[km/h\].
    pub max_speed: f64,
}

impl WorldState {
    /// Somebody leads the train of the vehicle.
    pub fn is_driven(&self) -> bool {
        match &self.replica {
            Some(replica) => replica.driven,
            None => self.owner.is_some() || self.crew.is_some(),
        }
    }
}

impl VehicleWorld {
    /// A vehicle with its physics.
    fn both(&self, id: VehicleId) -> Option<(&WorldVehicle, &VehicleDefinition, &VehicleState)> {
        let body = self.fleet.vehicle(id)?;
        Some((self.vehicle(id)?, body.definition(), &body.state))
    }

    /// The vehicles on a track, in the order they came onto it.
    pub fn on_tracks(&self) -> impl Iterator<Item = (VehicleId, TrackId)> + '_ {
        self.vehicles()
            .filter_map(|vehicle| Some((vehicle.id, vehicle.track()?)))
    }

    /// Whether there is a driver in the vehicle, a player or not, leading the train or not.
    pub fn has_driver(&self, id: VehicleId) -> bool {
        self.vehicle(id)
            .is_some_and(|vehicle| vehicle.state.crew.is_some())
    }

    /// The vehicle of the driver who leads the train of a vehicle: the vehicle itself, if its own driver does.
    pub fn driver_in_charge(&self, id: VehicleId) -> Option<VehicleId> {
        let state = &self.vehicle(id)?.state;
        if state.crew.as_ref().is_some_and(|crew| crew.primary) {
            return Some(id);
        }
        state.owner.filter(|owner| self.has_driver(*owner))
    }

    /// Whether two vehicles are coupled into one train.
    pub fn same_train(&self, one: VehicleId, other: VehicleId) -> bool {
        self.are_connected(one, other, Couplings::COUPLER)
    }

    /// What the event `whois` asks of a vehicle.
    pub fn facts(&self, id: VehicleId) -> Option<Facts<'_>> {
        let (vehicle, definition, state) = self.both(id)?;
        Some(Facts {
            name: vehicle.name(),
            type_name: &vehicle.stock.type_name,
            load: state.load.kind.as_ref().map_or("", |kind| kind.name.as_str()),
            load_amount: state.load.amount,
            load_limit: state.load.capacity,
            destination: &vehicle.state.destination.station,
            along: vehicle.state.along,
            power: definition.power(),
        })
    }

    /// The measures of the train of a vehicle.
    pub fn train_measures(&self, id: VehicleId) -> TrainMeasures {
        let train = super::trains::coupled(&self.fleet, id);
        let mut sum = TrainMeasures {
            max_speed: f64::INFINITY,
            ..TrainMeasures::default()
        };
        for body in train.into_iter().filter_map(|id| self.fleet.vehicle(id)) {
            let definition = body.definition();
            sum.vehicles += 1;
            sum.length += definition.length();
            sum.mass += body.state.body.mass.total - definition.fiz.body.rotating_mass;
            sum.power += definition.power().max(0.0);
            sum.max_speed = sum.max_speed.min(definition.fiz.body.max_speed);
        }
        if sum.vehicles == 0 {
            TrainMeasures::default()
        } else {
            sum
        }
    }

    /// Where a vehicle is and how it moves.
    pub fn motion(&self, id: VehicleId) -> Option<BodyMotion> {
        let (vehicle, _, state) = self.both(id)?;
        let frame = &vehicle.state.frame;
        let speed = state.body.velocity;
        let (forwards, turning) = if state.off_track.active {
            (state.off_track.heading, state.off_track.yaw_rate)
        } else {
            let radius = vehicle.state.input.shape.radius;
            (frame.front, if radius == 0.0 { 0.0 } else { speed / radius })
        };
        let velocity = forwards * speed;
        let angular_velocity = DVec3::Y * turning;
        Some(BodyMotion {
            pose: frame.pose(),
            velocity,
            angular_velocity,
            acceleration: forwards * state.body.smooth_acceleration + angular_velocity.cross(velocity),
        })
    }

    /// How far the doors of a side are open.
    pub fn doors(&self, id: VehicleId, side: Side) -> DoorsOpen {
        let Some((_, definition, state)) = self.both(id) else {
            return DoorsOpen::default();
        };
        let doors = &definition.fiz.doors;
        let door = &state.doors.sides[side];
        DoorsOpen {
            openness: openness(door.position, doors.range, door.open),
            step: f64::from(door.step_position.clamp(0.0, 1.0)),
            permitted: (!doors.permit_needed || door.open_permit) && !state.doors.locked,
        }
    }

    /// How every moving part of a vehicle stands, on top of its place in the model: by name, for a renderer. [`Part::door`] tells
    /// which door a part is of, so the people who walk get the place of each leaf and step.
    pub fn parts(&self, id: VehicleId) -> impl Iterator<Item = (&Part, Motion)> {
        self.both(id)
            .into_iter()
            .flat_map(|(vehicle, definition, state)| {
                vehicle
                    .stock
                    .parts
                    .motions(definition, state, &vehicle.state.moves)
            })
    }

    /// The clips of its model which show its pantographs, and how far along each is, 0 to 1.
    pub fn clips(&self, id: VehicleId) -> impl Iterator<Item = (&str, f32)> {
        self.vehicle(id)
            .into_iter()
            .flat_map(|vehicle| vehicle.stock.parts.clips(&vehicle.state.moves))
    }

    /// Which of the submodels which come and go are seen now: the couplers, the hoses, the lamps, the boards, the figure of the
    /// driver. `from_cab`: the player looks from the cab of this vehicle, drawn in its place.
    pub fn shown(&self, id: VehicleId, from_cab: bool) -> Vec<Shown> {
        let Some((vehicle, definition, state)) = self.both(id) else {
            return Vec::new();
        };
        let joined = ByEnd(End::BOTH.map(|end| {
            let joint = self.joined(id, end, Couplings(!0))?;
            Some((&self.vehicle(joint.vehicle)?.stock.look, joint.end))
        }));
        // with one desk for both ways the figure of a player turns with the reverser
        let person = vehicle.state.crew.as_ref().is_some_and(|crew| crew.person);
        let follows = self.settings.figure_follows && person && vehicle.stock.mmd.internal.single_desk;
        let view = View {
            id,
            switches: &vehicle.state.lamp_switches,
            joined,
            from_cab,
            driver: driver_figure::shown(state.cab.occupied, state.controllers.direction_absolute, follows),
        };
        vehicle.stock.look.shown(definition, state, &view)
    }

    /// What the light of its headlights is multiplied by, dimmed or not.
    pub fn headlight_brightness(&self, id: VehicleId) -> f64 {
        self.both(id).map_or(0.0, |(vehicle, definition, _)| {
            vehicle.state.lamp_switches.brightness(definition)
        })
    }

    /// How strongly each of its [`crate::animation::interior::Interior::sections`] is lit, 0 to 1.
    pub fn section_levels(&self, id: VehicleId) -> Vec<f32> {
        self.both(id)
            .map(|(vehicle, _, state)| {
                vehicle
                    .state
                    .section_lights
                    .levels(&vehicle.stock.interior, state)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// How far the model of its load is off the floor \[m\].
    pub fn load_offset(&self, id: VehicleId) -> f32 {
        self.fleet
            .vehicle(id)
            .map_or(0.0, |body| load::offset(&body.state))
    }

    /// What its board with the destination shows. None: it has none.
    pub fn sign(&self, id: VehicleId) -> Option<Showing> {
        let (vehicle, _, state) = self.both(id)?;
        Some(
            vehicle
                .stock
                .sign?
                .shows(&vehicle.state.destination, state, vehicle.state.is_driven()),
        )
    }

    /// Sets what the board of a vehicle says (`DestinationSet`).
    pub fn set_destination(&mut self, id: VehicleId, station: &str, train: &str) {
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.destination.set(station, train);
        }
    }

    /// Switches the board of a vehicle off.
    pub fn clear_destination(&mut self, id: VehicleId) {
        if let Some(vehicle) = self.vehicle_mut(id) {
            let sign = vehicle.stock.sign;
            vehicle.state.destination.clear(sign);
        }
    }

    /// How the fire of a steam locomotive glows. None for any other vehicle.
    pub fn fire(&self, id: VehicleId) -> Option<Glow> {
        let (_, definition, state) = self.both(id)?;
        steam::glow(definition, state)
    }

    /// The look of the smoke of its engine.
    pub fn exhaust(&self, id: VehicleId) -> Option<Exhaust> {
        self.both(id)
            .map(|(_, definition, state)| smoke::exhaust(definition, state))
    }

    /// How many particles a source of smoke in its model lets out in a time \[s\]: [`smoke::spawn_count`].
    pub fn smoke(&self, id: VehicleId, rate: &SpawnRate, dt: f64) -> f32 {
        self.both(id).map_or(0.0, |(vehicle, definition, state)| {
            smoke::spawn_count(
                definition,
                state,
                vehicle.state.enabled && vehicle.track().is_some(),
                rate,
                dt,
            )
        })
    }

    /// The snow a vehicle throws up. None: it throws up none.
    pub fn snow_wake(&self, id: VehicleId) -> Option<Wake> {
        let (vehicle, definition, state) = self.both(id)?;
        let strength = vehicle.state.snow.thrown;
        let body = &definition.fiz.body;
        (strength > 0.0).then_some(Wake {
            strength,
            middle: vehicle.state.frame.position,
            front: vehicle.state.frame.front,
            speed: state.body.velocity,
            size: [body.length, body.width, body.height],
        })
    }

    /// The model of the adapter on an end, and where it is in the world. None: there is none.
    pub fn adapter(&self, id: VehicleId, end: End) -> Option<(&str, DVec3)> {
        let (vehicle, _, state) = self.both(id)?;
        let adapter = state.couplers[end].adapter?;
        let model = vehicle.state.adapter_models[end].as_deref()?;
        let frame = &vehicle.state.frame;
        let along = frame.front * (end.sign() * adapter.length);
        Some((model, vehicle.end(end) + along + frame.up * adapter.height))
    }

    /// Where the coupler of an end is in the world: for who works on it on foot, and for its sounds.
    pub fn coupler_place(&self, id: VehicleId, end: End) -> Option<DVec3> {
        self.vehicle(id)
            .map(|vehicle| vehicle.end(end) + vehicle.state.frame.up * BUFFER_HEIGHT)
    }

    /// Writes the odometers which are worth it into the store of the player. Those of trains other machines move are theirs.
    pub fn record_odometers(&self, store: &mut Store, today: Day) {
        for vehicle in self.vehicles().filter(|vehicle| !vehicle.is_replica()) {
            if let Some(odometer) = self.odometer(vehicle.id) {
                store.record(vehicle.name(), odometer, today);
            }
        }
    }

    /// The odometer of a vehicle, if it is worth keeping.
    pub fn odometer(&self, id: VehicleId) -> Option<&Odometer> {
        let (_, definition, state) = self.both(id)?;
        let odometer = &state.cab.odometer;
        odometer::is_kept(definition.has_cab(), odometer).then_some(odometer)
    }
}
