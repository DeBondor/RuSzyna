// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/railsingingmodel.cpp
//! The looped sound of the singing rail: noise of the spectrum measured from a recording of one, a few close tones near
//! 1.2-1.5 kHz taking the lead from one another, a ring near 7.84 kHz and a high hiss, over a faint rumble; the smacks,
//! moments the whole singing band swells; and the plums, knocks of the wheels drawn out on their way along the rail.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::ops::Range;

use super::model::{PARTS, decibels, lerp};

/// The level in dB of every 1/24 of an octave from [`MEASURED_FIRST`] up, 0 at the loudest.
#[rustfmt::skip]
const MEASURED: [f64; 232] = [
    -13.4, -13.2, -12.9, -12.6, -12.3, -12.1, -11.5, -10.0, -8.8, -8.0, -8.1, -8.2, -8.5, -8.9, -9.5, -9.4,
    -9.1, -8.8, -8.5, -8.2, -8.0, -7.8, -7.9, -8.0, -8.2, -8.5, -8.9, -9.2, -9.1, -7.7, -6.7, -7.1,
    -7.5, -7.8, -8.0, -8.1, -8.1, -8.1, -7.1, -7.3, -8.1, -8.5, -8.7, -9.6, -8.0, -5.8, -7.3, -4.2,
    0.0, -2.3, -7.6, -6.6, -9.1, -7.9, -8.0, -10.0, -8.2, -6.6, -0.9, -5.5, -12.4, -13.7, -14.3, -16.4,
    -17.3, -15.6, -14.4, -17.8, -17.7, -17.5, -17.7, -17.3, -18.6, -18.2, -17.4, -20.3, -19.4, -20.7, -21.0, -20.2,
    -18.8, -21.2, -22.1, -22.2, -21.7, -21.7, -22.4, -23.4, -22.7, -23.9, -25.1, -24.1, -25.1, -25.3, -26.1, -25.5,
    -28.0, -27.8, -27.8, -27.4, -28.3, -27.2, -27.1, -28.1, -28.9, -29.1, -29.5, -30.1, -31.2, -32.3, -32.6, -30.9,
    -32.0, -32.4, -31.6, -32.4, -31.0, -31.6, -31.4, -33.0, -33.7, -32.8, -34.9, -33.8, -34.2, -33.3, -33.0, -31.1,
    -31.8, -33.1, -33.3, -33.2, -31.0, -32.6, -25.3, -25.4, -24.6, -18.4, -19.3, -23.9, -21.8, -20.8, -33.3, -40.0,
    -40.0, -41.5, -42.5, -43.2, -43.8, -43.3, -43.3, -45.2, -44.9, -45.7, -46.5, -47.2, -47.0, -48.0, -48.0, -48.1,
    -48.5, -48.6, -48.9, -49.6, -49.7, -50.6, -50.4, -50.5, -50.6, -50.8, -50.7, -51.0, -51.2, -51.9, -52.0, -51.6,
    -51.6, -51.7, -51.3, -51.1, -51.2, -51.7, -51.8, -52.2, -52.2, -51.9, -52.0, -51.7, -51.7, -51.4, -51.5, -51.7,
    -51.1, -50.9, -50.4, -49.4, -48.9, -46.5, -43.0, -40.4, -41.4, -43.4, -44.8, -47.9, -50.9, -52.0, -52.2, -53.1,
    -53.3, -53.7, -53.6, -53.4, -53.3, -52.7, -50.1, -50.4, -51.1, -51.0, -50.7, -48.8, -46.9, -48.4, -49.6, -48.4,
    -46.2, -46.2, -47.1, -46.4, -46.5, -46.5, -46.5, -46.1,
];
/// Hz
const MEASURED_FIRST: f64 = 25.0;
const PER_OCTAVE: f64 = 24.0;

/// Samples of every loop.
pub(crate) const LOOP: usize = 1 << 18;

