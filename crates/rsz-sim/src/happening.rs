// SPDX-License-Identifier: MPL-2.0
//! What happens in a simulation, told once to whoever plays it: for the ear, for the eye, for the log and for the rating.

use rsz_ai::Telling;
use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, PlayerId, TrackId, VehicleId, WalkerId};
use rsz_events::{Play, SoundId};
use rsz_physics::VehicleEvent;
use rsz_scenery::Name;
use rsz_track::road::Removal;
use rsz_vehicle::world::{Notice, Sign, Tiding};
use rsz_walk::WalkEvent;

use crate::action::Refusal;
use crate::signals::RouteNews;

/// Something which happened in a frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Happening {
    /// A sound of the scenery begins or ends: its place in [`Places::sounds`](crate::load::places::Places::sounds).
    Sound {
        /// Which one.
        sound: SoundId,
        /// What to do with it.
        play: Play,
    },
    /// A model of the scenery changed its lights, its skin or whether it is seen, or began to move:
    /// [`Simulation::objects`](crate::Simulation::objects) has how it is now.
    Model(InstanceId),
    /// A clip of a model was started or a channel set: [`ObjectState::movement`](crate::objects::ObjectState::movement) has all of them.
    Clip {
        /// The model.
        model: InstanceId,
        /// What.
        animation: rsz_scenery::Animation,
    },
    /// A switch was thrown.
    Switch {
        /// Which one.
        track: TrackId,
        /// Its path from now on.
        path: u8,
    },
    /// An event was to throw a switch which was run through and is out of use until it is mended.
    SwitchRefused {
        /// Which one.
        track: TrackId,
        /// It stayed as it was. Else the derailment model only watches, and it was thrown all the same.
        refused: bool,
    },
    /// An event or the heat buckled a track, or an event straightened it.
    Buckled {
        /// Which one.
        track: TrackId,
        /// The buckle; none, it is straight again.
        buckle: Option<rsz_track::buckle::Lobes>,
        /// The heat did it.
        by_heat: bool,
        /// The event which did it; none for a script.
        event: Option<EventId>,
    },
    /// The shape of a track changed: it is to be drawn anew.
    TrackMoved(TrackId),
    /// Of the physics of a vehicle: its sounds, a coupler which broke, a text for the driver.
    Vehicle(VehicleEvent),
    /// What is only heard and seen of a vehicle.
    Sign(VehicleId, Sign),
    /// What an author wants to know of a vehicle at a switch or a crossing, for the log.
    Tiding(VehicleId, Tiding),
    /// A derailment, a hit at a buffer stop, a switch run through.
    Accident(Notice),
    /// A vehicle came into the simulation.
    Added(VehicleId),
    /// A vehicle left it.
    Removed(VehicleId),
    /// A road vehicle came to the point where it vanishes, or was taken away.
    OffRoad(VehicleId, Removal),
    /// A car of a spawn point was put on a road.
    OnRoad {
        /// The car.
        vehicle: VehicleId,
        /// The lane.
        track: TrackId,
        /// Its middle from the start of it \[m\].
        distance: f64,
        /// \[km/h\]
        velocity: f64,
    },
    /// What a driver tells: signals passed, stations, announcements, the horn, faults.
    Driver(Telling),
    /// An event asks for another weather, in a session: the host tells it to all.
    WeatherAsked(rsz_weather::Command),
    /// A text of an event of the scenery, for all.
    Message(String),
    /// A line of a script.
    Script {
        /// It is an error.
        error: bool,
        /// The line.
        text: String,
    },
    /// A call on a channel of the radio, from a place.
    RadioCall {
        /// The vehicle it is given from.
        from: VehicleId,
        /// The channel.
        channel: i32,
        /// Which button, 1 or 3.
        call: u8,
    },
    /// The radio-stop was given, for all in reach of a place.
    RadioStop {
        /// Where from.
        position: DVec3,
    },
    /// A disconnector of the overhead line was moved by an event.
    Disconnector {
        /// Its name.
        name: Name,
        /// Its new state.
        state: rsz_scenery::DisconnectorState,
    },
    /// Somebody on foot: steps, falls, seats.
    Person(WalkerId, WalkEvent),
    /// Somebody had an accident, and is put back where they last stood on the ground of the scenery.
    Hurt(WalkerId),
    /// A player took a cab.
    CabTaken {
        /// Who.
        player: PlayerId,
        /// The vehicle.
        vehicle: VehicleId,
    },
    /// A player left a cab.
    CabLeft {
        /// Who.
        player: PlayerId,
        /// The vehicle.
        vehicle: VehicleId,
    },
    /// What a player asked for isn't done.
    Refused {
        /// Who.
        player: PlayerId,
        /// Why.
        why: Refusal,
    },
    /// An event of the scenery ran.
    Launched {
        /// Which one.
        event: EventId,
        /// The vehicle which set it off.
        by: Option<VehicleId>,
    },
    /// Something became of a route of a dispatcher.
    Route {
        /// Its number.
        number: u32,
        /// What.
        news: RouteNews,
    },
    /// A train ran into an obstacle an instructor has put down.
    ObstacleHit {
        /// The number of the obstacle.
        obstacle: u32,
        /// The vehicle its driver sits in.
        vehicle: VehicleId,
    },
}
