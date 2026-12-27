// SPDX-License-Identifier: MPL-2.0
//! What is heard of the running scenery, as plain data in the scene: the state of the vehicles in earshot as far as it is heard, what
//! happened with a noise, the cabs with somebody at their desk, the sounds the events play, the rails, and the texts of what is spoken.
//!
//! Nothing is played here: [`crate::sound::running`] does it on the thread of the game, and tells through [`Ears`] where one listens
//! from. Without anybody who listens only the texts are worked out.

mod cab;
mod facts;
mod rails;
pub mod speech;

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use rsz_ai::Told;
use rsz_cab::{CabInput, SoundCue};
use rsz_core::glam::DVec3;
use rsz_core::{End, Frame, PlayerId, Rng, VehicleId};
use rsz_events::{Effect, Play, SoundId};
use rsz_input::{Command, Phase};
use rsz_physics::Event;
use rsz_physics::event::{CouplerSound, VehicleSound};
use rsz_physics::types::Side;
use rsz_sim::sim::cabs_heard::MOST_HEARD;
use rsz_sim::{Action, Happening, Simulation};
use rsz_vehicle::animation::mirrors::MirrorMove;
use rsz_vehicle::destination::{Announcement, Spoken, announce};
use rsz_vehicle::world::Sign;
use rsz_vehicle_def::fiz::Couplings;
use rsz_vehicle_def::mmd::SoundSlot;
use rsz_vfs::Vfs;
use rsz_walk::vehicle::OpeningKind;

use crate::content::loudspeakers;

pub use cab::{BookedSound, CabBook, CabNoise, ReceiverNoise};
pub use facts::{Brakes, Devices, Doors, Genset, Power, Run, VehicleNoise};
pub use rails::{RailNoise, nearest_on};
use speech::{Speech, recording};

/// Nothing is heard from farther away than this, metres: a horn of 100 dB.
pub const EARSHOT: f64 = 2750.0;
/// Wheels, relays, doors and the like aren't, from farther than this.
const NEARBY: f64 = 1000.0;
/// What happened is kept for so long, seconds of the world: a picture may come late, and at a high pace many frames go by between two.
const KEPT: f64 = 3.0;
/// The most of it.
const MOST_KEPT: usize = 4096;
/// The rails are looked at in every so many frames: ten times a second.
const RAILS: u64 = 5;
/// The ears are no farther from the feet than this, metres, unless a camera flies.
const AT_THE_FEET: f64 = 4.0;
/// The conductor beside the train is heard this far, metres.
pub const CONDUCTOR_RANGE: f32 = 75.0;
/// The whistle of a person carries along the train to the cab, metres.
pub const WHISTLE_RANGE: f32 = 150.0;
/// His radio reaches this far.
pub const RADIO_RANGE: f64 = 3500.0;
/// A door or a window this near to the head lets the noise of the outside in, metres.
const DRAUGHT: f64 = 2.5;
/// Nobody hears a cab from farther beside its vehicle than this, metres: the loudest of its sounds reach 15 m, and a sound is gone at
/// five times its range at most, through two walls long before.
const CAB_EARSHOT: f64 = 40.0;
/// Who is as near as this to the middle of a cab is in it, metres.
const IN_CAB: f64 = 3.0;
/// The folders of the recordings of a scenery.
const FOLDERS: [&str; 2] = ["scenery/", "sounds/"];

/// Where one listens from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ear {
    /// In the world.
    pub place: DVec3,
    /// The first station of the list of the broadcast receiver \[MHz\].
    pub first_station: Option<f32>,
    /// Somebody is heard on the radio of the cab, so its lamp is lit.
    pub radio_speaks: bool,
}

/// Tells the world where one listens from. Shared by the two threads.
#[derive(Debug, Default)]
pub struct Ears(Mutex<Option<Ear>>);

impl Ears {
    /// Somebody listens from there from now on, or nobody.
    pub fn set(&self, ear: Option<Ear>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = ear;
    }

    /// Where from.
    pub fn get(&self) -> Option<Ear> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A recording of an announcement.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// The chime of the vehicle.
    Chime,
    /// One of the texts the vehicle has.
    Text(Announcement),
    /// The name of a stop, by its file.
    Stop(String),
}