type Signal = Vec<f64>;
type Spectrum = Vec<Complex>;
type Band = Range<f64>;

/// The close tones of the singing, Hz.
const SINGING: Band = 1000.0..1700.0;
/// The ring of the rail near 7.84 kHz, and the hiss over it.
const RING: Band = 7300.0..8400.0;
const HIGH: Band = 8400.0..17000.0;
/// Hz, below this is the rumble; it's less by so many dB than in the recording, and once more in the balance.
const RUMBLE_EDGE: f64 = 250.0;
const RUMBLE_CUT: f64 = -10.0;
const RUMBLE_BALANCE: f64 = -8.0;
/// dB, the noise between the tones and the ring against that of the recording.
const HISS_CUT: f64 = -2.0;
/// dB, the tones of the singing under the noise of their band, so that they don't whistle.
const TONE_LEVEL: f64 = -9.0;
/// dB, the singing band over that of the recording.
const SINGING_BOOST: f64 = 3.0;
/// Samples for every value of a wandering level, which changes slowly.
const CONTROL_STEP: usize = 128;

/// How a level wanders: at what rates (Hz), how steeply its power falls with the rate, and how far (dB, the standard
/// deviation).
struct Wandering {
    rates: Band,
    slope: f64,
    depth: f64,
}

const SINGING_WANDER: Wandering = Wandering {
    rates: 3.0..32.0,
    slope: -0.3,
    depth: 3.2,
};
/// Calm, or the ring chirps like a cricket.
const RING_WANDER: Wandering = Wandering {
    rates: 0.5..16.0,
    slope: 0.5,
    depth: 1.0,
};
const HIGH_WANDER: Wandering = Wandering {
    rates: 0.3..8.0,
    slope: 1.0,
    depth: 0.7,
};
const TONE_WANDER: Wandering = Wandering {
    rates: 1.0..8.0,
    slope: 0.5,
    depth: 12.0,
};

/// The tones measured in the recording, Hz, and how strong each is.
const TONES: [(f64, f64); 7] = [
    (1225.0, 0.3),
    (1300.0, 0.8),
    (1318.0, 1.0),
    (1345.0, 0.6),
    (1368.0, 0.6),
    (1437.0, 0.9),
    (1455.0, 0.8),
];
/// More of them, weaker, between and around the measured ones.
const EXTRA_TONES: usize = 6;

/// The time constants of the rise and of the fall of a swell, s. Those of a far train are drawn out on their way.
struct Swelling {
    rise: f64,
    fall: f64,
}
const NEAR_SWELLS: Swelling = Swelling {
    rise: 0.015,
    fall: 0.035,
};
const FAR_SWELLS: Swelling = Swelling {
    rise: 0.03,
    fall: 0.09,
};
/// A second, and the standard deviation of the spacing as a share of it.
const SWELL_RATE: f64 = 3.5;
const SWELL_SPREAD: f64 = 0.4;
/// dB at the top of the strongest swell.
const SWELL_DEPTH: f64 = 10.0;

/// What the plums are scaled against.
const PLUM_BAND: Band = 800.0..1500.0;
/// Hz, from and to.
const PLUM_FALL: (f64, f64) = (1320.0, 920.0);
/// Seconds.
const PLUM_LENGTH: Band = 0.035..0.06;
/// dB over the band they're heard in.
const PLUM_LEVEL: f64 = 12.0;
/// Seconds between the plums of a near and of a far train.
const NEAR_PLUMS: Band = 1.0..2.0;
const FAR_PLUMS: Band = 3.0..5.0;
/// -3 dB of the full scale.
const PEAK: f64 = 0.7079 * 32767.0;

#[derive(Clone, Copy, Default)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    fn polar(angle: f64) -> Self {
        let (im, re) = angle.sin_cos();
        Self { re, im }
    }
    fn power(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
}

