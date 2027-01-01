// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/sounds.cpp, vehicle/dynamic/mmd.cpp (where the sounds are), vehicle/dynamic/destinations.cpp (announce)
//! The sounds of the vehicles. Each vehicle in earshot has a [`Rig`]: the sources of its devices, made as one comes near enough to
//! hear them, and what the rules of the original remember of it. The rules go on whenever the simulation does, which is fifty times
//! a second whatever the pictures do; what the original does by the picture is taken for sixty of them.

mod body;
mod brakes;
mod power;
mod steam;

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::Arc;

use rsz_audio::{Audio, Play, ProofingTable, SourceId, SourceSetup};
use rsz_core::glam::DVec3;
use rsz_core::{Rng, VehicleId};
use rsz_physics::types::Side;
use rsz_vehicle::destination::Announcement;
use rsz_vehicle::world::Stock;
use rsz_vehicle_def::mmd::{Places, SoundSlot};
use rsz_vehicle_def::sound::{Choice, Placement as At, SoundDef};

use super::made_world;
use super::recorded;
use super::voice::{self, Voice};
use crate::world::Heard;
use crate::world::running::noises::{Noise, NoiseScene, Said, VehicleNoise};
use crate::world::scene::Scene;

/// So many sources are made for a look at most, so that a train coming near doesn't hold up a picture.
const MOST_MADE: usize = 6;
/// The pictures of a second the original takes for granted where it eases something by the picture.
const PICTURES: f64 = 60.0;
/// The doors of a vehicle without a sound for them are heard so far, metres.
const DOOR_RANGE: f32 = 25.0;
/// The strokes of a wiper, out and back, and how far one without a sound of its own is heard, metres. It has the usual ones of an
/// installation.
const WIPER_STROKES: [SoundSlot; 2] = [SoundSlot::WiperFromPark, SoundSlot::WiperToPark];
const WIPER_FILES: [&str; 2] = ["8522_motorak_wiper_from_park", "8522_motorak_wiper_to_park"];
const WIPER_RANGE: f32 = 8.0;
/// The arcs of a pantograph are heard so far, metres.
const ARC_RANGE: f32 = 250.0;
/// The pitch of an arc, and how much of it is by chance; its volume, and how much of that is by its strength (`pantograph_arcing`).
const ARC_PITCH: [f64; 2] = [0.85, 0.3];
const ARC_GAIN: [f64; 2] = [0.4, 0.6];

fn lerp(from: f64, to: f64, share: f64) -> f64 {
    from + (to - from) * share
}

fn share_of(part: f64, whole: f64) -> f64 {
    let share = part / whole;
    if share.is_finite() { share } else { 0.0 }
}

/// What the rules of a look have to know beside the vehicle.
#[derive(Clone, Copy, Debug)]
pub struct Tick {
    /// Seconds of the simulation since the last one.
    pub dt: f64,
    /// Where one listens from, in the world.
    pub ear: DVec3,
    /// One looks from outside of all vehicles.
    pub outside: bool,
    /// One sits in a closed cab which has a noise of its own for the wheels.
    pub cab_runs: bool,
}

impl Tick {
    /// What a share the original takes with each picture comes to in this time.
    fn share(&self, of_picture: f64) -> f64 {
        1.0 - rsz_core::math::pow(1.0 - of_picture, self.dt * PICTURES)
    }
}

/// What the rules remember.
#[derive(Debug)]
struct Memory {
    power: power::Memory,
    brakes: brakes::Memory,
    body: body::Memory,
}

/// A thing whose sources aren't made yet.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Device(SoundSlot),
    Wheels,
}

/// The sounds of a vehicle.
pub struct Rig {
    vehicle: VehicleId,
    stock: Arc<Stock>,
    /// By the slots, one for each of the places of the device.
    voices: Vec<Vec<Voice>>,
    wheels: Vec<Option<Voice>>,
    /// What isn't made yet, and how near one has to be for it; the nearest first.
    waiting: Vec<(f64, Part)>,
    memory: Memory,
    /// What is still to be said at the doors, and what is said now.
    said: VecDeque<Said>,
    saying: Option<SourceId>,
    /// The doors of a side which move without a sound of their own, and whether they open.
    door_moves: Option<(Side, bool)>,
    /// Sources which go as soon as they have sounded.
    passing: Vec<SourceId>,
}