/// Something which happened with a noise.
#[derive(Clone, Debug, PartialEq)]
pub enum Noise {
    /// A device of a vehicle: one with several places sounds at the one of a number, or at all of them. Its volume is a factor.
    Device {
        /// The vehicle.
        vehicle: VehicleId,
        /// The device.
        slot: SoundSlot,
        /// At which of its places.
        at: Option<usize>,
        /// How loud.
        gain: f32,
        /// It ends instead.
        ends: bool,
    },
    /// The relays of a vehicle in a frame, louder than usual or not.
    Relays(VehicleId, VehicleSound, bool),
    /// An end of a vehicle.
    Coupler(VehicleId, End, CouplerSound, bool),
    /// A wheelset went over a joint of the rails, so loud.
    Clatter(VehicleId, usize, f32),
    /// A mirror of the cab in use sets off: that of a side, at an end.
    Mirror(VehicleId, Side, End, MirrorMove),
    /// Somebody opened a door by hand, or shut it, there in the vehicle.
    HandDoor(VehicleId, DVec3, bool),
    /// In the cab of a vehicle.
    Cab(VehicleId, SoundCue),
    /// A sound of the scenery begins or ends; what goes on is in [`NoiseScene::loops`].
    Scenery(SoundId, Play),
    /// Something is said at the doors of a vehicle.
    Announcement(VehicleId, Arc<[Said]>),
    /// The conductor beside a train, there in the vehicle, with this recording.
    Conductor(VehicleId, DVec3, String),
    /// A person who is the conductor of a train blows their whistle, there by the vehicle.
    Whistle(VehicleId, DVec3),
    /// The conductor by radio, from the vehicle on a channel.
    ConductorByRadio(VehicleId, i32, String),
}

/// A noise with its number, by which nobody plays it twice.
#[derive(Clone, Debug, PartialEq)]
pub struct Numbered {
    /// Each has a higher one than those before.
    pub number: u64,
    /// What it is.
    pub noise: Noise,
}

/// What is heard at a moment.
#[derive(Clone, Debug, Default)]
pub struct NoiseScene {
    /// Seconds of the simulation. The same one means that nothing went on.
    pub time: f64,
    /// The vehicles in earshot, by their numbers.
    pub vehicles: Vec<(VehicleId, VehicleNoise)>,
    /// What happened in the last seconds.
    pub happened: Arc<[Numbered]>,
    /// The cabs with somebody at their desk near the listener. That of the player comes first.
    pub cabs: Vec<CabNoise>,
    /// The sounds of the scenery which go on.
    pub loops: Arc<[SoundId]>,
    /// The rails beside the listener.
    pub rails: Arc<RailNoise>,
    /// A window of the cab, or a door near the player, is open.
    pub open: bool,
}

/// What a look at a frame needs beside the simulation.
pub(super) struct Around {
    /// The player.
    pub me: PlayerId,
    /// The feet of the player, and what they are in.
    pub feet: (Frame, DVec3),
}

/// What is kept of a vehicle between two frames.
#[derive(Clone, Copy, Debug, Default)]
struct Before {
    /// The brake holds, for the accelerator.
    holds: bool,
    /// The wipers have sounded on their way out, and on their way back.
    wipers: [bool; 2],
    /// Air moves them.
    air: bool,
    /// It is off the rails.
    derailed: bool,
}

/// Gathers the noises.
pub struct Noises {
    ears: Arc<Ears>,
    files: Vfs,
    seed: u64,
    next: u64,
    kept: VecDeque<(f64, Numbered)>,
    /// Those of this frame which are told together at its end.
    relays: BTreeMap<VehicleId, [(bool, bool); 5]>,
    before: BTreeMap<VehicleId, Before>,
    bench: cab::Bench,
    /// How many sounds of each cab were heard.
    cues: BTreeMap<VehicleId, [u64; 2]>,
    loops: Arc<[SoundId]>,
    hand_doors: BTreeMap<(VehicleId, u16), bool>,
    rails: Arc<RailNoise>,
    speech: Speech,
    scene: Option<Arc<NoiseScene>>,
    /// The vehicle whose receiver was tuned for the first time.
    tuned: Option<VehicleId>,
}