/// The fast Fourier transform, in place; the count is a power of two. The inverse isn't divided by the count.
fn transform(data: &mut [Complex], inverse: bool) {
    let count = data.len();
    let mut reversed = 0;
    for index in 1..count {
        let mut bit = count >> 1;
        while reversed & bit != 0 {
            reversed ^= bit;
            bit >>= 1;
        }
        reversed ^= bit;
        if index < reversed {
            data.swap(index, reversed);
        }
    }
    let angle = if inverse { TAU } else { -TAU } / count as f64;
    // the turns of the whole length, of which every stage takes every n-th
    let turns: Vec<Complex> = (0..count / 2).map(|i| Complex::polar(angle * i as f64)).collect();
    let mut length = 2;
    while length <= count {
        let stride = count / length;
        for group in data.chunks_exact_mut(length) {
            let (evens, odds) = group.split_at_mut(length / 2);
            for ((even, odd), turn) in evens.iter_mut().zip(odds).zip(turns.iter().step_by(stride)) {
                let turned = Complex {
                    re: odd.re * turn.re - odd.im * turn.im,
                    im: odd.re * turn.im + odd.im * turn.re,
                };
                *odd = Complex {
                    re: even.re - turned.re,
                    im: even.im - turned.im,
                };
                even.re += turned.re;
                even.im += turned.im;
            }
        }
        length *= 2;
    }
}

fn to_spectrum(signal: &[f64]) -> Spectrum {
    let mut data: Spectrum = signal.iter().map(|re| Complex { re: *re, im: 0.0 }).collect();
    transform(&mut data, false);
    data
}

fn to_signal(mut data: Spectrum) -> Signal {
    transform(&mut data, true);
    let count = data.len() as f64;
    data.iter().map(|value| value.re / count).collect()
}

/// Multiplies every bin of the spectrum of a real signal by what `gain` gives for its frequency.
fn shape(data: &mut [Complex], rate: f64, gain: impl Fn(f64) -> f64) {
    let count = data.len();
    for index in 0..=count / 2 {
        let factor = gain(index as f64 * rate / count as f64);
        data[index].re *= factor;
        data[index].im *= factor;
        if index > 0 && index < count / 2 {
            data[count - index].re *= factor;
            data[count - index].im *= factor;
        }
    }
}

fn filtered(signal: &[f64], rate: f64, gain: impl Fn(f64) -> f64) -> Signal {
    let mut data = to_spectrum(signal);
    shape(&mut data, rate, gain);
    to_signal(data)
}

fn within(band: &Band) -> impl Fn(f64) -> f64 {
    |frequency| if band.contains(&frequency) { 1.0 } else { 0.0 }
}

fn root_mean_square(signal: &[f64]) -> f64 {
    if signal.is_empty() {
        return 0.0;
    }
    (signal.iter().map(|v| v * v).sum::<f64>() / signal.len() as f64).sqrt()
}

fn scale(signal: &mut [f64], factor: f64) {
    for value in signal {
        *value *= factor;
    }
}

/// The level measured at the given frequency, dB, straight between the measured points in octaves.
fn measured_level(frequency: f64) -> f64 {
    if frequency <= MEASURED_FIRST {
        return MEASURED[0];
    }
    let position = (frequency / MEASURED_FIRST).log2() * PER_OCTAVE;
    let index = position as usize;
    match MEASURED.get(index + 1) {
        Some(next) => lerp(MEASURED[index], *next, position - index as f64),
        None => MEASURED[MEASURED.len() - 1],
    }
}

/// The Mersenne Twister, MT19937: the same numbers for the same seed as in the C++.
struct Twister {
    state: [u32; 624],
    at: usize,
}

impl Twister {
    fn new(seed: u32) -> Self {
        let mut state = [seed; 624];
        for index in 1..state.len() {
            let before = state[index - 1];
            state[index] = 1_812_433_253_u32
                .wrapping_mul(before ^ (before >> 30))
                .wrapping_add(index as u32);
        }
        Self { state, at: 624 }
    }

