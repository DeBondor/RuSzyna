// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/sound.cpp (update*), audio/audiorenderer.cpp (openal_source)
//! One copy of a sound being played: it waits for its samples, starts its voice and keeps the volume, the pitch and
//! the side of it in step with the simulation.

use std::sync::Arc;
use std::sync::atomic::Ordering::*;

use rsz_core::glam::{DVec3, Vec3};

use crate::bank::{Fetch, SampleId, SoundBank};
use crate::decode::{Sample, start_sample};
use crate::mixer::MixerPort;
use crate::placement::{Placement, VARIANT_CROSSFADE, crossfade_gain};
use crate::scene::{Scene, Source};
use crate::source::{Definition, Part, Sequence, combined_point};
use crate::spatial::{
    CUTOFF, REFERENCE_SHARE, attenuation, direction, doppler, pan, range_factor, velocity_between,
};
use crate::streaming::Streamer;
use crate::system::SourceId;
use crate::voice::{Input, StreamInput, Voice, VoiceControl, VoiceStart};

/// The ambient sounds are placed on top of the listener, and turned down to make up for it.
const AMBIENT_TRIM: f32 = 0.4;
/// Seconds a sound played once waits for its sample; later it would only be out of place.
const PATIENCE: f64 = 3.0;
/// Samples of a long sound decoded before it starts.
const LONG_RESERVE: usize = 2048;
/// How much of the sounds within the vehicle of the listener the space around sends back.
const ECHO_WITHIN: f32 = 0.15;
/// The share of the high tones left after a metre of air, for an absorption of 1.
const AIR: f32 = 0.994;

enum State {
    /// For its samples to be decoded, for so many seconds.
    Waiting(f64),
    /// The live sound it's to start with.
    Live(StreamInput),
    Playing(Arc<VoiceControl>),
}

pub(crate) struct Emitter {
    pub source: SourceId,
    pub inside: bool,
    parts: Vec<Part>,
    /// Which of the parts holds the count.
    current: usize,
    state: State,
    /// The main sample as this copy began: the next one may play another recording of the set.
    main: Option<SampleId>,
    /// Made of more parts than one; such sounds are kept farther out, so that they needn't begin anew so often.
    multipart: bool,
    live: bool,
    /// Where it was at the last update, to tell its velocity by.
    position: Option<DVec3>,
}

/// What came of an update.
#[derive(Default)]
pub(crate) struct Outcome {
    pub goes_on: bool,
    pub caption: Option<Arc<str>>,
}

/// The parameters of a voice.
struct Mix {
    left: f32,
    right: f32,
    /// To the right, up and ahead.
    way: [f32; 3],
    pitch: f32,
    muffle: f32,
    echo: f32,
}

impl Mix {
    fn send(&self, control: &VoiceControl) {
        control.left.set(self.left);
        control.right.set(self.right);
        for (part, way) in control.way.iter().zip(self.way) {
            part.set(way);
        }
        control.pitch.set(self.pitch);
        control.muffle.set(self.muffle);
        control.echo.set(self.echo);
    }
}

impl Emitter {
    pub fn new(
        source: SourceId,
        inside: bool,
        sequence: Sequence,
        definition: &mut Definition,
    ) -> Option<Self> {
        let parts: Vec<Part> = sequence.into_iter().flatten().collect();
        definition.take(*parts.first()?);
        Some(Self {
            source,
            inside,
            multipart: parts.len() > 1,
            parts,
            current: 0,
            main: definition.main.sample,
            state: State::Waiting(0.0),
            live: false,
            position: None,
        })
    }

    pub fn live(source: SourceId, input: StreamInput, definition: &mut Definition) -> Self {
        definition.take(Part::Main);
        Self {
            source,
            inside: false,
            parts: vec![Part::Main],
            current: 0,
            main: definition.main.sample,
            state: State::Live(input),
            multipart: false,
            live: true,
            position: None,
        }
    }

    fn sample(&self, definition: &Definition, part: Part) -> Option<SampleId> {
        match part {
            Part::Main => self.main,
            _ => definition.slot(part).sample,
        }
    }

    /// The part which holds the count.
    pub fn counted(&self) -> Part {
        self.parts[self.current]
    }

    /// The energy of what was heard of the voice since this was asked last. It is counted from the first question on.
    pub fn take_energy(&self) -> f64 {
        let State::Playing(control) = &self.state else {
            return 0.0;
        };
        control.measured.store(true, Relaxed);
        let energy = control.energy.get();
        control.energy.set(0.0);
        energy.into()
    }

    /// Fades the voice out within some milliseconds.
    pub fn cut(&mut self) {
        if let State::Playing(control) = &self.state {
            control.stop.store(true, Relaxed);
        }
    }

    fn end(&mut self, definition: &mut Definition) -> Outcome {
        self.cut();
        definition.give_back(self.counted());
        if !definition.is_playing() {
            // the stop is over once all of them are gone, also when the last one ended by itself: what is played next
            // is not to be taken for a part of it
            definition.stop = false;
        }
        Outcome::default()
    }

