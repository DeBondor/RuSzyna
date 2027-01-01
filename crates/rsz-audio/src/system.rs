// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/sound.cpp, audio/audiorenderer.cpp
//! The sound of the world as the game drives it: the sources, the listener and the vehicles.

use std::collections::HashMap;
use std::sync::atomic::Ordering::*;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{Pose, Rng, VehicleId};

use crate::bank::{BankOptions, SampleId, SoundBank, SoundFiles};
use crate::definition::{Formula, SoundDef};
use crate::dsp::Speaker;
use crate::emitter::Emitter;
use crate::head::HEAD_RADIUS;
use crate::layout::{ChannelOrder, OutputMode};
use crate::live::{LiveFeed, LiveSetup, live_input};
use crate::mixer::{Meters, Mixer, MixerHandle, MixerPort};
use crate::placement::{ProofingTable, hears_inside_variant};
use crate::resampler::Resampler;
use crate::reverb::Echo;
use crate::scene::{Carrier, Listener, Scene, Source, SourceSetup};
use crate::source::{Definition, Play, Sequence, combined_point, default_variation};
use crate::spatial::{START_CUTOFF, velocity_between};
use crate::streaming::Streamer;
use crate::voice::Bus;

/// What the player wants of the broadcast receivers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiverOptions {
    /// Whether they work at all. Off, nothing is asked of the network.
    pub enabled: bool,
    /// The stations as they are sent, without the loudspeaker of the set.
    pub clean: bool,
    /// The file with the list of the stations, for whoever makes the receivers: [`crate::Station::read_list`] reads it.
    pub stations: Arc<str>,
}

impl Default for ReceiverOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            clean: false,
            stations: "fmradio.txt".into(),
        }
    }
}

/// How the sound works. All of it can be changed while it plays, but for the ones said otherwise.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioOptions {
    /// Only taken when the sound is made.
    pub bank: BankOptions,
    /// Sampling rate until an output says its own, Hz. Only taken when the sound is made.
    pub rate: u32,
    /// Decode and stream on threads of their own. Off, everything happens within [`Audio::update`] and
    /// [`Audio::render`], for rendering offline. Only taken when the sound is made.
    pub threads: bool,
    /// The seed of what is drawn by lot: the samples of the sets, the shifts of the pitch. Only taken when made.
    pub seed: u64,
    /// The most voices mixed at once; the quieter ones wait unheard.
    pub max_voices: u32,
    /// The strength of the Doppler effect, 1 as in nature.
    pub doppler: f32,
    /// Whether the walls of the vehicles take the high tones, and not the volume alone.
    pub muffling: bool,
    /// How fast the air takes the high tones over the distance, 0-10; 0 for not at all.
    pub air_absorption: f32,
    /// What the sound is mixed for. Changing it while the sound plays costs a fade of some hundredths of a second.
    pub output: OutputMode,
    /// The radius of the head for [`OutputMode::Headphones`], metres: the larger, the later a sound comes to the far ear.
    /// From 0.06 to 0.12.
    pub head_radius: f32,
    /// Whether the peaks are turned down before they come. Off, what is too loud is cut.
    pub limiter: bool,
    /// How a sound is read at another pitch or rate than its own.
    pub resampler: Resampler,
    /// The rate the sound is mixed at, Hz, whatever the device has; 0 for that of the device. Changing it silences the output for a
    /// moment.
    pub mixing_rate: u32,
    /// How the broadcast receivers work.
    pub receiver: ReceiverOptions,
    /// Whether the rails sing before a train.
    pub rail_singing: bool,
}

impl Default for AudioOptions {
    fn default() -> Self {
        Self {
            bank: BankOptions::default(),
            rate: 48_000,
            threads: true,
            seed: 0,
            max_voices: 96,
            doppler: 0.25,
            muffling: true,
            air_absorption: 0.0,
            output: OutputMode::Auto,
            head_radius: HEAD_RADIUS,
            limiter: true,
            resampler: Resampler::default(),
            mixing_rate: 0,
            receiver: ReceiverOptions::default(),
            rail_singing: true,
        }
    }
}

/// A sound source of an [`Audio`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SourceId {
    index: u32,
    generation: u32,
}

/// The text of a spoken sound which has just begun.
#[derive(Clone, Debug, PartialEq)]
pub struct Caption {
    /// What is said.
    pub text: Arc<str>,
    /// The source which says it.
    pub source: SourceId,
}