    fn next(&mut self) -> u32 {
        if self.at == self.state.len() {
            self.at = 0;
            for index in 0..624 {
                let mixed = (self.state[index] & 0x8000_0000) | (self.state[(index + 1) % 624] & 0x7fff_ffff);
                let twist = if mixed & 1 == 1 { 0x9908_b0df } else { 0 };
                self.state[index] = self.state[(index + 397) % 624] ^ (mixed >> 1) ^ twist;
            }
        }
        let mut value = self.state[self.at];
        self.at += 1;
        value ^= value >> 11;
        value ^= (value << 7) & 0x9d2c_5680;
        value ^= (value << 15) & 0xefc6_0000;
        value ^ (value >> 18)
    }

    /// 0-1.
    fn unit(&mut self) -> f64 {
        f64::from(self.next() >> 8) / 16_777_216.0
    }

    fn uniform(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * self.unit()
    }

    /// Of the normal distribution.
    fn gaussian(&mut self) -> f64 {
        let first = (f64::from(self.next() >> 8) + 1.0) / 16_777_217.0;
        let second = self.unit();
        (-2.0 * first.ln()).sqrt() * (TAU * second).cos()
    }

    fn noise(&mut self, count: usize) -> Signal {
        (0..count).map(|_| self.gaussian()).collect()
    }
}

struct Maker {
    random: Twister,
    rate: f64,
}

/// The loops of the parts of the sound, each of [`LOOP`] samples, their ends running into their starts without a jump.
/// They are of one scale: the peak of those of a near train together is at -3 dB. It takes a second or so.
pub(crate) fn make_sound(rate: u32, seed: u32) -> [Vec<i16>; PARTS] {
    if rate == 0 {
        return Default::default();
    }
    Maker {
        random: Twister::new(seed),
        rate: f64::from(rate),
    }
    .make()
}

impl Maker {
    fn make(mut self) -> [Vec<i16>; PARTS] {
        let mut singing = self.measured_noise();
        self.wander_band(&mut singing, &SINGING, &SINGING_WANDER);
        self.wander_band(&mut singing, &RING, &RING_WANDER);
        self.wander_band(&mut singing, &HIGH, &HIGH_WANDER);
        // the tones go into the noise of the singing band, under it, and the band is made a little louder
        let mut band = self.take_singing_band(&mut singing);
        let mut tones = self.singing_tones();
        let level = decibels(TONE_LEVEL) * root_mean_square(&band) / root_mean_square(&tones).max(1e-12);
        scale(&mut tones, level);
        let boost = decibels(SINGING_BOOST);
        for ((band, tone), singing) in band.iter_mut().zip(&tones).zip(&mut singing) {
            *band = (*band + tone) * boost;
            *singing += *band;
        }
        // the swells take the band louder for a moment: what they add is the smacks
        let mut near = self.swells(&band, &NEAR_SWELLS);
        let mut far = self.swells(&band, &FAR_SWELLS);
        let gains = self.balance(&singing, &near);
        for signal in [&mut singing, &mut near, &mut far] {
            *signal = self.equalised(signal, &gains);
        }
        let reference = self.level_in(&to_spectrum(&singing), &PLUM_BAND);
        let near_plums = self.plums(reference, &NEAR_PLUMS);
        let far_plums = self.plums(reference, &FAR_PLUMS);
        let peak = (0..LOOP)
            .map(|i| (singing[i] + near[i] + near_plums[i]).abs())
            .fold(0.0, f64::max);
        let factor = if peak > 0.0 { PEAK / peak } else { 0.0 };
        [singing, near, far, near_plums, far_plums].map(|signal| {
            signal
                .iter()
                .map(|value| (value * factor).round().clamp(-32767.0, 32767.0) as i16)
                .collect()
        })
    }

