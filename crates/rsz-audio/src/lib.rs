// SPDX-License-Identifier: MPL-2.0
//! Sound: decoding, mixing, 3D voices, radio effect.
//!
//! The game owns an [`Audio`]: it adds a source for every sound of a vehicle or of the scenery, plays and stops them,
//! says where the listener and the vehicles are, and calls [`Audio::update`] every frame. The [`Mixer`] behind it is
//! played by an [`Output`] on a thread of its own, or rendered into a buffer by [`Audio::render`].
//!
//! ```
//! use rsz_audio::{Audio, AudioOptions, FolderFiles, Play, Reading, SoundDef, SourceSetup};
//! use rsz_core::glam::DVec3;
//!
//! let mut audio = Audio::new(FolderFiles::new("."), AudioOptions::default());
//! let mut warnings = Vec::new();
//! let text = "{ soundmain: bell.ogg range: 80 }";
//! let def = SoundDef::parse("crossing", text, Reading::default(), &mut warnings);
//! let bell = audio.add(&def, SourceSetup::at(DVec3::new(10.0, 2.0, 0.0), 50.0));
//! // every frame:
//! audio.play(bell, Play::LOOPING);
//! audio.update(0.02);
//! let mut frames = [0.0; 1920];
//! audio.render(&mut frames);
//! ```

mod bank;
mod decode;
mod definition;
mod device;
mod dsp;
mod emitter;
mod fm_radio;
mod follow;
mod head;
mod layout;
mod live;
mod microphone;
mod mixer;
mod opus;
mod output;
mod placement;
mod radio;
pub mod rail_singing;
mod resampler;
mod reverb;
mod ring;
mod scene;
mod source;
mod spatial;
mod stage;
mod streaming;
mod system;
mod tokens;
mod uhj;
mod voice;
mod webstream;

pub use bank::{BankOptions, EXTENSIONS, Fetch, FolderFiles, SOUNDS_FOLDER, SampleId, SoundBank, SoundFiles};
pub use decode::{LongSound, Pcm, Sample, SoundError, decode, encode_wav, start_sample};
pub use definition::{Choice, ChunkDef, Formula, LegacyKind, LegacyNumbers, Reading, SoundDef};
pub use device::SystemBackend;
pub use dsp::{Speaker, db};
pub use fm_radio::{FM_BAND, FmRadio, FmState, Station};
pub use head::HEAD_RADIUS;
pub use layout::{ChannelOrder, OutputMode};
pub use live::{LiveFeed, LiveSetup};
pub use microphone::{InputBackend, Microphone, MicrophoneLink, OpenMicrophone};
pub use mixer::{Meters, Mixer, MixerHandle};
pub use opus::{SpeechDecoder, SpeechEncoder, SpeechSetup};
pub use output::{OpenStream, Output, OutputBackend, OutputError, OutputNews, OutputStatus, StreamLink};
pub use placement::{ListenerPlace, Placement, Proofing, ProofingTable};
pub use radio::{CabRadio, HANDHELD_RADIO_RANGE, RadioState};
pub use resampler::Resampler;
pub use reverb::{Echo, Space};
pub use scene::{Listener, SourceSetup};
pub use source::Play;
pub use spatial::{Cone, attenuation, doppler, pan, range_factor};
pub use system::{Audio, AudioOptions, Caption, ReceiverOptions, SourceId};
pub use tokens::{TextTokens, TokenSource};
pub use voice::Bus;
pub use webstream::StreamState;
