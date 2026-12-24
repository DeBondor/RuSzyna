// SPDX-License-Identifier: MPL-2.0
//! Animals, birds and insects as `rsz-wildlife` gives them: src/animals.rs.

mod common;

use common::*;
use glam::{DVec3, Vec3};
use rsz_render::animals::Animals;
use rsz_render::frame::Instance;
use rsz_render::material::{Features, MaterialDesc};
use rsz_render::mesh::ColouredVertex;
use rsz_render::*;
use rsz_wildlife::{Clip, Instance as Animal, Kind, Species, Stance};

fn animal(kind: Kind, position: DVec3, stance: Stance, scale: f32) -> Animal {
    Animal {
        kind,
        position,
        yaw: 1.2,
        pitch: 0.0,
        roll: 0.0,
        scale,
        stance,
    }
}

fn clip(clip: Clip, seconds: f32) -> Stance {
    Stance::Clip {
        clip,
        variant: 0,
        seconds,
    }
}

/// Draws until their figures are there.
fn shoot(stage: &mut Stage, animals: &mut Animals, all: &[Animal], camera: Camera) -> Picture {
    let ground = stage.colour([150, 150, 150, 255]);
    let ground = stage.model("ground", floor(200.0), ground);
    for _ in 0..600 {
        let mut instances = vec![thing(1, ground, at(0.0, 0.0, 0.0))];
        let time = stage.time + 1.0 / 60.0;
        animals.show(&mut stage.renderer.resources, time, all, &mut instances);
        let there = instances.len() == all.len() + 1;
        stage.draw(&Frame {
            camera,
            sky: noon(),
            instances: &instances,
            cut: true,
            ..Frame::default()
        });
        if there && !stage.renderer.resources.holdings().busy {
            stage.time -= 1.0 / 60.0;
            stage.draw(&Frame {
                camera,
                sky: noon(),
                instances: &instances,
                ..Frame::default()
            });
            return stage.read();
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the figures never came");
}

fn covered(picture: &Picture, without: &Picture) -> usize {
    picture.changed(without, 12)
}

#[test]
fn deer_birds_and_butterflies_are_seen_in_their_moments() {
    let Some(mut stage) = Stage::new((480, 270), plain_settings()) else {
        return;
    };
    let mut animals = Animals::new(1 << 50);
    let camera = Camera {
        fov: 0.7,
        ..Camera::looking_at(DVec3::new(0.0, 1.6, 0.0), DVec3::new(0.0, 1.0, 8.0))
    };
    let herd = |seconds: f32| {
        [
            animal(
                Kind::Deer,
                DVec3::new(1.6, 0.0, 8.0),
                clip(Clip::DeerFlight, seconds),
                1.0,
            ),
            animal(
                Kind::Deer,
                DVec3::new(-1.2, 0.0, 8.5),
                clip(Clip::DeerGrazing, seconds),
                1.0,
            ),
            animal(
                Kind::Boar,
                DVec3::new(-2.6, 0.0, 7.5),
                clip(Clip::BoarGallop, seconds),
                1.0,
            ),
            animal(
                Kind::Raven,
                DVec3::new(0.3, 2.6, 5.0),
                clip(Clip::RavenBeating, seconds),
                1.0,
            ),
            animal(
                Kind::Sparrow,
                DVec3::new(-0.5, 2.0, 3.0),
                clip(Clip::SparrowBeating, seconds),
                1.0,
            ),
            animal(
                Kind::Butterfly(Species::Peacock),
                DVec3::new(0.25, 1.35, 1.6),
                Stance::Wings(0.6),
                0.035,
            ),
        ]
    };
    let none = shoot(&mut stage, &mut animals, &[], camera);
    let first = shoot(&mut stage, &mut animals, &herd(1.0), camera);
    let later = shoot(&mut stage, &mut animals, &herd(1.4), camera);
    first.save("animals");
    later.save("animals later");
    assert!(covered(&first, &none) > 2500, "{}", covered(&first, &none));
    assert!(
        first.changed(&later, 12) > 400,
        "they move: {}",
        first.changed(&later, 12)
    );
    // each on its own is there, and the figure is where the animal is
    for one in herd(1.0) {
        let picture = shoot(&mut stage, &mut animals, &[one], camera);
        assert!(
            covered(&picture, &none) > 25,
            "{:?}: {}",
            one.kind,
            covered(&picture, &none)
        );
    }
    // whatever the time of the frame, the moment is that of the animal
    stage.time += 1000.123;
    let again = shoot(&mut stage, &mut animals, &herd(1.0), camera);
    let differs = first.changed(&again, 40);
    assert!(differs < 120, "{differs} pixels differ at another time");
}

#[test]
fn colours_at_the_corners_run_into_each_other() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let material = stage.renderer.resources.material(MaterialDesc {
        features: Features::MATTE | Features::COLOURED | Features::CORNER_COLOURS,
        ..MaterialDesc::default()
    });
    let corner = |x: f32, y: f32, colour: Vec3| ColouredVertex {
        position: Vec3::new(-x, y, 0.0) * 1.9,
        normal: Vec3::NEG_Z,
        colour,
    };
    let (red, blue) = (Vec3::new(0.8, 0.02, 0.02), Vec3::new(0.02, 0.02, 0.8));
    let mut model = PreparedModel::default();
    model.add_coloured(
        &[
            corner(-1.0, -1.0, red),
            corner(1.0, -1.0, blue),
            corner(1.0, 1.0, blue),
            corner(-1.0, 1.0, red),
        ],
        &[0, 1, 2, 0, 2, 3],
        material,
    );
    let model = stage.supply("two colours", model);
    let instances: [Instance; 1] = [thing(1, model, at(0.0, 0.0, 5.0))];
    let picture = stage.shoot(&Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    });
    picture.save("colours at corners");
    assert!(is_red(picture.pixel(4, 32)), "{:?}", picture.pixel(4, 32));
    assert!(is_blue(picture.pixel(60, 32)), "{:?}", picture.pixel(60, 32));
    let [r, g, b] = picture.middle();
    assert!(r > 2 * g && b > 2 * g, "between them both: {r} {g} {b}");
}
