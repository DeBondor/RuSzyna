// SPDX-License-Identifier: MPL-2.0
//! How many voices are mixed in real time: `cargo bench -p rsz-audio`. Renders into memory, opens no device.

use std::collections::HashMap;
use std::io;
use std::time::Instant;

use rsz_audio::{Audio, AudioOptions, Play, SoundDef, SoundFiles, SourceSetup, Space, encode_wav};
use rsz_core::glam::DVec3;

struct Files(HashMap<String, Vec<u8>>);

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

/// Seconds of sound rendered in a second, with so many voices heard of so many playing, and the longest block.
fn run(heard: u32, playing: usize, muffling: bool) -> (f64, f64) {
    let noise: Vec<i16> = (0..44_100_u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 18) as i16)
        .collect();
    let files = Files(HashMap::from([(
        "sounds/noise.wav".to_owned(),
        encode_wav(&noise, 1, 44_100),
    )]));
    let options = AudioOptions {
        threads: false,
        max_voices: heard,
        air_absorption: if muffling { 1.0 } else { 0.0 },
        ..AudioOptions::default()
    };
    let mut audio = Audio::new(files, options);
    audio.set_echo(Space::Tunnel.echo());
    let def = SoundDef::single("noise");
    for index in 0..playing {
        let angle = index as f64;
        let place = DVec3::new(angle.cos(), 0.1, angle.sin()) * 20.0;
        let source = audio.add(&def, SourceSetup::at(place, 100.0));
        audio.play(source, Play::LOOPING);
    }
    audio.bank().wait();
    // 10 ms at a time, as the outputs ask for it
    let mut out = [0.0; 960];
    let mut longest = 0.0_f64;
    let begun = Instant::now();
    let mut seconds = 0.0;
    while begun.elapsed().as_secs_f64() < 2.0 {
        audio.update(0.01);
        let block = Instant::now();
        audio.render(&mut out);
        longest = longest.max(block.elapsed().as_secs_f64());
        seconds += 0.01;
    }
    assert_eq!(audio.meters().heard as usize, playing.min(heard as usize));
    (seconds / begun.elapsed().as_secs_f64(), longest * 1000.0)
}

fn main() {
    println!("heard playing muffled   x real time   voices in real time   longest 10 ms block");
    for (heard, playing, muffling) in [
        (96, 96, false),
        (96, 96, true),
        (512, 512, true),
        (96, 2000, true),
    ] {
        let (speed, longest) = run(heard, playing, muffling);
        let voices = speed * f64::from(heard);
        println!("{heard:5} {playing:7} {muffling:7} {speed:13.0} {voices:21.0} {longest:18.2} ms");
    }
}
