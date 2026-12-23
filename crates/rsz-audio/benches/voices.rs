// SPDX-License-Identifier: MPL-2.0
//! How many voices are mixed in real time: `cargo bench -p rsz-audio`. Renders into memory, opens no device.

use std::collections::HashMap;
use std::io;
use std::time::Instant;

use rsz_audio::{
    Audio, AudioOptions, OutputMode, Play, SoundDef, SoundFiles, SourceSetup, Space, encode_wav,
};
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
fn run(heard: u32, playing: usize, muffling: bool, output: OutputMode) -> (f64, f64) {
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
        output,
        ..AudioOptions::default()
    };
    let mut audio = Audio::new(files, options);
    let channels = if output == OutputMode::Surround71 { 8 } else { 2 };
    audio.set_channels(channels);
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
    let mut out = vec![0.0; 480 * channels];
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
    println!("output      heard playing muffled   x real time   us for a 10 ms block   longest");
    let mut row = |heard: u32, playing, muffling, output: OutputMode| {
        let (speed, longest) = run(heard, playing, muffling, output);
        println!(
            "{:10} {heard:6} {playing:7} {muffling:7} {speed:13.0} {:22.0} {longest:8.2} ms",
            output.name(),
            10_000.0 / speed
        );
    };
    for (heard, playing, muffling) in [
        (96, 96, false),
        (96, 96, true),
        (512, 512, true),
        (96, 2000, true),
    ] {
        row(heard, playing, muffling, OutputMode::Stereo);
    }
    for output in [OutputMode::Headphones, OutputMode::Surround71] {
        for (heard, playing) in [(1, 1), (24, 24), (96, 96), (512, 512), (96, 2000)] {
            row(heard, playing, true, output);
        }
    }
}