/// The proofing of the walls of a vehicle.
pub fn proofing(stock: &Stock) -> ProofingTable {
    let own = &stock.mmd.internal.soundproofing;
    ProofingTable {
        internal: own.internal,
        engine: own.engine,
        external: own.external,
        external_ambient: own.ambient,
        custom: own.custom,
    }
}

impl Rig {
    fn new(vehicle: VehicleId, stock: &Arc<Stock>) -> Self {
        let sounds = &stock.mmd.sounds;
        let mut waiting: Vec<(f64, Part)> = sounds
            .devices
            .iter()
            .filter(|(_, device)| !device.sound.is_empty())
            .map(|(slot, device)| (range_of(&device.sound), Part::Device(*slot)))
            .collect();
        let of_wheels = sounds.wheel_clatter.iter().map(|wheel| range_of(&wheel.sound));
        if let Some(reach) = of_wheels.reduce(f64::max) {
            waiting.push((reach, Part::Wheels));
        }
        // those of the pantographs are made without a file of their own
        let has_arcs = !stock.parts.pantographs.is_empty()
            && sounds
                .get(SoundSlot::PantographArc)
                .is_none_or(|own| own.sound.is_empty());
        if has_arcs {
            waiting.push((voice::reach(ARC_RANGE), Part::Device(SoundSlot::PantographArc)));
        }
        // and those of the wipers
        if stock.parts.wipers > 0 {
            let is_silent = |slot: &SoundSlot| sounds.get(*slot).is_none_or(|own| own.sound.is_empty());
            let strokes = WIPER_STROKES.into_iter().filter(is_silent);
            waiting.extend(strokes.map(|slot| (voice::reach(WIPER_RANGE), Part::Device(slot))));
        }
        waiting.sort_by(|one, other| one.0.total_cmp(&other.0));
        Self {
            vehicle,
            stock: Arc::clone(stock),
            voices: (0..SoundSlot::all().count()).map(|_| Vec::new()).collect(),
            wheels: Vec::new(),
            waiting,
            memory: Memory {
                power: power::Memory::new(&format!("{}", vehicle.0)),
                brakes: brakes::Memory::default(),
                body: body::Memory::default(),
            },
            said: VecDeque::new(),
            saying: None,
            door_moves: None,
            passing: Vec::new(),
        }
    }

    /// The voices of a device.
    fn of(&mut self, slot: SoundSlot) -> &mut [Voice] {
        self.voices
            .get_mut(slot as usize)
            .map_or(&mut [], |voices| voices.as_mut_slice())
    }

    fn first(&self, slot: SoundSlot) -> Option<&Voice> {
        self.voices.get(slot as usize)?.first()
    }

    fn stop(&mut self, audio: &mut Audio, slot: SoundSlot) {
        for voice in self.of(slot) {
            voice.stop(audio);
        }
    }

    fn exclusive(&mut self, audio: &mut Audio, slot: SoundSlot) {
        for voice in self.of(slot) {
            voice.exclusive(audio);
        }
    }

    fn hold_if(&mut self, audio: &mut Audio, slot: SoundSlot, goes_on: bool) {
        for voice in self.of(slot) {
            voice.hold_if(audio, goes_on);
        }
    }

    /// A sound which has ended begins with its first recording the next time.
    fn rewind(&mut self, audio: &mut Audio, slot: SoundSlot) {
        for voice in self.of(slot) {
            if voice.is_on && !audio.is_playing(voice.id) {
                voice.stop(audio);
            }
        }
    }

    /// Makes the sources one is near enough for. Gives how many.
    fn grow(&mut self, audio: &mut Audio, away: f64, most: usize) -> usize {
        let mut made = 0;
        while made < most
            && let Some((reach, part)) = self.waiting.last().copied()
            && away <= reach
        {
            self.waiting.pop();
            made += self.make(audio, part);
        }
        made
    }

