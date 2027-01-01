// SPDX-License-Identifier: MPL-2.0
//! One sound being played by the mixer: reading its samples at the pitch wanted, muffling and fading it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};

use crate::decode::Pcm;
use crate::dsp::{BLOCK, Speaker, SpeakerFilter, muffle_coefficient, settle};
use crate::resampler::{Resampler, TAPS, sinc};
use crate::ring::Ring;
use crate::stage::Placing;

/// The group of sounds a voice belongs to; each has its own volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bus {
    /// Sounds of the vehicles.
    Vehicle = 0,
    /// Sounds of the scenery with a place.
    Environment = 1,
    /// Sounds of the scenery all around the listener.
    Ambient = 2,
    /// The radiotelephone and the broadcast receiver.
    Radio = 3,
    /// The other players speaking.
    Voice = 4,
    /// The interface of the game.
    Interface = 5,
}

impl Bus {
    /// All the buses, in the order of their numbers.
    pub const ALL: [Bus; 6] = [
        Bus::Vehicle,
        Bus::Environment,
        Bus::Ambient,
        Bus::Radio,
        Bus::Voice,
        Bus::Interface,
    ];

    /// Whether the bus falls silent while the simulation is paused.
    pub fn pauses(self) -> bool {
        !matches!(self, Bus::Voice | Bus::Interface)
    }
}

/// A number shared between the game and the mixer.
#[derive(Debug, Default)]
pub(crate) struct Shared32(AtomicU32);

impl Shared32 {
    pub fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    /// Stores a number; what isn't one becomes 0.
    pub fn set(&self, value: f32) {
        let value = if value.is_finite() { value } else { 0.0 };
        self.0.store(value.to_bits(), Relaxed);
    }
}

/// What the game sets for a voice while it plays, and what the voice tells back.
#[derive(Debug)]
pub(crate) struct VoiceControl {
    /// The volumes of the two sides, for two channels. Together they are the volume of the sound.
    pub left: Shared32,
    pub right: Shared32,
    /// Where it is, seen by the listener: to the right, up and ahead. It is 1 long, less for a sound so close that it has
    /// hardly a side, and 0 for one which has none.
    pub way: [Shared32; 3],
    pub pitch: Shared32,
    /// How much of the high tones gets through, 0-1.
    pub muffle: Shared32,
    /// How much goes to the echo of the space around.
    pub echo: Shared32,
    pub stop: AtomicBool,
    /// Which of the inputs is playing.
    pub input: AtomicU32,
    pub finished: AtomicBool,
    /// Somebody wants to know how loud it is ...
    pub measured: AtomicBool,
    /// ... and this is the energy of what was heard of it since they looked last: the squares of its samples, the mean of both sides.
    pub energy: Shared32,
}

impl Default for VoiceControl {
    fn default() -> Self {
        Self {
            left: Shared32::new(0.0),
            right: Shared32::new(0.0),
            way: Default::default(),
            pitch: Shared32::new(1.0),
            muffle: Shared32::new(1.0),
            echo: Shared32::new(0.0),
            stop: AtomicBool::new(false),
            input: AtomicU32::new(0),
            finished: AtomicBool::new(false),
            measured: AtomicBool::new(false),
            energy: Shared32::new(0.0),
        }
    }
}

/// Samples which come while the voice plays.
#[derive(Debug)]
pub(crate) struct StreamInput {
    pub ring: Arc<Ring>,
    pub rate: u32,
    /// Samples gathered before the voice starts, and again after it ran dry.
    pub reserve: usize,
    /// More samples waiting than this are dropped down to the reserve, so that the delay doesn't grow.
    pub most: usize,
}

#[derive(Debug)]
pub(crate) enum Input {
    Pcm(Arc<Pcm>),
    Stream(StreamInput),
}