struct Slot {
    generation: u32,
    source: Option<Source>,
}

/// The sound of the world: owned by the game, which sets it up and calls [`Audio::update`] every frame, while the
/// [`Mixer`] is played by an output on a thread of its own.
pub struct Audio {
    slots: Vec<Slot>,
    free: Vec<u32>,
    emitters: Vec<Emitter>,
    scene: Scene,
    /// The listener as of the last update, to tell its velocity by.
    heard_from: Option<Listener>,
    bank: SoundBank,
    streamer: Streamer,
    port: MixerPort,
    mixer: MixerHandle,
    rng: Rng,
    captions: Vec<Caption>,
    receiver: ReceiverOptions,
    rail_singing: bool,
    mixing_rate: u32,
    /// Those who speak by radio as it comes.
    speakers: Vec<SourceId>,
    enabled: bool,
    trimmed: f64,
}

/// The most captions waiting to be taken.
const MAX_CAPTIONS: usize = 1000;
/// Seconds between two looks at the memory.
const TRIM_EVERY: f64 = 1.0;

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

impl Audio {
    /// The sound with the samples of the given files. Nothing is heard until the [`Audio::mixer`] is given to an output.
    pub fn new(files: impl SoundFiles, options: AudioOptions) -> Self {
        let (mixer, port) = Mixer::new(options.rate);
        let mut audio = Self {
            slots: Vec::new(),
            free: Vec::new(),
            emitters: Vec::new(),
            scene: Scene {
                listener: Listener::default(),
                velocity: Vec3::ZERO,
                carriers: HashMap::new(),
                doppler: 0.0,
                muffling: false,
                air_absorption: 0.0,
                time: 0.0,
            },
            heard_from: None,
            bank: SoundBank::new(files, options.bank.clone()),
            streamer: Streamer::new(options.threads),
            port,
            mixer: Arc::new(Mutex::new(mixer)),
            rng: Rng::named(options.seed, "audio"),
            captions: Vec::new(),
            receiver: ReceiverOptions::default(),
            rail_singing: true,
            mixing_rate: 0,
            speakers: Vec::new(),
            enabled: true,
            trimmed: 0.0,
        };
        audio.set_options(&options);
        audio
    }

    /// Takes over the options which can be changed.
    pub fn set_options(&mut self, options: &AudioOptions) {
        self.scene.doppler = finite(options.doppler).clamp(0.0, 10.0);
        self.scene.muffling = options.muffling;
        self.scene.air_absorption = finite(options.air_absorption).clamp(0.0, 10.0);
        let voices = options.max_voices.max(1);
        self.port.controls.max_voices.store(voices, Relaxed);
        self.port.controls.set_mode(options.output);
        self.port.controls.head.set(options.head_radius);
        self.port.controls.limits.store(options.limiter, Relaxed);
        self.port.controls.set_resampler(options.resampler);
        self.receiver.clone_from(&options.receiver);
        self.rail_singing = options.rail_singing;
        if options.mixing_rate != self.mixing_rate {
            self.mixing_rate = options.mixing_rate;
            self.lock_mixer().mix_at(options.mixing_rate);
        }
    }

    /// What the player wants of the broadcast receivers.
    pub fn receiver(&self) -> &ReceiverOptions {
        &self.receiver
    }

    /// Whether the rails are to sing.
    pub fn has_rail_singing(&self) -> bool {
        self.rail_singing
    }

    /// The mixer, for an output to play.
    pub fn mixer(&self) -> MixerHandle {
        self.mixer.clone()
    }

    /// The samples, to ask for them ahead, to wait for them or to see the memory they take.
    pub fn bank(&mut self) -> &mut SoundBank {
        &mut self.bank
    }

    /// The volume of a group of sounds, 1 as recorded.
    pub fn set_volume(&mut self, bus: Bus, volume: f32) {
        self.port.controls.buses[bus as usize].set(finite(volume).clamp(0.0, 4.0));
    }

    /// The volume of everything.
    pub fn set_master(&mut self, volume: f32) {
        self.port.controls.master.set(finite(volume).clamp(0.0, 4.0));
    }

    /// The echo around the listener, such as `Space::Tunnel.echo()`.
    pub fn set_echo(&mut self, echo: Echo) {
        self.port.controls.set_echo(echo);
    }

