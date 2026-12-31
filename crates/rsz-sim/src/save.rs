// SPDX-License-Identifier: MPL-2.0
//! The whole state of a simulation: to be saved, to be sent to who joins, and to go on from.
//!
//! What a simulation goes on from is the same, to the bit, as the simulation it was taken from. The scenery isn't in it: it has to be
//! read again, from the same files.

use std::collections::BTreeMap;
use std::sync::Arc;

use rsz_ai::Drivers;
use rsz_ai::service::{Conductor, Duty};
use rsz_core::{InstanceId, VehicleId};
use rsz_events::{Events, Standing, State as EventState};
use rsz_script::ScriptEvents;
use rsz_script::ladder::vehicle::LaddersState;
use rsz_text::Diagnostics;
use rsz_track::catenary::{Supply, SupplyState};
use rsz_track::road::Traffic;
use rsz_track::{PowerState, State as TrackState};
use rsz_vehicle::world::WorldSnapshot;
use rsz_vehicle::world::network::{Limits, check};
use rsz_weather::Snapshot as WeatherState;
use serde::{Deserialize, Serialize};

use crate::load::Content;
use crate::load::kind::KindKey;
use crate::movement::Movement;
use crate::objects::Objects;
use crate::people::PersonState;
use crate::people::doors::Doors;
use crate::rules::Rules;
use crate::script::Work;
use crate::signals::Dispatch;
use crate::sim::Simulation;
use crate::sim::conducting::Closing;
use crate::sim::desks::DeskState;
use crate::sim::wildlife::WildlifeState;

/// The first bytes of a saved state.
const MAGIC: [u8; 8] = *b"RUSZYNA\0";
/// Raised with every change of what a state has.
const VERSION: u32 = 6;
/// The one before, which ended before the routes and the obstacles and what the scripts wait for: a number and two lists, which are three
/// zeros where there is nothing, and one more for no scripts.
const WITHOUT_ROUTES: u32 = 5;
/// The one before that, which ended before the conductors and the doors about to shut: the last two lists of a state, and an empty list
/// is a zero.
const WITHOUT_CONDUCTORS: u32 = 4;
/// And the one before that, which ended before the duties, the list ahead of those two.
const WITHOUT_DUTIES: u32 = 3;
/// A saved state isn't larger than this.
const MOST_BYTES: usize = 512 << 20;

/// What the scripts of a scenery are saved as.
type ScriptState = (Vec<u8>, ScriptEvents, Vec<String>);

/// The state of a simulation between two frames.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    /// The file of the scenery.
    pub scenery: String,
    /// Tells another version of the scenery from this one.
    pub(crate) fingerprint: u64,
    pub(crate) seed: u64,
    pub(crate) rules: Rules,
    /// It is for who joins a session, whose trains go on on the machines they are on.
    pub(crate) for_joining: bool,
    pub(crate) frame: u64,
    pub(crate) weather: WeatherState,
    pub(crate) events: EventState,
    pub(crate) standing: Standing,
    pub(crate) tracks: TrackState,
    pub(crate) power: PowerState,
    /// Of the lines made by types.
    pub(crate) supply: Option<SupplyState>,
    pub(crate) friction: f32,
    pub(crate) vehicles: WorldSnapshot,
    pub(crate) drivers: Drivers,
    pub(crate) traffic: Traffic,
    pub(crate) scripts: Option<ScriptState>,
    pub(crate) spawns: Vec<String>,
    pub(crate) people: Vec<PersonState>,
    pub(crate) doors: Doors,
    pub(crate) desks: Vec<DeskState>,
    pub(crate) animals: WildlifeState,
    /// The programs of the vehicles whose `.mmd` names one.
    pub(crate) ladders: LaddersState,
    /// The clips and the channels of the models of the scenery.
    pub(crate) movements: BTreeMap<InstanceId, Movement>,
    /// What persons who got up from the desks left to the next driver. From here on the order counts, see [`WITHOUT_DUTIES`].
    pub(crate) duties: BTreeMap<VehicleId, Duty>,
    /// The persons who serve trains, whose signal those wait for. Empty for who joins: they are told of them beside the state.
    pub(crate) conductors: Vec<Conductor>,
    /// The doors about to shut. Empty for who joins: they shut on the machine the train is on.
    pub(crate) closing: Vec<Closing>,
    /// The routes which are set and what an instructor has put down. Empty for who joins: they are told of them beside the state.
    pub(crate) dispatch: Dispatch,
    /// What the scripts wait for and what they moved. None for who joins: the scripts run on the machine which leads.
    pub(crate) script_work: Option<Work>,
}

