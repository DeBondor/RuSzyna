// SPDX-License-Identifier: MPL-2.0
//! The mixer: adds up the loudest voices, the echo of the space around and the volumes of the buses.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

use crate::dsp::{BLOCK, Limiter, settle};
use crate::head::{HEAD_RADIUS, length};
use crate::layout::{ChannelOrder, MAX_CHANNELS, OutputMode};
use crate::resampler::{self, Converter, Moment, Resampler};
use crate::reverb::{Echo, Reverb, Space};
use crate::stage::{Channels, OWN, Placing, Stage};
use crate::voice::{Shared32, Voice};

/// Voices which can wait for the mixer, and those it can hold.
const MAX_WAITING: usize = 1024;
const MAX_HELD: usize = 4096;
/// Quieter than this, -90 dB, a voice is only counted along.
const INAUDIBLE: f32 = 3.2e-5;
/// How much louder a voice must be to take the place of one being heard.
const KEEP: f32 = 1.25;
/// Seconds in which the volume and the pitch of a voice go most of the way to what is wanted.
const SMOOTHING: f32 = 0.01;
/// Blocks in which everything fades before the speakers are changed for headphones or back, and after it.
const CHANGE: f32 = 1.0 / 16.0;

/// What the game sets for the whole of the sound, and what the mixer tells back.
#[derive(Debug)]
pub(crate) struct Controls {
    pub master: Shared32,
    pub buses: [Shared32; 6],
    pub paused: AtomicBool,
    pub echo_level: Shared32,
    pub echo_decay: Shared32,
    pub echo_damping: Shared32,
    pub max_voices: AtomicU32,
    /// The sampling rate it is mixed at, Hz.
    pub rate: AtomicU32,
    /// Whether the peaks are taken down before they come.
    pub limits: AtomicBool,
    /// By its place in [`Resampler::ALL`].
    resampler: AtomicU32,
    /// The mode asked for, by its place in [`OutputMode::KNOWN`], and the one in use.
    mode: AtomicU32,
    playing: AtomicU32,
    /// The radius of the head for headphones, metres.
    pub head: Shared32,
    heard: AtomicU32,
    held: AtomicU32,
    peak: Shared32,
    limiter: Shared32,
}

impl Controls {
    fn new(rate: f32) -> Self {
        let echo = Space::Open.echo();
        Self {
            master: Shared32::new(1.0),
            buses: std::array::from_fn(|_| Shared32::new(1.0)),
            paused: AtomicBool::new(false),
            echo_level: Shared32::new(echo.level),
            echo_decay: Shared32::new(echo.decay),
            echo_damping: Shared32::new(echo.damping),
            max_voices: AtomicU32::new(96),
            rate: AtomicU32::new(rate as u32),
            limits: AtomicBool::new(true),
            resampler: AtomicU32::new(Resampler::default() as u32),
            mode: AtomicU32::new(0),
            playing: AtomicU32::new(number_of(OutputMode::Stereo)),
            head: Shared32::new(HEAD_RADIUS),
            heard: AtomicU32::new(0),
            held: AtomicU32::new(0),
            peak: Shared32::new(0.0),
            limiter: Shared32::new(1.0),
        }
    }

    pub fn set_echo(&self, echo: Echo) {
        self.echo_level.set(echo.level);
        self.echo_decay.set(echo.decay);
        self.echo_damping.set(echo.damping);
    }

    pub fn set_mode(&self, mode: OutputMode) {
        self.mode.store(number_of(mode), Relaxed);
    }

    pub fn set_resampler(&self, resampler: Resampler) {
        if resampler == Resampler::Sinc {
            resampler::prepare();
        }
        self.resampler.store(resampler as u32, Relaxed);
    }

    pub fn meters(&self) -> Meters {
        Meters {
            mode: mode_of(self.playing.load(Relaxed)),
            heard: self.heard.load(Relaxed),
            held: self.held.load(Relaxed),
            peak: self.peak.get(),
            limiter: self.limiter.get(),
        }
    }
}

