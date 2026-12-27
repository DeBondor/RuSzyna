// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp (sound_event::run_), audio/sound.cpp (play_event), simulation/simulation.cpp (radio_message), vehicle/ai/orders.cpp (UpdateObeyTrain)
//! The sounds which stand in the scenery and are played by its events, the conductors, and what is sent by radio.

use std::collections::BTreeMap;

use rsz_audio::{Audio, Placement, Play, SoundDef, SourceId, SourceSetup};
use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_events::{Play as Order, SoundId};
use rsz_scenery::Item;

use super::cab::CabSounds;
use super::voice::reach;
use crate::content::{Content, loudspeakers};
use crate::world::running::noises::{CONDUCTOR_RANGE, RADIO_RANGE, WHISTLE_RANGE, drawn};

/// Played by an event until another one stops it.
const LOOP: Play = Play {
    looping: true,
    exclusive: true,
    event: true,
};
/// Played by an event once.
const ONCE: Play = Play {
    looping: false,
    exclusive: true,
    event: true,
};

/// The whistles of an installation.
const WHISTLES: [&str; 2] = ["gwizdek", "gwizdek02"];

/// A sound of the scenery.
#[derive(Clone, Debug)]
struct Spot {
    position: DVec3,
    /// How far it is heard where it stands.
    range: f32,
    /// The range its author gave: how far it is sent by radio.
    sent: f32,
    /// The file it was given by lot.
    file: Option<String>,
}

/// The sounds of the scenery.
pub struct ScenerySounds {
    spots: Vec<Spot>,
    sources: BTreeMap<SoundId, SourceId>,
    looping: Vec<SoundId>,
    /// The conductors, by their vehicles.
    conductors: BTreeMap<VehicleId, SourceId>,
}

impl ScenerySounds {
    /// Those of a scenery, by their numbers.
    pub fn new(content: &Content) -> Self {
        let mut spots = Vec::new();
        for entry in content.entries.iter() {
            if let Item::Sound(sound) = &entry.item {
                let number = SoundId(spots.len() as u32);
                let own = drawn(content.seed, number, sound.files.len());
                let file = sound.files.get(own).map(ToString::to_string);
                let name = sound.node.name.as_deref();
                let sent = sound.node.range_max;
                let heard =
                    loudspeakers::range(name, file.as_deref().unwrap_or_default(), sound.position, sent);
                spots.push(Spot {
                    position: sound.position,
                    range: heard as f32,
                    sent: sent as f32,
                    file,
                });
            }
        }
        Self {
            spots,
            sources: BTreeMap::new(),
            looping: Vec::new(),
            conductors: BTreeMap::new(),
        }
    }

    fn source(&mut self, audio: &mut Audio, sound: SoundId) -> Option<SourceId> {
        if let Some(known) = self.sources.get(&sound) {
            return Some(*known);
        }
        let spot = self.spots.get(sound.0 as usize)?;
        let source = Self::make(audio, spot, spot.range)?;
        self.sources.insert(sound, source);
        Some(source)
    }

    fn make(audio: &mut Audio, spot: &Spot, range: f32) -> Option<SourceId> {
        let setup = SourceSetup {
            placement: Placement::External,
            ..SourceSetup::at(spot.position, range)
        };
        let file = spot.file.as_deref()?;
        super::made_world::provide_scenery(audio, file);
        Some(audio.add(&SoundDef::single(file), setup))
    }

    /// The simulation went on, and these sounds are to go on.
    pub fn step(&mut self, audio: &mut Audio, loops: &[SoundId], ear: DVec3) {
        for ended in std::mem::take(&mut self.looping) {
            if loops.contains(&ended)
                && self
                    .spots
                    .get(ended.0 as usize)
                    .is_some_and(|spot| ear.distance(spot.position) <= 1.5 * reach(spot.range))
            {
                self.looping.push(ended);
            } else if let Some(source) = self.sources.get(&ended) {
                audio.stop(*source, false);
            }
        }
        for sound in loops {
            let Some(spot) = self.spots.get(sound.0 as usize) else {
                continue;
            };
            if ear.distance(spot.position) > reach(spot.range) {
                continue;
            }
            if let Some(source) = self.source(audio, *sound) {
                audio.play(source, LOOP);
                if !self.looping.contains(sound) {
                    self.looping.push(*sound);
                }
            }
        }
        let looping = &self.looping;
        self.sources.retain(|sound, source| {
            let stays = looping.contains(sound) || audio.is_playing(*source);
            if !stays {
                audio.remove(*source);
            }
            stays
        });
        self.conductors.retain(|_, source| {
            let plays = audio.is_playing(*source);
            if !plays {
                audio.remove(*source);
            }
            plays
        });
    }