const RELAYS: [VehicleSound; 5] = [
    // a change of the shunts is heard before that of the groups, and this before any other contactor
    VehicleSound::ShuntField,
    VehicleSound::Parallel,
    VehicleSound::Relay,
    VehicleSound::Pneumatic,
    VehicleSound::DoorPermit,
];

/// The file of a sound of the scenery which has several is drawn once, the same for whoever asks.
pub fn drawn(seed: u64, sound: SoundId, count: usize) -> usize {
    let mut rng = Rng::named(seed, &format!("sound {}", sound.0));
    ((rng.unit() * count as f64) as usize).min(count.saturating_sub(1))
}

impl Noises {
    /// For a scenery with these files, whose chances follow from a number.
    pub fn new(ears: Arc<Ears>, files: Vfs, seed: u64) -> Self {
        Self {
            ears,
            files,
            seed,
            next: 1,
            kept: VecDeque::new(),
            relays: BTreeMap::new(),
            before: BTreeMap::new(),
            bench: cab::Bench::default(),
            cues: BTreeMap::new(),
            loops: Arc::default(),
            hand_doors: BTreeMap::new(),
            rails: Arc::default(),
            speech: Speech::default(),
            scene: None,
            tuned: None,
        }
    }

    /// What is heard now. Nothing if nobody listens.
    pub fn scene(&self) -> Option<Arc<NoiseScene>> {
        self.scene.clone()
    }

    /// The texts whose time has come.
    pub fn take_captions(&mut self, simulation: &Simulation) -> Vec<String> {
        self.speech.take(simulation.time())
    }

    fn add(&mut self, now: f64, noise: Noise) {
        let number = self.next;
        self.next += 1;
        self.kept.push_back((now, Numbered { number, noise }));
        if self.kept.len() > MOST_KEPT {
            self.kept.pop_front();
        }
    }

    fn device(&mut self, now: f64, vehicle: VehicleId, slot: SoundSlot, at: Option<usize>, gain: f32) {
        self.add(
            now,
            Noise::Device {
                vehicle,
                slot,
                at,
                gain,
                ends: false,
            },
        );
    }

    /// Takes what happened in a frame, whatever of it has a noise.
    pub(super) fn hear(&mut self, simulation: &Simulation, around: &Around, happening: &Happening) {
        let now = simulation.time();
        match happening {
            Happening::Sound { sound, play } => self.of_scenery(simulation, around, *sound, *play),
            Happening::Driver(telling) => self.of_driver(simulation, around, telling.by, &telling.what),
            _ => {}
        }
        let Some(ear) = self.ears.get() else { return };
        let is_near = |id: VehicleId| {
            let vehicle = simulation.vehicles().vehicle(id);
            vehicle.is_some_and(|vehicle| vehicle.state.frame.position.distance(ear.place) < NEARBY)
        };
        match happening {
            Happening::Vehicle(event) if is_near(event.vehicle) => match &event.event {
                Event::Sound { sound, loud } => {
                    if let Some(at) = RELAYS.iter().position(|own| own == sound) {
                        let relay = &mut self.relays.entry(event.vehicle).or_default()[at];
                        *relay = (true, relay.1 || *loud);
                    }
                }
                Event::CouplerSound { end, sound, loud } => {
                    self.add(now, Noise::Coupler(event.vehicle, *end, *sound, *loud));
                }
                Event::Derailed { .. } | Event::OutOfTheOrdinary
                    if facts::is_derailed(simulation, event.vehicle) =>
                {
                    self.device(now, event.vehicle, SoundSlot::Derailment, None, 1.0);
                }
                _ => {}
            },
            Happening::Sign(id, sign) if is_near(*id) => match sign {
                Sign::Clatter(clatter) => self.add(now, Noise::Clatter(*id, clatter.axle, clatter.volume)),
                Sign::Mirror(side, set_off) => {
                    let body = simulation.vehicles().fleet().vehicle(*id);
                    let occupied = body.map_or(0, |body| body.state.cab.occupied);
                    if occupied != 0 {
                        let end = if occupied > 0 { End::Front } else { End::Rear };
                        self.add(now, Noise::Mirror(*id, *side, end, *set_off));
                    }
                }
                Sign::PantographUp(at) => self.device(now, *id, SoundSlot::PantographUp, Some(*at), 1.0),
                Sign::PantographDown(at) => self.device(now, *id, SoundSlot::PantographDown, Some(*at), 1.0),
                Sign::Arc(at, strength) => {
                    self.device(
                        now,
                        *id,
                        SoundSlot::PantographArc,
                        Some(*at),
                        0.4 + 0.6 * strength,
                    );
                }
                Sign::Hit(..) | Sign::CompartmentLights(_) => {}
            },
            _ => {}
        }
    }