fn number_of(mode: OutputMode) -> u32 {
    OutputMode::KNOWN.iter().position(|m| *m == mode).unwrap_or(0) as u32
}

fn mode_of(number: u32) -> OutputMode {
    OutputMode::KNOWN
        .get(number as usize)
        .copied()
        .unwrap_or_default()
}

/// What the mixer is doing, for a panel of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meters {
    /// What the mode asked for comes to on the device there is.
    pub mode: OutputMode,
    /// Voices mixed.
    pub heard: u32,
    /// All voices, with those too quiet to be mixed.
    pub held: u32,
    /// The highest of the output of late, 0-1.
    pub peak: f32,
    /// The gain of the limiter, 1 when it takes nothing down.
    pub limiter: f32,
}

/// The mixer as the output takes it: locked by the thread which plays it, and only for a moment by the game when the
/// output changes.
pub type MixerHandle = Arc<Mutex<Mixer>>;

/// The end of the mixer the game holds.
pub(crate) struct MixerPort {
    pub controls: Arc<Controls>,
    voices: SyncSender<Box<Voice>>,
    spent: Receiver<Box<Voice>>,
}

impl MixerPort {
    /// Starts a voice. False if too many wait already.
    pub fn start(&self, voice: Voice) -> bool {
        self.voices.try_send(Box::new(voice)).is_ok()
    }

    /// Frees the memory of the voices which ended.
    pub fn collect(&self) {
        while self.spent.try_recv().is_ok() {}
    }
}

/// Mixes the voices for the speakers or the headphones there are. It allocates nothing and waits for nobody while it renders.
pub struct Mixer {
    controls: Arc<Controls>,
    waiting: Receiver<Box<Voice>>,
    spent: SyncSender<Box<Voice>>,
    #[expect(
        clippy::vec_box,
        reason = "a voice is let go of to the game as the box it came in"
    )]
    voices: Vec<Box<Voice>>,
    ranking: Vec<(f32, u32)>,
    /// Of those heard, the ones which have a side, for headphones.
    near: Vec<(f32, u32)>,
    /// The rate it is mixed at.
    rate: f32,
    /// That of the device, the one the player asked for, 0 for the same, and what goes between them if they differ.
    device: f32,
    asked: u32,
    converter: Option<Converter>,
    /// The channels of the device, and the order they are in.
    channels: usize,
    order: ChannelOrder,
    stage: Stage,
    /// 1 while the stage stands; on the way to another mode it goes below 0, by when the limiter has let go of the last of
    /// the sound too.
    change: f32,
    reverb: Reverb,
    limiter: Limiter,
    master: f32,
    /// The volumes of the buses reached.
    volumes: [f32; 6],
    /// Whether the simulation runs, 1, or is paused, 0; in between the sounds fade.
    gate: f32,
    peak: f32,
    ready: Channels,
    taken: usize,
}

impl Mixer {
    /// A mixer at the given sampling rate, with the end for the game.
    pub(crate) fn new(rate: u32) -> (Self, MixerPort) {
        let (voices, waiting) = sync_channel(MAX_WAITING);
        let (spent, collected) = sync_channel(MAX_WAITING);
        let rate = checked_rate(rate);
        let controls = Arc::new(Controls::new(rate));
        let mixer = Self {
            controls: controls.clone(),
            waiting,
            spent,
            voices: Vec::with_capacity(MAX_HELD),
            ranking: Vec::with_capacity(MAX_HELD),
            near: Vec::with_capacity(MAX_HELD),
            rate,
            device: rate,
            asked: 0,
            converter: None,
            channels: 2,
            order: ChannelOrder::Wave,
            stage: Stage::new(rate, OutputMode::Stereo),
            change: 1.0,
            reverb: Reverb::new(rate),
            limiter: Limiter::new(rate),
            master: controls.master.get(),
            volumes: [1.0; 6],
            gate: 1.0,
            peak: 0.0,
            ready: [[0.0; BLOCK]; MAX_CHANNELS],
            taken: BLOCK,
        };
        let port = MixerPort {
            controls,
            voices,
            spent: collected,
        };
        (mixer, port)
    }

