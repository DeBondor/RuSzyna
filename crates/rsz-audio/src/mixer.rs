// SPDX-License-Identifier: MPL-2.0
//! The mixer: adds up the loudest voices, the echo of the space around and the volumes of the buses.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

use crate::dsp::{BLOCK, Limiter, settle};
use crate::reverb::{Echo, Reverb, Space};
use crate::voice::{MIXER_TAIL, Shared32, Voice};

/// Voices which can wait for the mixer, and those it can hold.
const MAX_WAITING: usize = 1024;
const MAX_HELD: usize = 4096;
/// Quieter than this, -90 dB, a voice is only counted along.
const INAUDIBLE: f32 = 3.2e-5;
/// How much louder a voice must be to take the place of one being heard.
const KEEP: f32 = 1.25;
/// Seconds in which the volume and the pitch of a voice go most of the way to what is wanted.
const SMOOTHING: f32 = 0.01;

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
    /// The sampling rate of the output, Hz.
    pub rate: AtomicU32,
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

    pub fn meters(&self) -> Meters {
        Meters {
            heard: self.heard.load(Relaxed),
            held: self.held.load(Relaxed),
            peak: self.peak.get(),
            limiter: self.limiter.get(),
        }
    }
}

/// What the mixer is doing, for a panel of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meters {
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

/// Mixes the voices into stereo. It allocates nothing and waits for nobody while it renders.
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
    rate: f32,
    reverb: Reverb,
    limiter: Limiter,
    master: f32,
    /// The volumes of the buses reached.
    volumes: [f32; 6],
    /// Whether the simulation runs, 1, or is paused, 0; in between the sounds fade.
    gate: f32,
    /// What is left of the sounds which broke off.
    tail: [f32; 2],
    peak: f32,
    ready: [[f32; 2]; BLOCK],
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
            rate,
            reverb: Reverb::new(rate),
            limiter: Limiter::new(rate),
            master: controls.master.get(),
            volumes: [1.0; 6],
            gate: 1.0,
            tail: [0.0; 2],
            peak: 0.0,
            ready: [[0.0; 2]; BLOCK],
            taken: BLOCK,
        };
        let port = MixerPort {
            controls,
            voices,
            spent: collected,
        };
        (mixer, port)
    }

    /// The sampling rate of the output, Hz.
    pub fn rate(&self) -> u32 {
        self.rate as u32
    }

    /// Changes the sampling rate, as another output may want. Not for the thread which plays: it allocates.
    pub fn set_rate(&mut self, rate: u32) {
        let rate = checked_rate(rate);
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        self.controls.rate.store(rate as u32, Relaxed);
        self.reverb = Reverb::new(rate);
        self.limiter = Limiter::new(rate);
        for voice in &mut self.voices {
            voice.set_rate(rate);
        }
    }

    /// Fills the buffer with the next frames, left and right interleaved.
    pub fn render(&mut self, out: &mut [f32]) {
        let (frames, rest) = out.as_chunks_mut::<2>();
        rest.fill(0.0);
        for frame in frames {
            if self.taken == BLOCK {
                self.ready = self.block();
                self.taken = 0;
            }
            *frame = self.ready[self.taken];
            self.taken += 1;
        }
    }

    /// Lets the time of the sounds pass without computing them, for when there is no output to hear them on.
    pub fn skip(&mut self, frames: usize) {
        self.admit();
        let paused = self.controls.paused.load(Relaxed);
        self.gate = if paused { 0.0 } else { 1.0 };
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
        let voice = self.voices.swap_remove(index);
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
    }

    fn block(&mut self) -> [[f32; 2]; BLOCK] {
        self.admit();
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

        let mut out = [[0.0; 2]; BLOCK];
        let mut echo = [0.0; BLOCK];
        let mut tail = self.tail;
        for frame in &mut out {
            frame[0] = tail[0];
            frame[1] = tail[1];
            tail = tail.map(|t| t * MIXER_TAIL);
        }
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
                if let Some(rest) = voice.mix(&mut out, &mut echo, bus, smoothing, self.rate) {
                    tail[0] += rest[0];
                    tail[1] += rest[1];
                }
            } else {
                voice.skip(BLOCK, self.rate);
            }
            if self.voices[index].is_done() {
                self.retire(index);
            } else {
                index += 1;
            }
        }
        tail.iter_mut().for_each(settle);
        self.tail = tail;
        self.reverb.process(
            &echo,
            &mut out,
            Echo {
                level: self.controls.echo_level.get(),
                decay: self.controls.echo_decay.get(),
                damping: self.controls.echo_damping.get(),
            },
        );
        self.finish(&mut out, smoothing);
        self.controls.heard.store(heard, Relaxed);
        self.controls.held.store(self.voices.len() as u32, Relaxed);
        out
    }

    fn finish(&mut self, out: &mut [[f32; 2]; BLOCK], smoothing: f32) {
        let before = self.master;
        self.master += (self.controls.master.get() - before) * smoothing;
        settle(&mut self.master);
        let step = (self.master - before) / BLOCK as f32;
        for (index, frame) in out.iter_mut().enumerate() {
            let gain = before + step * (index + 1) as f32;
            frame[0] *= gain;
            frame[1] *= gain;
        }
        self.limiter.process(out);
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
