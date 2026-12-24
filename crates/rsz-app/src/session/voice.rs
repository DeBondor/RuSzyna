// SPDX-License-Identifier: MPL-2.0
//! Speaking to each other. The microphone is open only while its key is held, and never before the player has agreed to it.
//!
//! [`Speech`] is the key: while it is held a thread of its own listens to the microphone and makes frames of 20 ms. [`Voices`] plays
//! what comes from the others: over the radio as through a radio, and from where they stand otherwise.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rsz_audio::{Audio, Bus, LiveFeed, LiveSetup, Microphone, SourceId, SourceSetup, Speaker};
use rsz_audio::{SpeechDecoder, SpeechEncoder, SpeechSetup};
use rsz_core::PlayerId;
use rsz_core::glam::DVec3;
use rsz_net::packet::{Voice, VoiceWay};
use rsz_net::radio::{Playback, RadioKind, VoiceBuffer};
use rsz_net::talk::{MicrophoneState, TalkConditions, TalkState, Talker};

use crate::world::scene::Scene;

/// How long a frame sounds \[s\], and how long a talk waits before it begins, for the frames which come late.
const FRAME: f64 = 0.02;
const DELAY: f64 = 0.08;
/// How far a voice carries through the air \[m\].
const NEAR: f32 = 60.0;
/// The mouth of somebody who stands, over their feet \[m\].
const MOUTH: f64 = 1.6;
/// The microphone is asked so often for what it heard.
const LISTEN_EVERY: Duration = Duration::from_millis(10);

/// Opens the microphone. It is called on the thread which listens.
pub type OpenMicrophone = Arc<dyn Fn() -> Result<Microphone, String> + Send + Sync>;

enum Heard {
    Listens,
    Frame(Vec<u8>),
    Failed(String),
}

/// A microphone which is open, or being opened, on its thread.
struct Listening {
    held: Arc<AtomicBool>,
    heard: Receiver<Heard>,
}

/// The key to speak.
pub struct Speech {
    talker: Talker,
    open: OpenMicrophone,
    listening: Option<Listening>,
    /// Those whose key was let go, till their last frames are here.
    state: MicrophoneState,
    held: bool,
    since: Instant,
}

impl Speech {
    /// With the microphone of the system.
    pub fn new() -> Self {
        Self::with(Arc::new(|| {
            Microphone::open(None).map_err(|error| error.to_string())
        }))
    }

    /// With another one.
    pub fn with(open: OpenMicrophone) -> Self {
        // the others may still know the last talk of a game which was here a moment ago
        let first = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_micros() as u16);
        Self {
            talker: Talker::new(first),
            open,
            listening: None,
            state: MicrophoneState::Closed,
            held: false,
            since: Instant::now(),
        }
    }

    /// The key went down or up.
    pub fn hold(&mut self, held: bool) {
        if held == self.held {
            return;
        }
        self.held = held;
        if held {
            self.state = MicrophoneState::Closed;
            self.talker.press();
        } else {
            // what was said until now still goes out
            self.take_heard();
            self.stop();
            self.talker.release();
        }
    }

    /// Whether the key is held.
    pub fn is_held(&self) -> bool {
        self.held
    }

    /// Why the voice goes out or not.
    pub fn state(&self) -> TalkState {
        self.talker.state()
    }

    fn stop(&mut self) {
        if let Some(listening) = self.listening.take() {
            listening.held.store(false, Relaxed);
        }
    }

    fn listen(&mut self) {
        let (sender, heard) = channel();
        let held = Arc::new(AtomicBool::new(true));
        let (open, own) = (Arc::clone(&self.open), Arc::clone(&held));
        let thread = std::thread::Builder::new()
            .name("rsz-microphone".into())
            .spawn(move || listen(&open, &own, &sender));
        self.state = match thread {
            Ok(_) => MicrophoneState::Opening,
            Err(error) => {
                tracing::warn!("no thread for the microphone: {error}");
                MicrophoneState::Failed
            }
        };
        self.listening = Some(Listening { held, heard });
    }

    fn take_heard(&mut self) {
        let Some(listening) = &self.listening else { return };
        for heard in listening.heard.try_iter() {
            match heard {
                Heard::Listens => self.state = MicrophoneState::Listening,
                Heard::Frame(frame) => {
                    self.talker.frame(&frame);
                }
                Heard::Failed(reason) => {
                    tracing::warn!("the microphone: {reason}");
                    self.state = MicrophoneState::Failed;
                }
            }
        }
    }

    /// Goes on, and gives what is to be sent. `way` is where a voice goes now, `allowed` whether the player agreed to the microphone and
    /// may speak in the session.
    pub fn update(&mut self, way: Option<VoiceWay>, allowed: bool) -> Vec<Voice> {
        self.take_heard();
        let conditions = TalkConditions {
            way,
            allowed,
            microphone: self.state,
        };
        self.talker.update(conditions, self.since.elapsed().as_secs_f64());
        if self.talker.wants_microphone() {
            if self.listening.is_none() && self.state != MicrophoneState::Failed {
                self.listen();
            }
        } else if self.listening.is_some() {
            self.stop();
            self.state = MicrophoneState::Closed;
        }
        std::iter::from_fn(|| self.talker.next_voice()).collect()
    }
}