    /// Noise of the spectrum of the recording, with less of its rumble.
    fn measured_noise(&mut self) -> Signal {
        let noise = self.random.noise(LOOP);
        filtered(&noise, self.rate, |frequency| {
            if frequency <= 0.0 {
                return 0.0;
            }
            let low = 1.0 / (1.0 + (frequency / RUMBLE_EDGE).powi(8)).sqrt();
            decibels(measured_level(frequency)) * (1.0 - low * (1.0 - decibels(RUMBLE_CUT)))
        })
    }

    /// A level of the standard deviation of 1, wandering as given, of a value for every sample. It's made at a rate low
    /// enough for its slow changes, and drawn straight between its values, the last running into the first.
    fn wander(&mut self, wandering: &Wandering) -> Signal {
        let points = LOOP / CONTROL_STEP;
        let noise = self.random.noise(points);
        let mut coarse = filtered(&noise, self.rate / CONTROL_STEP as f64, |rate| {
            if wandering.rates.contains(&rate) {
                rate.powf(-wandering.slope / 2.0)
            } else {
                0.0
            }
        });
        let level = root_mean_square(&coarse).max(1e-12);
        scale(&mut coarse, 1.0 / level);
        (0..LOOP)
            .map(|index| {
                let point = index / CONTROL_STEP;
                let share = (index % CONTROL_STEP) as f64 / CONTROL_STEP as f64;
                lerp(coarse[point], coarse[(point + 1) % points], share)
            })
            .collect()
    }

    /// Lets the level of the part of the signal within the band wander, its mean power kept.
    fn wander_band(&mut self, signal: &mut Signal, band: &Band, wandering: &Wandering) {
        let part = filtered(signal, self.rate, within(band));
        let mut gains = self.wander(wandering);
        for value in &mut gains {
            *value = decibels(wandering.depth * *value);
        }
        let level = root_mean_square(&gains);
        for ((value, part), gain) in signal.iter_mut().zip(&part).zip(&gains) {
            *value += part * (gain / level - 1.0);
        }
    }

    /// Takes the singing band out of the signal and gives it back. The noise of the rest is made a little quieter, the
    /// rumble and the ring as they are.
    fn take_singing_band(&self, signal: &mut Signal) -> Signal {
        let taken = filtered(signal, self.rate, within(&SINGING));
        *signal = filtered(signal, self.rate, |frequency| {
            if SINGING.contains(&frequency) {
                0.0
            } else if frequency < RUMBLE_EDGE || RING.contains(&frequency) {
                1.0
            } else {
                decibels(HISS_CUT)
            }
        });
        taken
    }

    /// The close tones of the singing, each of a whole number of periods in the loop, taking the lead from one another.
    fn singing_tones(&mut self) -> Signal {
        let mut tones = TONES.to_vec();
        for _ in 0..EXTRA_TONES {
            let frequency = self.random.uniform(1180.0, 1520.0);
            tones.push((frequency, self.random.uniform(0.35, 0.7)));
        }
        let mut output = vec![0.0; LOOP];
        for (frequency, strength) in tones {
            let periods = (frequency * LOOP as f64 / self.rate).round();
            let phase = self.random.uniform(0.0, TAU);
            let level = self.wander(&TONE_WANDER);
            for (index, (value, level)) in output.iter_mut().zip(&level).enumerate() {
                let turn = TAU * periods * index as f64 / LOOP as f64;
                *value += strength * decibels(TONE_WANDER.depth * level) * (turn + phase).sin();
            }
        }
        output
    }

    /// The root mean square of the part of a signal within the band, from its spectrum.
    fn level_in(&self, data: &[Complex], band: &Band) -> f64 {
        let count = data.len();
        let power: f64 = (1..count / 2)
            .filter(|index| band.contains(&(*index as f64 * self.rate / count as f64)))
            .map(|index| 2.0 * data[index].power())
            .sum();
        power.sqrt() / count as f64
    }

