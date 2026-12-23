// SPDX-License-Identifier: MPL-2.0
//! Holds the port of the motion platform and of head tracking against what the C++ gives, as `reference/generate.cpp` wrote it
//! down. `RSZ_INPUT_REFERENCE` names a larger file to compare with as well.

use rsz_core::glam::{DMat3, DVec3};
use rsz_input::{
    HeadAxes, HeadSettings, HeadSource, HeadTracker, MotionCalculator, MotionSettings, MotionState, PadAxis,
    PadState,
};
use std::str::SplitAsciiWhitespace;

struct Words<'a>(SplitAsciiWhitespace<'a>);

impl Words<'_> {
    fn int(&mut self) -> i32 {
        self.0.next().unwrap().parse().unwrap()
    }
    fn flag(&mut self) -> bool {
        self.int() != 0
    }
    fn double(&mut self) -> f64 {
        f64::from_bits(u64::from_str_radix(self.0.next().unwrap(), 16).unwrap())
    }
    fn vector(&mut self) -> DVec3 {
        DVec3::new(self.double(), self.double(), self.double())
    }
    fn float(&mut self) -> f32 {
        f32::from_bits(u32::from_str_radix(self.0.next().unwrap(), 16).unwrap())
    }
    fn floats<const N: usize>(&mut self) -> [f64; N] {
        [(); N].map(|()| f64::from(self.float()))
    }
}

/// The numbers of a packet which come from positions before it: up, forward, sideways and the speed of the yaw.
fn needs_the_past(settings: &MotionSettings, number: usize) -> bool {
    match number {
        2 => true,
        3 => settings.forward_from_position,
        4 => settings.sideways_from_position,
        8 => true,
        _ => false,
    }
}

#[derive(Default)]
struct Compared {
    packets: usize,
    numbers: usize,
    heads: usize,
}

fn compare(text: &str) -> Compared {
    let mut compared = Compared::default();
    let mut settings = MotionSettings::default();
    let mut axes = None;
    let mut calculator = MotionCalculator::default();
    let mut index = 0;
    for (line, content) in text.lines().enumerate() {
        let mut words = Words(content.split_ascii_whitespace());
        match words.0.next() {
            Some("motion") => {
                settings.gravity = words.flag();
                settings.forward_from_position = words.flag();
                settings.sideways_from_position = words.flag();
                let round = words.flag();
                settings.bump_scale = f64::from(words.float());
                let columns = [words.vector(), words.vector(), words.vector()];
                axes = round.then(|| DMat3::from_cols(columns[0], columns[1], columns[2]));
                calculator = MotionCalculator::default();
                index = 0;
            }
            Some("packet") => {
                let from_rear_cab = words.int() < 0;
                let (time, dt) = (words.double(), words.double());
                let state = MotionState {
                    time,
                    position: words.vector(),
                    front: words.vector(),
                    up: words.vector(),
                    left: words.vector(),
                    speed: words.double(),
                    sideways_acceleration: words.double(),
                    upward_acceleration: words.double(),
                    forward_acceleration: words.double(),
                    from_rear_cab,
                    local_axes: axes,
                };
                let packet = calculator.packet(&settings, dt, &state);
                for (i, ours) in packet.0.iter().enumerate() {
                    let theirs = words.float();
                    // the C++ starts from the origin of the world, which is left out on purpose
                    if index < 2 && needs_the_past(&settings, i) {
                        continue;
                    }
                    assert_eq!(
                        ours.to_bits(),
                        theirs.to_bits(),
                        "line {}, number {i}: {ours} is not {theirs}",
                        line + 1
                    );
                    compared.numbers += 1;
                }
                compared.packets += 1;
                index += 1;
            }
            Some("head") => {
                compare_head(&mut words, line + 1);
                compared.heads += 1;
            }
            other => panic!("line {}: {other:?}", line + 1),
        }
    }
    compared
}

fn compare_head(words: &mut Words<'_>, line: usize) {
    let mut axis = || u8::try_from(words.int()).ok().map(PadAxis);
    let movement = [axis(), axis(), axis()];
    let [pitch, roll, yaw] = [axis(), axis(), axis()];
    let movement_scale = words.floats();
    let [pitch_scale, roll_scale, yaw_scale] = words.floats();
    let settings = HeadSettings {
        enabled: true,
        source: HeadSource::default(),
        smoothing: 0.0,
        movement_dead_zone: 0.0,
        rotation_dead_zone: 0.0,
        movement_scale,
        rotation_scale: [yaw_scale, pitch_scale, roll_scale],
        movement_limit: [1e9; 3],
        rotation_limit: [1e9; 3],
        ..HeadSettings::default()
    };
    let expected = words.floats::<12>();
    let device = HeadAxes {
        device: "stand-in".into(),
        movement,
        rotation: [yaw, pitch, roll],
    };
    let mut pad = PadState {
        name: "stand-in".into(),
        ..PadState::default()
    };
    for (i, value) in words.0.by_ref().enumerate() {
        let value = f32::from_bits(u32::from_str_radix(value, 16).unwrap());
        pad.axes.insert(PadAxis(i as u8), f64::from(value));
    }
    let mut tracker = HeadTracker::new(settings);
    let mut pose = Default::default();
    for _ in 0..3 {
        pose = tracker.update(1.0, device.read(std::slice::from_ref(&pad)));
    }
    let ours = pose
        .offset
        .to_array()
        .into_iter()
        .chain(pose.rotation().to_cols_array());
    for (i, (ours, theirs)) in ours.zip(expected).enumerate() {
        // there everything is f32
        assert!(
            (ours - theirs).abs() < 1e-6,
            "line {line}, number {i}: {ours} is not {theirs}"
        );
    }
}

#[test]
fn the_port_gives_what_the_cpp_gives() {
    let compared = compare(include_str!("reference/expected.txt"));
    assert_eq!((compared.packets, compared.heads), (72, 6));
}

#[test]
#[ignore = "needs a file made by reference/generate.cpp"]
fn the_port_gives_what_the_cpp_gives_for_many_more() {
    let Some(path) = std::env::var_os("RSZ_INPUT_REFERENCE") else {
        return;
    };
    let compared = compare(&std::fs::read_to_string(path).unwrap());
    eprintln!(
        "{} packets with {} numbers the same to the bit, {} heads",
        compared.packets, compared.numbers, compared.heads
    );
    assert!(compared.packets > 0 && compared.heads > 0);
}
