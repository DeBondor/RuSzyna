// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/fmradio.cpp (biquad, applySpeaker, limitChunk)
//! Filters, the speaker of a radio and the limiter of the output.

use std::f32::consts::{PI, TAU};

use crate::layout::MAX_CHANNELS;
use crate::stage::Channels;

/// Below this a filter's memory is taken as empty, before the numbers get so small that the processor slows down.
const EMPTY: f32 = 1e-15;

/// The amplitude of a level in decibels.
pub fn db(level: f32) -> f32 {
    10.0_f32.powf(level / 20.0)
}

pub(crate) fn settle(value: &mut f32) {
    if !(value.abs() > EMPTY && value.is_finite()) {
        *value = 0.0;
    }
}

/// Frequency at which the muffling of a voice is defined, as the EFX low-pass of OpenAL has it.
const MUFFLE_FREQUENCY: f32 = 5000.0;

/// The coefficient of a one pole low-pass which lets the given share of the amplitude through at 5 kHz.
pub(crate) fn muffle_coefficient(share: f32, rate: f32) -> f32 {
    if share.is_nan() || share >= 0.9999 {
        return 0.0;
    }
    let power = share.max(0.001).powi(2);
    let cosine = (TAU * MUFFLE_FREQUENCY.min(rate * 0.45) / rate).cos();
    // |H|^2 = (1-a)^2 / (1 - 2 a cos + a^2) solved for a
    let half = 1.0 - power * cosine;
    let a = (half - (half * half - (1.0 - power) * (1.0 - power)).max(0.0).sqrt()) / (1.0 - power);
    a.clamp(0.0, 0.9999)
}

/// Second order filter section, designed after the audio EQ cookbook of Robert Bristow-Johnson.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn design(rate: f32, frequency: f32, q: f32, coefficients: impl Fn(f32, f32) -> [f32; 6]) -> Self {
        let omega = 2.0 * PI * frequency.min(rate * 0.45) / rate;
        let [b0, b1, b2, a0, a1, a2] = coefficients(omega.cos(), omega.sin() / (2.0 * q));
        Self {
            b: [b0 / a0, b1 / a0, b2 / a0],
            a: [a1 / a0, a2 / a0],
            z: [0.0; 2],
        }
    }

    pub fn highpass(rate: f32, frequency: f32, q: f32) -> Self {
        Self::design(rate, frequency, q, |c, alpha| {
            let side = (1.0 + c) * 0.5;
            [side, -(1.0 + c), side, 1.0 + alpha, -2.0 * c, 1.0 - alpha]
        })
    }

    pub fn lowpass(rate: f32, frequency: f32, q: f32) -> Self {
        Self::design(rate, frequency, q, |c, alpha| {
            let side = (1.0 - c) * 0.5;
            [side, 1.0 - c, side, 1.0 + alpha, -2.0 * c, 1.0 - alpha]
        })
    }

    /// `gain` in decibels.
    pub fn peak(rate: f32, frequency: f32, q: f32, gain: f32) -> Self {
        let amplitude = 10.0_f32.powf(gain / 40.0);
        Self::design(rate, frequency, q, |c, alpha| {
            [
                1.0 + alpha * amplitude,
                -2.0 * c,
                1.0 - alpha * amplitude,
                1.0 + alpha / amplitude,
                -2.0 * c,
                1.0 - alpha / amplitude,
            ]
        })
    }

    pub fn process(&mut self, input: f32) -> f32 {
        let output = self.b[0] * input + self.z[0];
        self.z[0] = self.b[1] * input - self.a[0] * output + self.z[1];
        self.z[1] = self.b[2] * input - self.a[1] * output;
        output
    }

    pub fn settle(&mut self) {
        self.z.iter_mut().for_each(settle);
    }
}

/// The loudspeaker a voice is heard through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Speaker {
    /// The radiotelephone of a cab or a hand-held one: a narrow, overdriven voice with the noise of the channel under it.
    RadioPhone,
    /// A pocket-sized plastic receiver with a tiny speaker.
    Cheap,
    /// An old table receiver with a large speaker in a wooden cabinet.
    Wooden,
}

/// Fraction of the noise of the radio channel left under a voice.
const CHANNEL_NOISE: f32 = 0.006;
/// The level of the signal at the input of the amplifier, against overdriving it with modern, loud recordings.
const HEADROOM: f32 = 0.5;