impl Input {
    fn rate(&self) -> f64 {
        match self {
            Input::Pcm(pcm) => f64::from(pcm.rate),
            Input::Stream(stream) => f64::from(stream.rate),
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        if let Input::Stream(stream) = self {
            stream.ring.close();
        }
    }
}

/// Blocks over which a voice fades when it's stopped, or when a louder one takes its place: about 10 ms.
pub(crate) const FADE: f32 = 1.0 / 8.0;
/// How fast a sound cut off dies away, per sample.
const TAIL: f32 = 0.985;
/// Fastest reading of a sample, input frames per output frame.
const MAX_STEP: f64 = 4096.0;
const ONE: u64 = 1 << 32;

/// Everything a voice is started with.
pub(crate) struct VoiceStart {
    pub control: Arc<VoiceControl>,
    /// Played one after another without a gap.
    pub inputs: Vec<Input>,
    /// Repeat the last input.
    pub looping: bool,
    /// Sample of the last input it starts from, 0-1 of its length.
    pub start: usize,
    pub bus: Bus,
    /// Loudness of the samples themselves.
    pub loudness: f32,
    pub speaker: Option<Speaker>,
}

pub(crate) struct Voice {
    pub control: Arc<VoiceControl>,
    inputs: Vec<Input>,
    current: usize,
    /// Place in the current input, 32 bits of the sample and 32 of the fraction.
    at: u64,
    looping: bool,
    start: usize,
    pub bus: Bus,
    pub loudness: f32,
    speaker: Option<(Speaker, SpeakerFilter)>,
    /// The gains reached: left, right, echo.
    gains: [f32; 3],
    pitch: f32,
    /// Low-pass: its coefficient, the share it was computed for and its memory.
    pole: f32,
    pole_share: f32,
    low: f32,
    /// 1 while playing, goes to 0 once stopped.
    fade: f32,
    /// 1 while among the loudest, 0 while only counted along.
    focus: f32,
    fresh: bool,
    /// The last sample read, from which a sound cut off dies away.
    last: f32,
    /// Streams: the samples around the place played, and whether the reserve is gathered.
    window: [f32; 4],
    primed: bool,
    /// What is left of the last jump bridged over.
    offset: f32,
    /// Where in the block being read the samples jump, to be bridged over.
    bridge: Option<usize>,
    pub audible: bool,
    /// How it is read between its samples.
    pub resampler: Resampler,
    /// The sampling rate of the output its filters are made for.
    rate: f32,
    pub placing: Placing,
}

/// A block of a voice, to be put where it belongs.
pub(crate) struct Sound {
    pub samples: [f32; BLOCK],
    /// The volumes of the left and the right it begins and ends with.
    pub from: [f32; 2],
    pub to: [f32; 2],
    /// What the sound broke off with, before the volumes, if it ended here: the mixer lets it die away.
    pub ended: Option<f32>,
}

/// How far the reading of a block got.
enum Read {
    Going,
    /// The stream has nothing for now; it goes on once its reserve is gathered.
    Dry,
    Ended,
}

pub(crate) fn cubic(y: [f32; 4], t: f32) -> f32 {
    let c1 = 0.5 * (y[2] - y[0]);
    let c2 = y[0] - 2.5 * y[1] + 2.0 * y[2] - 0.5 * y[3];
    let c3 = 0.5 * (y[3] - y[0]) + 1.5 * (y[1] - y[2]);
    ((c3 * t + c2) * t + c1) * t + y[1]
}

fn split(at: u64) -> (usize, f32) {
    ((at >> 32) as usize, (at & (ONE - 1)) as f32 / ONE as f32)
}

/// Reads samples into `out` until it's full or the samples end; returns how many. Beyond the ends stands what
/// `around` gives.
fn read_pcm(
    samples: &[i16],
    at: &mut u64,
    step: u64,
    out: &mut [f32],
    resampler: Resampler,
    around: impl Fn(isize) -> f32,
) -> usize {
    const SCALE: f32 = 1.0 / 32768.0;
    let end = samples.len();
    for (count, out) in out.iter_mut().enumerate() {
        let (index, t) = split(*at);
        if index >= end {
            return count;
        }
        if resampler == Resampler::Sinc {
            const BEFORE: usize = TAPS / 2 - 1;
            let own = index
                .checked_sub(BEFORE)
                .and_then(|first| samples.get(first..first + TAPS));
            let near = std::array::from_fn(|tap| match own {
                Some(own) => f32::from(own[tap]) * SCALE,
                None => {
                    let k = index as isize + tap as isize - BEFORE as isize;
                    let own = usize::try_from(k).ok().and_then(|k| samples.get(k));
                    own.map_or_else(|| around(k), |sample| f32::from(*sample) * SCALE)
                }
            });
            *out = sinc(&near, t);
            *at += step;
            continue;
        }
        let y = match index.checked_sub(1).and_then(|i| samples.get(i..i + 4)) {
            Some(&[a, b, c, d]) => [a, b, c, d].map(|s| f32::from(s) * SCALE),
            _ => std::array::from_fn(|k| {
                let k = index as isize + k as isize - 1;
                match usize::try_from(k).ok().and_then(|k| samples.get(k)) {
                    Some(sample) => f32::from(*sample) * SCALE,
                    None => around(k),
                }
            }),
        };
        *out = resampler.between(y, t);
        *at += step;
    }
    out.len()
}

impl Voice {
    pub fn new(start: VoiceStart, rate: f32) -> Self {
        let single = start.inputs.len() == 1;
        Self {
            pitch: start.control.pitch.get(),
            control: start.control,
            inputs: start.inputs,
            current: 0,
            at: if single { (start.start as u64) << 32 } else { 0 },
            looping: start.looping,
            start: start.start,
            bus: start.bus,
            loudness: start.loudness,
            speaker: start.speaker.map(|s| (s, SpeakerFilter::new(s, rate))),
            gains: [0.0; 3],
            pole: 0.0,
            pole_share: 1.0,
            low: 0.0,
            fade: 1.0,
            focus: 1.0,
            fresh: true,
            last: 0.0,
            window: [0.0; 4],
            primed: false,
            offset: 0.0,
            // one which starts in the middle of the sample begins softly, one at its start has the attack it was recorded with
            bridge: (single && start.start > 0).then_some(0),
            audible: false,
            resampler: Resampler::default(),
            rate,
            placing: Placing::default(),
        }
    }