    #[expect(clippy::too_many_arguments, reason = "the parts of the system borrowed apart")]
    pub fn update(
        &mut self,
        source: &mut Source,
        scene: &Scene,
        bank: &SoundBank,
        streamer: &Streamer,
        port: &MixerPort,
        rate: f32,
        dt: f64,
    ) -> Outcome {
        let position = scene.position(source, self.inside);
        let varied = source.inside.is_some();
        let definition = source.definition_mut(self.inside);
        if position.is_none() {
            // the vehicle is gone
            definition.stop = true;
        }
        // a sound played once ends by itself in the variant it began in
        let mut variant_gain = 1.0;
        if varied && definition.flags.looping {
            let elapsed = scene.time - definition.switched;
            variant_gain = crossfade_gain(definition.chosen, elapsed, VARIANT_CROSSFADE);
            if !definition.chosen && variant_gain <= 0.0 {
                definition.stop = true;
            }
        }
        let gain = source.gain * variant_gain;
        let mut caption = None;
        if let State::Playing(control) = &self.state {
            let control = control.clone();
            let definition = source.definition_mut(self.inside);
            if control.finished.load(Acquire) {
                return self.end(definition);
            }
            let playing = control.input.load(Relaxed) as usize;
            if playing > self.current && playing < self.parts.len() {
                // on from the bookend to the sound itself
                definition.give_back(self.counted());
                self.current = playing;
                let first = definition.take(self.counted());
                caption = self.caption(definition, bank).filter(|_| first && gain > 0.0);
            }
        }
        let point = combined_point(source.pitch);
        let definition = source.definition_mut(self.inside);
        let part = self.counted();
        if definition.stop && part != Part::End {
            return self.end(definition);
        }
        if let (State::Playing(_), Part::Chunk(index)) = (&self.state, part)
            && !definition.covers(index, point)
        {
            return self.end(definition);
        }
        let mix = position.and_then(|p| self.sync(source, scene, p, gain, point, dt));
        let Some(mix) = mix else {
            // too far to be heard
            return self.end(source.definition_mut(self.inside));
        };
        if let State::Playing(control) = &self.state {
            mix.send(control);
            return Outcome {
                goes_on: true,
                caption,
            };
        }
        self.begin(source, &mix, bank, streamer, port, rate, dt)
    }

    fn caption(&self, definition: &Definition, bank: &SoundBank) -> Option<Arc<str>> {
        bank.caption(self.sample(definition, self.counted())?)
    }

    /// Starts the voice once the samples are ready.
    #[expect(clippy::too_many_arguments, reason = "the parts of the system borrowed apart")]
    fn begin(
        &mut self,
        source: &mut Source,
        mix: &Mix,
        bank: &SoundBank,
        streamer: &Streamer,
        port: &MixerPort,
        rate: f32,
        dt: f64,
    ) -> Outcome {
        // where in the sample it starts keeps many copies of one sound apart; a closing sample is heard from its beginning
        // (eu07/maszyna#1370)
        let start = match self.parts.last() {
            Some(Part::End) => 0.0,
            _ => source.start(self.inside),
        };
        let bus = source.bus(self.inside);
        let speaker = source.speaker;
        let gain = source.gain;
        let definition = source.definition_mut(self.inside);
        let sustained = matches!(self.parts.last(), Some(Part::Main | Part::Chunk(_)));
        // the table behind a bookend always loops: the simulation ends it
        let table = self.multipart && matches!(self.parts.last(), Some(Part::Chunk(_)));
        let looping = sustained && !self.live && (definition.flags.looping || table);

        let mut inputs = Vec::with_capacity(self.parts.len());
        let mut loudness: f32 = 0.0;
        let mut start_at = 0;
        match std::mem::replace(&mut self.state, State::Waiting(0.0)) {
            State::Live(input) => {
                loudness = 0.2;
                inputs.push(Input::Stream(input));
            }
            State::Waiting(waited) => {
                let mut samples = Vec::with_capacity(self.parts.len());
                for part in &self.parts {
                    match self.sample(definition, *part).map(|id| bank.get(id)) {
                        Some(Fetch::Ready(sample)) => samples.push((*part, sample)),
                        Some(Fetch::Pending) => {
                            if waited > PATIENCE && !definition.flags.looping {
                                return self.end(definition);
                            }
                            self.state = State::Waiting(waited + dt);
                            return Outcome {
                                goes_on: true,
                                caption: None,
                            };
                        }
                        Some(Fetch::Failed(_)) | None => {}
                    }
                }
                // a part which can't be played is left out, and its count goes over to the next one
                let Some((first, _)) = samples.first() else {
                    return self.end(definition);
                };
                let first = *first;
                if first != self.counted() {
                    definition.give_back(self.counted());
                    definition.take(first);
                }
                self.parts = samples.iter().map(|(part, _)| *part).collect();
                self.current = 0;
                let last = samples.len() - 1;
                for (index, (_, sample)) in samples.into_iter().enumerate() {
                    inputs.push(match sample {
                        Sample::Pcm(pcm) => {
                            loudness = loudness.max(pcm.loudness);
                            if index == last {
                                start_at = start_sample(start, pcm.samples.len());
                            }
                            Input::Pcm(pcm)
                        }
                        Sample::Long(long) => {
                            loudness = loudness.max(long.loudness);
                            // of a file which doesn't tell its length, from the start
                            let skip = match long.duration {
                                Some(duration) if index == last => {
                                    f64::from(start.clamp(0.0, 1.0)) * duration
                                }
                                _ => 0.0,
                            };
                            Input::Stream(StreamInput {
                                rate: long.rate,
                                ring: streamer.play(long, skip, looping && index == last),
                                reserve: LONG_RESERVE,
                                most: usize::MAX,
                            })
                        }
                    });
                }
            }
            State::Playing(_) => return self.end(definition),
        }

        let control = Arc::new(VoiceControl::default());
        mix.send(&control);
        let voice = Voice::new(
            VoiceStart {
                control: control.clone(),
                inputs,
                looping,
                start: start_at,
                bus,
                loudness,
                speaker,
            },
            rate,
        );
        if !port.start(voice) {
            return self.end(definition);
        }
        self.state = State::Playing(control);
        let first = definition.slot(self.counted()).playing == 1;
        Outcome {
            goes_on: true,
            caption: self.caption(definition, bank).filter(|_| first && gain > 0.0),
        }
    }

