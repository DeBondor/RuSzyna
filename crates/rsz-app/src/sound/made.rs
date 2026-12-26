// SPDX-License-Identifier: MPL-2.0
//! Sounds made in code, all our own: wind, rain, steps, the clicks of the interface.

use std::f32::consts::{PI, TAU};

use rsz_audio::{SampleId, SoundBank};
use rsz_core::Rng;

use crate::content::footing::Floor;

/// Samples a second.
pub const RATE: u32 = 24_000;
/// How many steps there are for each floor, so that no two after each other are the same.
pub const STEPS: usize = 5;

pub(super) fn seconds(length: f32) -> usize {
    (length * RATE as f32) as usize
}

pub(super) fn noise(rng: &mut Rng) -> f32 {
    rng.range(-1.0, 1.0) as f32
}

/// Lets a band of the tones through: two poles, tuned while it runs.
#[derive(Clone, Copy, Default)]
pub(super) struct Band {
    low: f32,
    band: f32,
}

impl Band {
    /// The low tones and those around `frequency`, the narrower the smaller `width` is.
    pub(super) fn step(&mut self, input: f32, frequency: f32, width: f32) -> (f32, f32) {
        let pull = 2.0 * (PI * (frequency / RATE as f32).min(0.16)).sin();
        self.low += pull * self.band;
        let high = input - self.low - width * self.band;
        self.band += pull * high;
        (self.low, self.band)
    }
}

/// Makes the end run into the beginning, so that it can go on for ever.
pub(super) fn loop_round(mut sound: Vec<f32>, overlap: usize) -> Vec<f32> {
    let length = sound.len().saturating_sub(overlap);
    for index in 0..overlap.min(length) {
        let share = index as f32 / overlap as f32;
        // two noises which have nothing to do with each other keep their strength this way
        sound[index] = sound[index] * share.sqrt() + sound[length + index] * (1.0 - share).sqrt();
    }
    sound.truncate(length);
    sound
}

/// As the mixer takes it, with its loudest sample at `peak`.
pub(super) fn finish(sound: &[f32], peak: f32) -> Vec<i16> {
    let loudest = sound
        .iter()
        .fold(0.0_f32, |most, sample| most.max(sample.abs()))
        .max(1e-6);
    let gain = peak / loudest * f32::from(i16::MAX);
    sound.iter().map(|sample| (sample * gain) as i16).collect()
}

/// Wind in the open: a low roar whose tone goes up and down with the gusts.
pub fn wind() -> Vec<i16> {
    let mut rng = Rng::named(1, "wind");
    let (length, overlap) = (seconds(12.0), seconds(2.0));
    let (mut roar, mut whistle) = (Band::default(), Band::default());
    let sound = (0..length + overlap)
        .map(|index| {
            let turn = index as f32 / length as f32 * TAU;
            // whole numbers of waves fit into the loop
            let gust = 0.5 + 0.28 * (turn * 2.0).sin() + 0.22 * (turn * 5.0 + 1.3).sin();
            let input = noise(&mut rng);
            let (low, _) = roar.step(input, 120.0 + 260.0 * gust, 0.9);
            let (_, band) = whistle.step(input, 420.0 + 380.0 * gust, 0.12);
            low * (0.45 + 0.55 * gust) + band * 0.05 * gust * gust
        })
        .collect();
    finish(&loop_round(sound, overlap), 0.7)
}

/// Rain on the ground and on leaves around one: a hiss of drops too many to count, and some one hears by themselves.
pub fn rain() -> Vec<i16> {
    let mut rng = Rng::named(1, "rain");
    let (length, overlap) = (seconds(8.0), seconds(1.0));
    let (mut hiss, mut near) = (Band::default(), Band::default());
    let mut drop = 0.0_f32;
    let sound = (0..length + overlap)
        .map(|_| {
            let input = noise(&mut rng);
            if rng.unit() < 0.004 {
                drop = 0.4 + 0.6 * rng.unit() as f32;
            }
            drop *= 0.985;
            let (low, band) = hiss.step(input, 2600.0, 1.2);
            let (_, patter) = near.step(input * drop, 3200.0, 0.4);
            band * 0.7 + low * 0.12 + patter * 0.8
        })
        .collect();
    finish(&loop_round(sound, overlap), 0.55)
}

/// Rain on a roof over one: duller, with a drumming.
pub fn rain_on_roof() -> Vec<i16> {
    let mut rng = Rng::named(1, "roof");
    let (length, overlap) = (seconds(8.0), seconds(1.0));
    let (mut body, mut ring) = (Band::default(), Band::default());
    let mut drops = [0.0_f32; 4];
    let sound = (0..length + overlap)
        .map(|_| {
            let input = noise(&mut rng);
            for drop in &mut drops {
                if rng.unit() < 0.0025 {
                    *drop = 0.3 + 0.7 * rng.unit() as f32;
                }
                *drop *= 0.992;
            }
            let hit: f32 = drops.iter().sum();
            let (low, _) = body.step(input * (0.25 + hit), 520.0, 0.8);
            let (_, tin) = ring.step(input * hit, 1150.0, 0.1);
            low + tin * 0.22
        })
        .collect();
    finish(&loop_round(sound, overlap), 0.6)
}

