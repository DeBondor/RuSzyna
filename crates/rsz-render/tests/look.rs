// SPDX-License-Identifier: MPL-2.0
//! The moon, the beams of headlights by their picture, and the light of the sun where no map tells where it comes in.

mod common;

use common::*;
use glam::{DVec3, Vec2, Vec3};
use rsz_render::frame::{Lamp, LampShape};
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::sky::{Moment, Sky};
use rsz_render::*;

const SIDE: u32 = 128;

/// The moon in the middle of the picture, 20 pixels wide, on an evening of January 2024.
fn moon(stage: &mut Stage, day: i32) -> (Picture, Vec3) {
    let sky = Sky {
        moment: Moment {
            year: 2024,
            month: 1,
            day,
            hours: 20.0,
        },
        ..Sky::default()
    };
    let bodies = sky.bodies();
    let moon = bodies.moon.direction;
    assert!(moon.y > 0.3, "it is up: {moon}");
    let camera = Camera {
        fov: 0.06,
        ..Camera::looking_at(DVec3::ZERO, moon.as_dvec3())
    };
    // where the sun is as seen in the picture
    let sun = camera.rotation.inverse().as_quat() * bodies.sun.direction;
    let picture = stage.shoot(&Frame {
        camera,
        sky,
        ..Frame::default()
    });
    picture.save(&format!("moon {day}"));
    (picture, sun)
}

#[test]
fn the_half_moon_is_bright_on_the_side_of_the_sun() {
    let Some(mut stage) = Stage::new((SIDE, SIDE), plain_settings()) else {
        return;
    };
    let middle = SIDE as f32 * 0.5;
    let at = |picture: &Picture, way: Vec2, far: f32| {
        // the picture has its first row at the top
        let spot = Vec2::new(middle + way.x * far, middle - way.y * far);
        let (x, y) = (spot.x as usize, spot.y as usize);
        picture.average(x - 1..x + 2, y - 1..y + 2)
    };
    let (half, sun) = moon(&mut stage, 18);
    let way = Vec2::new(sun.x, sun.y).normalize();
    let (lit, dark, beside) = (at(&half, way, 6.0), at(&half, -way, 6.0), at(&half, way, 40.0));
    assert!(lit > dark + 40.0 && lit > beside + 40.0, "{lit} {dark} {beside}");
    assert!(
        dark > beside - 8.0,
        "the air before its dark part shines: {dark} {beside}"
    );
    // the full one on both
    let (full, _) = moon(&mut stage, 25);
    let (one, other) = (at(&full, way, 6.0), at(&full, -way, 6.0));
    assert!(one.min(other) > beside + 60.0, "{one} {other}");
    // it has a face
    let across: Vec<f32> = (-5..=5).map(|far| at(&full, way, far as f32)).collect();
    let (least, most) = across
        .iter()
        .fold((f32::INFINITY, 0.0_f32), |(low, high), value| {
            (low.min(*value), high.max(*value))
        });
    assert!(most - least > 2.0, "{across:?}");
}

#[test]
fn the_headlights_shine_where_their_picture_says() {
    let Some(mut stage) = Stage::new((160, 90), plain_settings()) else {
        return;
    };
    let wall = stage.plate(Vec2::new(60.0, 30.0), [200, 200, 200, 255]);
    let things = [thing(1, wall, at(0.0, 0.0, 60.0))];
    let mut shoot = |name: &str, lit: [bool; 3]| {
        let lamp = Lamp {
            colour: Vec3::splat(40.0),
            range: 300.0,
            shape: LampShape::Headlights {
                direction: Vec3::Z,
                outer: 0.2,
                back: 75.0,
                up: 0.0,
                lit,
            },
            ..Lamp::default()
        };
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: night(),
            instances: &things,
            lamps: &[lamp],
            ..Frame::default()
        });
        picture.save(&format!("headlights {name}"));
        picture
    };
    let none = shoot("none", [false; 3]);
    let all = shoot("all", [true; 3]);
    let upper = shoot("upper", [false, true, false]);
    let sides = shoot("sides", [true, false, true]);
    let middle = |picture: &Picture| picture.average(60..100, 25..65) - none.average(60..100, 25..65);
    assert!(
        middle(&all) > middle(&upper) + 1.0 && middle(&all) > middle(&sides) + 1.0,
        "{} {} {}",
        middle(&all),
        middle(&upper),
        middle(&sides)
    );
    assert!(middle(&upper) > 3.0 && middle(&sides) > 3.0);
    let edge = all.average(0..6, 0..90) - none.average(0..6, 0..90);
    assert!(edge < 2.0, "the beam is narrow: {edge}");
}

/// Without the maps of its shadows nobody knows where the sun comes into a cab, so it doesn't.
#[test]
fn the_sun_stays_out_of_a_cab_without_shadows() {
    let settings = |cascades| Settings {
        shadow_cascades: cascades,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((64, 64), settings(0)) else {
        return;
    };
    let plain = stage.colour([60, 60, 60, 255]);
    let resources = &mut stage.renderer.resources;
    let desc = MaterialDesc::of_texture(resources.texture("[60, 60, 60, 255]", Role::Diffuse));
    let sunless = resources.material(MaterialDesc {
        features: desc.features | Features::SUNLESS,
        ..desc
    });
    let (plain, sunless) = (
        stage.model("plain", floor(20.0), plain),
        stage.model("sunless", floor(20.0), sunless),
    );
    let mut brightness = |model| {
        stage
            .shoot(&Frame {
                camera: Camera::looking_at(DVec3::new(0.0, 8.0, -0.1), DVec3::ZERO),
                sky: noon(),
                instances: &[thing(1, model, at(0.0, 0.0, 0.0))],
                ..Frame::default()
            })
            .average(16..48, 16..48)
    };
    let (open, cab) = (brightness(plain), brightness(sunless));
    assert!(cab < 0.8 * open, "{cab} {open}");
}
