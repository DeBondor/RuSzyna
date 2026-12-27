// SPDX-License-Identifier: MPL-2.0
//! The sounds of our own vehicles and of Testowo, made in code: the files name them, and nobody has recorded them. A recording of the same name
//! beside the others takes their place. Nothing of an installation ever gets one of them: they are only for the folder of our own vehicles and
//! for the names of our own scenery.

use std::f32::consts::{PI, TAU};

use rsz_audio::Audio;
use rsz_core::Rng;
use rsz_vehicle_def::sound::SoundDef;

/// The folder of our own vehicles.
const VEHICLES: &str = "dynamic/testowo/";

/// Samples a second.
const RATE: u32 = 24_000;
fn seconds(length: f32) -> usize {
    (length * RATE as f32) as usize
}

fn noise(rng: &mut Rng) -> f32 {
    rng.range(-1.0, 1.0) as f32
}

/// Lets a band of the tones through: two poles, tuned while it runs.
#[derive(Clone, Copy, Default)]
struct Band {
    low: f32,
    band: f32,
}

impl Band {
    /// The low tones and those around `frequency`, the narrower the smaller `width` is.
    fn step(&mut self, input: f32, frequency: f32, width: f32) -> (f32, f32) {
        let pull = 2.0 * (PI * (frequency / RATE as f32).min(0.16)).sin();
        self.low += pull * self.band;
        let high = input - self.low - width * self.band;
        self.band += pull * high;
        (self.low, self.band)
    }
}

/// Makes the end run into the beginning, so that it can go on for ever.
fn loop_round(mut sound: Vec<f32>, overlap: usize) -> Vec<f32> {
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
fn finish(sound: &[f32], peak: f32) -> Vec<i16> {
    let loudest = sound
        .iter()
        .fold(0.0_f32, |most, sample| most.max(sample.abs()))
        .max(1e-6);
    let gain = peak / loudest * f32::from(i16::MAX);
    sound.iter().map(|sample| (sample * gain) as i16).collect()
}

type Recipe = fn() -> Vec<i16>;

/// By the names in the files of the vehicles; those without a folder are the ones every vehicle has when its files have none.
const OWN: &[(&str, Recipe)] = &[
    ("testowo/silnik", motor),
    ("testowo/wentylator", fan),
    ("testowo/stukot", joint),
    ("testowo/szum_jazdy", rolling),
    ("testowo/hamulec", squeal),
    ("testowo/luzowanie", || hiss(3.0, 2600.0, 0.5)),
    ("testowo/odluzniacz", || hiss(2.0, 3400.0, 0.45)),
    ("testowo/odluzniacz_start", || valve(true)),
    ("testowo/odluzniacz_stop", || valve(false)),
    ("testowo/syrena_niska", || horn(330.0, Part::Loop)),
    ("testowo/syrena_niska_start", || horn(330.0, Part::Start)),
    ("testowo/syrena_niska_stop", || horn(330.0, Part::Stop)),
    ("testowo/syrena_wysoka", || horn(520.0, Part::Loop)),
    ("testowo/syrena_wysoka_start", || horn(520.0, Part::Start)),
    ("testowo/syrena_wysoka_stop", || horn(520.0, Part::Stop)),
    ("testowo/pantograf_gora", || knock(230.0, 0.09, 0.5, 5)),
    ("testowo/pantograf_dol", || knock(120.0, 0.12, 0.6, 6)),
    ("testowo/sprezarka", || compressor(Part::Loop)),
    ("testowo/sprezarka_start", || compressor(Part::Start)),
    ("testowo/sprezarka_stop", || compressor(Part::Stop)),
    ("testowo/przetwornica", || converter(Part::Loop)),
    ("testowo/przetwornica_start", || converter(Part::Start)),
    ("testowo/przetwornica_stop", || converter(Part::Stop)),
    ("testowo/drzwi_otwieranie", door),
    ("testowo/drzwi_zamykanie", door),
    ("testowo/sygnal_odjazdu", departure),
    ("testowo/brzeczyk", buzzer),
    ("testowo/przelacznik", || knock(900.0, 0.012, 0.3, 7)),
    ("testowo/stycznik", || knock(190.0, 0.05, 0.6, 8)),
    ("testowo/dzwonek_przejazdu", crossing_bell),
    ("testowo/ptaki", birds),
    ("testowo/dworzec_gwar", crowd),
    ("testowo/wies", village),
    ("testowo/swierszcze", crickets),
    ("testowo/tunel_krople", drips),
    ("testowo/transformator", transformer),
    ("wejscie_na_bezoporow", || knock(150.0, 0.07, 0.6, 9)),
    ("wescie_na_drugi_uklad", || knock(170.0, 0.06, 0.6, 10)),
    ("[1007]estluz", || hiss(3.0, 2600.0, 0.5)),
    ("couplerattach_default", || knock(260.0, 0.16, 0.6, 11)),
    ("couplerdetach_default", || knock(310.0, 0.12, 0.6, 12)),
    ("couplerstretch_default", || knock(210.0, 0.10, 0.5, 13)),
    ("bufferclamp_default", || knock(95.0, 0.22, 0.7, 14)),
    ("lomotpodkucia", flat_wheel),
    ("curve", curve),
    ("rainsound_default", rain_on_roof),
];

/// Which part of a sound with three of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Start,
    Loop,
    Stop,
}