    /// The vehicle in whose cab the player is: at its desk, or beside whoever is there.
    fn cab_around(simulation: &Simulation, around: &Around) -> Option<VehicleId> {
        simulation.desks().of_player(around.me).or_else(|| {
            let (Frame::Vehicle(id), feet) = around.feet else {
                return None;
            };
            let cab = simulation.cab_heard(id)?.cab;
            (cab.middle().as_dvec3().distance(feet) < IN_CAB).then_some(id)
        })
    }

    /// The cabs which are heard: that of the player, and those with somebody at their desk near the ear, the nearest first.
    fn cabs_near(simulation: &Simulation, ear: &Ear, own: Option<VehicleId>) -> Vec<VehicleId> {
        let mut near: Vec<(f64, VehicleId)> = simulation
            .vehicles()
            .vehicles()
            .filter(|vehicle| Some(vehicle.id()) != own && !vehicle.state.waiting)
            .map(|vehicle| {
                let away = vehicle.state.frame.position.distance(ear.place);
                (away - 0.5 * vehicle.stock.definition.length(), vehicle.id())
            })
            .filter(|(away, id)| *away < CAB_EARSHOT && simulation.is_cab_manned(*id))
            .collect();
        near.sort_by(|one, other| one.0.total_cmp(&other.0));
        let near = near.into_iter().map(|(_, id)| id);
        own.into_iter().chain(near).take(MOST_HEARD).collect()
    }

    /// Whether the player hears the radio on a channel, sent from a place and as far as it reaches; under 0 everywhere.
    fn hears_radio(
        simulation: &Simulation,
        around: &Around,
        channel: i32,
        sender: DVec3,
        reach: f64,
    ) -> bool {
        let Some(vehicle) = Self::cab_around(simulation, around) else {
            return false;
        };
        let tuned = simulation
            .cab_heard(vehicle)
            .is_some_and(|cab| cab.sound.channel == channel && cab.sound.volume > 0.0);
        let place = simulation.vehicles().vehicle(vehicle);
        let away = place.map_or(f64::INFINITY, |own| own.state.frame.position.distance(sender));
        tuned && cab::is_radio_on(simulation, vehicle) && (reach <= 0.0 || away <= reach)
    }

    fn of_scenery(&mut self, simulation: &Simulation, around: &Around, sound: SoundId, play: Play) {
        let now = simulation.time();
        let Some(place) = simulation.content().places.sounds.get(sound.0 as usize) else {
            return;
        };
        if play != Play::Loop {
            self.add(now, Noise::Scenery(sound, play));
        }
        let channel = match play {
            Play::Stop => return,
            Play::Radio(channel) => Some(channel),
            Play::Once | Play::Loop => None,
        };
        let file = place.files.get(drawn(self.seed, sound, place.files.len()));
        let hears = match channel {
            Some(channel) => Self::hears_radio(simulation, around, channel, place.position, place.range),
            None => {
                let here = world_place(simulation, around.feet);
                let file = file.map_or("", |file| &**file);
                let range = loudspeakers::reads(place.name.as_deref(), file, place.position, place.range);
                (-1.0..0.0).contains(&range) || here.distance(place.position) <= range.abs()
            }
        };
        if hears && let Some(path) = file.and_then(|name| recording(&self.files, &["", "sounds/"], name)) {
            self.speech.begin(&self.files, &[path], now);
        }
    }