    fn make(&mut self, audio: &mut Audio, part: Part) -> usize {
        let stock = Arc::clone(&self.stock);
        let place = |place: [f32; 3]| DVec3::from(place.map(f64::from));
        let setup = |offset: DVec3| SourceSetup {
            offset,
            ..SourceSetup::on(self.vehicle, &stock.folder, rsz_audio::Placement::General, 50.0)
        };
        let sounds = &stock.mmd.sounds;
        match part {
            Part::Wheels => {
                for wheel in &sounds.wheel_clatter {
                    made_world::provide(audio, &stock.folder, &wheel.sound);
                    let at = DVec3::new(0.0, 0.0, f64::from(wheel.along));
                    let voice = Voice::new(audio, &wheel.sound, setup(at));
                    self.wheels.push(voice);
                }
                self.wheels.len()
            }
            Part::Device(slot) => {
                let device = sounds.get(slot).filter(|device| !device.sound.is_empty());
                let own;
                let (sound, places) = match device {
                    Some(device) => (&device.sound, Some(&device.places)),
                    None => {
                        own = usual(audio, slot);
                        (&own, None)
                    }
                };
                made_world::provide(audio, &stock.folder, sound);
                let offsets: Vec<DVec3> = match places {
                    Some(Places::At(places)) => places.iter().map(|own| place(*own)).collect(),
                    None if WIPER_STROKES.contains(&slot) => {
                        // below the glass of each end
                        let end = (stock.definition.length() * 0.5 - 0.8).max(0.0);
                        vec![DVec3::new(0.0, 2.2, end), DVec3::new(0.0, 2.2, -end)]
                    }
                    Some(Places::Pantographs(_)) | None => {
                        let all = stock.parts.pantographs.iter();
                        all.map(|own| DVec3::new(0.0, own.place.y, own.place.z)).collect()
                    }
                };
                let made: Vec<Voice> = offsets
                    .into_iter()
                    .filter_map(|offset| Voice::new(audio, sound, setup(offset)))
                    .collect();
                let count = made.len();
                if let Some(voices) = self.voices.get_mut(slot as usize) {
                    *voices = made;
                }
                count.max(1)
            }
        }
    }

    fn step(&mut self, audio: &mut Audio, now: &VehicleNoise, tick: &Tick) {
        self.power(audio, now, tick);
        self.devices(audio, now);
        self.brakes(audio, now, tick);
        self.body(audio, now, tick);
        self.speak(audio, now);
        self.passing.retain(|source| {
            let plays = audio.is_playing(*source);
            if !plays {
                audio.remove(*source);
            }
            plays
        });
    }

    fn own_door(&mut self, audio: &mut Audio, place: DVec3, opens: bool) {
        let setup = SourceSetup {
            owner: Some(self.vehicle),
            offset: place,
            range: DOOR_RANGE,
            ..SourceSetup::default()
        };
        if let Some(source) = super::door(audio, opens, setup) {
            audio.play(source, Play::ONCE);
            self.passing.push(source);
        }
    }

    /// The announcements, one after another as long as there is voltage.
    fn speak(&mut self, audio: &mut Audio, now: &VehicleNoise) {
        if !now.devices.voltage {
            self.said.clear();
            if let Some(source) = self.saying.take() {
                audio.remove(source);
            }
            return;
        }
        if self.saying.is_some_and(|source| audio.is_playing(source)) {
            return;
        }
        if let Some(source) = self.saying.take() {
            audio.remove(source);
        }
        let Some(said) = self.said.pop_front() else { return };
        let own = &self.stock.mmd.sounds.announcements;
        let sound = match &said {
            Said::Chime => own.chime.clone(),
            Said::Text(Announcement::Approaching) => own.approaching.clone(),
            Said::Text(Announcement::Current) => own.current.clone(),
            Said::Text(Announcement::Next) => own.next.clone(),
            Said::Text(Announcement::Destination) => own.destination.clone(),
            Said::Stop(path) => Some(SoundDef {
                placement: Some(At::Engine),
                soundproofing: own.soundproofing,
                ..SoundDef::single(path)
            }),
        };
        let Some(sound) = sound else { return };
        // heard alike in the whole vehicle, whatever the sound says of its range
        let reach = -(0.5 * self.stock.definition.length()) as f32;
        let setup = SourceSetup::on(
            self.vehicle,
            &self.stock.folder,
            rsz_audio::Placement::Engine,
            reach,
        );
        let source = audio.add(&voice::definition(&sound), setup);
        audio.set_range(source, reach);
        audio.play(source, Play::ONCE);
        self.saying = Some(source);
    }

    /// Something happened.
    fn hear(&mut self, audio: &mut Audio, now: &VehicleNoise, noise: &Noise) {
        match noise {
            Noise::Device {
                slot, at, gain, ends, ..
            } => {
                let goes_on = *slot == SoundSlot::WiperAir;
                for (number, voice) in self.of(*slot).iter_mut().enumerate() {
                    if at.is_some_and(|at| at != number) {
                        continue;
                    }
                    if *ends {
                        voice.stop(audio);
                        continue;
                    }
                    voice.set_gain(audio, f64::from(*gain));
                    if goes_on {
                        voice.hold(audio);
                    } else {
                        voice.exclusive(audio);
                    }
                }
            }
            Noise::Relays(_, sound, loud) => self.relay(audio, now, *sound, *loud),
            Noise::Coupler(_, end, sound, loud) => self.coupler(audio, *end, *sound, *loud),
            Noise::Clatter(_, axle, volume) => self.clatter(audio, now, *axle, *volume),
            Noise::Mirror(_, side, end, set_off) => self.mirror(audio, now, (*side, *end), *set_off),
            Noise::HandDoor(_, place, opens) => self.own_door(audio, *place, *opens),
            Noise::Announcement(_, said) => self.said.extend(said.iter().cloned()),
            _ => {}
        }
    }