impl Default for Speech {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Speech {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Listens as long as the key is held.
fn listen(open: &OpenMicrophone, held: &AtomicBool, sender: &Sender<Heard>) {
    let tell = |heard| sender.send(heard).is_ok();
    let mut microphone = match open() {
        Ok(microphone) => microphone,
        Err(reason) => {
            tell(Heard::Failed(reason));
            return;
        }
    };
    let mut encoder = match SpeechEncoder::new(SpeechSetup::default()) {
        Ok(encoder) => encoder,
        Err(error) => {
            tell(Heard::Failed(error.to_string()));
            return;
        }
    };
    tell(Heard::Listens);
    let mut samples = Vec::new();
    while held.load(Relaxed) {
        std::thread::sleep(LISTEN_EVERY);
        if microphone.is_lost() {
            tell(Heard::Failed("the device is gone".into()));
            return;
        }
        samples.clear();
        microphone.take(&mut samples);
        let mut gone = false;
        let done = encoder.push(&samples, microphone.rate(), |frame| {
            gone |= !tell(Heard::Frame(frame.to_vec()));
        });
        if let Err(error) = done {
            tell(Heard::Failed(error.to_string()));
            return;
        }
        if gone {
            return;
        }
    }
}

struct Inbox {
    buffer: VoiceBuffer,
    /// The last frame of each who speaks: which way it came, and from how far.
    ways: HashMap<PlayerId, (VoiceWay, u32)>,
    since: Instant,
}

/// Where the voices of the others wait. The world puts them in, the sound takes them out.
#[derive(Clone)]
pub struct VoiceInbox(Arc<Mutex<Inbox>>);

impl std::fmt::Debug for VoiceInbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VoiceInbox")
    }
}

impl Default for VoiceInbox {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Inbox {
            buffer: VoiceBuffer::new(FRAME, DELAY),
            ways: HashMap::new(),
            since: Instant::now(),
        })))
    }
}

impl VoiceInbox {
    /// A frame came.
    pub fn add(&self, voice: Voice) {
        let mut inbox = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = inbox.since.elapsed().as_secs_f64();
        inbox.ways.insert(voice.from, (voice.way, voice.distance));
        inbox.buffer.add(voice, now);
    }

    /// What is to be played now, by who speaks.
    fn take(&self) -> Vec<(PlayerId, VoiceWay, u32, Playback)> {
        let mut inbox = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = inbox.since.elapsed().as_secs_f64();
        let speakers: Vec<PlayerId> = inbox.buffer.speakers().collect();
        let mut all = Vec::new();
        for player in speakers {
            let (way, distance) = inbox.ways.get(&player).copied().unwrap_or((VoiceWay::Near, 0));
            loop {
                let playback = inbox.buffer.next(player, now);
                let ends = matches!(playback, Playback::Wait | Playback::End);
                if playback != Playback::Wait {
                    all.push((player, way, distance, playback));
                }
                if ends {
                    break;
                }
            }
        }
        let Inbox { buffer, ways, .. } = &mut *inbox;
        ways.retain(|player, _| buffer.speakers().any(|speaker| speaker == *player));
        all
    }
}

struct Speaking {
    decoder: SpeechDecoder,
    feed: LiveFeed,
    source: SourceId,
    way: VoiceWay,
    /// It is over, and what is left of it still sounds.
    ends: Option<Instant>,
}

/// Plays the voices of the others.
#[derive(Default)]
pub struct Voices {
    speaking: HashMap<PlayerId, Speaking>,
}

impl Voices {
    /// Goes on. To be called for every picture, before the sound goes on itself.
    pub fn update(&mut self, inbox: &VoiceInbox, audio: &mut Audio, scene: &Scene) {
        for (player, way, distance, playback) in inbox.take() {
            let over_radio = matches!(way, VoiceWay::Radio { .. });
            let fits = |own: &Speaking| matches!(own.way, VoiceWay::Radio { .. }) == over_radio;
            if self.speaking.get(&player).is_some_and(|own| !fits(own)) {
                self.end(player, audio);
            }
            if playback == Playback::End {
                if let Some(own) = self.speaking.get_mut(&player) {
                    own.ends = Some(Instant::now());
                }
                continue;
            }
            let own = match self.speaking.entry(player) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(place) => {
                    let Ok(decoder) = SpeechDecoder::new() else {
                        continue;
                    };
                    let setup = if over_radio {
                        SourceSetup {
                            range: -1.0,
                            bus: Some(Bus::Radio),
                            speaker: Some(Speaker::RadioPhone),
                            ..SourceSetup::default()
                        }
                    } else {
                        SourceSetup {
                            bus: Some(Bus::Voice),
                            ..SourceSetup::at(place_of(scene, player).unwrap_or(DVec3::ZERO), NEAR)
                        }
                    };
                    let live = LiveSetup {
                        rate: SpeechDecoder::RATE,
                        ..LiveSetup::default()
                    };
                    let (source, feed) = audio.add_live(live, setup);
                    place.insert(Speaking {
                        decoder,
                        feed,
                        source,
                        way,
                        ends: None,
                    })
                }
            };
            own.ends = None;
            if over_radio {
                // at the edge of its reach a voice drowns
                let signal = RadioKind::Cab.reach().signal_at(f64::from(distance));
                audio.set_gain(own.source, 0.3 + 0.7 * signal);
            }
            let frame = match &playback {
                Playback::Frame(voice) => Some(&voice.data[..]),
                _ => None,
            };
            match own.decoder.decode(frame) {
                Ok(samples) => {
                    own.feed.push(samples);
                }
                Err(error) => tracing::debug!("a voice: {error}"),
            }
        }
        for (player, own) in &self.speaking {
            if !matches!(own.way, VoiceWay::Radio { .. })
                && let Some(place) = place_of(scene, *player)
            {
                audio.set_offset(own.source, place);
            }
        }
        let over: Vec<PlayerId> = self
            .speaking
            .iter()
            .filter(|(_, own)| own.ends.is_some_and(|since| since.elapsed().as_secs_f64() > 0.6))
            .map(|(player, _)| *player)
            .collect();
        for player in over {
            self.end(player, audio);
        }
    }

    fn end(&mut self, player: PlayerId, audio: &mut Audio) {
        if let Some(own) = self.speaking.remove(&player) {
            audio.remove(own.source);
        }
    }

    /// How many are heard now.
    pub fn count(&self) -> usize {
        self.speaking.len()
    }
}