    fn of_driver(&mut self, simulation: &Simulation, around: &Around, by: VehicleId, what: &Told) {
        match what {
            Told::Announcement {
                what,
                station,
                destination,
            } => self.announce(simulation, around, by, *what, (station, destination)),
            Told::DepartureCall {
                timetable,
                channel,
                place,
                person,
            } => {
                let now = simulation.time();
                let Some(position) = simulation
                    .vehicles()
                    .vehicle(by)
                    .map(|vehicle| vehicle.state.frame.position)
                else {
                    return;
                };
                let name = if channel.is_some() {
                    format!("{timetable}radio")
                } else {
                    timetable.clone()
                };
                // a person has none of their own
                let file = (!timetable.is_empty()).then_some(name);
                let file = file.and_then(|name| recording(&self.files, &FOLDERS, &name));
                let Some(file) = file else {
                    if person.is_some() {
                        self.add(now, Noise::Whistle(by, place.unwrap_or_default()));
                    }
                    return;
                };
                let hears = match channel {
                    Some(channel) => {
                        self.add(now, Noise::ConductorByRadio(by, *channel, file.clone()));
                        Self::hears_radio(simulation, around, *channel, position, RADIO_RANGE)
                    }
                    None => {
                        let place = place.unwrap_or_default();
                        self.add(now, Noise::Conductor(by, place, file.clone()));
                        let view = simulation.view().vehicle(by).map(|vehicle| vehicle.pose);
                        let stands = view.map_or(position, |pose| pose.to_parent(place));
                        world_place(simulation, around.feet).distance(stands) <= f64::from(CONDUCTOR_RANGE)
                    }
                };
                if hears {
                    self.speech.begin(&self.files, &[file], now);
                }
            }
            _ => {}
        }
    }

    /// Something is said in all vehicles of a train which have loudspeakers.
    fn announce(
        &mut self,
        simulation: &Simulation,
        around: &Around,
        by: VehicleId,
        what: Announcement,
        (station, destination): (&str, &str),
    ) {
        let now = simulation.time();
        let stop = |what: Announcement| {
            let name = if what == Announcement::Destination {
                destination
            } else {
                station
            };
            recording(&self.files, &["scenery/", "sounds/sip/"], name)
        };
        let of_destination = stop(Announcement::Destination);
        let of_station = stop(what);
        let named = |what: Announcement| {
            let stop = if what == Announcement::Destination {
                &of_destination
            } else {
                &of_station
            };
            stop.clone()
        };
        let world = simulation.vehicles();
        let here = world_place(simulation, around.feet);
        // who rides in another train beside it is behind the walls of both
        let is_elsewhere = matches!(around.feet.0, Frame::Vehicle(own) if !world.same_train(own, by));
        let mut spoken: Option<Vec<String>> = None;
        for (id, _) in world.train(by, End::Front, Couplings::COUPLER) {
            let (Some(vehicle), Some(body)) = (world.vehicle(id), world.fleet().vehicle(id)) else {
                continue;
            };
            let mmd = &vehicle.stock.mmd;
            let voltage = &body.state.electrics.low_voltage;
            if mmd.locations.speakers.is_empty() || !(voltage.power_24v || voltage.power_110v) {
                continue;
            }
            let own = &mmd.sounds.announcements;
            let sound = |what: Announcement| {
                match what {
                    Announcement::Approaching => &own.approaching,
                    Announcement::Current => &own.current,
                    Announcement::Next => &own.next,
                    Announcement::Destination => &own.destination,
                }
                .as_ref()
                .filter(|sound| !sound.is_empty())
            };
            let has_chime = own.chime.as_ref().is_some_and(|chime| !chime.is_empty());
            let parts = announce(
                what,
                has_chime,
                |what| sound(what).is_some(),
                |what| named(what).is_some(),
            );
            let said: Arc<[Said]> = parts
                .iter()
                .filter_map(|part| match part {
                    Spoken::Chime => Some(Said::Chime),
                    Spoken::Text(what) => Some(Said::Text(*what)),
                    Spoken::StopOf(what) => named(*what).map(Said::Stop),
                })
                .collect();
            if said.is_empty() {
                continue;
            }
            let reach = 0.5 * vehicle.stock.definition.length();
            let hears = !is_elsewhere
                && (around.feet.0 == Frame::Vehicle(id)
                    || here.distance(vehicle.state.frame.position) <= reach);
            if hears && spoken.is_none() {
                let folder = &vehicle.stock.folder;
                let file = |part: &Said| match part {
                    Said::Stop(path) => Some(path.clone()),
                    Said::Text(what) => {
                        let name = sound(*what)?.files().first()?.to_string();
                        recording(&self.files, &[folder, "", "sounds/"], &name)
                    }
                    Said::Chime => None,
                };
                spoken = Some(said.iter().filter_map(file).collect());
            }
            // a camera which flies may listen where the feet are not
            let is_shut_out = |ear: Ear| is_elsewhere && ear.place.distance(here) < AT_THE_FEET;
            if self.ears.get().is_some_and(|ear| !is_shut_out(ear)) {
                self.add(now, Noise::Announcement(id, said));
            }
        }
        if let Some(files) = spoken {
            self.speech.begin(&self.files, &files, now);
        }
    }