    /// Fits the filters to the sampling rate of the output.
    pub fn set_rate(&mut self, rate: f32) {
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        if let Some((speaker, filter)) = &mut self.speaker {
            *filter = SpeakerFilter::new(*speaker, rate);
        }
        self.pole_share = f32::NAN;
    }

    /// Whether it has faded out after a stop, or everything was played.
    pub fn is_done(&self) -> bool {
        self.fade <= 0.0 || self.current >= self.inputs.len()
    }

    /// Whether it has to be mixed: it's among the loudest, or was a moment ago and fades.
    pub fn is_heard(&mut self) -> bool {
        if self.fresh && !self.audible {
            self.focus = 0.0;
        }
        self.audible || self.focus > 0.0
    }

    /// The input frames taken for an output frame.
    fn step(&self, rate: f32) -> u64 {
        let input = self.inputs.get(self.current).map_or(0.0, Input::rate);
        let step = input / f64::from(rate) * f64::from(self.pitch.max(0.01));
        (step.clamp(0.0, MAX_STEP) * ONE as f64) as u64
    }

    /// Moves on past the end of the current input. False when nothing is left to play.
    fn wrap(&mut self) -> bool {
        while let Some(Input::Pcm(pcm)) = self.inputs.get(self.current) {
            let end = (pcm.samples.len() as u64) << 32;
            if end == 0 {
                self.next(0.0);
                continue;
            }
            if self.at < end {
                return true;
            }
            if self.looping && self.current + 1 == self.inputs.len() {
                self.at %= end;
                return true;
            }
            let over = (self.at - end) as f64 / ONE as f64 / f64::from(pcm.rate.max(1));
            self.next(over);
        }
        self.current < self.inputs.len()
    }

    /// To the next input, `over` seconds from its start.
    fn next(&mut self, over: f64) {
        self.current += 1;
        self.at = 0;
        if let Some(Input::Pcm(pcm)) = self.inputs.get(self.current) {
            self.at = (over.clamp(0.0, 1e6) * f64::from(pcm.rate) * ONE as f64) as u64;
            if self.start > 0 && self.current + 1 == self.inputs.len() {
                self.at += (self.start as u64) << 32;
                self.bridge = Some(0);
            }
        }
        self.control.input.store(self.current as u32, Relaxed);
    }

