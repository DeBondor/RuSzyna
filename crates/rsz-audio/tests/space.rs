// SPDX-License-Identifier: MPL-2.0
//! Headphones and speakers around, measured on what is rendered: the delay and the level between the ears by angle, the
//! height, movement without steps. Run with `--nocapture` to see the tables.

mod common;

use common::*;
use rsz_audio::*;
use rsz_core::glam::{DVec3, Vec3};

fn world(files: Files, output: OutputMode) -> Audio {
    let options = AudioOptions { output, ..options() };
    let mut audio = Audio::new(files, options);
    audio.set_channels(if output == OutputMode::Headphones { 2 } else { 8 });
    audio
}

/// A place 5 m from the listener, who looks along z with the right hand towards -x; `side` degrees to the right.
fn place(side: f32, height: f32) -> DVec3 {
    let (sin, cos) = f64::from(side).to_radians().sin_cos();
    let (up, level) = f64::from(height).to_radians().sin_cos();
    DVec3::new(-sin * level, up, cos * level) * 5.0
}

fn still(name: &str) -> SoundDef {
    let mut def = define(name);
    def.pitch_variation = Some(0.0);
    def
}

/// What the ears hear of a single click from there. Its spectrum is flat, so what comes out is that of the model.
fn hear(side: f32, height: f32) -> Tape {
    let mut click = vec![0; 4800];
    click[10] = 32_000;
    let mut audio = world(Files::default().with("click", &click), OutputMode::Headphones);
    let source = audio.add(&still("click"), SourceSetup::at(place(side, height), 100.0));
    audio.bank().wait();
    audio.play(source, Play::ONCE);
    let mut tape = Tape::default();
    tape.run(&mut audio, 8, |_, _| ());
    tape
}

/// How much later the left ear hears it, microseconds: where the two are the most alike.
fn delay(tape: &Tape) -> f32 {
    let most = 48_i32;
    let alike = |shift: i32| -> f64 {
        (most as usize..tape.len() - most as usize)
            .map(|at| f64::from(tape.left[(at as i32 + shift) as usize]) * f64::from(tape.right[at]))
            .sum()
    };
    let all: Vec<f64> = (-most..=most).map(alike).collect();
    let best = (1..all.len() - 1)
        .max_by(|a, b| all[*a].total_cmp(&all[*b]))
        .unwrap();
    let (a, b, c) = (all[best - 1], all[best], all[best + 1]);
    let shift = best as f64 - f64::from(most) + 0.5 * (a - c) / (a - 2.0 * b + c);
    (shift / RATE as f64 * 1e6) as f32
}

/// The level of a band, dB.
fn band(samples: &[f32], from: f32, to: f32) -> f32 {
    let steps = 60;
    let power: f32 = (0..steps)
        .map(|step| level_of(samples, from + (to - from) * step as f32 / steps as f32).powi(2))
        .sum();
    10.0 * power.log10()
}

#[test]
fn delay_and_level_between_the_ears_by_angle() {
    println!("angle   delay us (Woodworth)   level dB 100-300 Hz   level dB 4-8 kHz");
    let mut before = [f32::MIN; 2];
    for side in [0.0_f32, 15.0, 30.0, 45.0, 60.0, 75.0, 90.0] {
        let tape = hear(side, 0.0);
        let angle = side.to_radians();
        let expected = HEAD_RADIUS / 343.3 * (angle + angle.sin()) * 1e6;
        let found = delay(&tape);
        let low = band(&tape.right, 100.0, 300.0) - band(&tape.left, 100.0, 300.0);
        let high = band(&tape.right, 4000.0, 8000.0) - band(&tape.left, 4000.0, 8000.0);
        println!("{side:5} {found:10.0} ({expected:.0}) {low:18.1} {high:18.1}");
        assert!((found - expected).abs() < 25.0, "{side}: {found} {expected}");
        // the head throws no shadow for waves much longer than it is
        assert!(low.abs() < 2.0, "{side}: {low}");
        assert!(found > before[0], "{side}: later with every step");
        // the shadow is the darkest 150 degrees off the ear; straight across, the waves meet again behind the ball
        assert!(
            if side <= 60.0 {
                high > before[1]
            } else {
                high > 13.0
            },
            "{side}: {high}"
        );
        before = [found, high];
        // and the other side is the mirror of this one
        let mirror = hear(-side, 0.0);
        assert!((delay(&mirror) + found).abs() < 2.0);
    }
    // around to the back the delay goes down again
    let behind = delay(&hear(150.0, 0.0));
    assert!((behind - delay(&hear(30.0, 0.0))).abs() < 25.0, "{behind}");
}