    /// The sampling rate the sound is mixed at, Hz: that of the output unless told otherwise by [`Mixer::mix_at`].
    pub fn rate(&self) -> u32 {
        self.rate as u32
    }

    /// Changes the sampling rate, as another output may want. Not for the thread which plays: it allocates.
    pub fn set_rate(&mut self, rate: u32) {
        self.device = checked_rate(rate);
        self.fit();
    }

    /// Mixes at a rate of its own, Hz, whatever the device has; 0 for that of the device. Not for the thread which plays: it
    /// allocates.
    pub fn mix_at(&mut self, rate: u32) {
        if rate != self.asked {
            self.asked = rate;
            self.fit();
        }
    }

    fn fit(&mut self) {
        let rate = match self.asked {
            0 => self.device,
            asked => checked_rate(asked),
        };
        self.converter = (rate != self.device).then(|| Converter::new(rate, self.device));
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        self.controls.rate.store(rate as u32, Relaxed);
        self.reverb = Reverb::new(rate);
        self.limiter = Limiter::new(rate);
        self.stage = Stage::new(rate, self.stage.mode());
        for voice in &mut self.voices {
            voice.set_rate(rate);
            voice.placing = Placing::default();
        }
    }

    /// How many channels the frames have.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Changes the channels, as another output may want: how many there are, and which of them stands where. The sound goes
    /// over at once, since nothing of the old output is heard any more.
    pub fn set_channels(&mut self, channels: usize, order: ChannelOrder) {
        self.channels = channels.max(1);
        self.order = order;
        let mode = self.wanted_mode();
        if mode != self.stage.mode() {
            self.restage(mode);
        }
        // what the limiter holds and the rest of the block were for the old channels
        self.limiter = Limiter::new(self.rate);
        self.taken = BLOCK;
    }

    fn wanted_mode(&self) -> OutputMode {
        mode_of(self.controls.mode.load(Relaxed)).on_device(self.channels)
    }

    fn restage(&mut self, mode: OutputMode) {
        self.stage.reset(mode);
        for voice in &mut self.voices {
            voice.placing = Placing::default();
        }
        self.change = 1.0;
        self.controls.playing.store(number_of(mode), Relaxed);
    }

    /// Fills the buffer with the next frames, the channels interleaved: left and right unless told otherwise by
    /// [`Mixer::set_channels`].
    pub fn render(&mut self, out: &mut [f32]) {
        let channels = self.channels;
        let mut frames = out.chunks_exact_mut(channels);
        // taken out for the loop, since it asks the mixer for more
        let mut converter = self.converter.take();
        for frame in &mut frames {
            let sound = match &mut converter {
                Some(converter) => converter.next(|| self.moment()),
                None => self.moment(),
            };
            let mode = self.stage.mode();
            if mode == OutputMode::Mono {
                let middle = (sound[0] + sound[1]) * 0.5;
                for (channel, sample) in frame.iter_mut().enumerate() {
                    *sample = if channel < 2 { middle } else { 0.0 };
                }
                continue;
            }
            frame.fill(0.0);
            let seats = self.order.seats(mode, channels);
            for (sound, seat) in sound[..mode.channels()].iter().zip(seats) {
                if let Some(sample) = frame.get_mut(seat) {
                    *sample = *sound;
                }
            }
        }
        self.converter = converter;
        frames.into_remainder().fill(0.0);
    }

    /// The next frame of all that is mixed.
    fn moment(&mut self) -> Moment {
        if self.taken == BLOCK {
            self.ready = self.block();
            self.taken = 0;
        }
        let at = self.taken;
        self.taken += 1;
        self.ready.each_ref().map(|channel| channel[at])
    }