/// Why a state can't be gone on from.
#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    /// It isn't a saved state of RuSzyna.
    #[error("this is no saved drive of RuSzyna")]
    NotASave,
    /// It is of another version of the game.
    #[error("the drive was saved by another version of the game: {found}, this one reads {VERSION}")]
    Version {
        /// Its version.
        found: u32,
    },
    /// It is cut off or spoilt.
    #[error("the saved drive is damaged: {0}")]
    Damaged(String),
    /// It is of another scenery, or of another version of this one.
    #[error("the drive was saved in {found}, and this is {here}, or its files have changed since")]
    OtherScenery {
        /// The scenery it is of.
        found: String,
        /// The one which is loaded.
        here: String,
    },
    /// The vehicles can't be put back.
    #[error(transparent)]
    Vehicles(#[from] rsz_vehicle::world::RestoreError),
    /// The scripts can't.
    #[error(transparent)]
    Scripts(#[from] rsz_script::RestoreError),
}

/// Why a simulation can't be saved.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// A script did too much for all of it to be written down.
    #[error(transparent)]
    Scripts(#[from] rsz_script::SaveError),
    /// It can't be written.
    #[error("the drive can't be written down: {0}")]
    Write(String),
}

/// How many zeros stand for what a version doesn't have at the end of a state, none for a version which can't be read.
fn missing_zeros(version: u32) -> Option<usize> {
    match version {
        VERSION => Some(0),
        WITHOUT_ROUTES => Some(4),
        WITHOUT_CONDUCTORS => Some(6),
        WITHOUT_DUTIES => Some(7),
        _ => None,
    }
}

impl Saved {
    /// The parts in which two states differ, for whoever looks for the reason two machines went apart.
    pub fn differences(&self, other: &Self) -> Vec<String> {
        let mut found = Vec::new();
        let mut look = |name: &str, same: bool| {
            if !same {
                found.push(name.to_owned());
            }
        };
        look("frame", self.frame == other.frame);
        look("weather", self.weather == other.weather);
        look("events", self.events == other.events);
        look("what the events did", self.standing == other.standing);
        look("tracks", self.tracks == other.tracks);
        look("power", self.power == other.power);
        look("power of the lines made by types", self.supply == other.supply);
        look("drivers", self.drivers == other.drivers);
        look("duties", self.duties == other.duties);
        look("conductors", self.conductors == other.conductors);
        look("doors about to shut", self.closing == other.closing);
        look("routes and obstacles", self.dispatch == other.dispatch);
        look("traffic", self.traffic == other.traffic);
        look("scripts", self.scripts == other.scripts);
        look("what the scripts wait for", self.script_work == other.script_work);
        for (one, other) in self.people.iter().zip(&other.people) {
            look(&format!("a person: {one:?} and {other:?}"), one == other);
        }
        look("people", self.people.len() == other.people.len());
        look("doors", self.doors == other.doors);
        look("desks", self.desks == other.desks);
        look("animals", self.animals == other.animals);
        look("ladders", self.ladders == other.ladders);
        look("clips of models", self.movements == other.movements);
        look("vehicles", self.vehicles == other.vehicles);
        for (one, other) in self.vehicles.vehicles.iter().zip(&other.vehicles.vehicles) {
            if let Some((identity, state)) = one
                && other.as_ref().is_none_or(|(_, other)| other != state)
            {
                look(&format!("the vehicle {}", identity.name), false);
            }
        }
        found
    }

    /// As bytes, for a file or for who joins. They aren't packed: whoever stores or sends them does that.
    pub fn to_bytes(&self) -> Result<Vec<u8>, SaveError> {
        // who joins may have the version of the game before this one, and nothing for them is in the lists it doesn't know
        let is_as_before = self.for_joining
            && self.conductors.is_empty()
            && self.closing.is_empty()
            && self.dispatch == Dispatch::default()
            && self.script_work.is_none();
        let version = if is_as_before { WITHOUT_CONDUCTORS } else { VERSION };
        let mut bytes = MAGIC.to_vec();
        bytes.extend(version.to_le_bytes());
        let mut bytes =
            postcard::to_extend(self, bytes).map_err(|error| SaveError::Write(error.to_string()))?;
        if is_as_before {
            bytes.truncate(bytes.len() - missing_zeros(version).unwrap_or(0));
        }
        Ok(bytes)
    }

    /// From bytes, wherever they are from.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, RestoreError> {
        let rest = bytes.strip_prefix(&MAGIC).ok_or(RestoreError::NotASave)?;
        let (version, rest) = rest.split_first_chunk().ok_or(RestoreError::NotASave)?;
        let found = u32::from_le_bytes(*version);
        let missing = missing_zeros(found).ok_or(RestoreError::Version { found })?;
        if rest.len() > MOST_BYTES {
            return Err(RestoreError::Damaged("it is too large".into()));
        }
        let damaged = |error: &dyn std::fmt::Display| RestoreError::Damaged(error.to_string());
        let mut older = Vec::new();
        let rest = if missing > 0 {
            older.extend_from_slice(rest);
            older.resize(rest.len() + missing, 0);
            &older
        } else {
            rest
        };
        let saved: Self = postcard::from_bytes(rest).map_err(|error| damaged(&error))?;
        check(&saved.duties, &Limits::STATE).map_err(|error| damaged(&error))?;
        check(&saved.conductors, &Limits::STATE).map_err(|error| damaged(&error))?;
        check(&saved.closing, &Limits::STATE).map_err(|error| damaged(&error))?;
        check(&saved.dispatch, &Limits::STATE).map_err(|error| damaged(&error))?;
        check(&saved.vehicles, &Limits::STATE).map_err(|error| damaged(&error))?;
        check(&saved.drivers, &Limits::STATE).map_err(|error| damaged(&error))?;
        check(&saved.desks, &Limits::STATE).map_err(|error| damaged(&error))?;
        check(&saved.animals, &Limits::STATE).map_err(|error| damaged(&error))?;
        Ok(saved)
    }
}

