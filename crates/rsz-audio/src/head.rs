// SPDX-License-Identifier: MPL-2.0
//! The sound of a place as it reaches the two ears, computed from a model of the head. It is no measured set of ears and
//! sounds like nobody's in particular:
//!
//! - the **delay** between the ears is that around a ball, by R. S. Woodworth (*Experimental Psychology*, 1938);
//! - the **shadow** of the ball is the filter of one pole and one zero by C. P. Brown and R. O. Duda (*A structural model
//!   for binaural sound synthesis*, IEEE Transactions on Speech and Audio Processing 6(5), 1998);
//! - the **outer ear** is the five echoes of the same paper, whose delays change with the height of the sound. They are
//!   weakened to [`ECHO_STRENGTH`] of what the paper has, since at full strength they colour every sound, and the height is
//!   counted from the horizon all around, so that nothing jumps beside the ears;
//! - what comes from **behind** loses more of its high tones ([`BEHIND`]). This one is ours: the paper tells front and back
//!   apart only by the shoulders and the room, which aren't modelled here.
//!
//! All of it is a function of the direction without a step in it, so that a sound may go anywhere, also through the head.

use std::f32::consts::FRAC_1_SQRT_2;

use crate::dsp::{BLOCK, settle};
use crate::spatial::SPEED_OF_SOUND;
use crate::voice::cubic;

/// The radius of the head of the model, metres: the mean of the men and women measured for the paper.
pub const HEAD_RADIUS: f32 = 0.0875;
/// The radii accepted.
const RADII: (f32, f32) = (0.06, 0.12);
/// How strong the echoes of the outer ear are against those of the paper.
const ECHO_STRENGTH: f32 = 0.6;
/// The share of the high tones what comes from straight behind loses.
const BEHIND: f32 = 0.35;

/// The least of the high tones that gets around the head, and the angle off the ear at which it does, degrees.
const DARKEST: f32 = 0.1;
const DARKEST_AT: f32 = 150.0;

/// The echoes of the outer ear, by the table of the paper with the times in samples at 44.1 kHz: strength, A, B and D of
/// `A cos(side / 2) sin(D (90° - height)) + B`.
const ECHOES: [[f32; 4]; 5] = [
    [0.5, 1.0, 2.0, 1.0],
    [-1.0, 5.0, 4.0, 0.5],
    [0.5, 5.0, 7.0, 0.5],
    [-0.25, 5.0, 11.0, 0.5],
    [0.25, 5.0, 13.0, 0.5],
];
/// The longest delay of them.
const LONGEST_ECHO: f32 = 18.0;
/// Samples every sound is late by, which the reading between them needs.
const MARGIN: f32 = 2.0;
/// A delay which changes by less than this within a block, samples, isn't followed: a hundredth of the noise of 16 bits.
const STILL: f32 = 1e-4;

/// The head at a sampling rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Head {
    rate: f32,
    /// The samples the sound takes for the radius of the head.
    travel: f32,
    /// Twice the speed of sound over the radius, 1/s: where the shadow begins.
    corner: f32,
}

/// What an ear hears of a direction.
#[derive(Clone, Copy, Debug)]
struct Ear {
    /// Samples.
    delay: f32,
    /// The volume of the highest tones against the lowest.
    high: f32,
}

/// A direction as the model has it.
#[derive(Clone, Copy, Debug)]
struct Shape {
    /// Left and right.
    ears: [Ear; 2],
    /// The delays of the echoes, samples.
    echoes: [f32; ECHOES.len()],
    /// The strength of all of them.
    strength: f32,
}

impl Head {
    pub fn new(rate: f32, radius: f32) -> Self {
        let radius = if radius.is_finite() {
            radius.clamp(RADII.0, RADII.1)
        } else {
            HEAD_RADIUS
        };
        Self {
            rate,
            travel: radius / SPEED_OF_SOUND * rate,
            corner: 2.0 * SPEED_OF_SOUND / radius,
        }
    }

    /// `towards`: the cosine of the angle between the direction of the sound and that of the ear.
    fn ear(&self, towards: f32, way: [f32; 3], placed: f32) -> Ear {
        let towards = towards.clamp(-1.0, 1.0);
        // straight to an ear on the near side, around the ball to the other
        let path = if towards >= 0.0 {
            1.0 - towards
        } else {
            1.0 + (-towards).asin()
        };
        let angle = towards.acos().to_degrees() / DARKEST_AT * std::f32::consts::PI;
        let high = 1.0 + DARKEST / 2.0 + (1.0 - DARKEST / 2.0) * angle.cos();
        let high = high * (1.0 - BEHIND * (-way[2]).clamp(0.0, 1.0));
        Ear {
            delay: MARGIN + path * self.travel,
            high: 1.0 + (high - 1.0) * placed,
        }
    }