    /// An event plays a sound or stops it.
    pub fn play(&mut self, audio: &mut Audio, cab: &mut CabSounds, sound: SoundId, order: Order) {
        match order {
            Order::Stop => {
                if let Some(source) = self.sources.get(&sound) {
                    audio.stop(*source, false);
                }
            }
            Order::Once => {
                if let Some(source) = self.source(audio, sound) {
                    audio.play(source, ONCE);
                }
            }
            Order::Radio(channel) => {
                let spot = self.spots.get(sound.0 as usize);
                if let Some(source) = spot.and_then(|spot| Self::make(audio, spot, spot.sent)) {
                    // the radio has a copy of its own
                    cab.receive(audio, source, channel);
                    audio.remove(source);
                }
            }
            // what goes on is told as a state
            Order::Loop => {}
        }
    }

    /// The conductor beside a train gives the signal to go.
    pub fn conductor(&mut self, audio: &mut Audio, vehicle: VehicleId, place: DVec3, file: &str) {
        if let Some(before) = self.conductors.remove(&vehicle) {
            audio.remove(before);
        }
        let setup = SourceSetup {
            owner: Some(vehicle),
            placement: Placement::External,
            range: CONDUCTOR_RANGE,
            offset: place,
            ..SourceSetup::default()
        };
        let source = audio.add(&SoundDef::single(file), setup);
        audio.play(source, Play::EXCLUSIVE);
        self.conductors.insert(vehicle, source);
    }

    /// A person gives the signal without a recording: they blow a whistle.
    pub fn whistle(&mut self, audio: &mut Audio, vehicle: VehicleId, place: DVec3) {
        if let Some(before) = self.conductors.remove(&vehicle) {
            audio.remove(before);
        }
        let setup = SourceSetup {
            owner: Some(vehicle),
            placement: Placement::External,
            range: WHISTLE_RANGE,
            offset: place,
            ..SourceSetup::default()
        };
        // each has a whistle of their own
        let first = vehicle.0 as usize % WHISTLES.len();
        let whistles = WHISTLES.iter().cycle().skip(first).take(WHISTLES.len());
        let source = whistles
            .into_iter()
            .find_map(|name| super::recording(audio, name, setup.clone()));
        let Some(source) = source else { return };
        audio.play(source, Play::EXCLUSIVE);
        self.conductors.insert(vehicle, source);
    }

    /// He gives it by radio, from a place.
    pub fn conductor_by_radio(
        audio: &mut Audio,
        cab: &mut CabSounds,
        place: DVec3,
        channel: i32,
        file: &str,
    ) {
        let setup = SourceSetup {
            placement: Placement::Internal,
            ..SourceSetup::at(place, RADIO_RANGE as f32)
        };
        let source = audio.add(&SoundDef::single(file), setup);
        cab.receive(audio, source, channel);
        audio.remove(source);
    }

    /// The sounds which are heard.
    pub fn playing(&self, audio: &Audio) -> Vec<String> {
        let spots = self.sources.iter().map(|(sound, source)| {
            let file = self
                .spots
                .get(sound.0 as usize)
                .and_then(|spot| spot.file.as_deref());
            (
                format!("scenery {} {}", sound.0, file.unwrap_or_default()),
                source,
            )
        });
        let conductors = self.conductors.iter();
        let conductors = conductors.map(|(id, source)| (format!("{} conductor", id.0), source));
        spots
            .chain(conductors)
            .filter(|(_, source)| audio.is_playing(**source))
            .map(|(name, _)| name)
            .collect()
    }
}