/// Where somebody speaks from.
fn place_of(scene: &Scene, player: PlayerId) -> Option<DVec3> {
    let id = rsz_sim::walker_of(player);
    let person = scene.people.iter().find(|person| person.id == id)?;
    let mouth = person.state.position + DVec3::Y * MOUTH;
    Some(scene.pose(person.state.frame)?.to_parent(mouth))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_audio::{InputBackend, MicrophoneLink, OpenMicrophone as Opened, OutputError};

    /// A microphone which hears a tone.
    struct Tone;

    impl InputBackend for Tone {
        fn microphones(&mut self) -> Vec<String> {
            vec!["tone".into()]
        }
        fn open_microphone(&mut self, _: Option<&str>, link: MicrophoneLink) -> Result<Opened, OutputError> {
            let wave = (0..48_000 / 4).map(|n| (n as f32 * 0.06).sin() * 0.4);
            link.push(wave, 1);
            Ok(Opened {
                device: "tone".into(),
                rate: 48_000,
                keep: Box::new(()),
            })
        }
    }

    fn tone() -> OpenMicrophone {
        Arc::new(|| Microphone::with_backend(&mut Tone, None).map_err(|error| error.to_string()))
    }

    fn speak(speech: &mut Speech, allowed: bool) -> Vec<Voice> {
        let mut all = Vec::new();
        for _ in 0..60 {
            all.extend(speech.update(Some(VoiceWay::Near), allowed));
            std::thread::sleep(Duration::from_millis(5));
        }
        all
    }

    #[test]
    fn nothing_is_heard_without_the_key_or_without_consent() {
        let opened = Arc::new(AtomicBool::new(false));
        let own = Arc::clone(&opened);
        let mut speech = Speech::with(Arc::new(move || {
            own.store(true, Relaxed);
            Err("none".into())
        }));
        assert!(speak(&mut speech, true).is_empty());
        speech.hold(true);
        assert!(speak(&mut speech, false).is_empty());
        assert_eq!(speech.state(), TalkState::NotAllowed);
        assert!(!opened.load(Relaxed), "the microphone was never touched");
        // a microphone which fails is asked once for each press
        assert!(speak(&mut speech, true).is_empty());
        assert_eq!(speech.state(), TalkState::NoMicrophone);
        assert!(opened.swap(false, Relaxed));
        speak(&mut speech, true);
        assert!(!opened.load(Relaxed));
    }

    #[test]
    fn a_voice_goes_over_and_is_played() {
        let mut speech = Speech::with(tone());
        speech.hold(true);
        let mut voices = speak(&mut speech, true);
        speech.hold(false);
        voices.extend(speech.update(Some(VoiceWay::Near), true));
        assert!(voices.len() > 5, "{}", voices.len());
        assert!(voices.last().is_some_and(|voice| voice.last));
        // on the other side
        let inbox = VoiceInbox::default();
        let mut audio = Audio::new(Nothing, rsz_audio::AudioOptions::default());
        let mut out = Voices::default();
        for voice in voices {
            inbox.add(Voice {
                from: PlayerId(4),
                ..voice
            });
        }
        let mut heard = 0;
        for _ in 0..40 {
            out.update(&inbox, &mut audio, &Scene::default());
            audio.update(0.01);
            heard = heard.max(out.count());
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!((heard, out.count()), (1, 0), "it began and it ended");
    }

    struct Nothing;

    impl rsz_audio::SoundFiles for Nothing {
        fn find(&self, _: &str) -> Option<String> {
            None
        }
        fn read(&self, _: &str) -> std::io::Result<Vec<u8>> {
            Err(std::io::ErrorKind::NotFound.into())
        }
    }
}
