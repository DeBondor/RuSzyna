// SPDX-License-Identifier: MPL-2.0
//! Somebody walks, runs and jumps, and is heard: the real person on a flat ground, the real mixer into a buffer. `RSZ_APP_SOUNDS` names
//! a folder which gets each walk as a `.wav`, to be listened to.

use std::path::Path;
use std::sync::Arc;

use rsz_app::camera::{Shot, View};
use rsz_app::content::footing::Floor;
use rsz_app::sound::Sound;
use rsz_app::world::scene::Scene;
use rsz_app::world::walking::{Controls, Walking};
use rsz_core::glam::DVec3;
use rsz_walk::WalkEvent;
use rsz_walk::ground::GroundChunk;
use rsz_walk::mesh::Surface;

const PICTURE: f64 = 1.0 / 60.0;
/// The samples of both ears in a picture.
const FRAME: usize = 1600;

struct Walk {
    walking: Walking,
    scene: Scene,
    sound: Sound,
    floor: Floor,
    heard: Vec<f32>,
    /// The seconds at which the feet came down, by the pose alone.
    contacts: Vec<f64>,
    landings: Vec<f64>,
}

impl Walk {
    fn on(floor: Floor, wetness: f32, snow: f32) -> Self {
        let side = 200.0_f32;
        let points = [
            [-side, 0.0, -side],
            [side, 0.0, -side],
            [side, 0.0, side],
            [-side, 0.0, side],
        ];
        let ground = GroundChunk::from_indexed(DVec3::ZERO, &points, &[0, 2, 1, 0, 3, 2], Surface::Floor);
        let mut walking = Walking::new(DVec3::Y * 0.01, 0.0);
        walking.add_ground(0, Arc::new(ground));
        let mut scene = Scene::default();
        (scene.weather.wetness, scene.weather.snow_depth) = (wetness, snow);
        let mut sound = Sound::new(None);
        sound.audio.bank().wait();
        let mut walk = Self {
            walking,
            scene,
            sound,
            floor,
            heard: Vec::new(),
            contacts: Vec::new(),
            landings: Vec::new(),
        };
        walk.go(1.0, Controls::default());
        walk.heard.clear();
        walk.contacts.clear();
        walk
    }

    fn seconds(&self) -> f64 {
        self.heard.len() as f64 / 96_000.0
    }

    fn go(&mut self, seconds: f64, controls: Controls) {
        self.walking.set_controls(controls);
        for _ in 0..(seconds / PICTURE).round() as u32 {
            for _ in 0..2 {
                self.walking.step(PICTURE / 2.0, &self.scene);
            }
            let before = self.scene.player.map(|player| player.avatar);
            let player = self.walking.show(PICTURE).expect("the player");
            for event in self.walking.take_events() {
                if let WalkEvent::Landed { speed } = event {
                    assert!((1.0..6.0).contains(&speed), "{speed}");
                    self.landings.push(self.seconds());
                }
                self.sound.of_walk(&event, Some(self.floor));
            }
            let now = player.avatar;
            if let Some(before) = before
                && now.walk > 0.9
                && now.run < 0.1
                && now.air < 0.1
                && (before.phase * 2.0).floor() != (now.phase * 2.0).floor()
            {
                self.contacts.push(self.seconds());
            }
            self.scene.player = Some(player);
            let shot = Shot {
                position: player.eyes.position,
                rotation: player.eyes.rotation,
                inside: None,
                view: View::Eyes,
                follows: None,
            };
            self.sound
                .update(&self.scene, &shot, Some(self.floor), None, PICTURE, PICTURE);
            let mut frames = [0.0; FRAME];
            self.sound.audio.render(&mut frames);
            self.heard.extend(frames);
        }
    }

    /// The strength of so many seconds from a moment on.
    fn strength(&self, from: f64, length: f64) -> f32 {
        let at = |time: f64| ((time.max(0.0) * 48_000.0) as usize * 2).min(self.heard.len());
        let part = &self.heard[at(from)..at(from + length)];
        (part.iter().map(|one| one * one).sum::<f32>() / part.len().max(1) as f32).sqrt()
    }

    fn peak(&self) -> f32 {
        self.heard.iter().fold(0.0, |most, one| most.max(one.abs()))
    }