    /// A tone falling, up in the first tenth of it and dying away over the rest.
    fn add_plum(&mut self, signal: &mut [f64], start: usize, level: f64) {
        let random = &mut self.random;
        let duration = random.uniform(PLUM_LENGTH.start, PLUM_LENGTH.end);
        let from = PLUM_FALL.0 * (0.02 * random.gaussian()).exp2();
        let to = PLUM_FALL.1 * (0.02 * random.gaussian()).exp2();
        let mut phase = random.uniform(0.0, TAU);
        let length = (duration * self.rate) as usize;
        for index in 0..length {
            let share = index as f64 / length as f64;
            phase += TAU * from * (to / from).powf(share) / self.rate;
            let envelope = if share < 0.1 {
                (FRAC_PI_2 * share / 0.1).sin().powi(2)
            } else {
                (FRAC_PI_2 * (share - 0.1) / 0.9).cos().powi(2)
            };
            signal[(start + index) % LOOP] += level * envelope * phase.sin();
        }
    }

    /// The plums, spaced as given, over the given level of their band.
    fn plums(&mut self, reference: f64, spacing: &Band) -> Signal {
        let mut output = vec![0.0; LOOP];
        let length = LOOP as f64 / self.rate;
        let level = reference * std::f64::consts::SQRT_2 * decibels(PLUM_LEVEL);
        let mut time = self.random.uniform(0.0, spacing.start);
        // none running over the end of the loop: a plum cut in two would start the loop with its tail
        while time < length - PLUM_LENGTH.end {
            let level = level * self.random.uniform(0.6, 1.0);
            self.add_plum(&mut output, (time * self.rate) as usize, level);
            time += self.random.uniform(spacing.start, spacing.end);
        }
        output
    }

    /// What the swells add to the given band. Where two of them meet, the stronger counts.
    fn swells(&mut self, band: &[f64], swell: &Swelling) -> Signal {
        let mut level = vec![0.0_f64; LOOP];
        let before = (4.0 * swell.rise * self.rate) as usize;
        let after = (6.0 * swell.fall * self.rate) as usize;
        let length = LOOP as f64 / self.rate;
        let spacing = 1.0 / SWELL_RATE;
        let mut time = self.random.uniform(0.0, spacing);
        while time < length {
            let strength = self.random.uniform(0.5, 1.0);
            let top = (time * self.rate) as usize + LOOP;
            for index in top - before.min(LOOP)..top + after {
                let offset = (index as f64 - top as f64) / self.rate;
                let shape = if offset < 0.0 {
                    (offset / swell.rise).exp()
                } else {
                    (-offset / swell.fall).exp()
                };
                let value = &mut level[index % LOOP];
                *value = value.max(strength * shape);
            }
            let spread = 1.0 + SWELL_SPREAD * self.random.gaussian();
            time += spacing * spread.max(0.1);
        }
        band.iter()
            .zip(&level)
            .map(|(band, level)| band * (decibels(SWELL_DEPTH * level) - 1.0))
            .collect()
    }