/// A voice passed through an amplifier and a small speaker.
#[derive(Clone, Debug)]
pub(crate) struct SpeakerFilter {
    filters: [Biquad; 4],
    drive: f32,
    gain: f32,
    noise: f32,
    /// State of the noise generator.
    random: u32,
    /// How open the squelch is: the noise is heard only while somebody speaks.
    squelch: f32,
}

impl SpeakerFilter {
    pub fn new(speaker: Speaker, rate: f32) -> Self {
        let (filters, drive, gain, noise) = match speaker {
            // 300-3000 Hz of the telephone channel
            Speaker::RadioPhone => (
                [
                    Biquad::highpass(rate, 330.0, 0.8),
                    Biquad::highpass(rate, 300.0, 0.6),
                    Biquad::peak(rate, 1700.0, 1.0, 5.0),
                    Biquad::lowpass(rate, 3000.0, 0.9),
                ],
                3.0,
                0.75,
                CHANNEL_NOISE,
            ),
            Speaker::Cheap => (
                [
                    Biquad::highpass(rate, 420.0, 0.8),
                    Biquad::highpass(rate, 300.0, 0.6),
                    Biquad::peak(rate, 1900.0, 1.4, 7.0),
                    Biquad::lowpass(rate, 3400.0, 0.9),
                ],
                2.2,
                0.75,
                0.0,
            ),
            Speaker::Wooden => (
                [
                    Biquad::highpass(rate, 65.0, 0.7),
                    Biquad::peak(rate, 130.0, 0.9, 5.0),
                    Biquad::peak(rate, 2400.0, 0.8, -2.5),
                    Biquad::lowpass(rate, 4200.0, 0.6),
                ],
                1.0,
                1.1,
                0.0,
            ),
        };
        Self {
            filters,
            drive,
            gain,
            noise,
            random: 0x2545_f491,
            squelch: 0.0,
        }
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        for sample in samples.iter_mut() {
            self.random ^= self.random << 13;
            self.random ^= self.random >> 17;
            self.random ^= self.random << 5;
            let noise = self.random as f32 * (2.0 / 4_294_967_296.0) - 1.0;
            let open = if sample.abs() > 0.003 { 1.0 } else { 0.0 };
            // opens in a few milliseconds, closes over about a fifth of a second
            let speed = if open > self.squelch { 0.01 } else { 0.0001 };
            self.squelch += (open - self.squelch) * speed;
            let mut value = (*sample * HEADROOM * self.drive).tanh();
            value += noise * self.noise * self.squelch;
            for filter in &mut self.filters {
                value = filter.process(value);
            }
            *sample = value * self.gain;
        }
        settle(&mut self.squelch);
        self.filters.iter_mut().for_each(Biquad::settle);
    }
}

/// Frames the output is computed in at a time.
pub(crate) const BLOCK: usize = 64;

/// The most the output reaches.
pub(crate) const CEILING: f32 = 0.98;

/// Keeps the output below [`CEILING`] by turning it down before a peak comes, all the channels alike; delays it by one
/// block.
#[derive(Clone, Debug)]
pub(crate) struct Limiter {
    held: Channels,
    held_gain: f32,
    gain: f32,
    release: f32,
}

impl Limiter {
    pub fn new(rate: f32) -> Self {
        Self {
            held: [[0.0; BLOCK]; MAX_CHANNELS],
            held_gain: 1.0,
            gain: 1.0,
            // back to full in a fifth of a second
            release: 1.0 - (-(BLOCK as f32) / (0.2 * rate)).exp(),
        }
    }

    /// Takes the next block and gives back the one before it, limited. Switched off it only cuts what goes over the end of
    /// the scale.
    pub fn process(&mut self, block: &mut Channels, is_on: bool) {
        let mut peak = 0.0_f32;
        for sample in block.as_flattened_mut() {
            if !sample.is_finite() {
                *sample = 0.0;
            }
            peak = peak.max(sample.abs());
        }
        let needed = if is_on && peak > CEILING {
            CEILING / peak
        } else {
            1.0
        };
        let recovering = self.gain + (1.0 - self.gain) * self.release;
        // the gain never goes over what either of the blocks it runs between needs
        let end = recovering.min(self.held_gain).min(needed);
        let step = (end - self.gain) / BLOCK as f32;
        std::mem::swap(block, &mut self.held);
        for channel in block.iter_mut() {
            for (index, sample) in channel.iter_mut().enumerate() {
                let gain = self.gain + step * (index + 1) as f32;
                *sample = (*sample * gain).clamp(-1.0, 1.0);
            }
        }
        self.gain = end;
        self.held_gain = needed;
    }