    /// An arc strikes at a pantograph, each with a pitch of its own and over the one before.
    fn arc(&mut self, audio: &mut Audio, at: usize, gain: f64, chance: f64) {
        if let Some(voice) = self.of(SoundSlot::PantographArc).get_mut(at) {
            voice.set(audio, gain, ARC_PITCH[0] + ARC_PITCH[1] * chance);
            voice.once(audio);
        }
    }

    /// The vehicle is gone, or too far.
    fn remove(&mut self, audio: &mut Audio) {
        let voices = self.voices.iter().flatten();
        for voice in voices.chain(self.wheels.iter().flatten()) {
            audio.remove(voice.id);
        }
        for source in self.passing.drain(..).chain(self.saying.take()) {
            audio.remove(source);
        }
    }
}

/// The sound of a device whose vehicle has none for it: a wiper, or the arc of a pantograph. An empty one if there is no recording.
fn usual(audio: &mut Audio, slot: SoundSlot) -> SoundDef {
    if let Some(stroke) = WIPER_STROKES.iter().position(|own| *own == slot) {
        let name = WIPER_FILES[stroke];
        if audio.bank().find_file(name, None).is_none() {
            return SoundDef::default();
        }
        return SoundDef {
            placement: Some(At::Internal),
            range: Some(WIPER_RANGE),
            ..SoundDef::single(name)
        };
    }
    let arcs = recorded::samples(audio.bank(), "arc").len();
    let arcs = (0..arcs).map(|number| Choice::One(recorded::name("arc", number)));
    SoundDef {
        main: Some(Choice::Any(arcs.collect())),
        placement: Some(At::External),
        range: Some(ARC_RANGE),
        ..SoundDef::default()
    }
}

fn range_of(sound: &SoundDef) -> f64 {
    voice::reach(sound.range.unwrap_or(50.0))
}

/// The vehicle a noise is of.
fn vehicle_of(noise: &Noise) -> Option<VehicleId> {
    match noise {
        Noise::Device { vehicle, .. }
        | Noise::Relays(vehicle, ..)
        | Noise::Coupler(vehicle, ..)
        | Noise::Clatter(vehicle, ..)
        | Noise::Mirror(vehicle, ..)
        | Noise::HandDoor(vehicle, ..)
        | Noise::Announcement(vehicle, _) => Some(*vehicle),
        _ => None,
    }
}

/// An arc which struck at a pantograph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcStruck {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// Which of its pantographs.
    pub pantograph: usize,
    /// From 0 to 1.
    pub strength: f32,
}

/// All vehicles in earshot.
pub struct Trains {
    rigs: BTreeMap<VehicleId, Rig>,
    chance: Rng,
    /// The pictures tell of the arcs, so those of the simulation are the same ones once more.
    is_told_arcs: bool,
}

impl Default for Trains {
    fn default() -> Self {
        Self {
            rigs: BTreeMap::new(),
            // by chance only for the ear: nothing depends on it
            chance: Rng::named(0, "arcs"),
            is_told_arcs: false,
        }
    }
}

impl Trains {
    /// Tells the mixer where the vehicles are, for every picture.
    pub fn place(&self, audio: &mut Audio, scene: &Scene, noises: &NoiseScene) {
        for (id, noise) in &noises.vehicles {
            if self.rigs.contains_key(id)
                && let Some(vehicle) = scene.vehicle(*id)
            {
                audio.set_carrier(*id, vehicle.motion.pose, proofing(&noise.stock));
            }
        }
    }