/// A step on a floor. `number` tells the steps of one floor apart.
pub fn step(floor: Floor, number: usize) -> Vec<i16> {
    let mut rng = Rng::named(number as u64, &format!("step {floor:?}"));
    let vary = |rng: &mut Rng| 0.9 + 0.2 * rng.unit() as f32;
    // the heel, and the ball of the foot a little later
    let roll = seconds(0.085 * vary(&mut rng));
    let length = seconds(0.34);
    // how the floor answers: a thud, a band of noise, how long it rings, how it crunches
    let (thud, thud_tone, tone, width, decay, crunch, peak) = match floor {
        Floor::Earth => (0.8, 85.0, 700.0, 1.0, 0.045, 0.15, 0.42),
        Floor::Grass => (0.45, 70.0, 1900.0, 1.1, 0.075, 0.35, 0.34),
        Floor::Gravel => (0.4, 90.0, 2700.0, 0.7, 0.085, 1.0, 0.55),
        Floor::Stone => (0.75, 130.0, 1500.0, 0.6, 0.022, 0.05, 0.48),
        Floor::Wood => (1.0, 165.0, 620.0, 0.35, 0.05, 0.04, 0.55),
        Floor::Metal => (0.6, 210.0, 1350.0, 0.05, 0.11, 0.03, 0.45),
    };
    let tone = tone * vary(&mut rng);
    let mut band = Band::default();
    let mut grain = 0.0_f32;
    let sound: Vec<f32> = (0..length)
        .map(|index| {
            let hits = [(0, 1.0), (roll, 0.62)].map(|(start, strength)| {
                let after = index.checked_sub(start).map(|after| after as f32 / RATE as f32);
                after.map_or((0.0, 0.0), |after| {
                    let attack = (after / 0.002).min(1.0);
                    let low = (TAU * thud_tone * after).sin() * (-after / 0.03).exp();
                    (
                        attack * strength * (-after / decay).exp(),
                        attack * strength * low,
                    )
                })
            });
            let strength = hits[0].0 + hits[1].0;
            // stones which move under the shoe: bursts of noise which come by chance
            if rng.unit() < 0.012 {
                grain = rng.unit() as f32;
            }
            grain *= 0.975;
            let rough = 1.0 - crunch + crunch * grain * 3.0;
            let (_, answer) = band.step(noise(&mut rng) * strength * rough, tone, width);
            answer + thud * (hits[0].1 + hits[1].1)
        })
        .collect();
    // nothing is cut off at the end
    let fade = seconds(0.04);
    let faded: Vec<f32> = sound
        .iter()
        .enumerate()
        .map(|(index, sample)| sample * ((length - index) as f32 / fade as f32).min(1.0))
        .collect();
    finish(&faded, peak)
}

/// A door which slides shut or open: a hiss, and the latch.
pub fn door() -> Vec<i16> {
    let mut rng = Rng::named(1, "door");
    let length = seconds(1.5);
    let mut band = Band::default();
    let sound: Vec<f32> = (0..length)
        .map(|index| {
            let time = index as f32 / RATE as f32;
            let slide = (time / 0.12).min(1.0) * ((1.25 - time) / 0.2).clamp(0.0, 1.0);
            let (low, tone) = band.step(noise(&mut rng) * slide, 340.0 + 120.0 * time, 0.5);
            let latch = time - 1.22;
            let knock = if latch > 0.0 {
                ((TAU * 145.0 * latch).sin() + 0.5 * (TAU * 410.0 * latch).sin()) * (-latch / 0.035).exp()
            } else {
                0.0
            };
            low * 0.4 + tone * 0.25 + knock * 0.8
        })
        .collect();
    finish(&sound, 0.6)
}

/// The sound of a door as a sample of a bank.
pub fn door_sample(bank: &mut SoundBank) -> SampleId {
    bank.generated("ruszyna_door", door(), RATE)
}

/// The whistle of a conductor: a high tone the pea in it cuts into a trill, with the breath behind it.
pub fn whistle() -> Vec<i16> {
    let mut rng = Rng::named(1, "whistle");
    let mut breath = Band::default();
    let length = seconds(1.1);
    let mut turn = 0.0_f32;
    let sound: Vec<f32> = (0..length)
        .map(|index| {
            let time = index as f32 / RATE as f32;
            // the pea goes round some thirty times a second, a little unevenly, and lowers the tone as it covers the hole
            let pea = (TAU * (31.0 * time + 0.35 * (TAU * 2.3 * time).sin())).sin();
            turn += (2820.0 + 110.0 * pea) / RATE as f32;
            let tone = (TAU * turn).sin() + 0.32 * (TAU * 2.0 * turn).sin() + 0.12 * (TAU * 3.0 * turn).sin();
            let blown = (time / 0.03).min(1.0) * ((length - index) as f32 / seconds(0.09) as f32).min(1.0);
            let (_, hiss) = breath.step(noise(&mut rng), 3000.0, 0.5);
            blown * (tone * (0.62 + 0.38 * pea) + hiss * 0.25)
        })
        .collect();
    finish(&sound, 0.5)
}

