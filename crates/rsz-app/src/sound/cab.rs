// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/sounds.cpp, vehicle/cab/train.cpp (radio_message)
//! The sounds of the cabs with somebody at their desk, their radios and their broadcast receivers: of the one the player works in, and of
//! those near to them. What plays is worked out by `rsz_cab`; here it is played, and what one who isn't shut in the cab doesn't hear is
//! left out. How much of the rest comes through the walls is up to the mixer.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_audio::{Audio, CabRadio, FmRadio, FmState, RadioState, SourceId, SourceSetup, Speaker, Station};
use rsz_cab::{SoundCue, SoundSource};
use rsz_core::VehicleId;
use rsz_vehicle_def::cab::{CabSound, FmRadio as Kind};

use super::made_world;
use super::voice::Voice;
use crate::world::running::noises::{CabBook, CabNoise, ReceiverNoise};

/// The broadcast receiver is heard this far, metres.
const RECEIVER_RANGE: f32 = 15.0;
/// So many sources are made for a look at most.
const MOST_MADE: usize = 6;

/// What is only heard shut in the cab: outside there is the thing itself.
fn is_of_riding(sound: CabSound) -> bool {
    matches!(
        sound,
        CabSound::RunningNoise
            | CabSound::HuntingNoise
            | CabSound::ResonanceNoise
            | CabSound::Wind
            | CabSound::Rain
    )
}

/// A cab somebody works in, with its sources.
struct Desk {
    /// The player is the one.
    own: bool,
    vehicle: VehicleId,
    book: Arc<CabBook>,
    folder: String,
    waiting: Vec<SoundSource>,
    voices: HashMap<SoundSource, Voice>,
    radio: CabRadio,
    state: RadioState,
    /// Somebody speaks on the channel of the radio.
    speaks: bool,
    receiver: Option<FmRadio>,
}

/// The sounds of the cabs.
#[derive(Default)]
pub struct CabSounds {
    desks: Vec<Desk>,
    stations: Vec<Station>,
}

impl CabSounds {
    /// With the stations of the broadcast receiver, from the list of the player.
    pub fn new(stations: Vec<Station>) -> Self {
        Self {
            desks: Vec::new(),
            stations,
        }
    }

    /// With another list from now on. The receivers there are begin anew.
    pub fn set_stations(&mut self, audio: &mut Audio, stations: Vec<Station>) {
        self.stations = stations;
        for desk in &mut self.desks {
            if let Some(mut receiver) = desk.receiver.take() {
                receiver.update(audio, &FmState::default(), 0.0);
            }
        }
    }

    /// Whether a source is a sound of a cab itself, and not what its radio plays on.
    pub fn owns(&self, source: SourceId) -> bool {
        let mut voices = self.desks.iter().flat_map(|desk| desk.voices.values());
        voices.any(|voice| voice.id == source)
    }

    /// The frequency of the first station of the list \[MHz\].
    pub fn first_station(&self) -> Option<f32> {
        self.stations.first().map(|station| station.frequency)
    }

    /// Follows the player from cab to cab, and makes the sounds of those which are heard.
    fn follow(&mut self, audio: &mut Audio, now: &[(&CabNoise, &str, bool)]) {
        self.desks.retain_mut(|desk| {
            let stays = now
                .iter()
                .any(|(now, ..)| desk.vehicle == now.vehicle && Arc::ptr_eq(&desk.book, &now.book));
            if !stays {
                desk.leave(audio);
            }
            stays
        });
        for (now, folder, _) in now {
            if self.desks.iter().any(|desk| desk.vehicle == now.vehicle) {
                continue;
            }
            // the last ones are made first: what calls the driver and goes on before the clicks of the switches
            let mut waiting: Vec<SoundSource> = now.book.sounds.keys().copied().collect();
            waiting.sort_by_key(|source| matches!(source, SoundSource::Cab(_)));
            self.desks.push(Desk {
                own: now.own,
                vehicle: now.vehicle,
                book: Arc::clone(&now.book),
                folder: (*folder).to_owned(),
                waiting,
                voices: HashMap::new(),
                radio: CabRadio::new(now.vehicle, now.book.radio.as_dvec3()),
                state: RadioState::default(),
                speaks: false,
                receiver: None,
            });
        }
    }

