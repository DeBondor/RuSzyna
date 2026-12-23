// SPDX-License-Identifier: MPL-2.0
//! How many voices are mixed in real time: `cargo bench -p rsz-audio`. Renders into memory, opens no device.

use std::collections::HashMap;
use std::io;
use std::time::{Duration, Instant};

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

/// Microseconds for 10 ms of sound, with so many voices heard of so many playing: the quickest tenth, and the middle.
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
    let mut times = Vec::new();
    let begun = Instant::now();
    while begun.elapsed().as_secs_f64() < 1.5 {
        audio.update(0.01);
        let block = Instant::now();
        audio.render(&mut out);
        times.push(block.elapsed().as_secs_f64() * 1e6);
    }
    times.sort_by(f64::total_cmp);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(audio.meters().heard as usize, playing.min(heard as usize));
    // other programs take the processor away in the middle of a block: the quick ones show what a block takes
    (times[times.len() / 10], times[times.len() / 2])
}

fn main() {
    println!("us for 10 ms of sound:");
    println!("output      heard playing muffled   quickest tenth     middle   share of one core");
    let row = |heard: u32, playing, muffling, output: OutputMode| {
        let (quick, middle) = run(heard, playing, muffling, output);
        println!(
            "{:10} {heard:6} {playing:7} {muffling:7} {quick:16.0} {middle:10.0} {:18.2} %",
            output.name(),
            quick / 100.0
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