impl Simulation {
    /// The state as it is between two frames. Nothing changes here, so it can be taken at any time, by itself every few minutes too.
    pub fn save(&self) -> Result<Saved, SaveError> {
        self.state(true)
    }

    /// The state for who joins a session. Nothing of it changes here; the desks aren't in it, for they belong to the machines of those
    /// who sit there.
    pub(crate) fn state(&self, with_desks: bool) -> Result<Saved, SaveError> {
        Ok(Saved {
            scenery: self.content.scenery.clone(),
            fingerprint: self.content.program.fingerprint(),
            seed: self.content.seed,
            rules: self.rules.clone(),
            for_joining: !with_desks,
            frame: self.frame,
            weather: self.sky.snapshot(),
            events: self.events.state().clone(),
            standing: self.rail.objects.standing().clone(),
            tracks: self.rail.network.save(),
            power: self.rail.wires.save(),
            supply: self.rail.supply.as_ref().map(Supply::save),
            friction: self.rail.vehicles.settings().friction,
            vehicles: self.rail.vehicles.snapshot(),
            drivers: self.rail.drivers.clone(),
            traffic: self.rail.traffic.clone(),
            scripts: self.scripts.as_ref().map(|scripts| scripts.save()).transpose()?,
            spawns: self.spawns.clone(),
            people: self.folk.save(),
            doors: self.folk.doors.clone(),
            desks: if with_desks { self.desks.save() } else { Vec::new() },
            animals: self.wildlife.save(with_desks),
            ladders: self.ladders.state(),
            movements: self.rail.objects.movements(),
            duties: self.rail.drivers.duties().clone(),
            conductors: if with_desks {
                self.rail.drivers.conductors().to_vec()
            } else {
                Vec::new()
            },
            closing: if with_desks {
                self.closing.clone()
            } else {
                Vec::new()
            },
            dispatch: if with_desks {
                self.dispatch.clone()
            } else {
                Dispatch::default()
            },
            script_work: self
                .scripts
                .as_ref()
                .filter(|_| with_desks)
                .map(|scripts| scripts.save_work(&self.events)),
        })
    }

    /// The animals, the desks and the people as they were.
    fn put_back(&mut self, saved: &Saved) {
        self.wildlife.restore(saved.seed ^ saved.frame, &saved.animals);
        let depot = &self.content.depot;
        self.desks.restore(&saved.desks, &mut self.rail, |rail, id| {
            depot.of_stock(&rail.vehicles.vehicle(id)?.stock)
        });
        self.folk.restart(&saved.people);
    }

    /// The trains others drove as a session was saved are here now, for they aren't: nobody else moves them. Those a person drove are
    /// braked, as with a player who is lost.
    fn take_back_trains(&mut self) {
        let theirs: Vec<VehicleId> = self
            .rail
            .vehicles
            .vehicles()
            .filter(|vehicle| vehicle.is_replica())
            .map(|vehicle| vehicle.id())
            .collect();
        for id in &theirs {
            self.rail.vehicles.set_replica(*id, false);
        }
        for id in theirs {
            let is_person = self.rail.drivers.get(id).is_some_and(|driver| driver.person);
            if is_person && self.desks.get(id).is_none() {
                self.rail.with_drivers(&mut self.events, |drivers, around| {
                    drivers.remove_driver(around, id);
                });
            }
        }
    }