    /// What the relays did in the frame: the original keeps one flag for all of them, so only the first of the first three is heard.
    fn tell_relays(&mut self, now: f64) {
        for (vehicle, relays) in std::mem::take(&mut self.relays) {
            let loud = relays[..3].iter().any(|relay| relay.1);
            if let Some(at) = relays[..3].iter().position(|relay| relay.0) {
                self.add(now, Noise::Relays(vehicle, RELAYS[at], loud));
            }
            for at in 3..relays.len() {
                if relays[at].0 {
                    self.add(now, Noise::Relays(vehicle, RELAYS[at], relays[at].1));
                }
            }
        }
    }

    /// What begins and ends within a vehicle and isn't told by anybody: the accelerator of its brake, its wipers.
    fn watch(&mut self, simulation: &Simulation, id: VehicleId, now: f64) {
        let Some(body) = simulation.vehicles().fleet().vehicle(id) else {
            return;
        };
        let state = &body.state;
        let is_new = !self.before.contains_key(&id);
        let mut before = self.before.get(&id).copied().unwrap_or_default();
        let brakes = &state.air.brakes;
        let holds = simulation.vehicles().heard(id).is_some_and(|heard| heard.holds);
        if holds && !before.holds && !is_new && brakes.cylinder_pressure < 0.25 {
            // the main valve moves for a braking which begins, and the accelerator with it
            self.device(now, id, SoundSlot::BrakeAccelerator, None, 1.0);
        }
        before.holds = holds;
        let derailed = facts::is_derailed(simulation, id);
        let is_told = simulation
            .vehicles()
            .vehicle(id)
            .is_some_and(|own| own.is_replica());
        if derailed && !before.derailed && !is_new && is_told {
            // of one which moves here its physics tells
            self.device(now, id, SoundSlot::Derailment, None, 1.0);
        }
        before.derailed = derailed;
        let motions = &state.cab.wipers.motions;
        let mut air = false;
        for motion in motions {
            let ways = [
                (motion.stroke_out, motion.at_end, SoundSlot::WiperFromPark),
                (motion.stroke_back, motion.parked, SoundSlot::WiperToPark),
            ];
            for (sounds, (moves, _, slot)) in before.wipers.iter_mut().zip(ways) {
                if moves && !*sounds {
                    *sounds = true;
                    self.device(now, id, slot, None, 1.0);
                }
            }
            for (sounds, (_, done, slot)) in before.wipers.iter_mut().zip(ways) {
                if done && std::mem::take(sounds) {
                    self.add(
                        now,
                        Noise::Device {
                            vehicle: id,
                            slot,
                            at: None,
                            gain: 1.0,
                            ends: true,
                        },
                    );
                }
            }
            air |= motion.moved_by_air;
        }
        if air != before.air {
            before.air = air;
            self.add(
                now,
                Noise::Device {
                    vehicle: id,
                    slot: SoundSlot::WiperAir,
                    at: None,
                    gain: 1.0,
                    ends: !air,
                },
            );
        }
        self.before.insert(id, before);
    }

