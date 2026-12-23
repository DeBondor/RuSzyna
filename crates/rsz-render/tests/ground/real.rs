// SPDX-License-Identifier: MPL-2.0
//! What takes longer or needs more than a card: measuring, and the things of an installation.

use glam::{DVec3, Vec2, Vec3};
use rsz_render::frame::{Instance, Weather};
use rsz_render::ground::*;
use rsz_render::mesh::MeshVertex;
use rsz_render::*;

use super::common::*;
use super::scene::*;
use super::{drifted, from_to, installation, lying, over_the_yard, settings, wet};

/// How long the card works on it, at 1920x1080, by the level of quality. Best with `--release` and nothing else running:
/// `cargo test -p rsz-render --test ground -- --ignored --nocapture how_long`.
#[test]
#[ignore = "it measures and checks nothing"]
fn how_long_it_takes() {
    let Some(mut stage) = Stage::new((1920, 1080), settings()) else {
        return;
    };
    let gpu = stage.renderer.gpu.clone();
    let yard = yard(&mut stage);
    let marks = marks_in_the_yard();
    let snowy = GroundInput {
        ways: &yard.ways,
        ..lying(drifted(0.25))
    };
    let rainy = GroundInput {
        ways: &yard.ways,
        ..wet(1.0, 0.8)
    };
    let rain = Weather {
        rain: 0.7,
        ..Weather::default()
    };
    let pond = lake(&mut stage);
    for (scene, ground, weather, instances) in [
        (
            "nothing",
            GroundInput::default(),
            Weather::default(),
            &[] as &[Instance],
        ),
        ("snow", snowy, Weather::default(), &[]),
        ("rain", rainy, rain, &[]),
        (
            "lake",
            GroundInput::default(),
            Weather::default(),
            std::slice::from_ref(&pond),
        ),
    ] {
        let levels = [
            ("off", GroundSettings::nothing()),
            ("medium", GroundSettings::of(Quality::Medium)),
            ("high", GroundSettings::of(Quality::High)),
            ("ultra", GroundSettings::of(Quality::Ultra)),
        ];
        for (name, own) in levels {
            stage.renderer.set_settings(Settings {
                ground: own,
                precipitation: 0,
                upload_bytes: 1 << 30,
                ..Settings::default()
            });
            stage.renderer.measure(true);
            let mut all: Vec<Times> = Vec::new();
            for number in 0..150_u32 {
                // 130 km/h, so that the map follows
                let mut camera = over_the_yard();
                camera.position.z += f64::from(number) * 0.6 - 45.0;
                stage.draw(&Frame {
                    camera,
                    sky: winter(),
                    weather,
                    instances,
                    cut: number == 0,
                    ground: GroundInput {
                        marks: if number == 0 { &marks } else { &[] },
                        ..ground
                    },
                    ..Frame::default()
                });
                gpu.device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .expect("the card answers");
                if let Some(times) = stage.renderer.times()
                    && number > 20
                    && all.last().is_none_or(|last| last.frame < times.frame)
                {
                    all.push(times.clone());
                }
            }
            let of = |what: &dyn Fn(&Times) -> f32| {
                let mut found: Vec<f32> = all.iter().map(what).collect();
                found.sort_by(f32::total_cmp);
                let last = found.last().copied().unwrap_or(0.0);
                (found.get(found.len() / 2).copied().unwrap_or(0.0), last)
            };
            let whole = of(&|times| times.whole);
            let own = of(&|times| times.of("ground"));
            let map = of(&|times| times.of("ground: map"));
            let models = of(&|times| times.of("models"));
            println!(
                "{scene}, {name}: frame {:.2} ms, models {:.2}, transparent {:.2}, ground {:.2}, at most {:.2}, of it the map at most {:.2}",
                whole.0,
                models.0,
                of(&|times| times.of("transparent")).0,
                own.0,
                own.1,
                map.1
            );
        }
    }
}