    /// The gain for every sixth of an octave which gives the sound the balance of the bands of the recording: 1 over the
    /// singing band, the rumble lower.
    fn balance(&self, singing: &[f64], smacks: &[f64]) -> Vec<f64> {
        let both: Signal = singing.iter().zip(smacks).map(|(a, b)| a + b).collect();
        let data = to_spectrum(&both);
        let centres = balance_centres(self.rate);
        // the powers of the recording and of the sound in the bins nearest each centre; as many of each, so the ratio of
        // the sums is that of the means
        let mut sums = vec![(0.0, 0.0); centres.len()];
        for (index, bin) in data.iter().enumerate().take(LOOP / 2 + 1).skip(1) {
            let frequency = index as f64 * self.rate / LOOP as f64;
            let position = ((frequency / MEASURED_FIRST).log2() * 6.0 + 0.5).floor();
            if position < 0.0 {
                continue;
            }
            if let Some(sum) = sums.get_mut(position as usize) {
                sum.0 += 10.0_f64.powf(measured_level(frequency) / 10.0);
                sum.1 += bin.power();
            }
        }
        let mut gains: Vec<f64> = sums
            .iter()
            .map(|(target, actual)| if *actual > 0.0 { target / actual } else { 1.0 })
            .collect();
        let singing: Vec<f64> = centres
            .iter()
            .zip(&gains)
            .filter(|(centre, _)| SINGING.contains(centre))
            .map(|(_, gain)| *gain)
            .collect();
        let mean = if singing.is_empty() {
            1.0
        } else {
            singing.iter().sum::<f64>() / singing.len() as f64
        };
        for (gain, centre) in gains.iter_mut().zip(&centres) {
            *gain /= mean;
            if *centre < RUMBLE_EDGE {
                *gain *= 10.0_f64.powf(RUMBLE_BALANCE / 10.0);
            }
            *gain = gain.sqrt();
        }
        gains
    }

    /// The signal through the gains of the balance, straight between them in octaves.
    fn equalised(&self, signal: &[f64], gains: &[f64]) -> Signal {
        let Some(last) = gains.last() else {
            return signal.to_vec();
        };
        filtered(signal, self.rate, |frequency| {
            if frequency <= 0.0 {
                return 0.0;
            }
            let position = (frequency.max(MEASURED_FIRST) / MEASURED_FIRST).log2() * 6.0;
            let index = position as usize;
            match gains.get(index + 1) {
                Some(next) => lerp(gains[index], *next, position - index as f64),
                None => *last,
            }
        })
    }
}

