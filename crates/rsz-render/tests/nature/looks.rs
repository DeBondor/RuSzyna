// SPDX-License-Identifier: MPL-2.0
//! Pictures to look at and times to compare. With `RSZ_RENDER_PICTURES` set to a folder:
//! `cargo test --release -p rsz-render --test nature -- --ignored --nocapture --test-threads 1`.

use glam::{DMat4, DVec2, DVec3, Vec2, Vec3};
use rsz_render::frame::{Fog, Instance, Weather};
use rsz_render::nature::*;
use rsz_render::sky::{Moment, Sky};
use rsz_render::*;

use crate::common::*;
use crate::scenes::{self, Making};

/// The land with a track, trees and a coach in the grass.
struct Land {
    tiles: Vec<GroundTile>,
    kinds: Vec<GrassKind>,
    instances: Vec<Instance>,
}

fn land(stage: &mut Stage, reach: i32) -> Land {
    let layers = scenes::materials(stage);
    let making = Making {
        cells: 125,
        grass: true,
        layers,
    };
    let rails = scenes::rails(stage);
    let sway = Sway {
        height: 9.0,
        ..Sway::default()
    };
    let tree = scenes::tree(stage, Some(sway));
    let mut instances = vec![
        thing(1, rails, at(0.0, 0.0, 0.0)),
        thing(2, rails, at(0.0, 0.0, 200.0)),
    ];
    for number in 0..60 {
        let turn = f64::from(number) * 2.399;
        let place = DVec2::new(
            22.0 + f64::from(number % 13) * 9.0 + turn.sin() * 4.0,
            f64::from(number) * 7.0 - 60.0,
        );
        let ground = DVec3::new(place.x, scenes::height(place), place.y);
        let size = 0.8 + 0.4 * (turn * 3.0).sin().abs();
        instances.push(Instance::new(
            10 + number as u64,
            tree,
            DMat4::from_translation(ground)
                * DMat4::from_rotation_y(turn)
                * DMat4::from_scale(DVec3::splat(size)),
        ));
    }
    Land {
        tiles: scenes::land(reach, &making),
        kinds: scenes::kinds(),
        instances,
    }
}

fn eye(place: DVec3, target: DVec3) -> Camera {
    let ground = scenes::height(DVec2::new(place.x, place.z));
    let there = scenes::height(DVec2::new(target.x, target.z));
    Camera {
        fov: 55_f32.to_radians(),
        ..Camera::looking_at(place + DVec3::Y * ground, target + DVec3::Y * there)
    }
}

fn evening(day: i32, month: i32, hours: f64) -> Sky {
    Sky {
        moment: Moment {
            year: 2024,
            month,
            day,
            hours,
        },
        ..Sky::default()
    }
}

#[test]
#[ignore = "draws pictures to look at"]
fn pictures_of_the_land() {
    let Some(mut stage) = Stage::new((1280, 720), Settings::of(Quality::High)) else {
        return;
    };
    let land = land(&mut stage, 6);
    let standing = eye(DVec3::new(-5.5, 1.7, -30.0), DVec3::new(2.0, 1.0, 10.0));
    let wheat = eye(DVec3::new(-11.0, 1.7, -10.0), DVec3::new(-30.0, 0.4, 14.0));
    let close = eye(DVec3::new(7.0, 0.7, -10.0), DVec3::new(9.5, 0.1, -7.0));
    let hill = eye(DVec3::new(40.0, 14.0, -120.0), DVec3::new(-10.0, 0.0, 80.0));
    let high = eye(DVec3::new(60.0, 120.0, -420.0), DVec3::new(0.0, 0.0, 200.0));
    let against = eye(DVec3::new(9.0, 1.2, -12.0), DVec3::new(40.0, 6.0, -40.0));
    let summer = evening(21, 6, 10.0);
    let dry = Weather::default();
    let snow = Weather {
        snow_cover: 0.8,
        ..dry
    };
    let windy = Weather {
        wind: Vec2::new(9.0, 6.0),
        ..dry
    };
    let views = [
        ("track", standing, summer, dry, Quality::High),
        ("wheat", wheat, summer, dry, Quality::High),
        ("close", close, summer, dry, Quality::High),
        ("hill", hill, summer, dry, Quality::High),
        ("high", high, summer, dry, Quality::High),
        ("wind", standing, summer, windy, Quality::High),
        ("against", against, evening(21, 6, 17.5), dry, Quality::High),
        ("autumn", standing, evening(20, 10, 10.0), dry, Quality::High),
        ("winter", standing, evening(20, 1, 10.5), snow, Quality::High),
        ("low", standing, summer, dry, Quality::Low),
        ("medium", standing, summer, dry, Quality::Medium),
        ("ultra", standing, summer, dry, Quality::Ultra),
        ("ultra close", close, summer, dry, Quality::Ultra),
    ];
    let only = std::env::var("RSZ_NATURE_VIEWS").unwrap_or_default();
    for (name, camera, sky, weather, quality) in views {
        if !only.is_empty() && !only.split(',').any(|other| other == name) {
            continue;
        }
        let settings = Settings {
            upload_bytes: 1 << 30,
            ..Settings::of(quality)
        };
        stage.renderer.set_settings(settings);
        // a train passes and somebody walks
        let pushers = [Pusher {
            centre: DVec3::new(9.0, 0.9, -7.6),
            rotation: glam::DQuat::IDENTITY,
            half: Vec3::new(0.3, 0.9, 0.3),
            velocity: Vec3::ZERO,
            weight: 1.0,
        }];
        let frame = Frame {
            camera,
            sky,
            weather,
            elapsed: 0.5,
            fog: Fog {
                visibility: 12_000.0,
                ..Fog::default()
            },
            instances: &land.instances,
            nature: NatureInput {
                tiles: &land.tiles,
                kinds: &land.kinds,
                pushers: &pushers,
                ..NatureInput::default()
            },
            ..Frame::default()
        };
        let picture = stage.shoot(&frame);
        picture.save(&format!("land {name}"));
        println!("{name}: average {:.1}", picture.average(0..1280, 0..720));
    }
}