/// The whistle as a sample of a bank.
pub fn whistle_sample(bank: &mut SoundBank) -> SampleId {
    bank.generated("ruszyna_whistle", whistle(), RATE)
}

/// Something of the interface was pressed: a short tone going up.
pub fn press() -> Vec<i16> {
    tone(0.07, 620.0, 930.0, 0.28)
}

/// The keyboard or the pointer went on: a tick.
pub fn tick() -> Vec<i16> {
    tone(0.022, 1500.0, 1300.0, 0.10)
}

/// The shutter of the camera for a picture.
pub fn shutter() -> Vec<i16> {
    let mut rng = Rng::named(1, "shutter");
    let mut band = Band::default();
    let sound: Vec<f32> = (0..seconds(0.16))
        .map(|index| {
            let time = index as f32 / RATE as f32;
            let click = |at: f32| {
                if time >= at {
                    (-(time - at) / 0.008).exp()
                } else {
                    0.0
                }
            };
            band.step(noise(&mut rng) * (click(0.0) + click(0.075)), 2300.0, 0.4)
                .1
        })
        .collect();
    finish(&sound, 0.4)
}

fn tone(length: f32, from: f32, to: f32, peak: f32) -> Vec<i16> {
    let count = seconds(length);
    let mut turn = 0.0_f32;
    let sound: Vec<f32> = (0..count)
        .map(|index| {
            let share = index as f32 / count as f32;
            turn += TAU * (from + (to - from) * share) / RATE as f32;
            (turn.sin() + 0.25 * (turn * 2.0).sin()) * (share * 12.0).min(1.0) * (1.0 - share).powi(2)
        })
        .collect();
    finish(&sound, peak)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strength(sound: &[i16]) -> f64 {
        let sum: f64 = sound.iter().map(|sample| f64::from(*sample).powi(2)).sum();
        (sum / sound.len() as f64).sqrt()
    }

    /// The share of the strength which is in quick changes: high for a hiss, low for a rumble.
    fn sharpness(sound: &[i16]) -> f64 {
        let steps: Vec<i16> = sound
            .windows(2)
            .map(|two| ((i32::from(two[1]) - i32::from(two[0])) / 2) as i16)
            .collect();
        strength(&steps) / strength(sound)
    }

    #[test]
    fn a_whistle_is_a_high_tone_which_trills() {
        let sound = whistle();
        assert_eq!(sound.len(), seconds(1.1));
        // the tone crosses nothing twice in each wave
        let middle = &sound[seconds(0.3)..seconds(0.8)];
        let crossings = middle
            .windows(2)
            .filter(|two| (two[0] < 0) != (two[1] < 0))
            .count();
        let tone = crossings as f64 / 2.0 / 0.5;
        assert!((2500.0..3300.0).contains(&tone), "{tone} Hz");
        // the pea covers the hole some thirty times a second
        let parts: Vec<f64> = middle.chunks(seconds(0.004)).map(strength).collect();
        let mean = parts.iter().sum::<f64>() / parts.len() as f64;
        let turns = parts
            .windows(2)
            .filter(|two| two[0] < mean && two[1] >= mean)
            .count();
        assert!((11..=20).contains(&turns), "{turns} in half a second");
    }

    #[test]
    fn loops_have_no_seam_and_no_silence() {
        for sound in [wind(), rain(), rain_on_roof()] {
            let seam = (i32::from(sound[0]) - i32::from(*sound.last().expect("samples"))).abs();
            let usual = sound
                .windows(2)
                .map(|two| (i32::from(two[1]) - i32::from(two[0])).abs())
                .max()
                .expect("samples");
            assert!(seam <= usual, "{seam} against {usual}");
            let parts: Vec<f64> = sound.chunks(sound.len() / 16).map(strength).collect();
            assert!(parts.iter().all(|part| *part > 300.0), "{parts:?}");
        }
    }

    #[test]
    fn steps_end_in_silence_and_differ() {
        for floor in [
            Floor::Earth,
            Floor::Grass,
            Floor::Gravel,
            Floor::Stone,
            Floor::Wood,
            Floor::Metal,
        ] {
            let all: Vec<_> = (0..STEPS).map(|number| step(floor, number)).collect();
            for sound in &all {
                assert!(strength(sound) > 300.0, "{floor:?}");
                assert!(sound.last().is_some_and(|sample| sample.abs() < 400), "{floor:?}");
            }
            assert!(all.windows(2).all(|two| two[0] != two[1]));
        }
    }

    #[test]
    fn floors_sound_as_one_expects() {
        assert!(sharpness(&step(Floor::Gravel, 0)) > 2.0 * sharpness(&step(Floor::Wood, 0)));
        assert!(sharpness(&rain()) > 2.0 * sharpness(&rain_on_roof()));
        assert!(sharpness(&wind()) < 0.2);
    }

    #[test]
    fn the_same_every_time() {
        assert_eq!(wind(), wind());
        assert_eq!(door(), door());
        for sound in [press(), tick(), shutter()] {
            assert!(strength(&sound) > 50.0);
        }
    }
}