/// Makes the sounds a definition of one of our own vehicles names, so that they are found.
pub fn provide(audio: &mut Audio, folder: &str, sound: &SoundDef) {
    if !folder.eq_ignore_ascii_case(VEHICLES) {
        return;
    }
    for name in sound.files() {
        if let Some((name, recipe)) = OWN.iter().find(|(own, _)| own.eq_ignore_ascii_case(name))
            && audio.bank().find_file(name, Some(folder)).is_none()
        {
            audio.bank().promised(name, RATE, *recipe);
        }
    }
}

/// Makes a sound of our own scenery, if that is what the name is of.
pub fn provide_scenery(audio: &mut Audio, name: &str) {
    if let Some((name, recipe)) = OWN
        .iter()
        .find(|(own, _)| own.contains('/') && own.eq_ignore_ascii_case(name))
        && audio.bank().find_file(name, None).is_none()
    {
        audio.bank().promised(name, RATE, *recipe);
    }
}

/// Rain on a roof over one: duller, with a drumming.
fn rain_on_roof() -> Vec<i16> {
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

/// A door which slides shut or open: a hiss, and the latch.
fn door() -> Vec<i16> {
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

fn at(index: usize) -> f32 {
    index as f32 / RATE as f32
}

/// The tone of a motor: its commutator and its gears, with whole numbers of waves in a loop. It is one at full speed, so the pitch
/// goes up to 1.
fn motor() -> Vec<i16> {
    let brushes = air("motor", 2.0, 900.0, 0.6);
    let sound: Vec<f32> = brushes
        .iter()
        .enumerate()
        .map(|(index, brush)| {
            let turn = TAU * at(index);
            let hum: f32 = [
                (240.0, 1.0),
                (480.0, 0.45),
                (720.0, 0.5),
                (1440.0, 0.22),
                (2160.0, 0.1),
            ]
            .iter()
            .map(|(tone, strength)| strength * (turn * tone).sin())
            .sum();
            hum * (1.0 + 0.12 * (turn * 3.0).sin()) + 0.25 * brush
        })
        .collect();
    finish(&sound, 0.6)
}

/// Noise around a tone whose end runs into its beginning.
fn air(name: &str, length: f32, tone: f32, width: f32) -> Vec<f32> {
    let mut rng = Rng::named(2, name);
    let mut band = Band::default();
    let overlap = seconds(0.4);
    let sound = (0..seconds(length) + overlap)
        .map(|_| band.step(noise(&mut rng), tone, width).1)
        .collect();
    loop_round(sound, overlap)
}

fn fan() -> Vec<i16> {
    let mut rng = Rng::named(2, "fan");
    let (length, overlap) = (seconds(3.0), seconds(0.5));
    let mut air = Band::default();
    let sound = (0..length + overlap)
        .map(|index| {
            let turn = TAU * at(index);
            let (low, tone) = air.step(noise(&mut rng), 760.0, 0.7);
            tone * 0.5 + low * 0.3 + 0.16 * (turn * 290.0).sin() * (1.0 + 0.3 * (turn * 12.0).sin())
        })
        .collect();
    finish(&loop_round(sound, overlap), 0.5)
}

/// Both wheels of a set over a joint.
fn joint() -> Vec<i16> {
    let mut rng = Rng::named(2, "joint");
    let mut band = Band::default();
    let sound: Vec<f32> = (0..seconds(0.32))
        .map(|index| {
            let time = at(index);
            let strike = (time / 0.001).min(1.0) * (-time / 0.035).exp();
            let ring = (TAU * 620.0 * time).sin() * (-time / 0.05).exp();
            let thud = (TAU * 78.0 * time).sin() * (-time / 0.07).exp();
            let rattle = band.step(noise(&mut rng) * strike, 1300.0, 0.4).1;
            thud + 0.22 * ring + 0.5 * rattle
        })
        .collect();
    finish(&fade(sound, 0.05), 0.7)
}

/// The wheels on the rails.
fn rolling() -> Vec<i16> {
    let mut rng = Rng::named(2, "rolling");
    let (length, overlap) = (seconds(6.0), seconds(1.0));
    let (mut rumble, mut hiss) = (Band::default(), Band::default());
    let sound = (0..length + overlap)
        .map(|index| {
            let turn = TAU * at(index) / 6.0;
            let input = noise(&mut rng);
            let (low, _) = rumble.step(input, 170.0, 0.8);
            let (_, steel) = hiss.step(input, 1250.0, 0.55);
            low + steel * (0.16 + 0.04 * (turn * 4.0).sin())
        })
        .collect();
    finish(&loop_round(sound, overlap), 0.7)
}

/// The blocks squeal.
fn squeal() -> Vec<i16> {
    let sound: Vec<f32> = air("squeal", 3.0, 1700.0, 0.5)
        .iter()
        .enumerate()
        .map(|(index, rub)| {
            let turn = TAU * at(index);
            let shake = 0.6 + 0.4 * (turn * 7.0).sin() * (turn * 2.0).cos();
            let tones = (turn * 1950.0).sin() + 0.5 * (turn * 2930.0).sin() + 0.2 * (turn * 4410.0).sin();
            tones * shake * 0.4 + rub * 0.5
        })
        .collect();
    finish(&sound, 0.45)
}

fn curve() -> Vec<i16> {
    let sound: Vec<f32> = (0..seconds(4.0))
        .map(|index| {
            let turn = TAU * at(index);
            let first = (turn * 1310.0).sin() * (0.5 + 0.5 * (turn * 1.25).sin());
            let second = (turn * 2270.0).sin() * (0.5 - 0.5 * (turn * 0.75).sin());
            first + 0.7 * second
        })
        .collect();
    finish(&sound, 0.35)
}

/// Air which goes on leaving.
fn hiss(length: f32, tone: f32, peak: f32) -> Vec<i16> {
    let mut rng = Rng::named(2, &format!("hiss {tone}"));
    let overlap = seconds(0.4);
    let mut band = Band::default();
    let sound = (0..seconds(length) + overlap)
        .map(|_| {
            let (low, high) = band.step(noise(&mut rng), tone, 0.9);
            high + 0.3 * low
        })
        .collect();
    finish(&loop_round(sound, overlap), peak)
}

/// A valve opens with a knock and lets the air go, or shuts.
fn valve(opens: bool) -> Vec<i16> {
    let mut rng = Rng::named(2, "valve");
    let mut band = Band::default();
    let length = if opens { 0.2 } else { 0.3 };
    let sound: Vec<f32> = (0..seconds(length))
        .map(|index| {
            let time = at(index);
            let air = if opens {
                (time / 0.1).min(1.0)
            } else {
                (-time / 0.06).exp()
            };
            let knock = (TAU * 340.0 * time).sin() * (-time / 0.012).exp();
            band.step(noise(&mut rng), 3400.0, 0.9).1 * air + 0.7 * knock
        })
        .collect();
    let sound = if opens { sound } else { fade(sound, 0.05) };
    finish(&sound, 0.45)
}

/// A horn: a tone with many overtones. All parts have whole waves, so that one runs into the next.
fn horn(tone: f32, part: Part) -> Vec<i16> {
    let length = match part {
        Part::Start => 0.2,
        Part::Loop => 1.0,
        Part::Stop => 0.4,
    };
    let sound: Vec<f32> = (0..seconds(length))
        .map(|index| {
            let time = at(index);
            let turn = TAU * time * tone;
            let waves: f32 = (1..=9)
                .map(|number| {
                    let number = number as f32;
                    (turn * number).sin() / number.powf(0.7)
                })
                .sum();
            waves
                * match part {
                    Part::Start => (time / 0.15).min(1.0).powi(2),
                    Part::Loop => 1.0,
                    Part::Stop => (1.0 - time / length).max(0.0).powi(2),
                }
        })
        .collect();
    // the loudest is that of a whole wave, which every part has
    finish(&sound, 0.8)
}

/// Pistons, eight strokes a second.
fn compressor(part: Part) -> Vec<i16> {
    let mut rng = Rng::named(2, "compressor");
    let mut band = Band::default();
    let length = match part {
        Part::Start | Part::Stop => 0.75,
        Part::Loop => 2.0,
    };
    let sound: Vec<f32> = (0..seconds(length))
        .map(|index| {
            let time = at(index);
            let run = match part {
                Part::Start => (time / length).powf(0.5),
                Part::Loop => 1.0,
                Part::Stop => 1.0 - time / length,
            };
            let stroke = (time * 8.0).fract() / 8.0;
            let beat = (TAU * 62.0 * stroke).sin() * (-stroke / 0.03).exp();
            let breath = band.step(noise(&mut rng) * (-stroke / 0.02).exp(), 520.0, 0.6).1;
            let hum = 0.2 * (TAU * 50.0 * time).sin();
            (beat + 0.8 * breath + hum) * run
        })
        .collect();
    finish(&sound, if part == Part::Loop { 0.6 } else { 0.55 })
}

/// A rotating converter: it spins up, whirrs and spins down.
fn converter(part: Part) -> Vec<i16> {
    let length = match part {
        Part::Start => 2.0,
        Part::Loop => 2.0,
        Part::Stop => 3.0,
    };
    let mut turn = 0.0_f64;
    let sound: Vec<f32> = (0..seconds(length))
        .map(|index| {
            let share = at(index) / length;
            let run = match part {
                Part::Start => share,
                Part::Loop => 1.0,
                Part::Stop => 1.0 - share,
            };
            // only the part within a wave, or the sums would lose their places
            turn = (turn + 150.0 * f64::from(run) / f64::from(RATE)).fract();
            let turn = turn as f32;
            let waves: f32 = [(1.0, 1.0), (2.0, 0.6), (4.0, 0.3), (7.0, 0.18)]
                .iter()
                .map(|(number, strength)| strength * (TAU * turn * number).sin())
                .sum();
            waves * (0.2 + 0.8 * run) * if part == Part::Loop { 1.0 } else { run }
        })
        .collect();
    finish(&sound, 0.35)
}

/// The doors are about to shut: two tones in turn.
fn departure() -> Vec<i16> {
    let sound: Vec<f32> = (0..seconds(1.0))
        .map(|index| {
            let time = at(index);
            let half = (time * 2.0).fract() / 2.0;
            let tone = if time < 0.5 { 880.0 } else { 660.0 };
            let edge = (half / 0.01).min(1.0) * ((0.5 - half) / 0.05).min(1.0);
            ((TAU * tone * time).sin() + 0.3 * (TAU * tone * 2.0 * time).sin()) * edge
        })
        .collect();
    finish(&sound, 0.5)
}

fn buzzer() -> Vec<i16> {
    let sound: Vec<f32> = (0..seconds(1.0))
        .map(|index| {
            let time = at(index);
            (1..=5)
                .map(|number| (TAU * 420.0 * time * (2 * number - 1) as f32).sin() / (2 * number - 1) as f32)
                .sum::<f32>()
                * (0.75 + 0.25 * (TAU * 20.0 * time).sin())
        })
        .collect();
    finish(&sound, 0.45)
}

/// Iron on iron: a thud of a tone, which dies away in so many seconds, and what rattles with it.
fn knock(tone: f32, decay: f32, peak: f32, seed: u64) -> Vec<i16> {
    let mut rng = Rng::named(seed, "knock");
    let mut band = Band::default();
    let sound: Vec<f32> = (0..seconds(decay * 6.0))
        .map(|index| {
            let time = at(index);
            let strike = (time / 0.001).min(1.0) * (-time / (decay * 0.5)).exp();
            let body = (TAU * tone * time).sin() * (-time / decay).exp();
            let over = (TAU * tone * 2.76 * time).sin() * (-time / (decay * 0.6)).exp();
            body + 0.4 * over + 0.6 * band.step(noise(&mut rng) * strike, tone * 4.0, 0.4).1
        })
        .collect();
    finish(&fade(sound, decay), peak)
}

/// A flat place on a wheel, once in a turn: the rule plays it as it is at 4.35 turns a second.
fn flat_wheel() -> Vec<i16> {
    let one = knock(110.0, 0.035, 0.6, 15);
    let mut sound = vec![0_i16; seconds(0.23)];
    for (to, from) in sound.iter_mut().zip(one) {
        *to = from;
    }
    let count = sound.len();
    let edge = seconds(0.02);
    for (index, sample) in sound.iter_mut().enumerate().skip(count - edge) {
        *sample = (f32::from(*sample) * (count - index) as f32 / edge as f32) as i16;
    }
    sound
}

/// The bell of a level crossing: two strokes a second.
fn crossing_bell() -> Vec<i16> {
    let sound: Vec<f32> = (0..seconds(1.0))
        .map(|index| {
            let stroke = (at(index) * 2.0).fract() / 2.0;
            let edge = (stroke / 0.002).min(1.0) * ((0.5 - stroke) / 0.02).min(1.0);
            [
                (1180.0, 1.0, 0.25),
                (2360.0, 0.4, 0.12),
                (3310.0, 0.5, 0.09),
                (4870.0, 0.2, 0.05),
            ]
            .iter()
            .map(|(tone, strength, decay)| strength * (TAU * tone * stroke).sin() * (-stroke / decay).exp())
            .sum::<f32>()
                * edge
        })
        .collect();
    finish(&sound, 0.5)
}

/// Adds a chirp to a sound: from one tone to another, and how loud.
fn chirp(sound: &mut [f32], start: f32, length: f32, (from, to): (f32, f32), strength: f32) {
    let first = seconds(start);
    let count = seconds(length).max(1);
    let mut turn = 0.0_f32;
    for index in 0..count {
        let Some(sample) = sound.get_mut(first + index) else {
            return;
        };
        let share = index as f32 / count as f32;
        turn += (from + (to - from) * share) / RATE as f32;
        *sample += strength * (TAU * turn).sin() * (std::f32::consts::PI * share).sin();
    }
}

fn birds() -> Vec<i16> {
    let mut rng = Rng::named(2, "birds");
    let mut sound = vec![0.0; seconds(16.0)];
    for _ in 0..14 {
        // each sings its own phrase a few times over
        let begin = rng.range(0.2, 13.5) as f32;
        let tone = rng.range(2400.0, 5200.0) as f32;
        let bend = rng.range(-900.0, 900.0) as f32;
        let (count, pace) = (2 + (rng.unit() * 6.0) as usize, rng.range(0.09, 0.24) as f32);
        let strength = rng.range(0.15, 1.0) as f32;
        for number in 0..count {
            let start = begin + number as f32 * pace;
            chirp(&mut sound, start, pace * 0.6, (tone, tone + bend), strength);
        }
    }
    finish(&sound, 0.35)
}

/// People on a platform, too far to be understood.
fn crowd() -> Vec<i16> {
    let mut rng = Rng::named(2, "crowd");
    let (length, overlap) = (seconds(10.0), seconds(1.0));
    let mut voices: Vec<(Band, f32, f32, f32)> = (0..9)
        .map(|_| {
            let tone = rng.range(260.0, 900.0) as f32;
            (Band::default(), tone, 0.0, 0.0)
        })
        .collect();
    let sound = (0..length + overlap)
        .map(|index| {
            let mut sum = 0.0;
            for (band, tone, level, goal) in &mut voices {
                // a syllable now and then
                if index % seconds(0.13) == 0 {
                    *goal = if rng.unit() < 0.45 { rng.unit() as f32 } else { 0.0 };
                }
                *level += (*goal - *level) * 0.0012;
                sum += band.step(noise(&mut rng), *tone, 0.18).1 * *level;
            }
            sum
        })
        .collect();
    finish(&loop_round(sound, overlap), 0.3)
}

/// A village: birds, and a dog somewhere.
fn village() -> Vec<i16> {
    let mut sound: Vec<f32> = birds()
        .into_iter()
        .map(|sample| f32::from(sample) / 24_000.0)
        .collect();
    for start in [3.1_f32, 3.5, 4.2, 11.4, 11.8] {
        for (tone, strength) in [(420.0, 0.5), (840.0, 0.35), (1300.0, 0.2)] {
            chirp(&mut sound, start, 0.14, (tone, tone * 0.7), strength);
        }
    }
    finish(&sound, 0.3)
}

fn crickets() -> Vec<i16> {
    let sound: Vec<f32> = (0..seconds(4.0))
        .map(|index| {
            let time = at(index);
            let one = |tone: f32, pace: f32, part: f32| {
                let phase = (time * pace).fract();
                let on = if phase < part {
                    (std::f32::consts::PI * phase / part).sin()
                } else {
                    0.0
                };
                (TAU * tone * time).sin() * on * (0.5 + 0.5 * (TAU * 40.0 * time).sin())
            };
            one(4500.0, 1.5, 0.55) + 0.6 * one(4900.0, 2.25, 0.4) + 0.4 * one(4100.0, 1.0, 0.7)
        })
        .collect();
    finish(&sound, 0.25)
}

fn transformer() -> Vec<i16> {
    let sound: Vec<f32> = (0..seconds(1.0))
        .map(|index| {
            let turn = TAU * at(index);
            [
                (100.0, 1.0),
                (200.0, 0.5),
                (300.0, 0.4),
                (500.0, 0.2),
                (700.0, 0.12),
            ]
            .iter()
            .map(|(tone, strength)| strength * (turn * tone).sin())
            .sum()
        })
        .collect();
    finish(&sound, 0.3)
}

fn drips() -> Vec<i16> {
    let mut rng = Rng::named(2, "drips");
    let mut sound = vec![0.0; seconds(9.0)];
    for _ in 0..11 {
        let start = rng.range(0.1, 8.0) as f32;
        let tone = rng.range(900.0, 1900.0) as f32;
        let strength = rng.range(0.3, 1.0) as f32;
        chirp(&mut sound, start, 0.05, (tone, tone * 1.6), strength);
        // back from the walls
        chirp(
            &mut sound,
            start + 0.17,
            0.05,
            (tone, tone * 1.6),
            0.35 * strength,
        );
    }
    finish(&sound, 0.4)
}

fn fade(mut sound: Vec<f32>, length: f32) -> Vec<f32> {
    let count = sound.len();
    let edge = seconds(length).clamp(1, count.max(1));
    for (index, sample) in sound.iter_mut().enumerate() {
        *sample *= ((count - index) as f32 / edge as f32).min(1.0);
    }
    sound
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strength(sound: &[i16]) -> f64 {
        let sum: f64 = sound.iter().map(|sample| f64::from(*sample).powi(2)).sum();
        (sum / sound.len().max(1) as f64).sqrt()
    }

    #[test]
    fn every_sound_is_heard_and_the_same_every_time() {
        for (name, recipe) in OWN {
            let sound = recipe();
            assert!(strength(&sound) > 250.0, "{name}: {}", strength(&sound));
            assert!(sound.len() > seconds(0.05), "{name}");
            assert_eq!(sound, recipe(), "{name}");
        }
    }

    #[test]
    fn loops_have_no_seam() {
        for name in [
            "testowo/silnik",
            "testowo/wentylator",
            "testowo/szum_jazdy",
            "testowo/hamulec",
            "testowo/luzowanie",
            "testowo/syrena_niska",
            "testowo/syrena_wysoka",
            "testowo/przetwornica",
            "curve",
        ] {
            let (_, recipe) = OWN.iter().find(|(own, _)| *own == name).expect("it is there");
            let sound = recipe();
            let steps = sound
                .windows(2)
                .map(|two| (i32::from(two[1]) - i32::from(two[0])).abs());
            let usual = steps.max().expect("samples");
            let seam = (i32::from(sound[0]) - i32::from(*sound.last().expect("samples"))).abs();
            assert!(seam <= usual, "{name}: {seam} against {usual}");
        }
    }

    #[test]
    fn a_horn_runs_from_its_beginning_into_its_loop() {
        let (start, sustained) = (horn(330.0, Part::Start), horn(330.0, Part::Loop));
        let seam = i32::from(*start.last().expect("samples")) - i32::from(sustained[0]);
        let usual = sustained
            .windows(2)
            .map(|two| (i32::from(two[1]) - i32::from(two[0])).abs())
            .max()
            .expect("samples");
        assert!(seam.abs() <= usual, "{seam} against {usual}");
    }
}
