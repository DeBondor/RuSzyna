// SPDX-License-Identifier: MPL-2.0
//! The sources, the vehicles and the listener together, heard through the mixer into a buffer.

mod common;

use std::f32::consts::FRAC_1_SQRT_2;

use common::*;
use rsz_audio::*;
use rsz_core::glam::{DQuat, DVec3, Vec3};
use rsz_core::{Pose, VehicleId};

const ENGINE: VehicleId = VehicleId(7);
const WAGON: VehicleId = VehicleId(8);

fn world(files: Files) -> Audio {
    Audio::new(files, options())
}

fn ready(audio: &mut Audio) {
    audio.bank().wait();
    assert_eq!(audio.bank().take_warnings(), Vec::<String>::new());
}

fn listener(position: DVec3) -> Listener {
    Listener {
        position,
        ..Listener::default()
    }
}

fn aboard(vehicle: VehicleId, place: ListenerPlace) -> Listener {
    Listener {
        vehicle: Some(vehicle),
        place,
        ..Listener::default()
    }
}

fn no_spread(mut def: SoundDef) -> SoundDef {
    def.pitch_variation = Some(0.0);
    def
}

#[test]
fn levels_follow_distance_and_side() {
    let mut audio = world(Files::default().with("hum", &tone(480, 1.0)));
    let def = no_spread(define("hum"));
    let source = audio.add(&def, SourceSetup::at(DVec3::new(0.0, 0.0, 6.0), 100.0));
    ready(&mut audio);
    let mut tape = Tape::default();
    // straight ahead and closer than the reference distance: in full, shared evenly
    tape.run(&mut audio, 50, |audio, _| audio.play(source, Play::LOOPING));
    assert!((peak(&tape.left[9600..]) - 0.5 * FRAC_1_SQRT_2).abs() < 0.003);
    assert!((peak(&tape.right[9600..]) - 0.5 * FRAC_1_SQRT_2).abs() < 0.003);
    assert_eq!(audio.counts(), (1, 1));

    // 60 m to the right (the listener looks along z, so the right hand is on the side of -x)
    audio.set_offset(source, DVec3::new(-60.0, 0.0, 0.0));
    let from = tape.len() + 9600;
    tape.run(&mut audio, 60, |audio, _| audio.play(source, Play::LOOPING));
    let far = attenuation(60.0, 100.0 / 16.0) * 0.5;
    let [left, right] = [peak(&tape.left[from..]), peak(&tape.right[from..])];
    assert!((left.hypot(right) - far).abs() < 0.002, "{left} {right} {far}");
    assert!(right > left * 5.0);

    // beyond its range it fades, and farther still it's dropped; coming back it starts again by itself
    audio.set_offset(source, DVec3::new(0.0, 0.0, 110.0));
    let from = tape.len() + 9600;
    tape.run(&mut audio, 60, |audio, _| audio.play(source, Play::LOOPING));
    let faded = peak(&tape.left[from..]) / FRAC_1_SQRT_2;
    let expected = attenuation(110.0, 100.0 / 16.0) * range_factor(110.0, 100.0) * 0.5;
    assert!((faded - expected).abs() < 0.001, "{faded} {expected}");
    audio.set_offset(source, DVec3::new(0.0, 0.0, 800.0));
    tape.run(&mut audio, 20, |audio, _| audio.play(source, Play::LOOPING));
    assert!(!audio.is_playing(source));
    assert_eq!(audio.counts().1, 0);
    audio.set_offset(source, DVec3::ZERO);
    tape.run(&mut audio, 20, |audio, _| audio.play(source, Play::LOOPING));
    assert!(audio.is_playing(source));
    // stopped and moved without a click: the tone itself climbs by 0.0314 of its amplitude a sample
    audio.stop(source, false);
    tape.run(&mut audio, 20, |_, _| ());
    assert_eq!(*tape.left.last().unwrap(), 0.0);
    assert!(
        steepest(&tape.left) < 0.5 * 0.063 * 1.3,
        "{}",
        steepest(&tape.left)
    );
    tape.check();
}