/// The middles of the sixths of an octave the sound is balanced over: from 25 Hz up, below 20 kHz and half the rate.
fn balance_centres(rate: f64) -> Vec<f64> {
    let top = (0.5 * rate).min(20_000.0);
    if top <= MEASURED_FIRST {
        return Vec::new();
    }
    let count = ((top / MEASURED_FIRST).log2() * 6.0).ceil() as i32;
    (0..count)
        .map(|step| MEASURED_FIRST * (f64::from(step) / 6.0).exp2())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::model::Part;
    use super::*;
    use std::sync::OnceLock;

    const RATE: f64 = 44_100.0;

    fn sound() -> &'static [Vec<i16>; PARTS] {
        static MADE: OnceLock<[Vec<i16>; PARTS]> = OnceLock::new();
        MADE.get_or_init(|| make_sound(44_100, 3))
    }

    fn part(part: Part) -> &'static [i16] {
        &sound()[part as usize]
    }

    /// The power at one frequency (the Goertzel filter), for the whole of the loop.
    fn power_at(samples: &[i16], frequency: f64) -> f64 {
        let coefficient = 2.0 * (TAU * frequency / RATE).cos();
        let (mut previous, mut before) = (0.0, 0.0);
        for sample in samples {
            let current = f64::from(*sample) + coefficient * previous - before;
            before = previous;
            previous = current;
        }
        let count = samples.len() as f64;
        (previous * previous + before * before - coefficient * previous * before) / (count * count)
    }

    fn band_power(samples: &[i16], band: Band) -> f64 {
        let count = ((band.end - band.start) / 23.7).ceil() as usize;
        let sum: f64 = (0..count)
            .map(|i| power_at(samples, band.start + 23.7 * i as f64))
            .sum();
        sum / count as f64
    }

    fn rms(samples: &[i16]) -> f64 {
        root_mean_square(&samples.iter().map(|s| f64::from(*s)).collect::<Vec<_>>())
    }

    #[test]
    fn the_twister_is_the_standard_one() {
        let mut twister = Twister::new(5489);
        // the 10000th value the C++ standard asks of a default std::mt19937
        let value = (0..10_000).map(|_| twister.next()).last();
        assert_eq!(value, Some(4_123_659_995));
    }

    #[test]
    fn the_transform_goes_there_and_back() {
        let signal: Signal = (0..64).map(|i| f64::from(i * i % 17)).collect();
        let back = to_signal(to_spectrum(&signal));
        assert!(signal.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-9));
        let wave: Signal = (0..64).map(|i| (TAU * 5.0 * f64::from(i) / 64.0).cos()).collect();
        let data = to_spectrum(&wave);
        assert!((data[5].re - 32.0).abs() < 1e-9 && data[6].power() < 1e-9);
    }

    #[test]
    fn the_same_seed_gives_the_same_loops_of_one_length() {
        assert!(sound().iter().all(|samples| samples.len() == LOOP));
        assert!(*sound() == make_sound(44_100, 3));
        assert!(sound()[0] != make_sound(44_100, 4)[0]);
        assert!(make_sound(0, 3)[0].is_empty());
    }

    #[test]
    fn a_near_train_peaks_at_3_db_under_the_full_scale() {
        let parts = [Part::Singing, Part::SmacksNear, Part::PlumsNear].map(part);
        let peak = (0..LOOP)
            .map(|i| parts.iter().map(|p| i32::from(p[i])).sum::<i32>().abs())
            .max();
        assert!((f64::from(peak.unwrap()) / PEAK - 1.0).abs() < 0.001);
    }

    #[test]
    fn the_loops_run_into_their_starts() {
        for samples in sound() {
            let jump = |a: i16, b: i16| (i32::from(a) - i32::from(b)).abs();
            let steepest = samples.windows(2).map(|w| jump(w[1], w[0])).max().unwrap();
            assert!(jump(samples[0], samples[LOOP - 1]) <= steepest);
        }
    }

    #[test]
    fn the_singing_has_its_tones_and_its_ring() {
        let singing = part(Part::Singing);
        let tones = band_power(singing, 1250.0..1470.0);
        assert!(tones > 30.0 * band_power(singing, 3000.0..5000.0));
        let ring = band_power(singing, 7700.0..7950.0);
        assert!(ring > 5.0 * band_power(singing, 6000.0..6500.0));
    }

    #[test]
    fn the_smacks_are_swells_now_and_then() {
        let near = part(Part::SmacksNear);
        let quiet = near.iter().filter(|s| s.abs() < 30).count();
        assert!(quiet * 2 > near.len());
        assert!(band_power(near, 1250.0..1470.0) > 100.0 * band_power(near, 3000.0..6000.0));
        assert!(rms(part(Part::SmacksFar)) > 1.3 * rms(near));
    }

    #[test]
    fn the_plums_are_short_falling_tones() {
        let plums = part(Part::PlumsNear);
        let quiet = plums.iter().filter(|s| **s == 0).count();
        assert!(quiet as f64 > 0.9 * plums.len() as f64);
        assert!(band_power(plums, 900.0..1350.0) > 100.0 * band_power(plums, 2500.0..5000.0));
        assert!(rms(part(Part::PlumsFar)) < 0.8 * rms(plums));
        let start = plums.iter().position(|s| *s != 0).unwrap();
        let crossings = |range: Range<usize>| {
            let signs = plums[range].windows(2);
            signs.filter(|w| (w[0] < 0) != (w[1] < 0)).count()
        };
        assert!(crossings(start..start + 500) > crossings(start + 1000..start + 1500));
    }

    #[test]
    fn the_centres_of_the_balance() {
        for (rate, count, last) in [
            (44_100.0, 58, 18_101.934),
            (48_000.0, 58, 18_101.934),
            (96_000.0, 58, 18_101.934),
            (22_050.0, 53, 10_159.367),
        ] {
            let centres = balance_centres(rate);
            assert_eq!((centres.len(), centres[0]), (count, 25.0));
            assert!((centres[count - 1] / last - 1.0).abs() < 1e-6);
        }
        assert!(balance_centres(0.0).is_empty());
    }
}
