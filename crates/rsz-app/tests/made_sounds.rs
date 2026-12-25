// SPDX-License-Identifier: MPL-2.0
//! How loud the sounds of the game itself are, beside each other and beside recordings: they go into a buffer, no device is opened. Each has to be
//! heard when its cause is there, and not without it.
//!
//! Beside recordings of an installation: `cargo test -p rsz-app --test made_sounds -- --ignored --nocapture`, with `RSZ_MASZYNA_DIR`.

use std::path::PathBuf;

use rsz_app::camera::{Shot, View};
use rsz_app::content::files::mount;
use rsz_app::content::footing::Floor;
use rsz_app::sound::Sound;
use rsz_app::ui::UiSound;
use rsz_app::world::scene::Scene;
use rsz_audio::{Play, SoundDef, SourceSetup};
use rsz_core::VehicleId;
use rsz_core::glam::{DQuat, DVec3, Vec2};
use rsz_vfs::Vfs;
use rsz_walk::WalkEvent;

/// Pictures a second, and the samples of both ears in one.
const PICTURES: usize = 60;
const FRAME: usize = 2 * 48_000 / PICTURES;

/// The loudest sample and the mean strength of the loudest quarter of a second.
#[derive(Clone, Copy, Debug)]
struct Level {
    peak: f32,
    rms: f32,
}

fn shot(inside: bool) -> Shot {
    Shot {
        position: DVec3::ZERO,
        rotation: DQuat::IDENTITY,
        inside: inside.then_some(VehicleId(0)),
        view: View::Eyes,
        follows: None,
    }
}

/// Two seconds of the sound of a scene, after the first half of a second.
fn hear(sound: &mut Sound, scene: &Scene, inside: bool) -> Level {
    let dt = 1.0 / PICTURES as f64;
    let mut heard = Vec::new();
    for picture in 0..PICTURES * 5 / 2 {
        sound.update(scene, &shot(inside), None, None, dt, dt);
        let mut frames = [0.0; FRAME];
        sound.audio.render(&mut frames);
        if picture >= PICTURES / 2 {
            heard.extend(frames);
        }
    }
    level(&heard)
}

/// A sound which was just begun.
fn once(sound: &mut Sound) -> Level {
    let mut heard = Vec::new();
    for _ in 0..PICTURES {
        sound.audio.update(1.0 / PICTURES as f64);
        let mut frames = [0.0; FRAME];
        sound.audio.render(&mut frames);
        heard.extend(frames);
    }
    level(&heard)
}

fn level(heard: &[f32]) -> Level {
    let strength = |part: &[f32]| (part.iter().map(|one| one * one).sum::<f32>() / part.len() as f32).sqrt();
    Level {
        peak: heard.iter().fold(0.0, |most, one| most.max(one.abs())),
        rms: heard
            .chunks(FRAME * PICTURES / 4)
            .map(strength)
            .fold(0.0, f32::max),
    }
}

fn weather(wind: f32, rain: f32) -> Scene {
    let mut scene = Scene::default();
    (scene.weather.wind, scene.weather.rain) = (Vec2::new(wind, 0.0), rain);
    // which recording of the rain is played goes by the clouds
    scene.weather.overcast = if rain > 0.0 { 1.0 + rain } else { 0.0 };
    scene
}

fn sound(files: Option<Vfs>) -> Sound {
    let mut sound = Sound::new(files);
    sound.audio.bank().wait();
    sound
}

/// Every sound the game makes by itself, with its cause.
fn table(files: Option<&Vfs>) -> Vec<(String, Level)> {
    let mut all = Vec::new();
    for (name, wind, rain, inside) in [
        ("nothing, outside", 0.0, 0.0, false),
        ("nothing, inside", 0.0, 0.0, true),
        ("a breeze of 4 m/s, outside", 4.0, 0.0, false),
        ("wind of 8 m/s, outside", 8.0, 0.0, false),
        ("wind of 18 m/s, outside", 18.0, 0.0, false),
        ("wind of 18 m/s, inside", 18.0, 0.0, true),
        ("drizzle of 0.1, outside", 0.0, 0.1, false),
        ("the strongest rain, outside", 0.0, 1.0, false),
        ("the strongest rain, inside", 0.0, 1.0, true),
    ] {
        let mut own = sound(files.cloned());
        all.push((name.to_owned(), hear(&mut own, &weather(wind, rain), inside)));
    }
    for floor in [
        Floor::Earth,
        Floor::Grass,
        Floor::Gravel,
        Floor::Stone,
        Floor::Wood,
        Floor::Metal,
    ] {
        let mut own = sound(files.cloned());
        own.of_walk(&WalkEvent::Landed { speed: 4.0 }, Some(floor));
        all.push((format!("a jump onto {floor:?}"), once(&mut own)));
    }
    let mut own = sound(files.cloned());
    own.of_ui(&[UiSound::Press]);
    all.push(("a button of the interface".to_owned(), once(&mut own)));
    let mut own = sound(files.cloned());
    own.of_picture();
    all.push(("a picture taken".to_owned(), once(&mut own)));
    all
}

fn print(all: &[(String, Level)]) {
    for (name, level) in all {
        println!("{name:<60} peak {:.3}  rms {:.4}", level.peak, level.rms);
    }
}

#[test]
fn the_own_sounds_are_heard_with_their_cause_and_not_without_it() {
    let all = table(None);
    print(&all);
    let of = |name: &str| {
        all.iter()
            .find(|(own, _)| own.starts_with(name))
            .expect("it is there")
            .1
    };
    for silent in ["nothing, outside", "nothing, inside", "a breeze"] {
        assert_eq!(of(silent).peak, 0.0, "{silent}");
    }
    for (name, level) in &all[3..] {
        assert!(level.peak > 0.005, "{name}: {level:?}");
        assert!(level.peak < 0.9, "{name} is too loud: {level:?}");
    }
    let outside = of("the strongest rain, outside").rms;
    assert!(of("drizzle").rms < 0.5 * outside);
    assert!(
        of("the strongest rain, inside").rms < 0.75 * outside,
        "a roof keeps the rain out"
    );
    assert!(of("wind of 18 m/s, inside").rms < 0.3 * of("wind of 18 m/s, outside").rms);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn beside_the_recordings_of_an_installation() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let files = mount(&game, None, None, false).expect("the files");
    print(&table(Some(&files)));
    println!("recordings, heard from 3 m:");
    let names = std::env::var("RSZ_SOUNDS").unwrap_or_else(|_| {
        "07]runningnoise.ogg,07]motor.ogg,07]przetw-mid.ogg,07]hiss.ogg,07]stycznik.ogg,07]syrena1-mid.ogg,09]compressor.ogg".into()
    });
    for name in names.split(',') {
        let mut own = sound(Some(files.clone()));
        let source = own.audio.add(
            &SoundDef::single(name),
            SourceSetup::at(DVec3::new(0.0, 0.0, 3.0), 100.0),
        );
        own.audio.bank().wait();
        own.audio.play(source, Play::LOOPING);
        println!("{name:<60} {:?}", once(&mut own));
    }
}