    fn watch_doors(&mut self, simulation: &Simulation, ear: &Ear, now: f64) {
        let mut open = BTreeMap::new();
        for (vehicle, opening, door) in simulation.folk().doors().iter() {
            open.insert((vehicle, opening), door.open);
        }
        if open == self.hand_doors {
            return;
        }
        let was_open = |key: &(VehicleId, u16)| self.hand_doors.get(key).copied().unwrap_or(false);
        let keys = open.keys().chain(self.hand_doors.keys());
        let moved: std::collections::BTreeSet<_> = keys
            .filter(|key| open.get(key).copied().unwrap_or(false) != was_open(key))
            .map(|key| (*key, !was_open(key)))
            .collect();
        for ((vehicle, opening), opens) in moved {
            let Some(seen) = simulation.view().vehicle(vehicle) else {
                continue;
            };
            if seen.pose.position.distance(ear.place) > NEARBY {
                continue;
            }
            let kind = simulation.view().kind(vehicle).filter(|kind| kind.has_walk());
            let place = kind.and_then(|kind| {
                let form = kind.walk();
                Some(form.openings.get(usize::from(opening))?.center)
            });
            self.add(
                now,
                Noise::HandDoor(vehicle, place.unwrap_or_default() + DVec3::Y, opens),
            );
        }
        self.hand_doors = open;
    }

    /// Whether the noise of the outside comes in to the player: by a window of the cab, or by a door beside them.
    fn is_open(simulation: &Simulation, around: &Around) -> bool {
        let (Frame::Vehicle(id), feet) = around.feet else {
            return false;
        };
        let is_in_cab = Self::cab_around(simulation, around) == Some(id);
        if is_in_cab
            && let Some(heard) = simulation.cab_heard(id)
            && cab::has_open_window(heard.cab)
        {
            return true;
        }
        let kind = simulation.view().kind(id).filter(|kind| kind.has_walk());
        let Some(kind) = kind else { return false };
        let world = simulation.vehicles();
        let openings = (0_u16..).zip(&kind.walk().openings);
        openings
            .filter(|(_, opening)| opening.center.distance(feet) < DRAUGHT)
            .any(|(number, opening)| match opening.kind {
                OpeningKind::Side(side) => {
                    let side = rsz_sim::people::doors::physical(side);
                    world.doors(id, side).openness > 0.3
                }
                OpeningKind::Manual => simulation.folk().doors().openness(id, number) > 0.3,
                OpeningKind::Interior | OpeningKind::Gangway(_) => false,
            })
    }

    fn tune_receiver(&mut self, simulation: &mut Simulation, me: PlayerId, ear: &Ear) {
        let vehicle = simulation.desks().of_player(me);
        if vehicle == self.tuned {
            return;
        }
        self.tuned = vehicle;
        let has_new_one = vehicle
            .and_then(|vehicle| simulation.desks().get(vehicle))
            .is_some_and(|desk| desk.cab.receiver().is_present && !desk.cab.receiver().is_tuned);
        if let Some(station) = ear.first_station.filter(|_| has_new_one) {
            let input = CabInput::with(Command::FmRadioTuneSet, f64::from(station));
            for phase in [Phase::Press, Phase::Release] {
                let _ = simulation.act(
                    me,
                    &Action::Cab {
                        command: input.command,
                        phase,
                        value: input.value,
                    },
                );
            }
        }
    }

    /// The sounds which were started in the cabs. Those from before one came near are over.
    fn hear_cabs(&mut self, simulation: &Simulation, cabs: &[VehicleId], now: f64) {
        self.cues.retain(|id, _| cabs.contains(id));
        for id in cabs {
            let Some(cab) = simulation.cab_heard(*id) else {
                self.cues.remove(id);
                continue;
            };
            let count = cab.cues();
            let Some(before) = self.cues.insert(*id, count) else {
                continue;
            };
            for cue in cab.cues_since(before) {
                match cue.source {
                    rsz_cab::SoundSource::Vehicle(slot) => self.device(now, *id, slot, None, cue.gain),
                    _ => self.add(now, Noise::Cab(*id, *cue)),
                }
            }
        }
    }