    /// The gain now, 1 when nothing is taken down.
    pub fn gain(&self) -> f32 {
        self.gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(mut process: impl FnMut(f32) -> f32, frequency: f32) -> f32 {
        let mut peak = 0.0_f32;
        for i in 0..48_000 {
            let out = process((TAU * frequency * i as f32 / 48_000.0).sin());
            if i > 24_000 {
                peak = peak.max(out.abs());
            }
        }
        peak
    }

    #[test]
    fn muffling_is_as_defined_at_5_khz() {
        for share in [0.9, 0.447, 0.1] {
            let a = muffle_coefficient(share, 48_000.0);
            let pole = |state: &mut f32, x: f32| {
                *state = x + (*state - x) * a;
                *state
            };
            let mut y = 0.0;
            let high = response(|x| pole(&mut y, x), 5000.0);
            assert!((high - share).abs() < 0.01, "{share}: {high}");
            let mut y = 0.0;
            assert!(response(|x| pole(&mut y, x), 50.0) > 0.9);
        }
        assert_eq!(muffle_coefficient(1.0, 48_000.0), 0.0);
        assert!(muffle_coefficient(0.0, 48_000.0) < 1.0);
    }

    #[test]
    fn biquads_pass_and_stop() {
        let mut low = Biquad::lowpass(48_000.0, 3000.0, 0.7);
        assert!(response(|x| low.process(x), 100.0) > 0.98);
        assert!(response(|x| low.process(x), 12_000.0) < 0.07);
        let mut high = Biquad::highpass(48_000.0, 300.0, 0.7);
        assert!(response(|x| high.process(x), 30.0) < 0.02);
        let mut peak = Biquad::peak(48_000.0, 1000.0, 1.0, 6.0);
        assert!((response(|x| peak.process(x), 1000.0) - db(6.0)).abs() < 0.02);
    }

    #[test]
    fn a_radio_keeps_the_voice_and_loses_the_rest() {
        let level = |frequency| {
            let mut filter = SpeakerFilter::new(Speaker::RadioPhone, 48_000.0);
            response(
                |x| {
                    let mut one = [x * 0.3];
                    filter.process(&mut one);
                    one[0]
                },
                frequency,
            )
        };
        let voice = level(1200.0);
        assert!(voice > 0.2, "{voice}");
        assert!(level(60.0) < 0.1 * voice);
        assert!(level(10_000.0) < 0.1 * voice);
        // silent when nobody speaks
        let mut filter = SpeakerFilter::new(Speaker::RadioPhone, 48_000.0);
        let mut silence = [0.0; 4800];
        filter.process(&mut silence);
        assert!(silence.iter().all(|s| s.abs() < 1e-9));
    }

    #[test]
    fn the_limiter_holds_the_ceiling_without_jumps() {
        let mut limiter = Limiter::new(48_000.0);
        let mut out = Vec::new();
        for block in 0..200 {
            let level = if (50..100).contains(&block) { 5.0 } else { 0.3 };
            let mut samples = [[0.0; BLOCK]; MAX_CHANNELS];
            for (i, sample) in samples[0].iter_mut().enumerate() {
                let t = (block * BLOCK + i) as f32;
                *sample = level * (t * 0.02).sin();
            }
            samples[1].fill(f32::NAN);
            limiter.process(&mut samples, true);
            out.extend(samples[0]);
            assert!(samples[1].iter().all(|s| *s == 0.0));
        }
        assert!(out.iter().all(|s| s.abs() <= CEILING + 1e-4));
        // the quiet part before the peak is as it was
        assert!((out[BLOCK + 79] - 0.3 * (79.0_f32 * 0.02).sin()).abs() < 1e-6);
        // and comes back
        let end = out[out.len() - 400..].iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(end > 0.15, "{end}");
    }

    #[test]
    fn the_limiter_can_be_switched_off() {
        let peak = |is_on: bool| {
            let mut limiter = Limiter::new(48_000.0);
            let mut out = [[0.0; BLOCK]; MAX_CHANNELS];
            for _ in 0..3 {
                out[0].fill(0.5);
                out[1].fill(2.0);
                limiter.process(&mut out, is_on);
            }
            [out[0][BLOCK - 1], out[1][BLOCK - 1], limiter.gain()]
        };
        assert_eq!(peak(false), [0.5, 1.0, 1.0]);
        let [quiet, loud, gain] = peak(true);
        assert!(quiet < 0.25 && loud <= CEILING + 1e-4 && gain < 0.5);
    }
}