#[test]
fn bookends_come_before_and_after() {
    let files = Files::default()
        .with("start", &tone(300, 0.2))
        .with("run", &tone(600, 0.5))
        .with("end", &tone(1200, 0.2));
    let mut audio = world(files);
    let def = no_spread(define(
        "{ soundbegin: start soundmain: run soundend: end range: -1 }",
    ));
    let source = audio.add(&def, SourceSetup::default());
    assert!(audio.has_bookends(source) && !audio.is_combined(source));
    ready(&mut audio);
    let mut tape = Tape::default();
    tape.run(&mut audio, 100, |audio, _| audio.play(source, Play::LOOPING));
    audio.stop(source, false);
    assert!(audio.is_playing(source));
    tape.run(&mut audio, 40, |_, _| ());
    assert!(!audio.is_playing(source));
    assert_eq!(audio.counts(), (1, 0));
    let second = &tape.left;
    let level = |from: usize, frequency| level_of(&second[from * FRAME..(from + 10) * FRAME], frequency);
    let full = 0.5 * FRAC_1_SQRT_2;
    assert!((level(5, 300.0) - full).abs() < 0.01 && level(5, 600.0) < 0.01);
    assert!((level(50, 600.0) - full).abs() < 0.01 && level(50, 300.0) < 0.01);
    assert!((level(105, 1200.0) - full).abs() < 0.02 && level(105, 600.0) < 0.02);
    assert!(rms(&second[125 * FRAME..]) < 1e-4);
    // from the opening to the sound without a gap
    assert!((1..18).all(|i| rms(&second[i * 5 * FRAME..(i * 5 + 1) * FRAME]) > 0.2));
}

/// The closing sample begins at its own beginning, wherever in the main one the source starts: it is 300 Hz first and 1200 Hz then.
#[test]
fn the_closing_sample_begins_at_its_beginning() {
    let mut closing = tone(300, 0.2);
    closing.extend(tone(1200, 0.2));
    let files = Files::default()
        .with("run", &tone(600, 0.5))
        .with("end", &closing);
    let mut audio = world(files);
    let def = no_spread(define("{ soundmain: run soundend: end range: -1 }"));
    let source = audio.add(&def, SourceSetup::default());
    audio.set_start(source, 0.5);
    ready(&mut audio);
    let mut tape = Tape::default();
    tape.run(&mut audio, 50, |audio, _| audio.play(source, Play::LOOPING));
    audio.stop(source, false);
    tape.run(&mut audio, 45, |_, _| ());
    let level = |from: usize, frequency| level_of(&tape.left[from * FRAME..(from + 10) * FRAME], frequency);
    let full = 0.5 * FRAC_1_SQRT_2;
    assert!((level(55, 300.0) - full).abs() < 0.02 && level(55, 1200.0) < 0.02);
    assert!((level(78, 1200.0) - full).abs() < 0.02 && level(78, 300.0) < 0.02);
}

/// How often each of three recordings, told by their tones, is heard in so many playings of a source.
fn recordings_heard(text: &str, play: Play, times: usize) -> [usize; 3] {
    const TONES: [usize; 3] = [300, 600, 1200];
    let files = Files::default()
        .with("one", &tone(TONES[0], 0.1))
        .with("two", &tone(TONES[1], 0.1))
        .with("three", &tone(TONES[2], 0.1))
        .with("start", &tone(2400, 0.1));
    let mut audio = world(files);
    let source = audio.add(&no_spread(define(text)), SourceSetup::default());
    audio.bank().wait();
    let mut heard = [0; 3];
    for _ in 0..times {
        let mut tape = Tape::default();
        audio.play(source, play);
        tape.run(&mut audio, 20, |_, _| ());
        audio.stop(source, true);
        tape.run(&mut audio, 15, |_, _| ());
        for (count, tone) in heard.iter_mut().zip(TONES) {
            *count += usize::from(level_of(&tape.left[..20 * FRAME], tone as f32) > 0.1);
        }
    }
    assert_eq!(heard.iter().sum::<usize>(), times, "one of them each time");
    heard
}

#[test]
fn a_sound_played_once_draws_a_recording_of_its_set_each_time() {
    let set = "{ soundmain: [ one two three ] range: -1 }";
    let heard = recordings_heard(set, Play::ONCE, 60);
    assert!(heard.iter().all(|count| (8..=34).contains(count)), "{heard:?}");
    // an engine or a compressor keeps its voice, and the opening sample goes over into the one drawn with it
    for (text, play) in [
        (set, Play::LOOPING),
        (
            "{ soundbegin: start soundmain: [ one two three ] range: -1 }",
            Play::ONCE,
        ),
        (
            "{ soundset: [ one|one|one two|two|two three|three|three ] range: -1 }",
            Play::ONCE,
        ),
    ] {
        let heard = recordings_heard(text, play, 12);
        assert!(heard.contains(&12), "{text}: {heard:?}");
    }
}