    /// `way`: to the right, up and ahead. Its length, up to 1, is how much of a direction the sound has: with none it is in
    /// the middle of the head, as recorded.
    fn shape(&self, way: [f32; 3]) -> Shape {
        let placed = length(way).min(1.0);
        // cos(asin(x) / 2)
        let level = (1.0 - (way[0] * way[0]).min(1.0)).sqrt();
        let side = ((1.0 + level) * 0.5).sqrt();
        let below = std::f32::consts::FRAC_PI_2 - way[1].clamp(-1.0, 1.0).asin();
        let scale = self.rate / 44_100.0;
        Shape {
            ears: [self.ear(-way[0], way, placed), self.ear(way[0], way, placed)],
            echoes: ECHOES.map(|[_, a, b, d]| (a * side * (d * below).sin() + b) * scale),
            strength: ECHO_STRENGTH * placed,
        }
    }
}

pub(crate) fn length(way: [f32; 3]) -> f32 {
    way.iter().map(|v| v * v).sum::<f32>().sqrt()
}

/// One direction being played to the two ears. The cost of a block is the same whatever goes in, and none after silence.
pub(crate) struct Unit {
    /// What it is to play in this block; emptied by it.
    pub input: [f32; BLOCK],
    /// What is left of a sound which broke off.
    pub tail: f32,
    /// Whether a voice has it.
    pub held: bool,
    /// The input and the input with the echoes, each with the past it needs before the block.
    dry: Box<[f32]>,
    wet: Box<[f32]>,
    /// The last sample into the shadow of each ear, and out of it.
    memory: [[f32; 2]; 2],
    shape: Option<Shape>,
    /// Silent blocks so far.
    silent: usize,
}

impl Unit {
    pub fn new(rate: f32) -> Self {
        let echoes = (LONGEST_ECHO * rate / 44_100.0) as usize + 3;
        let around = Head::new(rate, RADII.1).travel * (1.0 + std::f32::consts::FRAC_PI_2);
        let delay = (MARGIN + around) as usize + 4;
        Self {
            input: [0.0; BLOCK],
            tail: 0.0,
            held: false,
            dry: vec![0.0; echoes + BLOCK].into(),
            wet: vec![0.0; delay + BLOCK].into(),
            memory: [[0.0; 2]; 2],
            shape: None,
            silent: usize::MAX,
        }
    }

    /// Whether nothing is left in it to be heard.
    pub fn is_silent(&self) -> bool {
        self.silent.saturating_mul(BLOCK) > self.dry.len() + self.wet.len() + BLOCK
    }

    /// Forgets all it holds, and takes the next direction at once.
    pub fn reset(&mut self) {
        self.input.fill(0.0);
        self.dry.fill(0.0);
        self.wet.fill(0.0);
        self.memory = [[0.0; 2]; 2];
        self.tail = 0.0;
        self.shape = None;
        self.silent = usize::MAX;
    }

    /// Adds the block to what the left and the right ear hear, going over from the direction before to `way`.
    pub fn process(&mut self, head: &Head, way: [f32; 3], tail_factor: f32, out: &mut [[f32; BLOCK]]) {
        if self.tail != 0.0 {
            for sample in &mut self.input {
                *sample += self.tail;
                self.tail *= tail_factor;
            }
            settle(&mut self.tail);
        }
        if self.input.iter().all(|sample| *sample == 0.0) {
            if self.is_silent() {
                // whatever comes next starts from there
                self.shape = None;
                return;
            }
            self.silent += 1;
        } else {
            self.silent = 0;
        }
        let to = head.shape(way);
        let from = self.shape.replace(to).unwrap_or(to);
        self.echo(&from, &to);
        let [left, right, ..] = out else {
            return;
        };
        for (ear, out) in [left, right].into_iter().enumerate() {
            self.hear(head, ear, from.ears[ear], to.ears[ear], out);
        }
        self.dry.copy_within(BLOCK.., 0);
        self.wet.copy_within(BLOCK.., 0);
        self.input.fill(0.0);
    }