    /// Lets the time of the sounds pass without computing them, for when there is no output to hear them on.
    pub fn skip(&mut self, frames: usize) {
        self.admit();
        let paused = self.controls.paused.load(Relaxed);
        self.gate = if paused { 0.0 } else { 1.0 };
        // nobody hears it: the next output begins with silence
        let mode = self.wanted_mode();
        self.restage(mode);
        let mut index = 0;
        while index < self.voices.len() {
            let voice = &mut self.voices[index];
            if !(paused && voice.bus.pauses()) || voice.control.stop.load(Relaxed) {
                voice.skip(frames, self.rate);
            }
            if self.voices[index].is_done() {
                self.retire(index);
            } else {
                index += 1;
            }
        }
        self.controls.heard.store(0, Relaxed);
        self.controls.held.store(self.voices.len() as u32, Relaxed);
    }

    fn admit(&mut self) {
        while self.voices.len() < MAX_HELD {
            let Ok(mut voice) = self.waiting.try_recv() else {
                return;
            };
            // made before the output changed, maybe
            voice.set_rate(self.rate);
            self.voices.push(voice);
        }
    }

    fn retire(&mut self, index: usize) {
        let mut voice = self.voices.swap_remove(index);
        self.stage.release(&mut voice);
        voice.control.finished.store(true, Release);
        // the game frees the memory. if it doesn't keep up it's freed here, which is only slower
        let _ = self.spent.try_send(voice);
    }

    /// Finds which voices are to be heard: the loudest, as many as allowed.
    fn rank(&mut self) {
        self.ranking.clear();
        for (index, voice) in self.voices.iter_mut().enumerate() {
            let control = &voice.control;
            let gain = control.left.get().max(control.right.get());
            let mut score = gain * self.controls.buses[voice.bus as usize].get() * voice.loudness;
            if voice.audible {
                score *= KEEP;
            }
            if score > INAUDIBLE {
                // the players and the interface never give way
                if !voice.bus.pauses() {
                    score += 1000.0;
                }
                self.ranking.push((score, index as u32));
            }
            voice.audible = false;
            voice.placing.near = false;
        }
        let most = self.controls.max_voices.load(Relaxed) as usize;
        if self.ranking.len() > most {
            if most > 0 {
                self.ranking
                    .select_nth_unstable_by(most - 1, |a, b| b.0.total_cmp(&a.0));
            }
            self.ranking.truncate(most);
        }
        for (_, index) in &self.ranking {
            self.voices[*index as usize].audible = true;
        }
        if self.stage.mode() == OutputMode::Headphones {
            self.rank_near();
        }
    }

    /// Finds which of those heard are to have a place of their own at the head: the loudest which come from somewhere.
    fn rank_near(&mut self) {
        self.near.clear();
        for (score, index) in &self.ranking {
            let voice = &self.voices[*index as usize];
            let keep = if voice.placing.has_unit() { KEEP } else { 1.0 };
            if length(voice.control.way.each_ref().map(|part| part.get())) > 0.01 {
                self.near.push((score * keep, *index));
            }
        }
        if self.near.len() > OWN {
            self.near
                .select_nth_unstable_by(OWN - 1, |a, b| b.0.total_cmp(&a.0));
            self.near.truncate(OWN);
        }
        for (_, index) in &self.near {
            self.voices[*index as usize].placing.near = true;
        }
    }

    /// Goes on towards another mode when one is asked for. Returns the volumes the block begins and ends with.
    fn turn_over(&mut self) -> [f32; 2] {
        let mode = self.wanted_mode();
        let from = self.change.clamp(0.0, 1.0);
        if mode == self.stage.mode() {
            self.change = (from + CHANGE).min(1.0);
        } else if self.change < 0.0 {
            self.restage(mode);
            // a block of silence, in which the sound finds its way around the head
            self.change = 0.0;
        } else {
            // once at 0 the limiter still holds the block before
            self.change = if self.change > 0.0 {
                (self.change - CHANGE).max(0.0)
            } else {
                -1.0
            };
        }
        [from, self.change.max(0.0)]
    }