#[test]
fn a_recording_which_isnt_there_silences_no_playing() {
    let heard = recordings_heard(
        "{ soundmain: [ gone one missing two ] range: -1 }",
        Play::ONCE,
        40,
    );
    assert!(heard[0] > 5 && heard[1] > 5 && heard[2] == 0, "{heard:?}");
}

#[test]
fn a_table_crosses_over_without_steps() {
    let files = Files::default()
        .with("low", &tone(240, 0.5))
        .with("high", &tone(480, 0.5));
    let mut audio = world(files);
    let def = no_spread(define(
        "{ sound0: low pitch0: 1 sound60: high pitch60: 2 crossfade: 50 range: -1 }",
    ));
    let source = audio.add(&def, SourceSetup::default());
    assert!(audio.is_combined(source));
    ready(&mut audio);
    let mut tape = Tape::default();
    let mut most = 0;
    // the speed rises from 0 to full over four seconds
    tape.run(&mut audio, 400, |audio, frame| {
        audio.set_pitch(source, frame as f32 / 400.0);
        audio.play(source, Play::LOOPING);
        most = most.max(audio.counts().1);
    });
    assert_eq!(most, 2);
    assert_eq!(audio.counts().1, 1, "only the last sample is left");
    let full = 0.5 * FRAC_1_SQRT_2;
    for at in 4..400 {
        // two copies of the same tone drift against each other, so only the bounds are known
        let level = rms(&tape.left[at * FRAME..(at + 1) * FRAME]) * std::f32::consts::SQRT_2;
        assert!(level < full * 1.45, "{at} {level}");
        if !(118..=242).contains(&at) {
            assert!((level - full).abs() < 0.03, "{at} {level}");
        }
    }
    assert!((level_of(&tape.left[380 * FRAME..], 480.0) - full).abs() < 0.01);
    assert!(steepest(&tape.left) < full * 0.063 * 1.5);
}

#[test]
fn walls_muffle_and_the_listener_moves_between_them() {
    let files = Files::default().with("hum", &tone(480, 0.5));
    let mut audio = world(files);
    audio.set_carrier(ENGINE, Pose::IDENTITY, ProofingTable::default());
    audio.set_carrier(WAGON, Pose::IDENTITY, ProofingTable::default());
    let def = no_spread(define("{ soundmain: hum range: -1 }"));
    let on = |placement| SourceSetup::on(ENGINE, "dynamic/x", placement, 100.0);
    let engine = audio.add(&def, on(Placement::Engine));
    let outside = audio.add(&def, on(Placement::External));
    ready(&mut audio);
    let some = 0.65_f32.sqrt();
    let strong = 0.2_f32.sqrt();
    audio.set_listener(aboard(ENGINE, ListenerPlace::FrontCab));
    assert_eq!(audio.soundproofing(engine), strong);
    assert_eq!(audio.soundproofing(outside), strong);
    audio.set_listener(aboard(ENGINE, ListenerPlace::EngineCompartment));
    assert_eq!(audio.soundproofing(engine), 1.0);
    audio.set_listener(aboard(ENGINE, ListenerPlace::CabWindow));
    assert_eq!(audio.soundproofing(engine), some);
    // in the next vehicle: out of the one and into the other
    audio.set_listener(aboard(WAGON, ListenerPlace::FrontCab));
    assert!((audio.soundproofing(engine) - some * strong).abs() < 1e-6);
    audio.set_listener(listener(DVec3::ZERO));
    assert_eq!(audio.soundproofing(engine), some);
    assert_eq!(audio.soundproofing(outside), 1.0);

    let mut tape = Tape::default();
    tape.run(&mut audio, 40, |audio, _| audio.play(outside, Play::LOOPING));
    audio.set_listener(aboard(ENGINE, ListenerPlace::FrontCab));
    tape.run(&mut audio, 40, |audio, _| audio.play(outside, Play::LOOPING));
    let [free, shut] = [&tape.left[20 * FRAME..40 * FRAME], &tape.left[60 * FRAME..]].map(peak);
    // the walls take the high tones on top of that, but little of them this low
    assert!((free - 0.5 * FRAC_1_SQRT_2).abs() < 0.005);
    assert!(
        shut < free * strong && shut > free * strong * 0.9,
        "{shut} {free}"
    );
    assert!(steepest(&tape.left) < 0.03);

    // the ambient sounds of the scenery: turned down, and once more by the walls
    let rain = audio.add(
        &def.clone(),
        SourceSetup {
            placement: Placement::External,
            ..SourceSetup::at(DVec3::ZERO, -50.0)
        },
    );
    audio.set_range(rain, -50.0);
    assert!((audio.soundproofing(rain) - 0.1).abs() < 1e-6);

    // the vehicle goes, and its sound with it
    audio.stop(outside, true);
    audio.play(engine, Play::LOOPING);
    audio.update(0.01);
    assert!(audio.is_playing(engine));
    audio.remove_carrier(ENGINE);
    audio.update(0.01);
    assert!(!audio.is_playing(engine));
}