    /// The outer ear. The model has the same one on both sides, so it is computed once.
    fn echo(&mut self, from: &Shape, to: &Shape) {
        let past = self.dry.len() - BLOCK;
        self.dry[past..].copy_from_slice(&self.input);
        let start = self.wet.len() - BLOCK;
        let wet = &mut self.wet[start..];
        wet.copy_from_slice(&self.input);
        if from.strength == 0.0 && to.strength == 0.0 {
            return;
        }
        for (index, [strength, ..]) in ECHOES.iter().enumerate() {
            let (delay, last) = (from.echoes[index], to.echoes[index]);
            let gain = strength * from.strength;
            let gain_step = (strength * to.strength - gain) / BLOCK as f32;
            let place = past as f32 - last;
            if (last - delay).abs() < STILL
                && let Some(dry) = self.dry.get(place as usize..=place as usize + BLOCK)
            {
                let share = place.fract();
                for (at, (out, pair)) in wet.iter_mut().zip(dry.array_windows::<2>()).enumerate() {
                    *out += (pair[0] + (pair[1] - pair[0]) * share) * (gain + gain_step * (at + 1) as f32);
                }
                continue;
            }
            let step = (last - delay) / BLOCK as f32;
            for (at, out) in wet.iter_mut().enumerate() {
                let t = (at + 1) as f32;
                let place = (past + at) as f32 - (delay + step * t);
                let whole = place as usize;
                let share = place - whole as f32;
                if let Some([a, b]) = self.dry.get(whole..whole + 2) {
                    *out += (a + (b - a) * share) * (gain + gain_step * t);
                }
            }
        }
    }

    /// The samples as late as the ear hears them, going from one delay to another.
    fn delayed(&self, from: f32, to: f32) -> [f32; BLOCK] {
        let past = self.wet.len() - BLOCK;
        let mut heard = [0.0; BLOCK];
        let place = past as f32 - to;
        let whole = place as usize;
        if (to - from).abs() < STILL
            && let Some(wet) = whole
                .checked_sub(1)
                .and_then(|start| self.wet.get(start..start + BLOCK + 3))
        {
            // the weights of the cubic are the same for the whole block
            let t = place.fract();
            let (t2, t3) = (t * t, t * t * t);
            let weights = [
                -0.5 * t + t2 - 0.5 * t3,
                1.0 - 2.5 * t2 + 1.5 * t3,
                0.5 * t + 2.0 * t2 - 1.5 * t3,
                0.5 * (t3 - t2),
            ];
            for (heard, y) in heard.iter_mut().zip(wet.array_windows::<4>()) {
                *heard = y[0] * weights[0] + y[1] * weights[1] + y[2] * weights[2] + y[3] * weights[3];
            }
            return heard;
        }
        let step = (to - from) / BLOCK as f32;
        for (at, heard) in heard.iter_mut().enumerate() {
            let place = (past + at) as f32 - (from + step * (at + 1) as f32);
            let whole = place as usize;
            if let Some(&[a, b, c, d]) = self.wet.get(whole.wrapping_sub(1)..whole + 3) {
                *heard = cubic([a, b, c, d], place - whole as f32);
            }
        }
        heard
    }