    fn block(&mut self) -> Channels {
        self.admit();
        let change = self.turn_over();
        self.stage.set_head(self.controls.head.get());
        self.rank();
        let smoothing = 1.0 - (-(BLOCK as f32) / (SMOOTHING * self.rate)).exp();
        let paused = self.controls.paused.load(Relaxed);
        let gate = self.gate;
        self.gate = if paused {
            (gate - 1.0 / 8.0).max(0.0)
        } else {
            (gate + 1.0 / 8.0).min(1.0)
        };
        let volumes = self.volumes;
        for (volume, wanted) in self.volumes.iter_mut().zip(&self.controls.buses) {
            *volume += (wanted.get() - *volume) * smoothing;
            settle(volume);
        }

        let resampler = Resampler::numbered(self.controls.resampler.load(Relaxed));
        let mut echo = [0.0; BLOCK];
        let mut heard = 0;
        let mut index = 0;
        while index < self.voices.len() {
            let voice = &mut self.voices[index];
            let gates = if voice.bus.pauses() {
                [gate, self.gate]
            } else {
                [1.0; 2]
            };
            if gates == [0.0; 2] {
                // held in place until the simulation goes on, unless stopped
                self.stage.release(voice);
                if voice.control.stop.load(Relaxed) {
                    self.retire(index);
                } else {
                    index += 1;
                }
                continue;
            }
            if voice.is_heard() {
                heard += 1;
                let bus = voice.bus as usize;
                let bus = [volumes[bus] * gates[0], self.volumes[bus] * gates[1]];
                voice.resampler = resampler;
                let sound = voice.mix(&mut echo, bus, smoothing, self.rate);
                self.stage.place(voice, &sound);
            } else {
                self.stage.release(voice);
                voice.skip(BLOCK, self.rate);
            }
            if self.voices[index].is_done() {
                self.retire(index);
            } else {
                index += 1;
            }
        }
        let mut out = self.stage.finish();
        self.reverb.process(
            &echo,
            &mut out,
            self.stage.mode().pairs(),
            Echo {
                level: self.controls.echo_level.get(),
                decay: self.controls.echo_decay.get(),
                damping: self.controls.echo_damping.get(),
            },
        );
        self.finish(&mut out, smoothing, change);
        self.controls.heard.store(heard, Relaxed);
        self.controls.held.store(self.voices.len() as u32, Relaxed);
        out
    }

    fn finish(&mut self, out: &mut Channels, smoothing: f32, change: [f32; 2]) {
        let before = self.master;
        self.master += (self.controls.master.get() - before) * smoothing;
        settle(&mut self.master);
        let from = before * change[0];
        let step = (self.master * change[1] - from) / BLOCK as f32;
        for channel in out.iter_mut() {
            for (index, sample) in channel.iter_mut().enumerate() {
                *sample *= from + step * (index + 1) as f32;
            }
        }
        self.limiter.process(out, self.controls.limits.load(Relaxed));
        // falls to a tenth in about half a second
        self.peak *= 1.0 - smoothing * 0.05;
        settle(&mut self.peak);
        for sample in out.as_flattened() {
            self.peak = self.peak.max(sample.abs());
        }
        self.controls.peak.set(self.peak);
        self.controls.limiter.set(self.limiter.gain());
    }
}

