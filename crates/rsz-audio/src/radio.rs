// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/train.cpp (radio_message), vehicle/cab/sounds.cpp (update_sounds_radio)
//! The radiotelephone of a cab: the messages of the scenery and the voices of the other players on their channels.

use rsz_core::VehicleId;
use rsz_core::glam::DVec3;

use crate::dsp::Speaker;
use crate::live::{LiveFeed, LiveSetup};
use crate::placement::Placement;
use crate::scene::SourceSetup;
use crate::source::Play;
use crate::system::{Audio, SourceId};
use crate::voice::Bus;

/// The range of a hand-held radio, metres.
pub const HANDHELD_RADIO_RANGE: f32 = 3500.0;
/// The range of the loudspeaker in the cab, metres.
const SPEAKER_RANGE: f32 = 15.0;

/// How the radio is set.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RadioState {
    /// The channel listened to; None when the radio has no power or nobody is in the cab.
    pub channel: Option<i32>,
    /// The volume knob, 0-1.
    pub volume: f32,
}

impl RadioState {
    fn hears(&self, channel: i32) -> bool {
        self.channel == Some(channel)
    }

    fn gain(&self, channel: i32) -> f32 {
        if self.hears(channel) { self.volume } else { 0.0 }
    }
}

/// The receiver of a cab with what is on the air. All of it plays from its beginning, heard or not, so that whoever
/// turns the radio on or changes the channel comes in the middle of a message.
#[derive(Debug)]
pub struct CabRadio {
    speaker: SourceSetup,
    on_air: Vec<(i32, SourceId)>,
}

impl CabRadio {
    /// A radio whose loudspeaker is at the given place of the vehicle.
    pub fn new(vehicle: VehicleId, offset: DVec3) -> Self {
        Self {
            speaker: SourceSetup {
                owner: Some(vehicle),
                placement: Placement::Internal,
                range: SPEAKER_RANGE,
                offset,
                bus: Some(Bus::Radio),
                ..SourceSetup::default()
            },
            on_air: Vec::new(),
        }
    }

    /// A message sent on a channel: a copy of the source is played in the cab, unless the vehicle is out of the range of
    /// the source (a range up to 0 reaches everywhere). Returns whether it was received.
    pub fn receive(
        &mut self,
        audio: &mut Audio,
        message: SourceId,
        channel: i32,
        state: &RadioState,
    ) -> bool {
        let range = f64::from(audio.range(message));
        let sender = audio.position(message);
        let receiver = self.speaker.owner.and_then(|v| audio.carrier_position(v));
        if range > 0.0 {
            let (Some(sender), Some(receiver)) = (sender, receiver) else {
                return false;
            };
            if sender.distance(receiver) > range {
                return false;
            }
        }
        let Some(copy) = audio.relay(message, self.speaker.clone()) else {
            return false;
        };
        audio.set_gain(copy, state.gain(channel));
        audio.play(copy, Play::ONCE);
        self.on_air.push((channel, copy));
        true
    }

    /// Another player speaking on a channel: what is pushed to the feed is heard through the loudspeaker of the radio.
    pub fn receive_live(
        &mut self,
        audio: &mut Audio,
        live: LiveSetup,
        channel: i32,
        state: &RadioState,
    ) -> LiveFeed {
        let setup = SourceSetup {
            speaker: Some(Speaker::RadioPhone),
            ..self.speaker.clone()
        };
        let (source, feed) = audio.add_live(live, setup);
        audio.set_gain(source, state.gain(channel));
        self.on_air.push((channel, source));
        feed
    }

    /// Follows the power, the channel and the volume, and lets go of what has ended; to be called every frame. Returns
    /// whether anything is received on the channel, which the lamp of the radio shows.
    pub fn update(&mut self, audio: &mut Audio, state: &RadioState) -> bool {
        self.on_air.retain(|(_, source)| {
            let playing = audio.is_playing(*source);
            if !playing {
                audio.remove(*source);
            }
            playing
        });
        for (channel, source) in &self.on_air {
            audio.set_gain(*source, state.gain(*channel));
        }
        self.on_air.iter().any(|(channel, _)| state.hears(*channel))
    }

    /// Falls silent, such as when the player leaves the vehicle.
    pub fn clear(&mut self, audio: &mut Audio) {
        for (_, source) in self.on_air.drain(..) {
            audio.remove(source);
        }
    }
}