    /// Goes on from a state. The scenery has to be the one it was saved in, read with the same seed.
    pub fn restore(content: &Arc<Content>, saved: &Saved) -> Result<Self, RestoreError> {
        if saved.fingerprint != content.program.fingerprint() || saved.seed != content.seed {
            return Err(RestoreError::OtherScenery {
                found: saved.scenery.clone(),
                here: content.scenery.clone(),
            });
        }
        let damaged = |error: &dyn std::fmt::Display| RestoreError::Damaged(error.to_string());
        let mut simulation = Self::bare(content, saved.rules.clone());
        simulation.frame = saved.frame;
        let mut weather = rsz_weather::World::new(&content.weather, rsz_weather::Stations::builtin()).0;
        weather
            .restore(saved.weather.clone())
            .map_err(|_| RestoreError::Damaged("the weather makes no sense".into()))?;
        simulation.sky = crate::sim::sky::Sky::new(weather, simulation.steps());
        simulation.events = Events::from_state(Arc::clone(&content.program), saved.events.clone())
            .map_err(|error| damaged(&format!("{error:?}")))?;
        let now = simulation.time();
        let rail = &mut simulation.rail;
        rail.network.restore(&saved.tracks);
        rail.wires.restore(&saved.power);
        if let (Some(supply), Some(state)) = (&mut rail.supply, &saved.supply) {
            supply.restore(state);
        }
        rail.objects = Objects::restore(saved.standing.clone(), &saved.movements, now);
        let mut settings = *rail.vehicles.settings();
        settings.friction = saved.friction;
        rail.vehicles.set_settings(settings);
        let faults = Diagnostics::default();
        rail.vehicles
            .restore(&saved.vehicles, &rail.network, &mut |identity| {
                let kind = content.depot.kind(&KindKey::of_identity(identity), &faults)?;
                Some(kind.stock.clone())
            })?;
        rail.drivers = saved.drivers.clone();
        rail.drivers.set_duties(saved.duties.clone());
        rail.drivers.set_conductors(saved.conductors.clone());
        simulation.closing.clone_from(&saved.closing);
        simulation.dispatch = saved
            .dispatch
            .sound(&rail.network, &content.program)
            .ok_or_else(|| damaged(&"a route makes no sense"))?;
        rail.traffic = saved.traffic.clone();
        if let Some(scripts) = &saved.scripts {
            let mut scripts = crate::sim::Scripts::restore(content, scripts)?;
            if let Some(work) = &saved.script_work {
                if !work.is_sound() {
                    return Err(damaged(&"what the scripts wait for makes no sense"));
                }
                scripts.restore_work(work, &mut simulation.rail, &mut simulation.events);
            }
            simulation.scripts = Some(scripts);
        }
        let own = simulation.rail.vehicles.ids();
        crate::sim::ladders::put(
            &mut simulation.ladders,
            &simulation.rail.vehicles,
            &content.files,
            own,
        );
        simulation
            .ladders
            .set_state(&saved.ladders)
            .map_err(|_| RestoreError::Damaged("a program of a vehicle isn't there".into()))?;
        simulation.spawns.clone_from(&saved.spawns);
        simulation.folk.doors = saved.doors.clone();
        simulation.put_back(saved);
        if !saved.for_joining {
            simulation.take_back_trains();
        }
        simulation.rail.objects.follow(&simulation.events);
        let ground = if saved.for_joining {
            crate::people::GroundNeed::None
        } else {
            crate::people::GroundNeed::All
        };
        simulation.folk.follow(
            content,
            &simulation.rail.objects,
            &mut simulation.rail.vehicles,
            0.0,
            ground,
        );
        simulation.rail.out.clear();
        Ok(simulation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn what_is_no_save_is_told_from_one_of_another_version() {
        assert!(matches!(Saved::from_bytes(b"hello"), Err(RestoreError::NotASave)));
        let mut other = MAGIC.to_vec();
        other.extend(99_u32.to_le_bytes());
        assert!(matches!(
            Saved::from_bytes(&other),
            Err(RestoreError::Version { found: 99 })
        ));
    }

    proptest! {
        #[test]
        fn garbage_is_refused(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
            let mut all = MAGIC.to_vec();
            all.extend(VERSION.to_le_bytes());
            all.extend(bytes);
            let _ = Saved::from_bytes(&all);
        }
    }
}