#[test]
fn the_inside_variant_takes_over_smoothly() {
    let files = Files::default()
        .with("out", &tone(480, 0.5))
        .with("in", &tone(960, 0.5))
        .with("begin", &tone(240, 0.5));
    let mut audio = world(files);
    audio.set_carrier(ENGINE, Pose::IDENTITY, ProofingTable::default());
    let def = no_spread(define(
        "{ soundmain: out range: -1 inside: { soundbegin: begin soundmain: in } }",
    ));
    let setup = SourceSetup::on(ENGINE, "", Placement::General, 100.0);
    let source = audio.add(&def, setup);
    ready(&mut audio);
    let mut tape = Tape::default();
    audio.set_listener(aboard(ENGINE, ListenerPlace::AttachedCamera));
    tape.run(&mut audio, 40, |audio, _| audio.play(source, Play::LOOPING));
    audio.set_listener(aboard(ENGINE, ListenerPlace::FrontCab));
    let mut both = 0;
    tape.run(&mut audio, 60, |audio, _| {
        audio.play(source, Play::LOOPING);
        both += usize::from(audio.counts().1 == 2);
    });
    assert!((28..=33).contains(&both), "0.3 s of crossfade, {both} frames");
    let full = 0.5 * FRAC_1_SQRT_2;
    let level = |from: usize, frequency| level_of(&tape.left[from * FRAME..][..1000], frequency);
    assert!((level(30, 480.0) - full).abs() < 0.01);
    // half way the two have equal power, and no opening bookend is heard
    let (old, new) = (level(54, 480.0), level(54, 960.0));
    assert!((old.hypot(new) - full).abs() < 0.02, "{old} {new}");
    assert!((old - new).abs() < 0.08 && level(54, 240.0) < 0.02, "{old} {new}");
    let (old, new) = (level(90, 480.0), level(90, 960.0));
    assert!((new - full).abs() < 0.01 && old < 2e-3, "{old} {new}");
    assert!(steepest(&tape.left) < full * 0.126 * 1.3);

    // out and in again before the crossfade is over: it turns back from where it is
    for place in [ListenerPlace::FreeCamera, ListenerPlace::FrontCab] {
        audio.set_listener(aboard(ENGINE, place));
        tape.run(&mut audio, 10, |audio, _| audio.play(source, Play::LOOPING));
    }
    tape.run(&mut audio, 20, |audio, _| audio.play(source, Play::LOOPING));
    assert_eq!(audio.counts().1, 1);
    assert!(steepest(&tape.left) < full * 0.126 * 1.3);
    audio.stop(source, false);
    tape.run(&mut audio, 3, |_, _| ());
    assert!(!audio.is_playing(source));
}

#[test]
fn passing_by_shifts_the_pitch() {
    let mut files = options();
    files.doppler = 1.0;
    let mut audio = Audio::new(Files::default().with("hum", &tone(480, 1.0)), files);
    audio.set_carrier(ENGINE, Pose::IDENTITY, ProofingTable::default());
    let def = no_spread(define("hum"));
    let setup = SourceSetup::on(ENGINE, "", Placement::General, 1000.0);
    let source = audio.add(&def, setup);
    ready(&mut audio);
    audio.set_listener(listener(DVec3::new(5.0, 0.0, 0.0)));
    let mut tape = Tape::default();
    tape.run(&mut audio, 600, |audio, frame| {
        // 30 m/s, passing after 3 s
        let pose = Pose {
            position: DVec3::new(0.0, 0.0, (frame as f64 * 0.01 - 3.0) * 30.0),
            rotation: DQuat::IDENTITY,
        };
        audio.set_carrier(ENGINE, pose, ProofingTable::default());
        audio.play(source, Play::LOOPING);
    });
    let crossings = |range: std::ops::Range<usize>| {
        tape.left[range]
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count() as f32
    };
    let coming = crossings(RATE / 2..RATE / 2 * 3);
    let going = crossings(RATE * 9 / 2..RATE * 11 / 2);
    assert!((coming - 480.0 * 343.3 / 313.3).abs() < 3.0, "{coming}");
    assert!((going - 480.0 * 343.3 / 373.3).abs() < 3.0, "{going}");
    tape.check();
}