    /// The simulation went on.
    pub fn step(&mut self, audio: &mut Audio, scene: &Scene, noises: &NoiseScene, tick: &Tick) {
        let there: HashSet<VehicleId> = noises.vehicles.iter().map(|(id, _)| *id).collect();
        self.rigs.retain(|id, rig| {
            let stays = there.contains(id) && scene.vehicle(*id).is_some();
            if !stays {
                rig.remove(audio);
                audio.remove_carrier(*id);
            }
            stays
        });
        let mut near: Vec<(f64, usize)> = Vec::with_capacity(noises.vehicles.len());
        for (at, (id, noise)) in noises.vehicles.iter().enumerate() {
            let Some(vehicle) = scene.vehicle(*id) else {
                continue;
            };
            let away =
                vehicle.motion.pose.position.distance(tick.ear) - 0.5 * noise.stock.definition.length();
            let rig = self.rigs.entry(*id);
            let rig = rig.or_insert_with(|| Rig::new(*id, &noise.stock));
            if !Arc::ptr_eq(&rig.stock, &noise.stock) {
                // another vehicle has the number of one which is gone
                rig.remove(audio);
                *rig = Rig::new(*id, &noise.stock);
            }
            near.push((away, at));
        }
        self.place(audio, scene, noises);
        near.sort_by(|one, other| one.0.total_cmp(&other.0));
        let mut left = MOST_MADE;
        for (away, at) in near {
            let (id, noise) = &noises.vehicles[at];
            let Some(rig) = self.rigs.get_mut(id) else {
                continue;
            };
            left = left.saturating_sub(rig.grow(audio, away, left));
            rig.step(audio, noise, tick);
        }
    }

    /// The arcs which struck since the last picture. From the first call on, also one without any, the arcs are told in this way only.
    pub fn arcs(&mut self, audio: &mut Audio, struck: impl IntoIterator<Item = ArcStruck>) {
        self.is_told_arcs = true;
        for own in struck {
            let gain = ARC_GAIN[0] + ARC_GAIN[1] * f64::from(own.strength.clamp(0.0, 1.0));
            if let Some(rig) = self.rigs.get_mut(&own.vehicle) {
                rig.arc(audio, own.pantograph, gain, self.chance.unit());
            }
        }
    }

    /// Whether a source is a device or a wheel of a vehicle, and not what is said at its doors.
    pub fn owns(&self, source: SourceId) -> bool {
        self.rigs.values().any(|rig| {
            let wheels = rig.wheels.iter().flatten();
            let mut own = rig.voices.iter().flatten().chain(wheels);
            own.any(|voice| voice.id == source)
        })
    }

    /// Something happened to a vehicle.
    pub fn hear(&mut self, audio: &mut Audio, noises: &NoiseScene, noise: &Noise) {
        if let Noise::Device {
            vehicle,
            slot: SoundSlot::PantographArc,
            at: Some(at),
            gain,
            ends: false,
        } = noise
        {
            if let Some(rig) = self.rigs.get_mut(vehicle).filter(|_| !self.is_told_arcs) {
                rig.arc(audio, *at, f64::from(*gain), self.chance.unit());
            }
            return;
        }
        let Some(id) = vehicle_of(noise) else { return };
        let now = noises.vehicles.binary_search_by_key(&id, |(own, _)| *own);
        if let (Some(rig), Ok(at)) = (self.rigs.get_mut(&id), now) {
            rig.hear(audio, &noises.vehicles[at].1, noise);
        }
    }

    /// The sources of what goes on or still sounds, with their vehicles and their names.
    pub(super) fn sources(&self, audio: &Audio) -> Vec<(VehicleId, &'static str, SourceId, [f32; 2])> {
        let mut all = Vec::new();
        for (id, rig) in &self.rigs {
            let voices = SoundSlot::all().zip(&rig.voices);
            let devices =
                voices.flat_map(|(slot, voices)| voices.iter().map(move |voice| (slot.key(), voice)));
            let wheels = rig.wheels.iter().flatten().map(|voice| ("wheel_clatter:", voice));
            all.extend(
                devices
                    .chain(wheels)
                    .map(|(name, voice)| (*id, name, voice.id, voice.level)),
            );
            for (what, sources) in [
                ("door by hand", &rig.passing[..]),
                ("announcement", rig.saying.as_slice()),
            ] {
                all.extend(sources.iter().map(|source| (*id, what, *source, [1.0; 2])));
            }
        }
        all.retain(|(_, _, source, _)| audio.is_playing(*source));
        all
    }

    /// What goes on or still sounds.
    pub fn playing(&self, audio: &Audio) -> Vec<Heard> {
        let sources = self.sources(audio).into_iter();
        sources
            .map(|(id, what, _, level)| Heard {
                source: format!("{} {what}", id.0),
                level,
            })
            .collect()
    }
}
