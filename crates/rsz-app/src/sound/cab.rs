// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/sounds.cpp, vehicle/cab/train.cpp (radio_message)
//! The sounds of the cab the player works in, its radio and its broadcast receiver. What plays is worked out by `rsz_cab`; here it is
//! played, and what one who isn't shut in the cab doesn't hear is left out.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_audio::{Audio, CabRadio, FmRadio, FmState, RadioState, SourceId, SourceSetup, Speaker, Station};
use rsz_cab::{SoundCue, SoundSource};
use rsz_core::VehicleId;
use rsz_vehicle_def::cab::{CabSound, FmRadio as Kind};

use super::made_world;
use super::voice::Voice;
use crate::world::running::noises::{CabBook, CabNoise};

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

/// The cab one works in, with its sources.
struct Desk {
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

/// The sounds of the cab of the player.
#[derive(Default)]
pub struct CabSounds {
    desk: Option<Desk>,
    stations: Vec<Station>,
}

impl CabSounds {
    /// With the stations of the broadcast receiver, from the list of the player.
    pub fn new(stations: Vec<Station>) -> Self {
        Self { desk: None, stations }
    }

    /// The frequency of the first station of the list \[MHz\].
    pub fn first_station(&self) -> Option<f32> {
        self.stations.first().map(|station| station.frequency)
    }

    fn leave(&mut self, audio: &mut Audio) {
        let Some(mut desk) = self.desk.take() else { return };
        for voice in desk.voices.values() {
            audio.remove(voice.id);
        }
        desk.radio.clear(audio);
        if let Some(receiver) = &mut desk.receiver {
            receiver.update(audio, &FmState::default(), 0.0);
        }
    }

    /// Follows the player from cab to cab, and makes the sounds of the one they are in. `folder` is that of the vehicle.
    fn follow(&mut self, audio: &mut Audio, now: Option<(&CabNoise, &str)>) {
        let is_same = match (&self.desk, now) {
            (Some(desk), Some((now, _))) => desk.vehicle == now.vehicle && Arc::ptr_eq(&desk.book, &now.book),
            (None, None) => true,
            _ => false,
        };
        if !is_same {
            self.leave(audio);
            self.desk = now.map(|(now, folder)| Desk {
                vehicle: now.vehicle,
                book: Arc::clone(&now.book),
                folder: folder.to_owned(),
                waiting: now.book.sounds.keys().copied().collect(),
                voices: HashMap::new(),
                radio: CabRadio::new(now.vehicle, now.book.radio.as_dvec3()),
                state: RadioState::default(),
                speaks: false,
                receiver: None,
            });
        }
        let Some(desk) = &mut self.desk else { return };
        for _ in 0..MOST_MADE {
            let Some(source) = desk.waiting.pop() else { break };
            let Some(own) = desk.book.sounds.get(&source) else {
                continue;
            };
            made_world::provide(audio, &desk.folder, &own.definition);
            let setup = SourceSetup {
                offset: own.place.as_dvec3(),
                ..SourceSetup::on(desk.vehicle, &desk.folder, rsz_audio::Placement::Internal, 7.5)
            };
            if let Some(voice) = Voice::new(audio, &own.definition, setup) {
                desk.voices.insert(source, voice);
            }
        }
    }

    /// The simulation went on. `shut` is whether one listens in this cab with its windows shut, `outside` whether one looks from
    /// outside of all vehicles.
    pub fn step(&mut self, audio: &mut Audio, now: Option<(&CabNoise, &str)>, (shut, outside): (bool, bool)) {
        self.follow(audio, now);
        let (Some(desk), Some((now, _))) = (&mut self.desk, now) else {
            return;
        };
        for (source, voice) in &mut desk.voices {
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
        desk.state = RadioState {
            channel: now.channel,
            volume: now.volume,
        };
        desk.speaks = desk.radio.update(audio, &desk.state);
    }

    /// Whether somebody is heard on the radio.
    pub fn speaks(&self) -> bool {
        self.desk.as_ref().is_some_and(|desk| desk.speaks)
    }

    /// Goes on with the receiver, for every picture.
    pub fn play(&mut self, audio: &mut Audio, now: Option<&CabNoise>, dt: f64) {
        let (Some(desk), Some(now)) = (&mut self.desk, now) else {
            return;
        };
        let Some(state) = now.receiver else { return };
        if desk.receiver.is_none() && !state.is_on {
            return;
        }
        let receiver = desk.receiver.get_or_insert_with(|| {
            let speaker = match state.kind {
                Kind::Cheap => Speaker::Cheap,
                Kind::Wooden => Speaker::Wooden,
            };
            FmRadio::new(
                self.stations.clone(),
                Some(speaker),
                desk.vehicle,
                desk.book.middle.as_dvec3(),
                RECEIVER_RANGE,
            )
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

    /// A control, a lamp or a device of the cab sounds once.
    pub fn cue(&mut self, audio: &mut Audio, cue: &SoundCue) {
        let Some(voice) = self
            .desk
            .as_mut()
            .and_then(|desk| desk.voices.get_mut(&cue.source))
        else {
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

    /// Something is sent on a channel, by a source which may be gone afterwards. Whether the radio of the cab received it.
    pub fn receive(&mut self, audio: &mut Audio, message: SourceId, channel: i32) -> bool {
        let Some(desk) = &mut self.desk else { return false };
        desk.radio.receive(audio, message, channel, &desk.state)
    }

    /// The keys of the sounds which are heard, with their volume and pitch.
    pub fn playing(&self, audio: &Audio) -> Vec<(String, [f32; 2])> {
        let radio = self.desk.iter().filter(|desk| desk.speaks);
        let radio = radio.map(|desk| ("radio".to_owned(), [desk.state.volume, 1.0]));
        let receiver = self.desk.iter().filter_map(|desk| desk.receiver.as_ref());
        let receiver = receiver
            .filter(|receiver| receiver.is_playing())
            .map(|_| ("receiver".to_owned(), [1.0; 2]));
        let voices = self.desk.iter().flat_map(|desk| &desk.voices);
        voices
            .filter(|(_, voice)| audio.is_playing(voice.id))
            .map(|(source, voice)| {
                let name = match source {
                    SoundSource::Cab(sound) => sound.key().to_owned(),
                    other => format!("{other:?}"),
                };
                (name, voice.level)
            })
            .chain(radio)
            .chain(receiver)
            .collect()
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