#[test]
fn single_plays_overlap_and_are_counted() {
    let files = Files::default()
        .with("click", &tone(480, 0.1))
        .with_text("click-pl.txt", "Trzask.");
    let mut audio = world(files);
    let source = audio.add(&define("click"), SourceSetup::interface());
    ready(&mut audio);
    let mut tape = Tape::default();
    audio.play(source, Play::ONCE);
    audio.play(source, Play::ONCE);
    audio.play(source, Play::EXCLUSIVE);
    tape.run(&mut audio, 2, |_, _| ());
    assert_eq!(audio.counts().1, 2);
    tape.run(&mut audio, 20, |_, _| ());
    assert_eq!((audio.counts().1, audio.is_playing(source)), (0, false));
    audio.play(source, Play::ONCE);
    audio.update(0.01);
    let captions = audio.take_captions();
    assert_eq!(captions.len(), 1, "two at once are told once: {captions:?}");
    assert_eq!((&*captions[0].text, captions[0].source), ("Trzask.", source));
}

#[test]
fn a_pause_holds_all_but_the_interface() {
    let mut audio = world(Files::default().with("hum", &tone(480, 0.5)));
    let def = no_spread(define("{ soundmain: hum range: -1 }"));
    let world = audio.add(&def, SourceSetup::default());
    let button = audio.add(&def, SourceSetup::interface());
    ready(&mut audio);
    let mut tape = Tape::default();
    tape.run(&mut audio, 10, |audio, _| audio.play(world, Play::LOOPING));
    let from = tape.len() + 2 * FRAME;
    for _ in 0..10 {
        audio.update(0.0);
        tape.render(&mut audio);
    }
    assert_eq!(peak(&tape.left[from..]), 0.0);
    audio.play(button, Play::ONCE);
    for _ in 0..10 {
        audio.update(0.0);
        tape.render(&mut audio);
    }
    assert!(peak(&tape.left[from..]) > 0.3);
    audio.stop(button, true);
    tape.run(&mut audio, 10, |_, _| ());
    assert!(audio.is_playing(world) && !audio.is_playing(button));
    assert!(peak(&tape.left[tape.len() - FRAME..]) > 0.3);
}

#[test]
fn removed_and_reused_sources_dont_mix() {
    let mut audio = world(Files::default().with("hum", &tone(480, 0.5)));
    let def = define("{ soundmain: hum range: -1 }");
    let first = audio.add(&def, SourceSetup::default());
    ready(&mut audio);
    audio.play(first, Play::LOOPING);
    let mut tape = Tape::default();
    tape.run(&mut audio, 10, |_, _| ());
    audio.remove(first);
    let second = audio.add(&def, SourceSetup::default());
    assert_ne!(first, second);
    assert!(!audio.is_playing(second) && audio.is_empty(first));
    // the old name does nothing
    audio.play(first, Play::LOOPING);
    audio.set_gain(first, 0.0);
    audio.remove(first);
    assert_eq!(audio.gain(second), 1.0);
    assert_eq!(audio.counts(), (1, 0));
    let copy = audio.duplicate(second).unwrap();
    audio.play(copy, Play::LOOPING);
    assert!(audio.is_playing(copy) && !audio.is_playing(second));
    tape.run(&mut audio, 10, |_, _| ());
    audio.clear();
    assert_eq!(audio.counts(), (0, 0));
    assert!(audio.is_empty(copy));
    tape.run(&mut audio, 10, |_, _| ());
    assert_eq!(*tape.left.last().unwrap(), 0.0);
    assert!(steepest(&tape.left) < 0.05); // the end of one tone and the start of another
}

#[test]
fn events_start_again_when_the_listener_is_near() {
    let mut audio = world(Files::default().with("hum", &tone(480, 0.5)));
    let source = audio.add(&define("hum"), SourceSetup::at(DVec3::ZERO, 20.0));
    ready(&mut audio);
    audio.set_listener(listener(DVec3::new(0.0, 0.0, 500.0)));
    let event = Play {
        event: true,
        ..Play::LOOPING
    };
    audio.play(source, event);
    audio.update(0.01);
    assert!(!audio.is_playing(source));
    audio.set_listener(listener(DVec3::new(0.0, 0.0, 50.0)));
    audio.play_event(source);
    audio.update(0.01);
    assert!(audio.is_playing(source));
    audio.stop(source, false);
    audio.update(0.01);
    audio.play_event(source);
    assert!(!audio.is_playing(source), "a stopped one stays so");
}