    /// The end of a frame: what is heard now, for the scene.
    pub(super) fn frame(&mut self, simulation: &mut Simulation, around: &Around) {
        let now = simulation.time();
        let cab_of = simulation.desks().of_player(around.me);
        let ear = self.ears.get();
        simulation.desks_mut().is_radio_speaking = ear.is_some_and(|ear| ear.radio_speaks);
        let Some(ear) = ear else {
            // nobody listens: nothing is kept
            self.relays.clear();
            self.before.clear();
            self.kept.clear();
            self.bench.keep(&[]);
            self.cues.clear();
            simulation.listen_to_cabs(&[]);
            self.scene = None;
            return;
        };
        self.tune_receiver(simulation, around.me, &ear);
        self.tell_relays(now);
        self.watch_doors(simulation, &ear, now);
        let near_cabs = Self::cabs_near(simulation, &ear, cab_of);
        simulation.listen_to_cabs(&near_cabs);
        self.bench.keep(&near_cabs);
        self.hear_cabs(simulation, &near_cabs, now);

        let mut own_train: Vec<VehicleId> = Vec::new();
        if let Some(own) = Self::cab_around(simulation, around) {
            let train = simulation.vehicles().train(own, End::Front, Couplings::COUPLER);
            own_train.extend(train.into_iter().map(|(id, _)| id));
        }
        let mut vehicles = Vec::new();
        let mut near = Vec::new();
        for vehicle in simulation.vehicles().vehicles() {
            let away = vehicle.state.frame.position.distance_squared(ear.place);
            if vehicle.state.waiting || away > EARSHOT * EARSHOT {
                continue;
            }
            let id = vehicle.id();
            if away < NEARBY * NEARBY {
                near.push(id);
            }
            if let Some(noise) = facts::of(simulation, id, own_train.contains(&id)) {
                vehicles.push((id, noise));
            }
        }
        vehicles.sort_by_key(|(id, _)| *id);
        self.before.retain(|id, _| near.contains(id));
        for id in near {
            self.watch(simulation, id, now);
        }

        let loops: Vec<SoundId> = simulation
            .objects()
            .standing()
            .effects()
            .filter_map(|effect| match effect {
                Effect::Sound {
                    sound,
                    play: Play::Loop,
                } => Some(*sound),
                _ => None,
            })
            .collect();
        if *loops != *self.loops {
            self.loops = loops.into();
        }
        if simulation.frames().is_multiple_of(RAILS) {
            self.rails = Arc::new(rails::look(simulation, ear.place, simulation.frames()));
        }
        while self
            .kept
            .front()
            .is_some_and(|(at, _)| now - at > KEPT || *at > now)
        {
            self.kept.pop_front();
        }
        let last = self.scene.as_ref().map(|scene| &scene.happened);
        let numbers = |all: Option<&Numbered>| all.map(|own| own.number);
        let is_same = last.is_some_and(|last| {
            last.len() == self.kept.len()
                && numbers(last.last()) == numbers(self.kept.back().map(|own| &own.1))
        });
        let happened = match last {
            Some(last) if is_same => Arc::clone(last),
            _ => self.kept.iter().map(|(_, own)| own.clone()).collect(),
        };
        let cabs = near_cabs
            .into_iter()
            .filter_map(|id| self.bench.look(simulation, id, cab_of == Some(id)))
            .collect();
        self.scene = Some(Arc::new(NoiseScene {
            time: now,
            vehicles,
            happened,
            cabs,
            loops: Arc::clone(&self.loops),
            rails: Arc::clone(&self.rails),
            open: Self::is_open(simulation, around),
        }));
    }
}

fn world_place(simulation: &Simulation, (frame, place): (Frame, DVec3)) -> DVec3 {
    let frame = simulation.view().frame(frame);
    frame.map_or(place, |(pose, _)| pose.to_parent(place))
}

#[cfg(test)]
mod heard_tests;
#[cfg(test)]
mod tests;
