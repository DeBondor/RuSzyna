// SPDX-License-Identifier: MPL-2.0
//! A world whose sound is rendered into a buffer; nothing is ever played.
#![allow(dead_code)]

use std::collections::HashMap;
use std::io;

use rsz_audio::{Audio, AudioOptions, Reading, SoundDef, SoundFiles, encode_wav};

pub const RATE: usize = 48_000;
/// Samples of a frame of the game.
pub const FRAME: usize = 480;

/// Sound files kept in memory, under `sounds/`.
#[derive(Default)]
pub struct Files(HashMap<String, Vec<u8>>);

impl Files {
    pub fn with(mut self, name: &str, samples: &[i16]) -> Self {
        let file = encode_wav(samples, 1, RATE as u32);
        self.0.insert(format!("sounds/{name}.wav"), file);
        self
    }

    pub fn with_text(mut self, name: &str, text: &str) -> Self {
        self.0.insert(format!("sounds/{name}"), text.into());
        self
    }
}

impl SoundFiles for Files {
    fn find(&self, path: &str) -> Option<String> {
        self.0.contains_key(path).then(|| path.to_owned())
    }

    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        self.0
            .get(path)
            .cloned()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

/// A sine of half the full scale; whole periods, so that it loops without a seam.
pub fn tone(frequency: usize, seconds: f32) -> Vec<i16> {
    let periods = (frequency as f32 * seconds) as usize;
    (0..periods * RATE / frequency)
        .map(|i| {
            let phase = (i * frequency % RATE) as f32 / RATE as f32;
            ((phase * std::f32::consts::TAU).sin() * 16_384.0).round() as i16
        })
        .collect()
}

pub fn options() -> AudioOptions {
    AudioOptions {
        threads: false,
        ..AudioOptions::default()
    }
}

pub fn define(text: &str) -> SoundDef {
    let mut warnings = Vec::new();
    let def = SoundDef::parse("test", text, Reading::default(), &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    def
}

/// The left and the right channel rendered so far.
#[derive(Default)]
pub struct Tape {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl Tape {
    /// Lets the world run for some frames of the game, 10 ms each, `each` being called before every one.
    pub fn run(&mut self, audio: &mut Audio, frames: usize, mut each: impl FnMut(&mut Audio, usize)) {
        for frame in 0..frames {
            each(audio, frame);
            audio.update(FRAME as f64 / RATE as f64);
            self.render(audio);
        }
    }

    pub fn render(&mut self, audio: &mut Audio) {
        let mut out = [0.0; FRAME * 2];
        audio.render(&mut out);
        for frame in out.as_chunks::<2>().0 {
            self.left.push(frame[0]);
            self.right.push(frame[1]);
        }
    }

    pub fn len(&self) -> usize {
        self.left.len()
    }

    pub fn check(&self) {
        let ok = |s: &f32| s.is_finite() && s.abs() <= 1.0;
        assert!(self.left.iter().chain(&self.right).all(ok));
    }
}

pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |most, s| most.max(s.abs()))
}

pub fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

/// The largest jump from one sample to the next.
pub fn steepest(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .fold(0.0, |most, w| most.max((w[1] - w[0]).abs()))
}

/// The amplitude of one frequency.
pub fn level_of(samples: &[f32], frequency: f32) -> f32 {
    let (mut re, mut im) = (0.0_f64, 0.0_f64);
    for (index, sample) in samples.iter().enumerate() {
        let phase = std::f64::consts::TAU * f64::from(frequency) * index as f64 / RATE as f64;
        re += f64::from(*sample) * phase.cos();
        im += f64::from(*sample) * phase.sin();
    }
    ((re * re + im * im).sqrt() * 2.0 / samples.len() as f64) as f32
}