#[test]
fn missing_and_broken_samples_stay_silent() {
    let files = Files::default()
        .with("hum", &tone(480, 0.5))
        .with_text("broken.wav", "this is not a sound");
    let mut audio = world(files);
    let missing = audio.add(&define("nothing"), SourceSetup::default());
    let broken = audio.add(&define("broken"), SourceSetup::default());
    let half = audio.add(
        &define("{ soundbegin: broken soundmain: hum range: -1 }"),
        SourceSetup::default(),
    );
    audio.bank().wait();
    assert_eq!(audio.bank().take_warnings().len(), 2);
    assert!(audio.is_empty(missing));
    let mut tape = Tape::default();
    tape.run(&mut audio, 10, |audio, _| {
        for source in [missing, broken, half] {
            audio.play(source, Play::LOOPING);
        }
    });
    assert!(!audio.is_playing(missing));
    assert!(audio.is_playing(half));
    assert!(peak(&tape.left) > 0.3);
    audio.stop(half, false);
    tape.run(&mut audio, 3, |_, _| ());
    assert_eq!(audio.counts().1, 0);
    assert!(!audio.is_playing(half));
}

#[test]
fn a_player_speaks_through_a_radio() {
    let mut audio = world(Files::default());
    let live = LiveSetup {
        rate: 16_000,
        reserve: 0.04,
        longest_delay: 0.2,
    };
    let setup = SourceSetup {
        range: -1.0,
        speaker: Some(Speaker::RadioPhone),
        ..SourceSetup::default()
    };
    let (source, mut feed) = audio.add_live(live, setup);
    let mut tape = Tape::default();
    let mut phase = 0.0_f32;
    let mut speak = |feed: &mut LiveFeed, samples: usize| {
        let voice: Vec<f32> = (0..samples)
            .map(|_| {
                phase = (phase + 1000.0 / 16_000.0).fract();
                (phase * std::f32::consts::TAU).sin() * 0.3
            })
            .collect();
        feed.push(&voice)
    };
    // 10 ms of the game against packets of 20 ms, also while the simulation is paused
    for frame in 0..100 {
        if frame % 2 == 0 {
            assert_eq!(speak(&mut feed, 320), 320);
        }
        audio.update(if frame < 50 { 0.01 } else { 0.0 });
        tape.render(&mut audio);
    }
    assert!(level_of(&tape.left[30 * FRAME..], 1000.0) > 0.15);
    assert!(feed.waiting() < 16_000 / 5);
    assert!(audio.is_playing(source));
    // the last words are heard to their end
    drop(feed);
    tape.run(&mut audio, 60, |_, _| ());
    assert!(!audio.is_playing(source));
    assert!(rms(&tape.left[tape.len() - FRAME..]) < 1e-3);

    let (source, feed) = audio.add_live(live, SourceSetup::at(DVec3::Z * 5000.0, 50.0));
    tape.run(&mut audio, 5, |_, _| ());
    assert!(audio.is_playing(source), "far away is silent, not over");
    audio.remove(source);
    tape.run(&mut audio, 5, |_, _| ());
    assert!(feed.is_closed());
    tape.check();
}

#[test]
fn who_speaks_by_radio_is_known_as_long_as_they_do() {
    let mut audio = world(Files::default());
    let setup = |bus: Bus, speaker: Speaker| SourceSetup {
        range: -1.0,
        bus: Some(bus),
        speaker: Some(speaker),
        ..SourceSetup::default()
    };
    assert!(!audio.is_radio_spoken());
    // neither a neighbour nor the broadcast receiver is the radiotelephone
    let _near = audio.add_live(LiveSetup::default(), setup(Bus::Voice, Speaker::RadioPhone));
    let _music = audio.add_live(LiveSetup::default(), setup(Bus::Radio, Speaker::Wooden));
    assert!(!audio.is_radio_spoken());
    let (one, _feed) = audio.add_live(LiveSetup::default(), setup(Bus::Radio, Speaker::RadioPhone));
    let (_two, feed) = audio.add_live(LiveSetup::default(), setup(Bus::Radio, Speaker::RadioPhone));
    assert!(audio.is_radio_spoken());
    audio.remove(one);
    assert!(audio.is_radio_spoken(), "the other one goes on");
    drop(feed);
    Tape::default().run(&mut audio, 60, |_, _| ());
    assert!(!audio.is_radio_spoken());
}