    fn read(&mut self, out: &mut [f32], rate: f32) -> (usize, Read) {
        let mut filled = 0;
        while filled < out.len() {
            let playing = self.current;
            if !self.wrap() {
                return (filled, Read::Ended);
            }
            if self.current != playing && self.bridge.is_some() {
                self.bridge = Some(filled);
            }
            let step = self.step(rate);
            match &self.inputs[self.current] {
                Input::Pcm(pcm) => {
                    let samples = &pcm.samples[..];
                    let looped = self.looping && self.current + 1 == self.inputs.len();
                    let after = match self.inputs.get(self.current + 1) {
                        Some(Input::Pcm(next)) if self.start == 0 => Some(&next.samples[..]),
                        _ => None,
                    };
                    let length = samples.len() as isize;
                    let around = |k: isize| {
                        let sample = if looped {
                            samples.get(k.rem_euclid(length) as usize)
                        } else if k < 0 {
                            samples.first()
                        } else {
                            after
                                .and_then(|a| a.get((k - length) as usize))
                                .or(samples.last())
                        };
                        sample.map_or(0.0, |s| f32::from(*s) / 32768.0)
                    };
                    filled += read_pcm(
                        samples,
                        &mut self.at,
                        step,
                        &mut out[filled..],
                        self.resampler,
                        around,
                    );
                }
                Input::Stream(stream) => {
                    if !self.primed {
                        let ready = stream.ring.is_finished() || stream.ring.len() >= stream.reserve.max(1);
                        if !ready {
                            return (filled, Read::Dry);
                        }
                        self.primed = true;
                        // the window is filled before the first sample goes out
                        self.at = self.at % ONE + 3 * ONE;
                        self.bridge = Some(filled);
                    }
                    let waiting = stream.ring.len();
                    if waiting > stream.most {
                        stream.ring.skip(waiting - stream.reserve);
                        self.at = self.at % ONE + 3 * ONE;
                        self.bridge = Some(filled);
                    }
                    while filled < out.len() {
                        while self.at >= ONE {
                            // asked before the pop: what comes in between is not lost
                            let finished = stream.ring.is_finished();
                            match stream.ring.pop() {
                                Some(sample) => {
                                    self.window.rotate_left(1);
                                    self.window[3] = sample;
                                    self.at -= ONE;
                                }
                                None if finished => {
                                    self.next(0.0);
                                    return (filled, Read::Ended);
                                }
                                None => {
                                    self.primed = false;
                                    return (filled, Read::Dry);
                                }
                            }
                        }
                        out[filled] = self.resampler.between(self.window, split(self.at).1);
                        filled += 1;
                        self.at += step;
                    }
                }
            }
        }
        (filled, Read::Going)
    }

    /// Moves the place in the sound on without computing it.
    pub fn skip(&mut self, frames: usize, rate: f32) {
        self.pitch = self.control.pitch.get();
        self.fresh = false;
        self.last = 0.0;
        self.offset = 0.0;
        self.low = 0.0;
        if self.control.stop.load(Relaxed) {
            self.fade = 0.0;
        }
        let step = self.step(rate);
        let way = step.saturating_mul(frames as u64);
        match self.inputs.get(self.current) {
            Some(Input::Stream(stream)) => {
                let finished = stream.ring.is_finished();
                let ready = self.primed || finished || stream.ring.len() >= stream.reserve;
                let whole = (way >> 32) as usize;
                if ready && stream.ring.skip(whole) < whole && finished {
                    self.next(0.0);
                }
            }
            Some(Input::Pcm(_)) => {
                self.at = self.at.saturating_add(way);
                self.wrap();
            }
            None => {}
        }
    }