    /// What the place of the sound makes of it for the listener. None when it's too far to be kept playing.
    fn sync(
        &mut self,
        source: &Source,
        scene: &Scene,
        position: DVec3,
        gain: f32,
        point: f32,
        dt: f64,
    ) -> Option<Mix> {
        let range = source.range(self.inside);
        let listener = &scene.listener;
        let to_source = (position - listener.position).as_vec3();
        let distance = to_source.length();
        let velocity = match self.position {
            Some(before) if range >= 0.0 => velocity_between(before, position, dt),
            _ => Vec3::ZERO,
        };
        self.position = Some(position);

        if range != -1.0 && !self.live {
            let cutoff = if self.multipart {
                CUTOFF
            } else {
                (range * 7.5).abs().min(CUTOFF)
            };
            if distance.is_nan() || distance > cutoff {
                return None;
            }
        }
        let let_through = scene.proofing(source, self.inside);
        let trim = if range < -1.0 { AMBIENT_TRIM } else { 1.0 };
        let proofing = let_through * trim;
        let definition = source.definition(self.inside);
        let (blend, pitch) = definition.blend(self.counted(), point, source.pitch);
        let mut gain = gain * blend * proofing;
        if range != -1.0 {
            gain *= range_factor(distance, range);
        }
        let mut shift = 1.0;
        let mut sides = [std::f32::consts::FRAC_1_SQRT_2; 2];
        let mut way = [0.0; 3];
        let mut muffle = if scene.muffling { let_through } else { 1.0 };
        if range >= 0.0 {
            // the walls draw in the distance at which the sound begins to fade, as the content was tuned with
            gain *= attenuation(distance, range * REFERENCE_SHARE * proofing);
            if let Some(cone) = &source.cone {
                let carrier = source.owner.and_then(|owner| scene.carriers.get(&owner));
                let axis = carrier.map_or(cone.direction, |carrier| {
                    (carrier.pose.rotation * cone.direction.as_dvec3()).as_vec3()
                });
                gain *= cone.gain(axis, to_source);
            }
            shift = doppler(to_source, velocity, scene.velocity, scene.doppler);
            sides = pan(to_source, listener.right());
            way = direction(to_source, listener.right(), listener.forward);
            if scene.air_absorption > 0.0 {
                let full = range * REFERENCE_SHARE;
                muffle *= AIR.powf((distance - full).max(0.0) * scene.air_absorption);
            }
        }
        // no voice is ever louder than its recording
        let gain = gain.min(1.0);
        let within = source.owner.is_some()
            && source.owner == listener.vehicle
            && listener.place.enclosed()
            && !matches!(
                source.placement(self.inside),
                Placement::External | Placement::ExternalAmbient
            );
        let around = if within || !source.bus(self.inside).pauses() {
            ECHO_WITHIN
        } else {
            1.0
        };
        let echo = if source.bus(self.inside) == crate::voice::Bus::Interface {
            0.0
        } else {
            gain * around
        };
        Some(Mix {
            left: gain * sides[0],
            right: gain * sides[1],
            way,
            pitch: (pitch * source.variation(self.inside)).clamp(0.1, 10.0) * shift,
            muffle,
            echo,
        })
    }
}