#[test]
fn long_sounds_are_streamed() {
    let mut options = options();
    options.bank.long = 0.5;
    let files = Files::default()
        .with("music", &tone(480, 3.0))
        .with("begin", &tone(960, 0.1));
    let mut audio = Audio::new(files, options);
    let def = no_spread(define("{ soundbegin: begin soundmain: music range: -1 }"));
    let source = audio.add(&def, SourceSetup::default());
    ready(&mut audio);
    let (sounds, bytes) = audio.bank().memory();
    assert!(sounds == 2 && bytes > 0);
    let mut tape = Tape::default();
    tape.run(&mut audio, 500, |audio, _| audio.play(source, Play::LOOPING));
    let full = 0.5 * FRAC_1_SQRT_2;
    for second in [20, 200, 400, 480] {
        let level = level_of(&tape.left[second * FRAME..(second + 20) * FRAME], 480.0);
        assert!((level - full).abs() < 0.01, "{second}: {level}");
    }
    assert!(steepest(&tape.left) < 0.05, "{}", steepest(&tape.left));
}

#[test]
fn an_engine_in_a_tunnel_echoes() {
    let render = |space: Space| {
        let mut audio = world(Files::default().with("shot", &tone(500, 0.05)));
        audio.set_echo(space.echo());
        let source = audio.add(
            &define("{ soundmain: shot }"),
            SourceSetup::at(DVec3::Z * 3.0, 100.0),
        );
        ready(&mut audio);
        audio.play(source, Play::ONCE);
        let mut tape = Tape::default();
        tape.run(&mut audio, 100, |_, _| ());
        tape.check();
        rms(&tape.left[20 * FRAME..60 * FRAME])
    };
    assert_eq!(render(Space::Open), 0.0);
    assert!(render(Space::Tunnel) > 0.003, "{}", render(Space::Tunnel));
}

#[test]
fn a_horn_points_forward() {
    let mut audio = world(Files::default().with("horn", &tone(480, 0.5)));
    let setup = SourceSetup {
        cone: Some(Cone {
            direction: Vec3::Z,
            inner: 90.0,
            outer: 200.0,
            outer_gain: 0.25,
        }),
        ..SourceSetup::on(ENGINE, "", Placement::General, 500.0)
    };
    // the vehicle is turned round, so the horn points at -z
    let pose = Pose {
        position: DVec3::ZERO,
        rotation: DQuat::from_rotation_y(std::f64::consts::PI),
    };
    audio.set_carrier(ENGINE, pose, ProofingTable::default());
    let horn = audio.add(&no_spread(define("horn")), setup);
    ready(&mut audio);
    let mut heard = [-10.0, 10.0].map(|z| {
        audio.set_listener(listener(DVec3::new(0.0, 0.0, z)));
        let mut tape = Tape::default();
        tape.run(&mut audio, 40, |audio, _| audio.play(horn, Play::LOOPING));
        let [left, right] = [&tape.left, &tape.right].map(|c| peak(&c[20 * FRAME..]));
        left.hypot(right)
    });
    heard[1] /= 0.25;
    assert!(
        (heard[0] - 0.5).abs() < 0.01 && (heard[1] - 0.5).abs() < 0.02,
        "{heard:?}"
    );
}