/// What the ground and the grass cost the card, by comparing frames with and without them.
#[test]
#[ignore = "measures times"]
fn times_of_the_land() {
    for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
        let settings = Settings {
            upload_bytes: 1 << 30,
            ..Settings::of(quality)
        };
        let Some(mut stage) = Stage::new((1920, 1080), settings.clone()) else {
            return;
        };
        let land = land(&mut stage, 6);
        let turf = stage.colour([100, 110, 60, 255]);
        let flat = stage.model("flat land", floor(1500.0), turf);
        let mut plain = land.instances.clone();
        plain.push(thing(5, flat, at(0.0, -0.3, 0.0)));
        let camera = eye(DVec3::new(-5.5, 1.7, -30.0), DVec3::new(2.0, 1.0, 10.0));
        if !stage.renderer.measure(true) {
            println!("the card has no clock");
            return;
        }
        let bare: Vec<GroundTile> = Vec::new();
        let pusher = [Pusher {
            centre: DVec3::new(0.0, 2.3, -10.0),
            rotation: glam::DQuat::IDENTITY,
            half: Vec3::new(1.5, 2.0, 10.0),
            velocity: Vec3::Z * 30.0,
            weight: 0.0,
        }];
        let kinds: &[GrassKind] = &land.kinds;
        let ways = [
            ("a flat plate in its place", &plain, &bare, &[][..], &[][..]),
            ("ground", &land.instances, &land.tiles, &[][..], &[][..]),
            (
                "ground and grass",
                &land.instances,
                &land.tiles,
                kinds,
                &pusher[..],
            ),
        ];
        let mut all = ways.map(|_| Vec::new());
        // in turns, for the card changes its clock
        for round in 0..6 {
            for (way, times) in ways.iter().zip(&mut all) {
                let &(_, instances, tiles, kinds, pushers) = way;
                let frame = Frame {
                    camera,
                    sky: noon(),
                    weather: Weather {
                        wind: Vec2::new(5.0, 3.0),
                        ..Weather::default()
                    },
                    instances,
                    nature: NatureInput {
                        tiles,
                        kinds,
                        pushers,
                        ..NatureInput::default()
                    },
                    ..Frame::default()
                };
                stage.draw(&Frame { cut: true, ..frame });
                for number in 0..40 {
                    stage.draw(&frame);
                    // no more than a frame at a time is on its way
                    stage
                        .renderer
                        .gpu
                        .device
                        .poll(wgpu::PollType::wait_indefinitely())
                        .expect("the card answers");
                    if round > 0 && number > 15 {
                        times.extend(stage.renderer.times().cloned());
                    }
                }
            }
        }
        for ((name, ..), times) in ways.iter().zip(&all) {
            let median = |of: &dyn Fn(&Times) -> f32| {
                let mut values: Vec<f32> = times.iter().map(of).collect();
                values.sort_by(f32::total_cmp);
                values.get(values.len() / 2).copied().unwrap_or(0.0)
            };
            let mut line = format!("{quality:?}, {name}: {:.2} ms", median(&|times| times.whole));
            for part in [
                "nature: ground",
                "nature: press",
                "nature: sow",
                "shadows",
                "scene",
                "opaque",
                "early depth",
                "nature",
            ] {
                let time = median(&|times| times.of(part));
                if time >= 0.005 {
                    line += &format!(", {part} {time:.2}");
                }
            }
            println!("{line}");
        }
    }
}