    fn keep(&self, name: &str) {
        if let Some(folder) = std::env::var_os("RSZ_APP_SOUNDS") {
            let samples: Vec<i16> = self
                .heard
                .iter()
                .map(|one| (one.clamp(-1.0, 1.0) * 32_767.0) as i16)
                .collect();
            let path = Path::new(&folder).join(format!("{name}.wav"));
            std::fs::write(&path, rsz_audio::encode_wav(&samples, 2, 48_000)).expect("the file");
        }
    }
}

const AHEAD: Controls = Controls {
    forward: 1.0,
    right: 0.0,
    run: false,
    jump: false,
    crouch: false,
    turned: rsz_core::glam::DVec2::ZERO,
    uses: 0,
    torch: false,
};

fn floors() -> [(&'static str, Floor, f32, f32); 8] {
    [
        ("earth", Floor::Earth, 0.0, 0.0),
        ("grass", Floor::Grass, 0.0, 0.0),
        ("gravel", Floor::Gravel, 0.0, 0.0),
        ("stone", Floor::Stone, 0.0, 0.0),
        ("stone_wet", Floor::Stone, 1.0, 0.0),
        ("snow", Floor::Stone, 0.0, 0.1),
        ("wood", Floor::Wood, 0.0, 0.0),
        ("metal", Floor::Metal, 0.0, 0.0),
    ]
}

#[test]
fn every_step_is_heard_as_the_foot_comes_down() {
    for (name, floor, wetness, snow) in floors() {
        let mut walk = Walk::on(floor, wetness, snow);
        walk.go(10.0, AHEAD);
        walk.keep(&format!("walk_{name}"));
        let count = walk.contacts.len();
        assert!((14..24).contains(&count), "{name}: {count} steps in 10 s");
        assert!((0.02..0.6).contains(&walk.peak()), "{name}: {}", walk.peak());
        // the mixer answers within two hundredths of a second, and the foot is louder than what was left of the last step
        let clear = walk.contacts[1..count - 1]
            .iter()
            .filter(|time| walk.strength(**time, 0.09) > 1.3 * walk.strength(**time - 0.06, 0.055))
            .count();
        println!(
            "{name:<10} {count} steps, {clear} clear, peak {:.3}, strength {:.4}",
            walk.peak(),
            walk.strength(1.0, 9.0)
        );
        assert!(
            clear * 10 >= (count - 2) * 9,
            "{name}: only {clear} of {count} begin with the foot"
        );
    }
}

#[test]
fn who_runs_is_louder_and_who_sneaks_is_quieter() {
    let strength = |name: &str, controls: Controls| {
        let mut walk = Walk::on(Floor::Gravel, 0.0, 0.0);
        walk.go(10.0, controls);
        walk.keep(name);
        walk.strength(2.0, 8.0)
    };
    let walked = strength("walk_gravel_again", AHEAD);
    let ran = strength("run_gravel", Controls { run: true, ..AHEAD });
    let sneaked = strength(
        "sneak_gravel",
        Controls {
            crouch: true,
            ..AHEAD
        },
    );
    println!("walking {walked:.4}, running {ran:.4}, sneaking {sneaked:.4}");
    assert!(
        ran > 1.4 * walked && sneaked < 0.6 * walked,
        "{ran} {walked} {sneaked}"
    );
    let mut run = Walk::on(Floor::Stone, 0.0, 0.0);
    run.go(10.0, Controls { run: true, ..AHEAD });
    run.keep("run_stone");
    assert!(run.peak() < 0.8, "{}", run.peak());
}

#[test]
fn a_jump_is_heard_as_it_begins_and_louder_as_it_ends() {
    for (name, floor) in [
        ("gravel", Floor::Gravel),
        ("stone", Floor::Stone),
        ("wood", Floor::Wood),
    ] {
        let mut walk = Walk::on(floor, 0.0, 0.0);
        for _ in 0..3 {
            walk.go(
                0.1,
                Controls {
                    jump: true,
                    ..Controls::default()
                },
            );
            walk.go(2.4, Controls::default());
        }
        walk.keep(&format!("jump_{name}"));
        assert_eq!(walk.landings.len(), 3, "{name}");
        for landing in &walk.landings {
            let (off, down) = (walk.strength(landing - 0.52, 0.3), walk.strength(*landing, 0.15));
            println!("{name}: off {off:.4}, down {down:.4}");
            assert!(off > 0.0004 && down > 1.5 * off, "{name}: {off} {down}");
        }
    }
}
