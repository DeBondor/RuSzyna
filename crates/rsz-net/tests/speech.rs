// SPDX-License-Identifier: MPL-2.0
//! A real voice in Opus from the key to the ears of those who should hear it. No device is opened: the voice is computed.

mod common;

use common::*;
use rsz_audio::{SpeechDecoder, SpeechEncoder, SpeechSetup};
use rsz_core::glam::DVec3;
use rsz_core::{Frame, VehicleId, WalkerId};
use rsz_net::packet::{MAX_VOICE, VoiceWay, WalkerMotion};
use rsz_net::radio::{Playback, RadioKind, RadioSet, VoiceBuffer};
use rsz_net::talk::{MicrophoneState, TalkConditions, TalkState, Talker};
use rsz_net::virtual_net::LineQuality;
use std::f32::consts::TAU;

const RATE: u32 = 48_000;

/// One who listens: the frames in their order, and the sound of them.
struct Ear {
    buffer: VoiceBuffer,
    decoder: SpeechDecoder,
    sound: Vec<f32>,
    missing: usize,
    ends: usize,
    log: String,
}

impl Ear {
    fn new() -> Self {
        Self {
            buffer: VoiceBuffer::new(0.02, 0.12),
            decoder: SpeechDecoder::new().unwrap(),
            sound: Vec::new(),
            missing: 0,
            ends: 0,
            log: String::new(),
        }
    }

    fn listen(&mut self, play: &mut Play, index: usize, from: usize) {
        let now = play.net.now;
        while let Some(voice) = play.session(index).next_voice() {
            self.buffer.add(voice, now);
        }
        let speaker = play.player(from);
        loop {
            let frame = match self.buffer.next(speaker, now) {
                Playback::Wait => {
                    if self.buffer.speakers().count() > 0 { self.log.push('w'); }
                    return;
                }
                Playback::End => {
                    self.ends += 1;
                    return;
                }
                Playback::Frame(voice) => { self.log.push('F'); Some(voice) }
                Playback::Missing => {
                    self.missing += 1;
                    self.log.push('M');
                    None
                }
            };
            let data = frame.as_ref().map(|voice| &voice.data[..]);
            self.sound.extend(self.decoder.decode(data).unwrap());
        }
    }

    /// The share of a tone in what was heard, 0 to 1.
    fn purity(&self, hertz: f32) -> f32 {
        // in pieces, as a gap shifts the phase
        let (mut best, mut all) = (0.0, 0.0);
        for piece in self.sound.chunks_exact(4800) {
            let (mut a, mut b) = (0.0, 0.0);
            for (i, sample) in piece.iter().enumerate() {
                let (sin, cos) = (TAU * hertz * i as f32 / RATE as f32).sin_cos();
                (a, b) = (a + sample * cos, b + sample * sin);
                all += sample * sample;
            }
            best += 2.0 * (a * a + b * b) / piece.len() as f32;
        }
        best / f32::max(all, 1e-9)
    }
}

fn stand(play: &mut Play, index: usize, frame: Frame, x: f64) {
    let walker = WalkerMotion {
        walker: WalkerId(0),
        time: 0.0,
        frame,
        position: DVec3::new(x, 0.0, 0.0),
        yaw: 0.0,
        pitch: 0.0,
        posture: 0,
        action: 0,
    };
    assert!(play.session(index).report_walker(walker));
}

/// The first player speaks for two seconds; all the others listen.
fn speak(play: &mut Play, way: VoiceWay, listeners: usize) -> Vec<Ear> {
    let mut encoder = SpeechEncoder::new(SpeechSetup::default()).unwrap();
    let mut talker = Talker::new(100);
    let mut ears: Vec<Ear> = (0..listeners).map(|_| Ear::new()).collect();
    for step in 0..400_u32 {
        let now = play.net.now;
        match step {
            10 => talker.press(),
            210 => {
                encoder.finish(|frame| assert!(talker.frame(frame))).unwrap();
                talker.release();
            }
            _ => {}
        }
        let microphone = if talker.wants_microphone() {
            MicrophoneState::Listening
        } else {
            MicrophoneState::Closed
        };
        let conditions = TalkConditions {
            way: Some(way),
            allowed: true,
            microphone,
        };
        talker.update(conditions, now);
        if talker.state() == TalkState::Sending {
            // 10 ms of a tone with one above it, of a microphone at 44.1 kHz
            let samples: Vec<f32> = (0..441)
                .map(|i| {
                    let t = (step * 441 + i) as f32 / 44_100.0;
                    0.3 * (TAU * 440.0 * t).sin()
                })
                .collect();
            encoder
                .push(&samples, 44_100, |frame| {
                    assert!(frame.len() <= MAX_VOICE);
                    assert!(talker.frame(frame));
                })
                .unwrap();
        }
        while let Some(voice) = talker.next() {
            play.session(0).speak(voice);
        }
        play.step();
        for (place, ear) in ears.iter_mut().enumerate() {
            ear.listen(play, place + 1, 0);
        }
    }
    ears
}

#[test]
fn a_voice_reaches_those_who_should_hear_it() {
    // trains of two vehicles at 0, 200 and 400 m
    let mut play = Play::new(config(), trains(3, 2), 1);
    let line = LineQuality {
        delay: 0.05,
        jitter: 0.03,
        loss: 0.05,
        doubled: 0.02,
        rate: 1e6,
    };
    for number in 1..=4 {
        play.enter(number, line);
    }
    // the speaker drives the first train; one rides in its last carriage, one stands 30 m beside it, one drives another one
    play.take(0, 0);
    play.take(3, 2);
    let radio = RadioSet {
        on: true,
        kind: RadioKind::Cab,
        channel: 5,
    };
    play.session(0).set_radio(radio);
    play.session(3).set_radio(radio);
    for _ in 0..50 {
        stand(&mut play, 0, Frame::Vehicle(VehicleId(0)), 0.0);
        stand(&mut play, 1, Frame::Vehicle(VehicleId(1)), 0.0);
        stand(&mut play, 2, Frame::World, 30.0);
        play.step();
    }
    let expected = [
        (VoiceWay::Near, [true, true, false]),
        (VoiceWay::Train, [true, false, false]),
        (VoiceWay::Radio { channel: 5 }, [false, false, true]),
    ];
    for (way, hears) in expected {
        let ears = speak(&mut play, way, 3);
        for (ear, hears) in ears.iter().zip(hears) {
            let seconds = ear.sound.len() as f32 / RATE as f32;
            println!("{way:?}: {seconds:.2} s, {} missing, {:.2} {}", ear.missing, ear.purity(440.0), ear.log);
            if hears {
                assert!((1.7..2.2).contains(&seconds), "{way:?} {seconds}");
                assert!(ear.purity(440.0) > 0.85, "{way:?} {}", ear.purity(440.0));
                // two ways of a line which loses five of a hundred
                assert!(ear.missing < 25 && ear.ends == 1, "{} {}", ear.missing, ear.ends);
            } else {
                assert_eq!((ear.sound.len(), ear.ends), (0, 0), "{way:?}");
            }
        }
    }
    // somebody who isn't wanted to be heard, and one whom the host has muted
    let speaker = play.player(0);
    play.session(1).ignore(speaker, true);
    let ears = speak(&mut play, VoiceWay::Near, 2);
    assert!(ears[0].sound.is_empty() && !ears[1].sound.is_empty());
    play.net.host.mute(speaker, true);
    let ears = speak(&mut play, VoiceWay::Near, 2);
    assert!(ears.iter().all(|ear| ear.sound.is_empty()));
}