    /// Turns the sound off, which ends all that plays, or on again.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.end_emitters(|_| true);
        }
    }

    /// Whether the sound is on, see [`Audio::set_enabled`].
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Where the listener is from the next update on.
    pub fn set_listener(&mut self, listener: Listener) {
        self.scene.listener = listener;
    }

    /// The strength of the Doppler effect.
    pub fn doppler(&self) -> f32 {
        self.scene.doppler
    }

    /// The listener as last set.
    pub fn listener(&self) -> &Listener {
        &self.scene.listener
    }

    /// Where a vehicle is, and how its walls hold the sound. To be set before the sounds of the vehicle are played,
    /// and then every frame.
    pub fn set_carrier(&mut self, vehicle: VehicleId, pose: Pose, proofing: ProofingTable) {
        let carrier = Carrier { pose, proofing };
        self.scene.carriers.insert(vehicle, carrier);
    }

    /// Where the vehicle is, as last set.
    pub fn carrier_position(&self, vehicle: VehicleId) -> Option<DVec3> {
        self.scene.carriers.get(&vehicle).map(|c| c.pose.position)
    }

    /// A vehicle is gone, and its sounds end.
    pub fn remove_carrier(&mut self, vehicle: VehicleId) {
        self.scene.carriers.remove(&vehicle);
    }

    /// Adds a source. Its samples begin to be decoded at once; missing ones are reported by
    /// [`SoundBank::take_warnings`] and stay silent.
    pub fn add(&mut self, def: &SoundDef, setup: SourceSetup) -> SourceId {
        let folder = setup.folder.as_deref();
        let outer = Definition::new(def, folder, &mut self.bank, &mut self.rng);
        let mut inside = def
            .inside
            .as_deref()
            .map(|def| Definition::new(def, folder, &mut self.bank, &mut self.rng));
        // the simulation drives a table differently from a single sample
        inside = inside.filter(|i| !i.is_empty() && i.is_combined() == outer.is_combined());
        if def.inside.is_some() && inside.is_none() {
            self.bank.warn(format!(
                "sound \"{}\": the inside variant has no sound, or is a table of samples where the sound is not (or the \
                 other way round), ignored",
                def.files().first().copied().unwrap_or_default()
            ));
        }
        if let Some(inside) = &mut inside {
            inside.chosen = false;
        }
        let id = self.insert(outer, inside, setup);
        if let Some(source) = self.source_mut(id) {
            source.amplitude = def.amplitude;
            source.frequency = def.frequency;
        }
        id
    }

    /// Adds a source of a sample of the bank, such as one made by [`SoundBank::generated`].
    pub fn add_sample(&mut self, sample: SampleId, setup: SourceSetup) -> SourceId {
        self.insert(Definition::of_sample(Some(sample)), None, setup)
    }

    fn insert(&mut self, outer: Definition, inside: Option<Definition>, setup: SourceSetup) -> SourceId {
        let source = Source {
            outer,
            inside,
            owner: setup.owner,
            placement: setup.placement,
            range: finite(setup.range),
            offset: setup.offset,
            bus: setup.bus,
            speaker: setup.speaker,
            cone: setup.cone,
            variation: default_variation(&mut self.rng),
            gain: 1.0,
            pitch: 1.0,
            amplitude: Formula::default(),
            frequency: Formula::default(),
        };
        self.store(source)
    }

    fn store(&mut self, source: Source) -> SourceId {
        let index = self.free.pop().unwrap_or_else(|| {
            self.slots.push(Slot {
                generation: 0,
                source: None,
            });
            (self.slots.len() - 1) as u32
        });
        let slot = &mut self.slots[index as usize];
        slot.source = Some(source);
        SourceId {
            index,
            generation: slot.generation,
        }
    }

    /// Another source of the same samples, with the same parameters, silent for now.
    pub fn duplicate(&mut self, id: SourceId) -> Option<SourceId> {
        let variation = default_variation(&mut self.rng);
        let source = self.source(id)?;
        let copy = Source {
            outer: source.outer.fresh(true),
            inside: source.inside.as_ref().map(|inside| inside.fresh(false)),
            variation,
            ..*source
        };
        Some(self.store(copy))
    }

    /// Another source of the same samples, set up anew: such as a message of the scenery heard from a radio.
    pub fn relay(&mut self, id: SourceId, setup: SourceSetup) -> Option<SourceId> {
        let source = self.source(id)?;
        let outer = Definition {
            offset: None,
            placement: None,
            range: None,
            proofing: None,
            variation: None,
            start: None,
            ..source.outer.fresh(true)
        };
        let inside = source.inside.as_ref().map(|inside| inside.fresh(false));
        Some(self.insert(outer, inside, setup))
    }

    /// Removes a source; what it plays ends at once.
    pub fn remove(&mut self, id: SourceId) {
        if self.source(id).is_none() {
            return;
        }
        self.end_emitters(|emitter| emitter.source == id);
        let slot = &mut self.slots[id.index as usize];
        slot.source = None;
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(id.index);
    }

    /// Removes all the sources and vehicles, for another scenery. The samples stay in the bank while there is room.
    pub fn clear(&mut self) {
        self.end_emitters(|_| true);
        self.free.clear();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            slot.source = None;
            slot.generation = slot.generation.wrapping_add(1);
            self.free.push(index as u32);
        }
        self.scene.carriers.clear();
        self.captions.clear();
        self.heard_from = None;
        self.bank.forget_lookups();
    }

    fn end_emitters(&mut self, which: impl Fn(&Emitter) -> bool) {
        let slots = &mut self.slots;
        self.emitters.retain_mut(|emitter| {
            let ends = which(emitter);
            if ends {
                emitter.cut();
                if let Some(source) = lookup_mut(slots, emitter.source) {
                    let definition = source.definition_mut(emitter.inside);
                    definition.give_back(emitter.counted());
                    definition.stop = false;
                }
            }
            !ends
        });
    }

    fn source(&self, id: SourceId) -> Option<&Source> {
        let slot = self.slots.get(id.index as usize)?;
        slot.source.as_ref().filter(|_| slot.generation == id.generation)
    }

    fn source_mut(&mut self, id: SourceId) -> Option<&mut Source> {
        lookup_mut(&mut self.slots, id)
    }

    /// Plays a source, or keeps it playing: to be called every frame for a looped one, which also starts and ends the
    /// samples of a table as its parameter changes, and moves over to the inside variant as the listener goes in. Does
    /// nothing for one too far to be heard.
    pub fn play(&mut self, id: SourceId, play: Play) {
        if !self.enabled {
            return;
        }
        let scene = &self.scene;
        let Some(source) = lookup_mut(&mut self.slots, id).filter(|s| !s.is_empty()) else {
            return;
        };
        let in_owner = source.owner.is_some() && source.owner == scene.listener.vehicle;
        let inside = source.inside.is_some() && hears_inside_variant(scene.listener.place, in_owner);
        source.choose(inside, scene.time);
        // kept also when the variant plays: the sounds started by events are started again by it
        source.outer.flags = play;
        if source.definition(inside).is_empty() {
            return;
        }
        source.definition_mut(inside).flags = play;
        let range = source.range(inside);
        if range != -1.0 {
            let cutoff = f64::from((range * 5.0).abs().min(START_CUTOFF));
            let near = scene.position(source, inside).is_some_and(|position| {
                position.distance_squared(scene.listener.position) <= cutoff * cutoff
            });
            if !near {
                // taken as begun all the same: coming closer, one hears it in the middle
                source.definition_mut(inside).play_beginning = false;
                return;
            }
        }
        let point = combined_point(source.pitch);
        for sequence in source.definition_mut(inside).start(point, &mut self.rng) {
            self.start(id, inside, sequence);
        }
    }

    fn start(&mut self, id: SourceId, inside: bool, sequence: Sequence) {
        let Some(source) = lookup_mut(&mut self.slots, id) else {
            return;
        };
        if let Some(emitter) = Emitter::new(id, inside, sequence, source.definition_mut(inside)) {
            self.emitters.push(emitter);
        }
    }

    /// Starts again a looped sound started by an event, if it ended because the listener was too far. To be called
    /// every frame for the sounds of the scenery.
    pub fn play_event(&mut self, id: SourceId) {
        if let Some(flags) = self.source(id).map(|s| s.outer.flags)
            && flags.event
            && flags.looping
        {
            self.play(id, flags);
        }
    }

    /// Ends what the source plays, with its closing bookend unless told to skip it.
    pub fn stop(&mut self, id: SourceId, skip_end: bool) {
        let Some(source) = self.source_mut(id) else {
            return;
        };
        // only the variant heard ends with the bookend
        let skip = skip_end || !source.outer.chosen;
        let outer = source.outer.stop(skip);
        let inside = source.inside.as_mut().and_then(|inside| {
            let skip = skip_end || !inside.chosen;
            inside.stop(skip)
        });
        for (inside, sequence) in [(false, outer), (true, inside)] {
            if let Some(sequence) = sequence {
                self.start(id, inside, sequence);
            }
        }
    }

    /// The volume of a source, 0-2.
    pub fn set_gain(&mut self, id: SourceId, gain: f32) {
        if let Some(source) = self.source_mut(id) {
            source.gain = finite(gain).clamp(0.0, 2.0);
        }
    }

    /// The volume last set.
    pub fn gain(&self, id: SourceId) -> f32 {
        self.source(id).map_or(0.0, |s| s.gain)
    }

    /// The pitch of a source, 1 as recorded. For one with a table of samples it is the parameter which chooses the
    /// sample, a hundredth of the numbers of the table.
    pub fn set_pitch(&mut self, id: SourceId, pitch: f32) {
        if let Some(source) = self.source_mut(id) {
            source.pitch = finite(pitch);
        }
    }

    /// Moves a source, whatever its definition says.
    pub fn set_offset(&mut self, id: SourceId, offset: DVec3) {
        if let Some(source) = self.source_mut(id) {
            source.offset = offset;
            source.outer.offset = None;
        }
    }

    /// Changes the range of a source, whatever its definition says.
    pub fn set_range(&mut self, id: SourceId, range: f32) {
        if let Some(source) = self.source_mut(id) {
            source.range = finite(range);
            source.outer.range = None;
        }
    }

    /// Hands a source over to a vehicle, or to the scenery.
    pub fn set_owner(&mut self, id: SourceId, owner: Option<VehicleId>) {
        if let Some(source) = self.source_mut(id) {
            source.owner = owner;
        }
    }

    /// Where in the sample the source starts, 0-1, such as to keep many copies of one sound apart.
    pub fn set_start(&mut self, id: SourceId, start: f32) {
        if let Some(source) = self.source_mut(id) {
            source.outer.start = Some(finite(start).clamp(0.0, 1.0));
        }
    }

    /// Whether the source plays, its closing bookend aside.
    pub fn is_playing(&self, id: SourceId) -> bool {
        self.source(id).is_some_and(Source::is_playing)
    }

    /// Whether the source has nothing to play.
    pub fn is_empty(&self, id: SourceId) -> bool {
        self.source(id).is_none_or(Source::is_empty)
    }

    /// Whether the source plays a table of samples, chosen by [`Audio::set_pitch`].
    pub fn is_combined(&self, id: SourceId) -> bool {
        self.source(id).is_some_and(|s| s.outer.is_combined())
    }

    /// Whether the source has both of its bookends.
    pub fn has_bookends(&self, id: SourceId) -> bool {
        self.source(id)
            .is_some_and(|s| s.outer.begin.sample.is_some() && s.outer.end.sample.is_some())
    }

    /// Whether the source has a closing bookend, as `has_end` of a sound in the original.
    pub fn has_end(&self, id: SourceId) -> bool {
        self.source(id).is_some_and(|s| s.outer.end.sample.is_some())
    }

    /// The range of the source, metres.
    pub fn range(&self, id: SourceId) -> f32 {
        self.source(id).map_or(0.0, |s| s.range(false))
    }

    /// The place of the source in the world.
    pub fn position(&self, id: SourceId) -> Option<DVec3> {
        self.scene.position(self.source(id)?, false)
    }

    /// The formulas of the definition for the volume and for the pitch.
    pub fn formulas(&self, id: SourceId) -> (Formula, Formula) {
        self.source(id)
            .map_or_else(Default::default, |s| (s.amplitude, s.frequency))
    }

    /// How much of the source the walls let through to where the listener is now.
    pub fn soundproofing(&self, id: SourceId) -> f32 {
        self.source(id).map_or(1.0, |s| self.scene.proofing(s, false))
    }

    /// Adds a source which plays what is given to it as it comes, such as another player speaking. It plays until the
    /// feed is dropped or the source removed.
    pub fn add_live(&mut self, live: LiveSetup, setup: SourceSetup) -> (SourceId, LiveFeed) {
        let mut setup = setup;
        setup.bus = setup.bus.or(Some(Bus::Voice));
        let is_radio = setup.bus == Some(Bus::Radio) && setup.speaker == Some(Speaker::RadioPhone);
        let id = self.insert(Definition::of_sample(None), None, setup);
        if is_radio {
            let slots = &mut self.slots;
            self.speakers.retain(|id| lookup_mut(slots, *id).is_some());
            self.speakers.push(id);
        }
        let (input, feed) = live_input(live);
        if let Some(source) = lookup_mut(&mut self.slots, id) {
            // a voice is not to be shifted by the lot
            source.variation = 1.0;
            let emitter = Emitter::live(id, input, &mut source.outer);
            self.emitters.push(emitter);
        }
        (id, feed)
    }

    /// Whether somebody speaks by radio as it comes, one of those of [`Audio::add_live`] through the loudspeaker of a radiotelephone.
    pub fn is_radio_spoken(&self) -> bool {
        self.speakers.iter().any(|id| self.is_playing(*id))
    }

    /// Lets `dt` seconds pass: moves the sources, starts and ends their samples. With 0 the simulation is paused, and
    /// all but the interface and the voices of the players is held silent.
    pub fn update(&mut self, dt: f64) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.port.collect();
        self.port.controls.paused.store(dt == 0.0, Relaxed);
        self.scene.time += dt;
        if dt > 0.0 {
            let now = self.scene.listener;
            self.scene.velocity = match self.heard_from {
                // moving over to another seat is no movement
                Some(before) if before.place == now.place && before.vehicle == now.vehicle => {
                    velocity_between(before.position, now.position, dt)
                }
                _ => Vec3::ZERO,
            };
            self.heard_from = Some(now);
        }
        let rate = self.lock_rate();
        let Self {
            slots,
            emitters,
            scene,
            bank,
            streamer,
            port,
            captions,
            ..
        } = self;
        emitters.retain_mut(|emitter| {
            let Some(source) = lookup_mut(slots, emitter.source) else {
                emitter.cut();
                return false;
            };
            if dt == 0.0 && source.bus(emitter.inside).pauses() {
                return true;
            }
            let outcome = emitter.update(source, scene, bank, streamer, port, rate, dt);
            if let Some(text) = outcome.caption
                && captions.len() < MAX_CAPTIONS
            {
                captions.push(Caption {
                    text,
                    source: emitter.source,
                });
            }
            outcome.goes_on
        });
        self.pump();
        if (self.scene.time - self.trimmed).abs() > TRIM_EVERY {
            self.trimmed = self.scene.time;
            self.bank.trim();
        }
    }

    fn lock_rate(&self) -> f32 {
        self.port.controls.rate.load(Relaxed) as f32
    }

    fn pump(&self) {
        if !self.streamer.is_threaded() {
            self.streamer.pump();
        }
    }

    fn lock_mixer(&self) -> MutexGuard<'_, Mixer> {
        self.mixer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says how many channels [`Audio::render`] is to give, in the order of wav files; 2 until then. An output does it by
    /// itself.
    pub fn set_channels(&mut self, channels: usize) {
        self.lock_mixer().set_channels(channels, ChannelOrder::Wave);
    }

    /// Renders the next frames, left and right interleaved unless [`Audio::set_channels`] asked for more, for when there is
    /// no output: tests, recordings of the sound of a replay. Without the threads of its own the long sounds are decoded as they are needed.
    pub fn render(&mut self, out: &mut [f32]) {
        // no more at once than the streams are filled ahead, whatever their rate
        let channels = self.lock_mixer().channels();
        for piece in out.chunks_mut(2048 * channels) {
            self.pump();
            self.lock_mixer().render(piece);
        }
    }

    /// The texts of the spoken sounds begun since the last call.
    pub fn take_captions(&mut self) -> Vec<Caption> {
        std::mem::take(&mut self.captions)
    }

    /// The energy of what was heard of a source since this was asked last: the squares of its samples, the mean of both sides. It is
    /// counted from the first question on, for tests and measurements of what reaches the listener through distance and walls.
    pub fn take_energy(&self, id: SourceId) -> f64 {
        let own = self.emitters.iter().filter(|emitter| emitter.source == id);
        own.map(|emitter| emitter.take_energy()).sum()
    }

    /// What the mixer is doing.
    pub fn meters(&self) -> Meters {
        self.port.controls.meters()
    }

    /// The number of the sources, and of the emitters they play with.
    pub fn counts(&self) -> (usize, usize) {
        (self.slots.len() - self.free.len(), self.emitters.len())
    }
}

fn lookup_mut(slots: &mut [Slot], id: SourceId) -> Option<&mut Source> {
    let slot = slots.get_mut(id.index as usize)?;
    slot.source.as_mut().filter(|_| slot.generation == id.generation)
}