#[test]
fn the_radio_of_a_cab() {
    let mut audio = world(Files::default().with("message", &tone(600, 0.3)));
    audio.set_carrier(ENGINE, Pose::IDENTITY, ProofingTable::default());
    audio.set_listener(aboard(ENGINE, ListenerPlace::FrontCab));
    let def = no_spread(define("message"));
    let near = SourceSetup::at(DVec3::Z * 3000.0, HANDHELD_RADIO_RANGE);
    let near = audio.add(&def, near);
    let far = SourceSetup::at(DVec3::Z * 4000.0, HANDHELD_RADIO_RANGE);
    let far = audio.add(&def, far);
    ready(&mut audio);
    let mut radio = CabRadio::new(ENGINE, DVec3::new(0.0, 1.0, 0.5));
    let mut state = RadioState {
        channel: Some(3),
        volume: 0.5,
    };
    assert!(!radio.receive(&mut audio, far, 5, &state));
    assert!(radio.receive(&mut audio, near, 5, &state));
    let mut tape = Tape::default();
    tape.run(&mut audio, 10, |audio, _| {
        assert!(!radio.update(audio, &state), "another channel");
    });
    assert_eq!(peak(&tape.left), 0.0);
    // tuned in, one hears the rest
    state.channel = Some(5);
    tape.run(&mut audio, 10, |audio, _| assert!(radio.update(audio, &state)));
    let level = peak(&tape.left[15 * FRAME..]);
    let expected = 0.5 * 0.5 * FRAC_1_SQRT_2 * attenuation(1.25_f32.sqrt(), 15.0 / 16.0);
    assert!((level - expected).abs() < 0.01, "{level} {expected}");
    tape.run(&mut audio, 20, |_, _| ());
    assert!(!radio.update(&mut audio, &state));
    assert_eq!(audio.counts(), (2, 0));

    let mut feed = radio.receive_live(&mut audio, LiveSetup::default(), 5, &state);
    let from = tape.len() + 10 * FRAME;
    tape.run(&mut audio, 20, |audio, frame| {
        let samples: Vec<f32> = (frame * FRAME..(frame + 1) * FRAME)
            .map(|i| (i as f32 * std::f32::consts::TAU / 40.0).sin() * 0.3)
            .collect();
        feed.push(&samples);
        assert!(radio.update(audio, &state));
    });
    assert!(peak(&tape.left[from..]) > 0.05);
    radio.clear(&mut audio);
    assert_eq!(audio.counts(), (2, 0));
    assert!(!radio.update(&mut audio, &state));
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig {
        failure_persistence: None,
        ..proptest::prelude::ProptestConfig::with_cases(200)
    })]

    /// Whatever the simulation does in whatever order, the sound stays within bounds, every count is given back, and
    /// once all is stopped nothing is left.
    #[test]
    fn any_order_of_calls_ends_in_silence(
        steps in proptest::collection::vec((0_usize..12, 0_usize..4, -0.5_f32..1.5), 1..150)
    ) {
        let files = Files::default()
            .with("a", &tone(300, 0.05))
            .with("b", &tone(600, 0.02))
            .with("c", &tone(1200, 0.03));
        let mut audio = world(files);
        audio.set_carrier(ENGINE, Pose::IDENTITY, ProofingTable::default());
        let setup = SourceSetup::on(ENGINE, "", Placement::Engine, 50.0);
        let sources = [
            "a",
            "{ soundbegin: b soundmain: a soundend: c inside: { soundbegin: c soundmain: b soundend: a } }",
            "{ soundbegin: c sound0: a sound40: b pitch40: 1.5 sound80: c crossfade: 60 soundend: b }",
            "{ sound0: a sound50: b crossfade: 30 inside: { sound0: c sound50: a soundend: b } }",
        ]
        .map(|text| audio.add(&define(text), setup.clone()));
        audio.bank().wait();
        let mut tape = Tape::default();
        for (step, source, value) in steps {
            let id = sources[source];
            match step {
                0 | 1 => audio.play(id, Play::LOOPING),
                2 => audio.play(id, Play::ONCE),
                3 => audio.play(id, Play::EXCLUSIVE),
                4 => audio.stop(id, value > 0.5),
                5 => audio.set_pitch(id, value),
                6 => audio.set_gain(id, value),
                7 => audio.set_listener(aboard(ENGINE, ListenerPlace::ALL[source])),
                8 => audio.set_listener(listener(DVec3::Z * f64::from(value) * 300.0)),
                9 => audio.update(0.0),
                _ => tape.run(&mut audio, source + 1, |_, _| ()),
            }
        }
        for source in sources {
            audio.stop(source, false);
        }
        tape.run(&mut audio, 80, |_, _| ());
        tape.check();
        proptest::prop_assert_eq!(audio.counts(), (4, 0));
        proptest::prop_assert!(sources.iter().all(|s| !audio.is_playing(*s)));
        proptest::prop_assert_eq!(*tape.left.last().unwrap(), 0.0);
        // and it plays again as if nothing had happened
        audio.set_listener(aboard(ENGINE, ListenerPlace::EngineCompartment));
        for source in sources {
            audio.set_pitch(source, 0.5);
            audio.play(source, Play::LOOPING);
        }
        tape.run(&mut audio, 2, |_, _| ());
        proptest::prop_assert!(sources.iter().all(|s| audio.is_playing(*s)));
    }
}
