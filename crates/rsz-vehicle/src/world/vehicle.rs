// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/DynObj.h (TDynamicObject)
//! A vehicle of the world: its body in the physics is in the [`rsz_physics::Fleet`] under the same id.

use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, Rng, TrackId, VehicleId, WireId};
use rsz_dynamics::derailment::{Notice, Stretch};
use rsz_physics::VehicleInput;
use rsz_physics::offtrack::ground::MeshGround;
use rsz_physics::types::LampSet;
use rsz_track::Follower;
use rsz_track::wayside::{Antennas, Radio};
use serde::{Deserialize, Serialize};

use super::crew::Crew;
use super::forks::Forks;
use super::frame::Frame;
use super::network::{Replica, Tally};
use super::stock::Stock;
use crate::animation::Moves;
use crate::animation::interior::SectionLights;
use crate::destination::Destination;
use crate::joints::Joints;
use crate::lights::LightSwitches;
use crate::load::Exchange;
use crate::shake::Shake;

/// A pantograph and the wire over it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    /// The wire its strip can touch.
    pub wire: Option<WireId>,
    /// Where along that wire, from 0 at its first end to 1.
    pub along: f64,
    /// How long the ice on the wire still keeps it off \[s\].
    pub(super) break_time: f64,
    /// The ice has kept it off since it last took current.
    pub(super) was_broken: bool,
    /// The pantograph was to be up in the step before.
    pub(super) raised: bool,
    /// The strength of the arc it draws, 0 to 1.
    pub arc: f32,
}

/// The way of a vehicle on the ground beside its track (`m_offtrack...`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Sliding {
    /// Since it left the track \[s\].
    pub total: f64,
    /// When its ground was gathered \[s\].
    pub gathered: f64,
    /// The ground was cut down to what it lies on.
    pub cropped: bool,
    /// The ground is good for this vehicle only: it was cut down, or only the nearest of a dense one was taken.
    pub own_ground: bool,
    /// How far its axles are behind it along the track \[m\].
    pub axles: f64,
    /// Where it was then.
    pub from: DVec3,
    /// How far the flange of the vehicle coupled to each end has climbed.
    pub pulled: ByEnd<Stretch>,
}

/// How a train goes without its forces (`kinematic_state`). It is kept by the vehicle of its driver.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kinematics {
    /// The train of the vehicle goes so.
    pub active: bool,
    /// It has just come back to its forces.
    pub(super) resumed: bool,
    /// In which of the steps of a period the driver decides.
    pub(super) phase: Option<u32>,
    /// The step the train was last decided for.
    pub(super) ticked: u64,
    /// How long the last tick took it on \[s\].
    pub(super) time: f64,
    /// Since the last tick \[s\].
    pub(super) pending: f64,
    /// How hard it brakes \[m/s2\], not above 0.
    pub(super) braking: f64,
    /// Braking for a stop which came up late.
    pub(super) stopping: bool,
    /// It stood after such a stop.
    pub(super) stood: bool,
    /// It stands and waits.
    pub(super) waiting: bool,
    /// Since when it has stood by its forces \[s\].
    pub(super) standing_since: Option<f64>,
    /// The handles of the driver as it began to wait.
    pub(super) handles: [f64; 2],
    /// How many vehicles it had.
    pub(super) vehicles: usize,
    /// It is parked far from everybody, held like all it is coupled with: nothing is done for it at all.
    pub(super) parked: bool,
    /// Its driver has no engine working (`set_engine_running`).
    pub(super) engineless: bool,
    /// How long its raised pantographs have had no voltage while it goes so \[s\]. None: none is raised, or it goes by its forces.
    pub(super) dead_time: Option<f64>,
    /// Since the wires over it were last looked at \[s\].
    pub(super) unwatched: f64,
}

/// What of a vehicle in the world changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldState {
    /// Its two outer axles, or the pivots of its bogies: the front one and the rear one.
    pub(super) axles: [Follower; 2],
    /// Which of them its events and its place among the vehicles of a track go by.
    pub(super) active_axle: usize,
    /// Between them \[m\].
    pub axle_distance: f64,
    /// The track it is counted on.
    pub(super) registered: Option<TrackId>,
    /// How its body stands.
    pub frame: Frame,
    /// Where it was before the last movement \[m\].
    pub(super) before: DVec3,
    /// How much light falls on it from the sky: 1 all, 0.2 in a tunnel. 0 in open country, as in the original.
    pub shade: f32,
    /// It is on the ground beside its track, and its place was taken from there.
    pub(super) on_ground: bool,
    /// How far it went along the tracks since it was put down \[m\], less when it went backwards.
    pub travelled: f64,
    /// Another number each time it is put down somewhere.
    pub placed: u8,
    /// Another machine moves it: here it is only shown ([`super::network`]).
    pub(super) replica: Option<Replica>,
    /// Its front looks to the head of its train.
    pub along: bool,
    /// The vehicle with the driver who leads its train.
    pub owner: Option<VehicleId>,
    /// Its driver.
    pub crew: Option<Crew>,
    /// How many persons ride in it: it isn't simplified then.
    pub riders: u32,
    /// It is part of the simulation. One which came into a portal is taken away at the end of the frame.
    pub enabled: bool,
    /// It is off the road and waits for its turn at a spawn point ([`super::VehicleWorld::wait_off_road`]): not to be drawn or heard.
    pub waiting: bool,
    /// The antennas of its train protection.
    pub(super) antennas: Antennas,
    /// How far its axles have gone and the antennas haven't yet \[m\], positive to its front.
    pub(super) unread: f64,
    /// When the radio block centre sends its next message.
    pub(super) radio: Radio,
    /// What it runs over switches with, one axle this way and one the other.
    pub(super) forks: Forks,
    /// The parts which the physics has no state for.
    pub moves: Moves,
    /// The wires over its pantographs.
    pub contacts: Vec<Contact>,
    /// The passengers and goods still to be moved at the stop.
    pub exchange: Exchange,
    /// What its board says.
    pub destination: Destination,
    /// The models of the adapters on its couplers.
    pub adapter_models: ByEnd<Option<String>>,
    /// The switches of its lamps.
    pub lamp_switches: LightSwitches,
    /// The lamps for the position of the switch which lets the driver pick them.
    pub custom_lamps: ByEnd<LampSet>,
    /// The lamps of its compartments.
    pub section_lights: SectionLights,
    /// Its wheels over the joints of the rails.
    pub(super) joints: Joints,
    /// The swaying of its body.
    pub shake: Shake,
    /// Its dice for what only shows.
    pub(super) dice: Rng,
    /// How far its flange has climbed, pushed by a vehicle beside the track.
    pub(super) struck: Stretch,
    /// Its way on the ground.
    pub(super) sliding: Sliding,
    /// The derailment which was told already.
    pub derailment: Option<Notice>,
    /// How its train goes without its forces.
    pub kinematics: Kinematics,
    /// What the snow it goes through does.
    pub snow: SnowUnder,
    /// What the physics was given last.
    pub(super) input: VehicleInput,
}