    /// The simulation went on. With each cab comes the folder of its vehicle, and whether one listens in it with its windows shut;
    /// `outside` is whether one looks from outside of all vehicles.
    pub fn step(&mut self, audio: &mut Audio, cabs: &[(&CabNoise, &str, bool)], outside: bool) {
        self.follow(audio, cabs);
        for (now, _, shut) in cabs {
            let desk = self.desks.iter_mut().find(|desk| desk.vehicle == now.vehicle);
            if let Some(desk) = desk {
                desk.own = now.own;
                desk.grow(audio);
                desk.step(audio, now, (*shut, outside));
            }
        }
    }

    /// Whether somebody is heard on the radio of the player's cab.
    pub fn speaks(&self) -> bool {
        self.desks.iter().any(|desk| desk.own && desk.speaks)
    }

    /// Goes on with the receivers, for every picture.
    pub fn play(&mut self, audio: &mut Audio, cabs: &[CabNoise], dt: f64) {
        for desk in &mut self.desks {
            let now = cabs.iter().find(|now| now.vehicle == desk.vehicle);
            if let Some(state) = now.and_then(|now| now.receiver) {
                desk.listen(audio, &self.stations, state, dt);
            }
        }
    }

    /// A control, a lamp or a device of the cab of a vehicle sounds once.
    pub fn cue(&mut self, audio: &mut Audio, vehicle: VehicleId, cue: &SoundCue) {
        let desk = self.desks.iter_mut().find(|desk| desk.vehicle == vehicle);
        let Some(voice) = desk.and_then(|desk| desk.voices.get_mut(&cue.source)) else {
            return;
        };
        // the original gives a pitch only to those of the devices
        let is_of_device = matches!(
            cue.source,
            SoundSource::Cab(CabSound::DistanceCounter | CabSound::EtcsInfo | CabSound::EtcsOverspeed)
        );
        let pitch = if is_of_device { voice.pitch_at(1.0) } else { 1.0 };
        voice.set(audio, f64::from(cue.gain), pitch);
        if cue.is_exclusive {
            voice.exclusive(audio);
        } else {
            voice.once(audio);
        }
    }

    /// Something is sent on a channel, by a source which may be gone afterwards. Whether the radio of a cab received it.
    pub fn receive(&mut self, audio: &mut Audio, message: SourceId, channel: i32) -> bool {
        let mut is_received = false;
        for desk in &mut self.desks {
            is_received |= desk.radio.receive(audio, message, channel, &desk.state);
        }
        is_received
    }

    /// The sources of the sounds which are played, with the names of the sounds, their volume and pitch.
    pub(super) fn sources(&self, audio: &Audio) -> Vec<(VehicleId, String, SourceId, [f32; 2])> {
        let voices = self.desks.iter().flat_map(|desk| {
            let voices = desk.voices.iter();
            voices.map(move |(source, voice)| (desk.vehicle, source, voice))
        });
        voices
            .filter(|(.., voice)| audio.is_playing(voice.id))
            .map(|(vehicle, source, voice)| {
                let name = match source {
                    SoundSource::Cab(sound) => sound.key().to_owned(),
                    other => format!("{other:?}"),
                };
                (vehicle, name, voice.id, voice.level)
            })
            .collect()
    }