    /// The way around the head to one ear, and its shadow.
    fn hear(&mut self, head: &Head, ear: usize, from: Ear, to: Ear, out: &mut [f32; BLOCK]) {
        let samples = self.delayed(from.delay, to.delay);
        // (high s + corner) / (s + corner) by the bilinear transform; the lowest tones pass unchanged
        let double = 2.0 * head.rate;
        let scale = 1.0 / (double + head.corner);
        let pole = (double - head.corner) * scale;
        let high_step = (to.high - from.high) / BLOCK as f32;
        let [mut before, mut heard] = self.memory[ear];
        for (at, (out, sample)) in out.iter_mut().zip(samples).enumerate() {
            let t = (at + 1) as f32;
            let high = (from.high + high_step * t) * double;
            heard = ((high + head.corner) * sample + (head.corner - high) * before) * scale + pole * heard;
            before = sample;
            *out += heard * FRAC_1_SQRT_2;
        }
        settle(&mut heard);
        settle(&mut before);
        self.memory[ear] = [before, heard];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn towards(side: f32, height: f32) -> [f32; 3] {
        let (sin, cos) = side.to_radians().sin_cos();
        let (up, level) = height.to_radians().sin_cos();
        [sin * level, up, cos * level]
    }

    #[test]
    fn the_delay_is_woodworths() {
        let head = Head::new(48_000.0, HEAD_RADIUS);
        for side in -90..=90 {
            let shape = head.shape(towards(side as f32, 0.0));
            let found = (shape.ears[0].delay - shape.ears[1].delay) / 48_000.0;
            let angle = (side as f32).to_radians();
            let expected = HEAD_RADIUS / SPEED_OF_SOUND * (angle + angle.sin());
            assert!((found - expected).abs() < 1e-7, "{side}: {found} {expected}");
        }
        // 0.655 ms at the most
        let most = head.shape([1.0, 0.0, 0.0]);
        assert!(((most.ears[0].delay - most.ears[1].delay) / 48.0 - 0.655).abs() < 0.001);
    }

    /// Nothing jumps anywhere on the sphere, nor within it.
    #[test]
    fn a_small_step_of_the_sound_is_a_small_one_of_the_model() {
        let head = Head::new(48_000.0, HEAD_RADIUS);
        let mut random = rsz_core::Rng::named(3, "sphere");
        let mut worst = [0.0_f32; 3];
        for _ in 0..50_000 {
            let mut draw = || random.range(-1.0, 1.0) as f32;
            let way = [draw(), draw(), draw()];
            let size = length(way).max(1.0);
            let way = way.map(|v| v / size);
            let near = [
                way[0] + 1e-3 * draw(),
                way[1] + 1e-3 * draw(),
                way[2] + 1e-3 * draw(),
            ];
            let size = length(near).max(1.0);
            let (a, b) = (head.shape(way), head.shape(near.map(|v| v / size)));
            for ear in 0..2 {
                worst[0] = worst[0].max((a.ears[ear].delay - b.ears[ear].delay).abs());
                worst[1] = worst[1].max((a.ears[ear].high - b.ears[ear].high).abs());
            }
            for (a, b) in a.echoes.iter().zip(b.echoes) {
                worst[2] = worst[2].max((a - b).abs());
            }
        }
        // the slopes of the arcs grow towards the poles; a thousandth of the way stays below a sample all the same
        assert!(worst[0] < 0.6 && worst[1] < 0.1 && worst[2] < 0.4, "{worst:?}");
    }

    /// The quick way for what stands still gives the same as the one for what moves.
    #[test]
    fn standing_still_is_no_other_sound() {
        let head = Head::new(48_000.0, HEAD_RADIUS);
        let way = towards(70.0, 30.0);
        let run = |creep: f32| {
            let mut unit = Unit::new(48_000.0);
            let mut all = Vec::new();
            for block in 0..60 {
                for (at, sample) in unit.input.iter_mut().enumerate() {
                    *sample = ((block * BLOCK + at) as f32 * 0.3).sin();
                }
                let mut out = [[0.0; BLOCK]; 2];
                let side = if block % 2 == 0 { creep } else { -creep };
                unit.process(&head, [way[0] + side, way[1], way[2]], 0.985, &mut out);
                all.extend(out.concat());
            }
            all
        };
        for (a, b) in run(0.0).iter().zip(run(1e-4)) {
            assert!((a - b).abs() < 1e-3, "{a} {b}");
        }
    }

    #[test]
    fn a_sound_with_no_side_is_as_recorded() {
        let head = Head::new(48_000.0, HEAD_RADIUS);
        let mut unit = Unit::new(48_000.0);
        let mut all = Vec::new();
        for block in 0..40 {
            for (at, sample) in unit.input.iter_mut().enumerate() {
                *sample = ((block * BLOCK + at) as f32 * 0.05).sin();
            }
            let mut out = [[0.0; BLOCK]; 2];
            unit.process(&head, [0.0; 3], 0.985, &mut out);
            assert_eq!(out[0], out[1]);
            all.extend(out[0]);
        }
        let delay = MARGIN + head.travel;
        for (at, sample) in all.iter().enumerate().skip(200) {
            let expected = ((at as f32 - delay) * 0.05).sin() * FRAC_1_SQRT_2;
            assert!((sample - expected).abs() < 1e-3, "{at}: {sample} {expected}");
        }
    }

    #[test]
    fn it_works_at_every_rate_and_falls_silent() {
        for rate in [8000.0, 44_100.0, 384_000.0] {
            for radius in [0.0, HEAD_RADIUS, 1.0, f32::NAN] {
                let head = Head::new(rate, radius);
                let mut unit = Unit::new(rate);
                assert!(unit.is_silent());
                unit.tail = 0.5;
                let mut energy = 0.0;
                let mut blocks = 0;
                while blocks == 0 || !unit.is_silent() {
                    let angle = blocks as f32 * 40.0;
                    let mut out = [[0.0; BLOCK]; 2];
                    unit.process(&head, towards(angle, angle * 0.3), 0.985, &mut out);
                    energy += out.as_flattened().iter().map(|s| s * s).sum::<f32>();
                    blocks += 1;
                    assert!(blocks < 200, "{rate}: it never ends");
                }
                assert!(energy > 0.1 && energy.is_finite(), "{rate} {radius}: {energy}");
            }
        }
    }
}