    /// Computes a block of the sound, at the volume of its bus going from `bus[0]` to `bus[1]`, and adds its share to the
    /// echo.
    pub fn mix(&mut self, echo: &mut [f32; BLOCK], bus: [f32; 2], smoothing: f32, rate: f32) -> Sound {
        let control = &self.control;
        let wanted = [control.left.get(), control.right.get(), control.echo.get()];
        let pitch = control.pitch.get();
        let stopping = control.stop.load(Relaxed);
        let share = control.muffle.get();
        self.pitch = if self.fresh {
            pitch
        } else {
            self.pitch + (pitch - self.pitch) * smoothing
        };
        let mut samples = [0.0; BLOCK];
        let (filled, state) = self.read(&mut samples, rate);
        if let Some(jump) = self.bridge.take() {
            // the difference to the sample before dies away, so that the jump isn't heard as a click
            let before = jump.checked_sub(1).map_or(self.last, |i| samples[i]);
            let mut offset = before - samples[jump.min(BLOCK - 1)];
            for sample in samples.iter_mut().take(filled).skip(jump) {
                *sample += offset;
                offset *= TAIL;
            }
            self.offset = if jump < filled { offset } else { 0.0 };
        } else if self.offset != 0.0 {
            for sample in &mut samples[..filled] {
                *sample += self.offset;
                self.offset *= TAIL;
            }
        }
        settle(&mut self.offset);
        if let Some(last) = filled.checked_sub(1) {
            self.last = samples[last];
        }
        for sample in &mut samples[filled..] {
            self.last *= TAIL;
            *sample = self.last;
        }
        settle(&mut self.last);
        if let Some((_, filter)) = &mut self.speaker {
            filter.process(&mut samples);
        }
        if share != self.pole_share {
            self.pole_share = share;
            self.pole = muffle_coefficient(share, rate);
        }
        if self.pole > 0.0 {
            for sample in &mut samples {
                self.low = *sample + (self.low - *sample) * self.pole;
                *sample = self.low;
            }
            settle(&mut self.low);
        } else {
            self.low = samples[BLOCK - 1];
        }

        let before = self.fade * self.focus * bus[0];
        if stopping {
            self.fade = (self.fade - FADE).max(0.0);
        }
        self.focus = if self.audible {
            (self.focus + FADE).min(1.0)
        } else {
            (self.focus - FADE).max(0.0)
        };
        let after = self.fade * self.focus * bus[1];
        let mut from = [0.0; 3];
        let mut to = [0.0; 3];
        for index in 0..3 {
            from[index] = self.gains[index] * before;
            self.gains[index] = if self.fresh {
                wanted[index]
            } else {
                self.gains[index] + (wanted[index] - self.gains[index]) * smoothing
            };
            settle(&mut self.gains[index]);
            to[index] = self.gains[index] * after;
        }
        self.fresh = false;
        let step = (to[2] - from[2]) / BLOCK as f32;
        if from[2] > 0.0 || step != 0.0 {
            for (index, sample) in samples.iter().enumerate() {
                echo[index] += sample * (from[2] + step * (index + 1) as f32);
            }
        }
        if self.control.measured.load(Relaxed) {
            let squares: f32 = samples.iter().map(|sample| sample * sample).sum();
            let energy = squares * 0.5 * (to[0] * to[0] + to[1] * to[1]);
            self.control.energy.set(self.control.energy.get() + energy);
        }
        Sound {
            ended: matches!(state, Read::Ended).then(|| samples[BLOCK - 1] * TAIL),
            samples,
            from: [from[0], from[1]],
            to: [to[0], to[1]],
        }
    }
}

/// How fast what is left of the sounds cut off dies away in the mixer, per sample.
pub(crate) const MIXER_TAIL: f32 = TAIL;

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn voice(inputs: Vec<Input>, looping: bool, pitch: f32) -> Voice {
        let control = Arc::new(VoiceControl::default());
        control.left.set(1.0);
        control.right.set(1.0);
        control.pitch.set(pitch);
        let mut voice = Voice::new(
            VoiceStart {
                control,
                inputs,
                looping,
                start: 0,
                bus: Bus::Interface,
                loudness: 1.0,
                speaker: None,
            },
            RATE,
        );
        voice.audible = true;
        voice
    }

    fn run(voice: &mut Voice, blocks: usize) -> Vec<f32> {
        let mut all = Vec::new();
        for _ in 0..blocks {
            let sound = voice.mix(&mut [0.0; BLOCK], [1.0; 2], 0.125, RATE);
            let step = (sound.to[0] - sound.from[0]) / BLOCK as f32;
            let volume = |index: usize| sound.from[0] + step * (index + 1) as f32;
            all.extend(sound.samples.iter().enumerate().map(|(i, s)| s * volume(i)));
        }
        all
    }

    fn sine(frequency: f32, rate: u32, count: usize) -> Input {
        let samples = (0..count)
            .map(|i| {
                let t = i as f32 / rate as f32;
                ((std::f32::consts::TAU * frequency * t).sin() * 16_000.0) as i16
            })
            .collect();
        Input::Pcm(Arc::new(Pcm::new(samples, rate)))
    }

    fn crossings(samples: &[f32]) -> usize {
        samples
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count()
    }