    /// The keys of the sounds which are heard, with their volume and pitch: those of the player's cab as they are, those of others with
    /// the number of their vehicle before them.
    pub fn playing(&self, audio: &Audio) -> Vec<(String, [f32; 2])> {
        let own = self.desks.iter().find(|desk| desk.own).map(|desk| desk.vehicle);
        let named = |vehicle: VehicleId, name: &str| {
            if own == Some(vehicle) {
                name.to_owned()
            } else {
                format!("of {} {name}", vehicle.0)
            }
        };
        let mut all: Vec<(String, [f32; 2])> = self
            .sources(audio)
            .into_iter()
            .map(|(vehicle, name, _, level)| (named(vehicle, &name), level))
            .collect();
        for desk in &self.desks {
            if desk.speaks {
                all.push((named(desk.vehicle, "radio"), [desk.state.volume, 1.0]));
            }
            if desk.receiver.as_ref().is_some_and(FmRadio::is_playing) {
                all.push((named(desk.vehicle, "receiver"), [1.0; 2]));
            }
        }
        all
    }
}

impl Desk {
    fn leave(&mut self, audio: &mut Audio) {
        for voice in self.voices.values() {
            audio.remove(voice.id);
        }
        self.radio.clear(audio);
        if let Some(receiver) = &mut self.receiver {
            receiver.update(audio, &FmState::default(), 0.0);
        }
    }

    /// Makes some of the sources which are still to be made.
    fn grow(&mut self, audio: &mut Audio) {
        for _ in 0..MOST_MADE {
            let Some(source) = self.waiting.pop() else { break };
            let Some(own) = self.book.sounds.get(&source) else {
                continue;
            };
            made_world::provide(audio, &self.folder, &own.definition);
            let setup = SourceSetup {
                offset: own.place.as_dvec3(),
                ..SourceSetup::on(self.vehicle, &self.folder, rsz_audio::Placement::Internal, 7.5)
            };
            if let Some(voice) = Voice::new(audio, &own.definition, setup) {
                self.voices.insert(source, voice);
            }
        }
    }

    fn step(&mut self, audio: &mut Audio, now: &CabNoise, (shut, outside): (bool, bool)) {
        for (source, voice) in &mut self.voices {
            let SoundSource::Cab(sound) = source else {
                continue;
            };
            let state = now.loops.iter().find(|(own, _)| own == sound);
            let of_riding = is_of_riding(*sound);
            let Some((_, state)) = state.filter(|_| shut || !of_riding) else {
                // a sound played once isn't one of those which go on
                if voice.is_on && !is_cue(*sound) {
                    voice.end(audio, of_riding && outside);
                }
                continue;
            };
            // from outside the blocks are muted and not ended, or they would begin anew with their opening
            let muted = outside && *sound == CabSound::BrakeFriction;
            let gain = if muted { 0.0 } else { f64::from(state.gain) };
            voice.set(audio, gain, f64::from(state.pitch));
            voice.hold(audio);
        }
        self.state = RadioState {
            channel: now.channel,
            volume: now.volume,
        };
        self.speaks = self.radio.update(audio, &self.state);
    }

    fn listen(&mut self, audio: &mut Audio, stations: &[Station], state: ReceiverNoise, dt: f64) {
        if self.receiver.is_none() && !state.is_on {
            return;
        }
        let (vehicle, middle) = (self.vehicle, self.book.middle.as_dvec3());
        let receiver = self.receiver.get_or_insert_with(|| {
            let speaker = match state.kind {
                Kind::Cheap => Speaker::Cheap,
                Kind::Wooden => Speaker::Wooden,
            };
            FmRadio::new(stations.to_vec(), Some(speaker), vehicle, middle, RECEIVER_RANGE)
        });
        let state = FmState {
            power: state.is_on,
            frequency: state.frequency,
            volume: state.volume,
        };
        receiver.update(audio, &state, dt);
        for news in receiver.take_news() {
            tracing::info!("the receiver: {news}");
        }
    }
}

/// The sounds of a cab which are played once, by a cue.
fn is_cue(sound: CabSound) -> bool {
    matches!(
        sound,
        CabSound::MainController
            | CabSound::SecondController
            | CabSound::Reverser
            | CabSound::Switch
            | CabSound::PneumaticSwitch
            | CabSound::DistanceCounter
            | CabSound::EtcsInfo
            | CabSound::EtcsOverspeed
            | CabSound::EtcsClick
    )
}