/// The places of a door and of its step, from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct DoorPlaces {
    pub door: f32,
    pub step: f32,
}

/// The snow a vehicle goes through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SnowUnder {
    /// Its depth on the track ahead of its axles \[m\].
    pub ahead: f64,
    /// How much it lifts \[m\].
    pub lifted: f64,
    /// The strength of the cloud it throws up, from 0.
    pub thrown: f32,
}

/// A vehicle of the world.
#[derive(Clone, Debug)]
pub struct WorldVehicle {
    pub(super) id: VehicleId,
    pub(super) name: String,
    /// Its type.
    pub stock: Arc<Stock>,
    /// Its skin.
    pub skin: Option<String>,
    /// What changes.
    pub state: WorldState,
    /// The ground it slides over. None: not gathered yet, or there is none.
    pub(super) terrain: Option<Arc<MeshGround>>,
    /// The ground was looked for. A state put back doesn't bring it.
    pub(super) terrain_gathered: bool,
    /// How often it began each sound which ends by itself, for the other machines. Nothing goes by it here.
    pub(super) tally: Tally,
}

impl WorldVehicle {
    /// Its id, also that in the physics and on the tracks.
    pub fn id(&self) -> VehicleId {
        self.id
    }

    /// Its name in the scenery.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its outer axles, the front one first.
    pub fn axles(&self) -> &[Follower; 2] {
        &self.state.axles
    }

    /// The axle its place on the tracks is told by (`RaTrackGet`).
    pub fn axle(&self) -> &Follower {
        &self.state.axles[self.state.active_axle & 1]
    }

    /// The track it is counted on (`MyTrack`).
    pub fn track(&self) -> Option<TrackId> {
        self.state.registered
    }

    /// Where an end of it is, in the middle of its buffer beam at the height of the rails (`vCoulpler`).
    pub fn end(&self, end: End) -> DVec3 {
        self.state.frame.end(end, self.stock.definition.length())
    }

    /// The end which looks along the track, to its end or to its start.
    pub(super) fn end_towards(&self, forwards: bool) -> End {
        if self.axle().forwards() == forwards {
            End::Front
        } else {
            End::Rear
        }
    }

    /// The end towards the rear of its train.
    pub fn rearward(&self) -> End {
        if self.state.along { End::Rear } else { End::Front }
    }

    /// The path of a switch it stands on. None with one axle on each, or none at all (`path_on`).
    pub(super) fn path_on(&self, switch: TrackId) -> Option<u8> {
        let mut paths = self
            .axles()
            .iter()
            .filter(|axle| axle.track() == Some(switch))
            .map(Follower::path);
        let first = paths.next()?;
        paths.all(|path| path == first).then_some(first)
    }

    /// Its width for the contacts, 3 m where the definition gives none.
    pub(super) fn body_width(&self) -> f64 {
        let width = self.stock.definition.fiz.body.width;
        if width > 0.5 { width } else { 3.0 }
    }

    /// Whether it runs on rails.
    pub fn is_rail(&self) -> bool {
        self.stock.definition.is_rail()
    }

    /// Half the diagonal of its body, for finding what is in view \[m\] (`radius`).
    pub fn radius(&self) -> f64 {
        let body = &self.stock.definition.fiz.body;
        0.5 * DVec3::new(body.length, body.width, body.height).length()
    }

    /// Whether the two are in line with one another, so that their ends can meet (`in_line_with`).
    pub(super) fn in_line_with(&self, other: &Self) -> bool {
        let reach = 0.5 * (self.stock.definition.fiz.body.width + other.stock.definition.fiz.body.width);
        let apart = other.state.frame.position - self.state.frame.position;
        apart.dot(self.state.frame.left).abs() < reach && apart.dot(other.state.frame.left).abs() < reach
    }
}