    #[test]
    fn resampling_keeps_the_pitch_and_the_shape() {
        for (rate, pitch, expected) in [(22_050, 1.0, 440.0), (44_100, 2.0, 880.0), (96_000, 0.5, 220.0)] {
            let mut voice = voice(vec![sine(440.0, rate, rate as usize)], false, pitch);
            let out = run(&mut voice, 300);
            for (i, s) in out.iter().enumerate().skip(BLOCK) {
                let ideal = (std::f32::consts::TAU * expected * i as f32 / RATE).sin() * 16_000.0 / 32_768.0;
                assert!((s - ideal).abs() < 0.003, "{rate} {pitch} {i}: {s} {ideal}");
            }
        }
    }

    #[test]
    fn a_loop_is_seamless_and_a_sequence_has_no_gap() {
        // whole periods
        let mut looped = voice(vec![sine(480.0, 48_000, 1000)], true, 1.37);
        let out = run(&mut looped, 750);
        let steepest = std::f32::consts::TAU * 480.0 * 1.37 / RATE * 0.49;
        assert!(
            out.windows(2)
                .skip(BLOCK)
                .all(|w| (w[1] - w[0]).abs() < steepest * 1.05)
        );
        let periods = crossings(&out) as f32 / 2.0;
        assert!((periods - 480.0 * 1.37).abs() < 2.0, "{periods}");

        let parts = vec![sine(480.0, 48_000, 1000), sine(480.0, 24_000, 1000)];
        let mut sequence = voice(parts, false, 1.0);
        let out = run(&mut sequence, 60);
        assert!(sequence.is_done());
        let steepest = std::f32::consts::TAU * 480.0 / RATE * 0.49;
        assert!(
            out.windows(2)
                .skip(BLOCK)
                .all(|w| (w[1] - w[0]).abs() < steepest * 1.6)
        );
        // 3000 output frames in all
        assert!(out[2900..2990].iter().any(|s| s.abs() > 0.4));
        assert!(out[3500..].iter().all(|s| s.abs() < 1e-3));
    }

    #[test]
    fn skipping_keeps_time() {
        let make = || {
            voice(
                vec![sine(300.0, 44_100, 4000), sine(700.0, 32_000, 9000)],
                true,
                1.21,
            )
        };
        let (mut a, mut b) = (make(), make());
        run(&mut a, 500);
        for _ in 0..5 {
            b.skip(100 * BLOCK, RATE);
        }
        assert_eq!((a.current, b.current), (1, 1));
        let difference = (a.at as f64 - b.at as f64).abs() / ONE as f64;
        let length = 9000.0;
        assert!(difference < 1.0 || (length - difference) < 1.0, "{difference}");
    }

    #[test]
    fn a_sound_cut_off_dies_away() {
        let mut voice = voice(
            vec![Input::Pcm(Arc::new(Pcm::new(vec![16_000; 1000], 48_000)))],
            false,
            1.0,
        );
        let out = run(&mut voice, 20);
        // 0.488 falls no faster than by a sixtieth of it a sample
        assert!(out[BLOCK..].windows(2).all(|w| (w[1] - w[0]).abs() < 0.0085));
        assert!(out[1200..].iter().all(|s| s.abs() < 0.03));
    }

    #[test]
    fn a_stream_waits_for_its_reserve_and_survives_running_dry() {
        let ring = Arc::new(Ring::new(8192));
        let stream = StreamInput {
            ring: ring.clone(),
            rate: 48_000,
            reserve: 480,
            most: 4000,
        };
        let mut voice = voice(vec![Input::Stream(stream)], false, 1.0);
        ring.push(&[0.5; 400]);
        assert!(run(&mut voice, 5).iter().all(|s| *s == 0.0));
        ring.push(&[0.5; 400]);
        let mut out = run(&mut voice, 40);
        assert!(!voice.is_done(), "it ran dry, it didn't end");
        ring.push(&[0.5; 600]);
        out.extend(run(&mut voice, 40));
        assert!(out.windows(2).all(|w| (w[1] - w[0]).abs() < 0.05), "no clicks");
        assert!(out[2700..3100].iter().any(|s| *s > 0.45), "it came back");
        // too much waiting is cut down
        ring.push(&[0.25; 6000]);
        run(&mut voice, 1);
        assert!(ring.len() <= 480);
        ring.finish();
        run(&mut voice, 20);
        assert!(voice.is_done());
        assert!(!ring.is_closed());
        drop(voice);
        assert!(ring.is_closed());
    }
}