#[test]
fn behind_is_darker_and_the_height_moves_the_notch() {
    let bright = |side, height| {
        let tape = hear(side, height);
        band(&tape.right, 5000.0, 12_000.0) - band(&tape.right, 200.0, 800.0)
    };
    let (ahead, behind) = (bright(0.0, 0.0), bright(180.0, 0.0));
    println!("5-12 kHz against 200-800 Hz: ahead {ahead:.1} dB, behind {behind:.1} dB");
    assert!(ahead - behind > 3.0);

    // where the lowest place of the spectrum is
    let notch = |height: f32| {
        let tape = hear(0.0, height);
        (0..90)
            .map(|step| 4000.0 + step as f32 * 100.0)
            .map(|at| (at, band(&tape.right, at - 200.0, at + 200.0)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap()
            .0
    };
    let notches: Vec<f32> = [-45.0, 0.0, 45.0].into_iter().map(notch).collect();
    println!("the notch at -45, 0 and 45 degrees of height: {notches:?} Hz");
    assert!(
        notches[0] + 200.0 < notches[1] && notches[1] + 200.0 < notches[2],
        "{notches:?}"
    );
    // the ears are alike for whatever is right ahead or above
    let above = hear(0.0, 90.0);
    assert!(delay(&above).abs() < 2.0);
}

/// The largest bend of the curve. A click is one, a step of the volume too; a pure tone has next to none.
fn sharpest(samples: &[f32]) -> f32 {
    samples
        .windows(3)
        .fold(0.0, |most, w| most.max((w[0] - 2.0 * w[1] + w[2]).abs()))
}

/// Renders a tone with the source, the listener and the options changed every 10 ms.
fn tone_while(
    output: OutputMode,
    frames: usize,
    mut each: impl FnMut(&mut Audio, SourceId, usize),
) -> Vec<Vec<f32>> {
    let mut audio = world(Files::default().with("hum", &tone(480, 1.0)), output);
    let source = audio.add(&still("hum"), SourceSetup::at(place(0.0, 0.0), 100.0));
    audio.bank().wait();
    let channels = if output == OutputMode::Headphones { 2 } else { 8 };
    let mut all = vec![Vec::new(); channels];
    for frame in 0..frames {
        each(&mut audio, source, frame);
        audio.play(source, Play::LOOPING);
        audio.update(FRAME as f64 / RATE as f64);
        let mut out = vec![0.0; FRAME * channels];
        audio.render(&mut out);
        for frame in out.chunks(channels) {
            for (channel, sample) in all.iter_mut().zip(frame) {
                channel.push(*sample);
            }
        }
    }
    all
}

#[test]
fn nothing_clicks_however_it_moves() {
    // the tone itself bends by w^2 of its amplitude: 0.5 from the file, and the head adds a part of its high tones
    let itself = (std::f32::consts::TAU * 480.0 / RATE as f32).powi(2) * 0.5;
    let turn = |audio: &mut Audio, degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        audio.set_listener(Listener {
            forward: Vec3::new(sin, 0.0, cos),
            ..Listener::default()
        });
    };
    type Move = Box<dyn Fn(&mut Audio, SourceId, usize)>;
    let moves: [(&str, Move); 5] = [
        (
            "around the head twice a second",
            Box::new(|audio, source, frame| {
                audio.set_offset(source, place(frame as f32 * 7.2, 20.0));
            }),
        ),
        (
            "straight through the head",
            Box::new(|audio, source, frame| {
                let way = (frame % 100) as f64 / 50.0 - 1.0;
                audio.set_offset(source, DVec3::new(way * 3.0, 0.01, 0.0));
            }),
        ),
        (
            "over the head",
            Box::new(|audio, source, frame| audio.set_offset(source, place(0.0, frame as f32 * 3.0))),
        ),
        (
            "to the other side at once",
            Box::new(|audio, source, frame| {
                let side = if frame / 20 % 2 == 0 { 90.0 } else { -90.0 };
                audio.set_offset(source, place(side, 0.0));
            }),
        ),
        (
            "the head turned back and forth",
            Box::new(move |audio, _, frame| turn(audio, (frame as f32 * 0.3).sin() * 90.0)),
        ),
    ];
    for output in [
        OutputMode::Headphones,
        OutputMode::Stereo,
        OutputMode::Surround51,
        OutputMode::Surround71,
    ] {
        for (name, change) in &moves {
            let all = tone_while(output, 200, change);
            let worst = all
                .iter()
                .map(|channel| sharpest(&channel[960..]))
                .fold(0.0, f32::max);
            println!(
                "{:10} {name:32} the sharpest bend is {:.2} times that of the tone",
                output.name(),
                worst / itself
            );
            // a click of a hundredth of the tone would be 2.5 times as much alone
            assert!(
                worst < itself * 1.6,
                "{} {name}: {}",
                output.name(),
                worst / itself
            );
        }
    }
}

#[test]
fn going_over_to_another_output_makes_no_click() {
    let itself = (std::f32::consts::TAU * 480.0 / RATE as f32).powi(2) * 0.5;
    let modes = [
        OutputMode::Stereo,
        OutputMode::Headphones,
        OutputMode::Surround71,
        OutputMode::Mono,
        OutputMode::Quad,
    ];
    let all = tone_while(OutputMode::Stereo, 250, |audio, _, frame| {
        if frame % 25 == 0 {
            let output = modes[frame / 25 % modes.len()];
            audio.set_options(&AudioOptions { output, ..options() });
        }
        if frame % 25 == 24 {
            assert_eq!(audio.meters().mode, modes[frame / 25 % modes.len()]);
        }
    });
    for channel in &all {
        assert!(
            sharpest(&channel[960..]) < itself * 1.6,
            "{}",
            sharpest(&channel[960..]) / itself
        );
    }
    // it is heard in every one of them, and only where there are speakers of the mode
    let level =
        |channel: usize, turn: usize| rms(&all[channel][(turn * 25 + 12) * FRAME..(turn * 25 + 24) * FRAME]);
    for turn in 0..10 {
        let front: f32 = [0, 1, 2].map(|channel| level(channel, turn).powi(2)).iter().sum();
        assert!(front.sqrt() > 0.2, "{turn}: {front}");
        assert_eq!(level(2, turn) > 0.0, turn % 5 == 2, "the centre in {turn}");
        assert_eq!(level(3, turn), 0.0, "the low tones");
    }
}

/// Of many sources only the loudest are computed one by one. Which ones these are changes all the time as they move, and
/// nobody is to hear it.
#[test]
fn a_crowd_moves_without_clicks() {
    let mut audio = world(
        Files::default().with("hum", &tone(480, 1.0)),
        OutputMode::Headphones,
    );
    let sources: Vec<SourceId> = (0..90)
        .map(|index| {
            let source = audio.add(
                &still("hum"),
                SourceSetup::at(place(index as f32 * 4.0, 0.0), 100.0),
            );
            audio.set_gain(source, 0.02);
            source
        })
        .collect();
    audio.bank().wait();
    let mut tape = Tape::default();
    tape.run(&mut audio, 300, |audio, frame| {
        for (index, source) in sources.iter().enumerate() {
            // each comes and goes on its own circle
            let phase = frame as f64 * 0.05 + index as f64;
            let far = 14.0 + 7.0 * (phase * 0.7).sin();
            let position = DVec3::new(phase.sin() * far, 1.0, phase.cos() * far);
            audio.set_offset(*source, position);
            audio.play(*source, Play::LOOPING);
        }
    });
    tape.check();
    assert_eq!(audio.meters().heard, 90);
    let itself = (std::f32::consts::TAU * 480.0 / RATE as f32).powi(2);
    for ear in [&tape.left, &tape.right] {
        let (loud, sharp) = (peak(&ear[960..]), sharpest(&ear[960..]));
        println!(
            "90 sources: peak {loud:.2}, the sharpest bend {:.2} times that of a tone so loud",
            sharp / itself / loud
        );
        assert!(sharp < itself * loud * 1.6);
    }
}

#[test]
fn speakers_around_have_the_sound_where_it_is() {
    for (output, ring) in [
        (
            OutputMode::Surround51,
            &[(0, -30.0), (1, 30.0), (4, -110.0), (5, 110.0)][..],
        ),
        (
            OutputMode::Surround71,
            &[(6, -90.0), (7, 90.0), (4, -150.0), (5, 150.0)],
        ),
        (
            OutputMode::Quad,
            &[(0, -45.0), (1, 45.0), (2, -135.0), (3, 135.0)],
        ),
    ] {
        for (channel, side) in ring {
            let mut audio = world(Files::default().with("hum", &tone(480, 1.0)), output);
            // as the device of that mode has them
            let channels = match output {
                OutputMode::Quad => 4,
                OutputMode::Surround51 => 6,
                _ => 8,
            };
            audio.set_channels(channels);
            let source = audio.add(&still("hum"), SourceSetup::at(place(*side, 0.0), 100.0));
            audio.bank().wait();
            audio.play(source, Play::LOOPING);
            let mut out = Vec::new();
            for _ in 0..20 {
                audio.play(source, Play::LOOPING);
                audio.update(0.01);
                let mut piece = vec![0.0; FRAME * channels];
                audio.render(&mut piece);
                out.extend(piece);
            }
            for index in 0..channels {
                let heard: Vec<f32> = out[out.len() / 2..]
                    .iter()
                    .skip(index)
                    .step_by(channels)
                    .copied()
                    .collect();
                let expected = if index == *channel { 0.5 } else { 0.0 };
                assert!(
                    (peak(&heard) - expected).abs() < 0.01,
                    "{} {side} {index}: {}",
                    output.name(),
                    peak(&heard)
                );
            }
        }
    }
}

#[test]
fn doppler_and_walls_work_as_before() {
    // coming at 20 m/s with the whole of the effect: 480 Hz becomes 510
    let mut audio = Audio::new(
        Files::default().with("hum", &tone(480, 1.0)),
        AudioOptions {
            output: OutputMode::Headphones,
            doppler: 1.0,
            ..options()
        },
    );
    let source = audio.add(&still("hum"), SourceSetup::at(DVec3::new(0.0, 0.0, 60.0), 200.0));
    audio.bank().wait();
    let mut tape = Tape::default();
    tape.run(&mut audio, 200, |audio, frame| {
        audio.set_offset(source, DVec3::new(0.0, 0.0, 60.0 - frame as f64 * 0.2));
        audio.play(source, Play::LOOPING);
    });
    let part = &tape.left[48_000..81_600];
    let crossings = part.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    let found = crossings as f32 / part.len() as f32 * RATE as f32;
    assert!((found - 480.0 * 343.3 / 323.3).abs() < 2.0, "{found}");

    // the wall of a vehicle takes the same share of the volume with headphones as with two speakers
    let level = |output, place| {
        let mut audio = world(Files::default().with("hum", &tone(480, 1.0)), output);
        audio.set_channels(2);
        let owner = rsz_core::VehicleId(1);
        audio.set_carrier(owner, rsz_core::Pose::IDENTITY, ProofingTable::default());
        audio.set_listener(Listener {
            vehicle: Some(owner),
            place,
            ..Listener::default()
        });
        let mut setup = SourceSetup::on(owner, "x", Placement::External, 400.0);
        setup.offset = DVec3::new(0.0, 0.0, 5.0);
        let source = audio.add(&still("hum"), setup);
        audio.bank().wait();
        let mut tape = Tape::default();
        tape.run(&mut audio, 40, |audio, _| audio.play(source, Play::LOOPING));
        rms(&tape.left[9600..])
    };
    let through =
        |output| level(output, ListenerPlace::FrontCab) / level(output, ListenerPlace::AttachedCamera);
    let (stereo, head) = (through(OutputMode::Stereo), through(OutputMode::Headphones));
    assert!((stereo - head).abs() < 0.01 && stereo < 0.6, "{stereo} {head}");
    // and a sound straight ahead is as loud in both
    let ahead = [OutputMode::Stereo, OutputMode::Headphones].map(|o| level(o, ListenerPlace::AttachedCamera));
    assert!((ahead[0] / ahead[1] - 1.0).abs() < 0.12, "{ahead:?}");
}