fn checked_rate(rate: u32) -> f32 {
    rate.clamp(8000, 384_000) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Pcm;
    use crate::voice::{Bus, Input, VoiceControl, VoiceStart};

    fn start(port: &MixerPort, samples: Vec<i16>, gain: f32, bus: Bus, looping: bool) -> Arc<VoiceControl> {
        let pcm = Arc::new(Pcm::new(samples, 48_000));
        let control = Arc::new(VoiceControl::default());
        control.left.set(gain);
        control.right.set(gain);
        assert!(port.start(Voice::new(
            VoiceStart {
                control: control.clone(),
                loudness: pcm.loudness,
                inputs: vec![Input::Pcm(pcm)],
                looping,
                start: 0,
                bus,
                speaker: None,
            },
            48_000.0
        )));
        control
    }

    fn render(mixer: &mut Mixer, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        mixer.render(&mut out);
        out.chunks(2).map(|f| f[0]).collect()
    }

    fn tone(period: usize) -> Vec<i16> {
        (0..period * 100)
            .map(|i| ((i as f32 / period as f32 * std::f32::consts::TAU).sin() * 16_384.0) as i16)
            .collect()
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    fn steepest(samples: &[f32]) -> f32 {
        samples.windows(2).fold(0.0, |m, w| m.max((w[1] - w[0]).abs()))
    }

    #[test]
    fn it_can_be_mixed_at_another_rate_than_the_device_has() {
        for (asked, device) in [
            (24_000, 48_000),
            (96_000, 48_000),
            (44_100, 48_000),
            (48_000, 44_100),
        ] {
            let (mut mixer, port) = Mixer::new(48_000);
            mixer.set_rate(device);
            mixer.mix_at(asked);
            assert_eq!((mixer.rate(), port.controls.rate.load(Relaxed)), (asked, asked));
            // 480 Hz
            start(&port, tone(100), 0.8, Bus::Vehicle, true);
            let out = render(&mut mixer, device as usize);
            let second_half = &out[device as usize / 2..];
            let ups = second_half
                .windows(2)
                .filter(|two| two[0] < 0.0 && two[1] >= 0.0)
                .count();
            assert!(ups.abs_diff(240) <= 1, "{asked} on {device}: {ups}");
            assert!((peak(second_half) - 0.4).abs() < 0.01, "{}", peak(second_half));
            mixer.mix_at(0);
            assert_eq!(mixer.rate(), device);
        }
    }

    #[test]
    fn the_resampler_and_the_limiter_are_taken_over_while_it_plays() {
        // a tone near the end of the band, at another rate: the rougher the reading, the farther from a pure tone it is
        let rough = |resampler: Resampler| {
            let (mut mixer, port) = Mixer::new(48_000);
            port.controls.set_resampler(resampler);
            let samples = (0..44_100)
                .map(|i| ((i as f32 * 1.4).sin() * 16_384.0) as i16)
                .collect();
            let pcm = Arc::new(Pcm::new(samples, 44_100));
            let control = Arc::new(VoiceControl::default());
            control.left.set(1.0);
            control.right.set(1.0);
            let start = VoiceStart {
                control,
                loudness: 1.0,
                inputs: vec![Input::Pcm(pcm)],
                looping: false,
                start: 0,
                bus: Bus::Vehicle,
                speaker: None,
            };
            assert!(port.start(Voice::new(start, 48_000.0)));
            let out = render(&mut mixer, 24_000);
            // a pure tone obeys x[n+1] + x[n-1] = 2 cos(w) x[n]
            let twice = 2.0 * (1.4_f32 * 44_100.0 / 48_000.0).cos();
            let off = out[9600..]
                .windows(3)
                .map(|w| (w[0] + w[2] - twice * w[1]).powi(2));
            off.sum::<f32>().sqrt()
        };
        let all = Resampler::ALL.map(rough);
        assert!(all.windows(2).all(|two| two[1] < 0.8 * two[0]), "{all:?}");

        let loudest = |limits: bool| {
            let (mut mixer, port) = Mixer::new(48_000);
            port.controls.limits.store(limits, Relaxed);
            for _ in 0..4 {
                start(&port, tone(100), 1.0, Bus::Vehicle, true);
            }
            render(&mut mixer, 9600);
            peak(&render(&mut mixer, 9600))
        };
        assert!((loudest(true) - crate::dsp::CEILING).abs() < 0.02);
        assert_eq!(loudest(false), 1.0);
    }

    #[test]
    fn levels_buses_and_master() {
        let (mut mixer, port) = Mixer::new(48_000);
        start(&port, tone(100), 0.5, Bus::Vehicle, true);
        assert!((peak(&render(&mut mixer, 9600)[4800..]) - 0.25).abs() < 0.002);
        port.controls.buses[Bus::Vehicle as usize].set(0.5);
        port.controls.buses[Bus::Radio as usize].set(0.0);
        let change = render(&mut mixer, 9600);
        assert!((peak(&change[4800..]) - 0.125).abs() < 0.002);
        assert!(steepest(&change) < 0.02);
        port.controls.master.set(1.5);
        assert!((peak(&render(&mut mixer, 9600)[4800..]) - 0.1875).abs() < 0.002);
    }

    #[test]
    fn only_the_loudest_are_heard_and_the_rest_keep_time() {
        let (mut mixer, port) = Mixer::new(48_000);
        port.controls.max_voices.store(2, Relaxed);
        let quiet = start(&port, vec![3277; 4800], 0.1, Bus::Vehicle, false);
        start(&port, tone(100), 0.5, Bus::Vehicle, true);
        start(&port, tone(100), 0.6, Bus::Environment, true);
        let interface = start(&port, vec![1000; 48_000], 0.01, Bus::Interface, false);
        render(&mut mixer, 640);
        let meters = port.controls.meters();
        assert_eq!((meters.heard, meters.held), (2, 4));
        assert!(!quiet.finished.load(Relaxed));
        // unheard, it ends on time all the same
        render(&mut mixer, 4200);
        assert!(quiet.finished.load(Relaxed));
        assert!(!interface.finished.load(Relaxed));
        assert!(mixer.voices.iter().any(|v| v.audible && v.bus == Bus::Interface));
    }

    #[test]
    fn changing_places_makes_no_clicks() {
        let (mut mixer, port) = Mixer::new(48_000);
        port.controls.max_voices.store(1, Relaxed);
        let a = start(&port, tone(100), 0.5, Bus::Vehicle, true);
        let b = start(&port, tone(150), 0.1, Bus::Vehicle, true);
        let mut out = render(&mut mixer, 4800);
        for turn in 0..10 {
            let (loud, quiet) = if turn % 2 == 0 { (&b, &a) } else { (&a, &b) };
            for control in [loud, quiet] {
                let gain = if Arc::ptr_eq(control, loud) { 0.5 } else { 0.1 };
                control.left.set(gain);
            }
            out.extend(render(&mut mixer, 2400));
        }
        a.stop.store(true, Relaxed);
        b.stop.store(true, Relaxed);
        out.extend(render(&mut mixer, 2400));
        assert!(steepest(&out) < 0.035, "{}", steepest(&out));
        assert_eq!(*out.last().unwrap(), 0.0);
        assert!(mixer.voices.is_empty());
    }

    #[test]
    fn a_pause_holds_the_world_but_not_the_interface() {
        let (mut mixer, port) = Mixer::new(48_000);
        let world = start(&port, vec![16_000; 9600], 0.5, Bus::Vehicle, false);
        render(&mut mixer, 4800);
        port.controls.paused.store(true, Relaxed);
        let out = render(&mut mixer, 9600);
        assert!(steepest(&out) < 0.01);
        assert_eq!(*out.last().unwrap(), 0.0);
        assert!(!world.finished.load(Relaxed));
        start(&port, tone(100), 0.5, Bus::Interface, false);
        assert!(peak(&render(&mut mixer, 4800)) > 0.2);
        port.controls.paused.store(false, Relaxed);
        assert!(peak(&render(&mut mixer, 9600)) > 0.2);
        assert!(world.finished.load(Relaxed));
    }

    #[test]
    fn many_loud_voices_stay_under_the_ceiling() {
        let (mut mixer, port) = Mixer::new(44_100);
        for _ in 0..50 {
            start(&port, tone(97), 1.0, Bus::Vehicle, true);
        }
        let out = render(&mut mixer, 20_000);
        assert!(peak(&out) <= 0.981 && peak(&out) > 0.9);
        assert!(port.controls.meters().limiter < 0.05);
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn without_an_output_the_sounds_end_all_the_same() {
        let (mut mixer, port) = Mixer::new(48_000);
        let once = start(&port, vec![1; 48_000], 1.0, Bus::Vehicle, false);
        let looped = start(&port, vec![1; 48_000], 1.0, Bus::Vehicle, true);
        mixer.skip(24_000);
        assert!(!once.finished.load(Relaxed));
        mixer.skip(24_001);
        assert!(once.finished.load(Relaxed));
        assert!(!looped.finished.load(Relaxed));
        looped.stop.store(true, Relaxed);
        mixer.skip(10);
        assert!(looped.finished.load(Relaxed));
        port.collect();
    }
}