/// Real things in the snow: a vehicle, and the trees and the water of the installation.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn real_things_hold_snow_and_water() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        println!("RSZ_MASZYNA_DIR isn't set, nothing is checked");
        return;
    };
    let folder = std::path::PathBuf::from(&root);
    let Some(mut stage) = Stage::new((1280, 720), settings()) else {
        return;
    };
    let mut loader = installation::Loader::new(&root);
    let mut yard = yard(&mut stage);
    let mut put = |stage: &mut Stage, path: &str, materials: &str, x: f64, y: f64, z: f64| {
        let found = loader.model(&mut stage.renderer.resources, path, materials);
        let Ok((model, _)) = found else {
            return false;
        };
        let place = HERE + DVec3::new(x, y, z);
        yard.instances.push(thing(
            1000 + yard.instances.len() as u64,
            model,
            at(place.x, place.y, place.z),
        ));
        true
    };
    // the first models of each kind there are
    let first = |from: &str, count: usize| -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder.join(from))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|it| it == "e3d"))
            .map(|entry| {
                format!(
                    "{from}/{}",
                    entry.path().file_stem().unwrap_or_default().to_string_lossy()
                )
            })
            .collect();
        names.sort();
        names.truncate(count);
        names
    };
    let mut there = 0;
    there += usize::from(put(&mut stage, "models/forest/logs_10m", "", 7.0, 0.0, 26.0));
    there += usize::from(put(&mut stage, "models/bud/dom1tynk01", "", -24.0, 0.0, 14.0));
    let vehicle = std::fs::read_dir(folder.join("dynamic/pkp"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("ep09"))
        .map(|entry| format!("dynamic/pkp/{}", entry.file_name().to_string_lossy()))
        .min();
    if let Some(from) = vehicle {
        for model in first(&from, 1) {
            there += usize::from(put(&mut stage, &model, &format!("{from}/"), 0.0, 0.43, 16.0));
        }
    }
    // trees as the sceneries have them: a texture on two planes which cross
    for (number, letter) in ["a", "b", "c", "d"].into_iter().enumerate() {
        let name = format!("l61_plants/drzewo1024{letter}");
        let Some(material) = loader.material(&mut stage.renderer.resources, "textures/", &name) else {
            continue;
        };
        let mut cross = plate(Vec2::splat(4.0));
        for corner in cross.0.clone() {
            let turned = |v: Vec3| Vec3::new(v.z, v.y, -v.x);
            cross.0.push(MeshVertex {
                position: turned(corner.position),
                normal: turned(corner.normal),
                ..corner
            });
        }
        cross.1.extend([4, 5, 6, 4, 6, 7]);
        let model = stage.model(&name, cross, material);
        let place = HERE + DVec3::new(7.5, 3.9, 5.0 + number as f64 * 5.0);
        yard.instances
            .push(thing(2000 + number as u64, model, at(place.x, place.y, place.z)));
        there += 1;
    }
    let pond = loader.material(&mut stage.renderer.resources, "textures/", "@water03");
    if let Some(material) = pond {
        let model = stage.model("pond", floor(1.8), material);
        yard.instances
            .push(thing(5000, model, at(HERE.x + 9.0, HERE.y - 0.25, HERE.z)));
        there += 1;
    }
    println!("{there} things are there");
    assert!(there > 0);
    let mut shoot = |name: &str, camera: Camera, weather: Weather<'_>, ground: GroundInput<'_>| {
        let frame = Frame {
            camera,
            sky: winter(),
            weather,
            instances: &yard.instances,
            ground: GroundInput {
                ways: &yard.ways,
                ..ground
            },
            ..Frame::default()
        };
        for _ in 0..4 {
            stage.draw(&frame);
            loader.serve(&mut stage.renderer.resources);
        }
        let picture = stage.shoot(&frame);
        picture.save(name);
        picture
    };
    let camera = from_to([3.6, 3.0, -8.0], [1.0, 2.0, 12.0]);
    let bare = shoot("real bare", camera, Weather::default(), GroundInput::default());
    let snow = shoot("real snow", camera, Weather::default(), lying(drifted(0.15)));
    let rain = Weather {
        rain: 0.5,
        ..Weather::default()
    };
    let soaked = shoot("real rain", camera, rain, wet(1.0, 0.8));
    let (white, dull) = (snow.changed(&bare, 40), soaked.changed(&bare, 8));
    println!("of 921600 pixels {white} change with snow, {dull} with rain");
    assert!(white > 200_000 && dull > 100_000);
    let over = from_to([6.4, 1.6, -4.5], [9.0, -0.4, 0.5]);
    shoot("real pond", over, Weather::default(), GroundInput::default());
}
