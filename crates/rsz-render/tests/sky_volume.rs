// SPDX-License-Identifier: MPL-2.0
//! Fog, clouds and light in the depth of the air: src/sky_volume.

mod common;

use common::*;
use glam::{DMat4, DQuat, DVec2, DVec3, Vec2, Vec3};
use rsz_render::frame::{Fog, GroundFog, Lamp, Shelter, Weather};
use rsz_render::sky::Sky;
use rsz_render::sky_volume::{
    CloudLayer, CloudShape, SkyVolumeInput, SkyVolumeSettings, SnowHaze, Stir, layers_of,
};
use rsz_render::*;

const SIZE: (u32, u32) = (160, 90);

/// The plain settings with clouds and fog in depth.
fn deep() -> Settings {
    Settings {
        sky_volume: SkyVolumeSettings::default(),
        ..plain_settings()
    }
}

fn with(change: impl FnOnce(&mut SkyVolumeSettings)) -> Settings {
    let mut settings = deep();
    change(&mut settings.sky_volume);
    settings
}

fn off() -> Settings {
    with(|volume| (volume.fog, volume.clouds) = (false, false))
}

/// Draws the frame often enough for the blending to come to rest.
fn settle(stage: &mut Stage, frame: &Frame<'_>, frames: usize) -> Picture {
    for number in 0..frames {
        stage.draw(&Frame {
            cut: number == 0,
            ..*frame
        });
    }
    stage.read()
}

fn covered(overcast: f32) -> Sky {
    Sky { overcast, ..noon() }
}

fn upwards() -> Camera {
    Camera {
        fov: 1.4,
        ..Camera::looking_at(DVec3::ZERO, DVec3::new(0.0, 12.0, 10.0))
    }
}

/// Average red, green and blue.
fn mean(picture: &Picture) -> Vec3 {
    let sum = picture
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| Vec3::new(p[0].into(), p[1].into(), p[2].into()))
        .sum::<Vec3>();
    sum * 4.0 / picture.rgba.len() as f32
}

/// Share of the pixels which are not blue as the clear sky is.
fn cloudy(picture: &Picture) -> f32 {
    let texels = picture.rgba.as_chunks::<4>().0;
    let white = texels.iter().filter(|p| f32::from(p[0]) > 0.8 * f32::from(p[2]));
    white.count() as f32 / texels.len() as f32
}

#[test]
fn the_beam_of_a_headlight_is_seen_in_the_fog() {
    for volume in [false, true] {
        let brightness = |lit: bool, visibility| {
            let mut settings = with(|it| {
                it.fog = volume;
                it.fog_lamps = f32::from(u8::from(lit));
            });
            settings.beams = lit;
            let mut stage = Stage::new((96, 64), settings)?;
            // it stands on the left and shines past the camera
            let lamp = Lamp::headlight(
                DVec3::new(8.0, 0.0, 14.0),
                Vec3::new(-1.0, 0.0, -0.15),
                Vec3::ONE,
                2.0,
            );
            let picture = stage.shoot(&Frame {
                camera: north(),
                sky: night(),
                lamps: &[lamp],
                fog: Fog {
                    ground: Some(GroundFog {
                        visibility,
                        thickness: 50.0,
                    }),
                    level: -5.0,
                    ..Fog::default()
                },
                ..Frame::default()
            });
            picture.save(&format!("beam {volume} {lit} {visibility}"));
            Some(picture.average(10..60, 28..36))
        };
        let Some(seen) = brightness(true, 300.0) else {
            return;
        };
        let other = |lit, visibility| brightness(lit, visibility).expect("there is a card");
        let (dark, clear) = (other(false, 300.0), other(true, 50_000.0));
        assert!(seen > dark + 15.0, "{volume}: {seen} {dark}");
        assert!(seen > clear + 15.0, "{volume}: {seen} {clear}");
    }
}

#[test]
fn without_layers_the_sky_stays_flat() {
    let Some(mut flat) = Stage::new(SIZE, off()) else {
        return;
    };
    let mut deep = Stage::new(SIZE, with(|volume| volume.fog = false)).expect("there is a card");
    let frame = Frame {
        camera: upwards(),
        sky: covered(0.6),
        ..Frame::default()
    };
    let (flat, deep) = (settle(&mut flat, &frame, 3), settle(&mut deep, &frame, 3));
    assert!(flat.difference(&deep) <= 1, "{}", flat.difference(&deep));
}

#[test]
fn the_clouds_take_the_share_of_the_sky_they_cover() {
    let Some(mut stage) = Stage::new(SIZE, deep()) else {
        return;
    };
    let mut share = |cover: f32| {
        // the average of several places of the world
        let shares = (0..6).map(|place| {
            let layers = [CloudLayer {
                cover,
                base: 1200.0,
                top: 1500.0,
                density: 1.0,
                shape: CloudShape::ALTOCUMULUS,
            }];
            let picture = settle(
                &mut stage,
                &Frame {
                    camera: upwards(),
                    sky_volume: SkyVolumeInput {
                        clouds: &layers,
                        carried: DVec2::splat(f64::from(place) * 7000.0),
                        ..SkyVolumeInput::default()
                    },
                    sky: noon(),
                    ..Frame::default()
                },
                10,
            );
            picture.save(&format!("cover {cover} {place}"));
            cloudy(&picture)
        });
        shares.sum::<f32>() / 6.0
    };
    let shares = [0.0, 0.3, 0.7, 1.0].map(&mut share);
    println!("{shares:?}");
    assert!(shares[0] < 0.02, "{shares:?}");
    assert!((0.1..0.5).contains(&shares[1]), "{shares:?}");
    assert!((0.45..0.95).contains(&shares[2]), "{shares:?}");
    assert!(shares[3] > 0.97, "{shares:?}");
}

#[test]
fn a_thicker_layer_is_darker_from_below() {
    let Some(mut stage) = Stage::new(SIZE, deep()) else {
        return;
    };
    let mut under = |thickness: f32| {
        let layers = [CloudLayer {
            cover: 1.0,
            base: 1000.0,
            top: 1000.0 + thickness,
            density: 1.0,
            shape: CloudShape::NIMBOSTRATUS,
        }];
        let picture = settle(
            &mut stage,
            &Frame {
                camera: upwards(),
                sky: covered(1.0),
                sky_volume: SkyVolumeInput {
                    clouds: &layers,
                    ..SkyVolumeInput::default()
                },
                ..Frame::default()
            },
            10,
        );
        picture.save(&format!("thickness {thickness}"));
        mean(&picture).element_sum()
    };
    let (thin, thick) = (under(200.0), under(3000.0));
    assert!(thin > thick + 30.0, "{thin} {thick}");
}

/// A field seen from above under half a sky of clouds, `carried` by the wind so far.
fn field(stage: &mut Stage, carried: DVec2, frames: usize) -> Picture {
    let ground = stage.colour([110, 120, 90, 255]);
    let ground = stage.model("ground", floor(20_000.0), ground);
    let layers = [CloudLayer {
        cover: 0.5,
        base: 3000.0,
        top: 3600.0,
        density: 1.0,
        shape: CloudShape::STRATOCUMULUS,
    }];
    let camera = Camera {
        fov: 1.2,
        ..Camera::looking_at(DVec3::new(0.0, 2500.0, 0.0), DVec3::new(0.0, 0.0, 900.0))
    };
    settle(
        stage,
        &Frame {
            camera,
            sky: covered(0.4),
            fog: Fog {
                visibility: 500_000.0,
                ..Fog::default()
            },
            instances: &[thing(1, ground, DMat4::IDENTITY)],
            sky_volume: SkyVolumeInput {
                clouds: &layers,
                carried,
                ..SkyVolumeInput::default()
            },
            ..Frame::default()
        },
        frames,
    )
}

fn deviation(picture: &Picture) -> f32 {
    let (width, height) = (picture.width, picture.height);
    let mean = picture.average(0..width, 0..height);
    let sum: f32 = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| (picture.brightness(x, y) as f32 - mean).powi(2))
        .sum();
    (sum / (width * height) as f32).sqrt()
}

#[test]
fn the_clouds_shade_the_land_and_the_shade_goes_with_the_wind() {
    let Some(mut stage) = Stage::new(SIZE, deep()) else {
        return;
    };
    let still = field(&mut stage, DVec2::ZERO, 20);
    still.save("shade");
    let mut even = Stage::new(SIZE, with(|volume| volume.cloud_shade = 0)).expect("there is a card");
    let even = field(&mut even, DVec2::ZERO, 5);
    let (spots, plain) = (deviation(&still), deviation(&even));
    assert!(spots > 3.0 * plain + 10.0, "{spots} {plain}");
    // on average the light is the same, as the light of the scene goes by the cover already
    let light = [&still, &even].map(|picture| picture.average(0..SIZE.0 as usize, 0..SIZE.1 as usize));
    assert!((light[0] / light[1] - 1.0).abs() < 0.35, "{light:?}");
    // a map made at once is the same as one made over some frames
    let again = field(&mut stage, DVec2::ZERO, 2);
    assert!(still.difference(&again) <= 3, "{}", still.difference(&again));
    let blown = field(&mut stage, DVec2::new(1500.0, 0.0), 20);
    blown.save("shade blown");
    assert!(still.changed(&blown, 20) > 1000, "{}", still.changed(&blown, 20));
}

#[test]
fn in_the_open_the_volume_is_as_bright_as_the_formula() {
    let picture = |settings, fog| {
        let mut stage = Stage::new(SIZE, settings)?;
        let ground = stage.colour([110, 120, 90, 255]);
        let ground = stage.model("ground", floor(20_000.0), ground);
        // to the north, away from the sun
        let camera = Camera::looking_at(DVec3::new(0.0, 3.0, 0.0), DVec3::new(0.0, 4.0, 20.0));
        let picture = settle(
            &mut stage,
            &Frame {
                camera,
                sky: noon(),
                fog,
                instances: &[thing(1, ground, DMat4::IDENTITY)],
                ..Frame::default()
            },
            20,
        );
        Some(picture)
    };
    for (name, fog) in [
        (
            "haze",
            Fog {
                visibility: 2000.0,
                ..Fog::default()
            },
        ),
        (
            "thick",
            Fog {
                visibility: 150.0,
                ..Fog::default()
            },
        ),
        (
            "on the ground",
            Fog {
                ground: Some(GroundFog {
                    visibility: 200.0,
                    thickness: 30.0,
                }),
                ..Fog::default()
            },
        ),
    ] {
        let Some(volume) = picture(deep(), fog) else {
            return;
        };
        let formula = picture(off(), fog).expect("there is a card");
        volume.save(&format!("open {name}"));
        formula.save(&format!("open {name} formula"));
        let rows = SIZE.1 as usize / 10;
        for row in 0..10 {
            let [a, b] =
                [&volume, &formula].map(|p| p.average(0..SIZE.0 as usize, row * rows..(row + 1) * rows));
            assert!((a - b).abs() < 0.08 * b + 6.0, "{name}, row {row}: {a} and {b}");
        }
    }
}

/// A dark hall without a front, whose west wall has one high window. The sun of the afternoon falls in.
fn hall(stage: &mut Stage, dust: f32) -> Picture {
    let wall = stage.colour([90, 90, 90, 255]);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut slab = |low: Vec3, high: Vec3| {
        let centre = (low + high) * 0.5;
        let half = (high - low) * 0.5;
        for (normal, side) in [
            (Vec3::X, Vec3::NEG_Z),
            (Vec3::NEG_X, Vec3::Z),
            (Vec3::Z, Vec3::X),
            (Vec3::NEG_Z, Vec3::NEG_X),
            (Vec3::Y, Vec3::X),
            (Vec3::NEG_Y, Vec3::X),
        ] {
            let up = normal.cross(side);
            let base = vertices.len() as u32;
            vertices.extend(
                [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
                    rsz_render::mesh::MeshVertex {
                        position: centre + (normal + side * x + up * y) * half,
                        normal,
                        uv: Vec2::ZERO,
                    }
                }),
            );
            indices.extend([0, 1, 2, 0, 2, 3].map(|corner| base + corner));
        }
    };
    slab(Vec3::new(-10.0, 8.0, -2.0), Vec3::new(10.0, 8.5, 20.0));
    slab(Vec3::new(-10.0, 0.0, 19.5), Vec3::new(10.0, 8.0, 20.0));
    slab(Vec3::new(-10.0, 0.0, -2.0), Vec3::new(-9.5, 8.0, 20.0));
    slab(Vec3::new(9.5, 0.0, -2.0), Vec3::new(10.0, 4.0, 20.0));
    slab(Vec3::new(9.5, 4.0, -2.0), Vec3::new(10.0, 8.0, 8.0));
    slab(Vec3::new(9.5, 4.0, 11.0), Vec3::new(10.0, 8.0, 20.0));
    let hall = stage.model("hall", (vertices, indices), wall);
    let mut sky = noon();
    sky.moment.hours = 14.0;
    let dry = [Shelter {
        centre: DVec3::new(0.0, 4.0, 9.0),
        rotation: DQuat::IDENTITY,
        half: Vec3::new(10.0, 4.0, 11.0),
    }];
    settle(
        stage,
        &Frame {
            camera: Camera::looking_at(DVec3::new(-3.0, 2.0, 0.0), DVec3::new(2.0, 3.5, 12.0)),
            sky,
            fog: Fog {
                visibility: 100_000.0,
                ..Fog::default()
            },
            weather: Weather {
                dry: &dry,
                ..Weather::default()
            },
            instances: &[thing(1, hall, DMat4::IDENTITY)],
            sky_volume: SkyVolumeInput {
                dust,
                ..SkyVolumeInput::default()
            },
            ..Frame::default()
        },
        30,
    )
}

#[test]
fn dust_shows_the_sun_coming_in_through_a_window() {
    let Some(mut stage) = Stage::new(SIZE, deep()) else {
        return;
    };
    let (clean, dusty) = (hall(&mut stage, 0.0), hall(&mut stage, 0.05));
    clean.save("hall clean");
    dusty.save("hall dusty");
    let shaft = clean.changed(&dusty, 8);
    let all = clean.width * clean.height;
    // a shaft: a part of the picture gets brighter and the rest does not
    assert!((all / 50..all / 2).contains(&shaft), "{shaft} of {all}");
    let brighter = mean(&dusty).element_sum() - mean(&clean).element_sum();
    assert!(brighter > 0.5, "{brighter}");
    let mut unshaded = Stage::new(SIZE, with(|volume| volume.fog_shadows = false)).expect("there is a card");
    let (clean, dusty) = (hall(&mut unshaded, 0.0), hall(&mut unshaded, 0.05));
    assert!(
        clean.changed(&dusty, 8) > shaft * 3 / 2,
        "without shadows all of the air shines"
    );
}

#[test]
fn a_wall_shades_the_fog_behind_it() {
    let Some(mut stage) = Stage::new(SIZE, deep()) else {
        return;
    };
    // to the south, against the sun; the wall hangs above the picture and its shadow falls through it
    let camera = Camera::looking_at(DVec3::ZERO, DVec3::new(0.0, 0.0, -10.0));
    let wall = stage.plate(Vec2::new(4.0, 25.0), [80, 80, 80, 255]);
    let mut shoot = |shadows| {
        let mut wall = thing(1, wall, at(0.0, 45.0, -20.0));
        wall.shadows = shadows;
        settle(
            &mut stage,
            &Frame {
                camera,
                sky: noon(),
                fog: Fog {
                    ground: Some(GroundFog {
                        visibility: 100.0,
                        thickness: 30.0,
                    }),
                    level: -10.0,
                    ..Fog::default()
                },
                instances: &[wall],
                ..Frame::default()
            },
            30,
        )
    };
    let (open, shaded) = (shoot(false), shoot(true));
    open.save("fog open");
    shaded.save("fog shaded");
    let lost = |x: std::ops::Range<usize>| open.average(x.clone(), 30..60) - shaded.average(x, 30..60);
    let (middle, side) = (lost(70..90), lost(0..15));
    assert!(middle > 6.0 && middle > side + 5.0, "{middle} {side}");
}

#[test]
fn a_lamp_has_a_halo_in_the_fog_but_not_in_a_cab() {
    let Some(mut stage) = Stage::new(SIZE, deep()) else {
        return;
    };
    let lamp = [Lamp {
        position: DVec3::new(0.0, 0.0, 12.0),
        colour: Vec3::splat(10.0),
        range: 30.0,
        ..Lamp::default()
    }];
    let cab = [Shelter {
        centre: DVec3::new(0.0, 0.0, 12.0),
        rotation: DQuat::IDENTITY,
        half: Vec3::ONE,
    }];
    let mut shoot = |lamps: &[Lamp], dry: &[Shelter]| {
        settle(
            &mut stage,
            &Frame {
                camera: north(),
                sky: night(),
                fog: Fog {
                    visibility: 200.0,
                    ..Fog::default()
                },
                lamps,
                weather: Weather {
                    dry,
                    ..Weather::default()
                },
                ..Frame::default()
            },
            20,
        )
    };
    let (dark, open, inside) = (shoot(&[], &[]), shoot(&lamp, &[]), shoot(&lamp, &cab));
    open.save("halo");
    let near = |picture: &Picture| picture.average(70..90, 35..55);
    let far = |picture: &Picture| picture.average(0..10, 0..10);
    assert!(
        near(&open) > near(&dark) + 60.0,
        "{} {}",
        near(&open),
        near(&dark)
    );
    assert!(near(&open) - near(&dark) > 2.0 * (far(&open) - far(&dark)));
    assert!(inside.difference(&dark) <= 2, "{}", inside.difference(&dark));
}

#[test]
fn the_fog_lies_on_transparent_things_too() {
    let Some(mut stage) = Stage::new(SIZE, deep()) else {
        return;
    };
    let pane = stage.plate(Vec2::new(30.0, 30.0), [250, 0, 0, 200]);
    let mut redness = |far: f64| {
        let picture = settle(
            &mut stage,
            &Frame {
                camera: north(),
                sky: noon(),
                fog: Fog {
                    visibility: 100.0,
                    ..Fog::default()
                },
                instances: &[thing(1, pane, at(0.0, 0.0, far))],
                ..Frame::default()
            },
            10,
        );
        let [red, _, blue] = picture.middle();
        red - blue
    };
    let reds = [5.0, 30.0, 120.0].map(&mut redness);
    assert!(reds[0] > reds[1] + 20 && reds[1] > reds[2] + 10, "{reds:?}");
}

#[test]
fn a_still_picture_comes_to_rest() {
    let Some(mut stage) = Stage::new(SIZE, deep()) else {
        return;
    };
    let layers = layers_of(0.5);
    let lamps = [Lamp {
        position: DVec3::new(3.0, 1.0, 12.0),
        colour: Vec3::splat(10.0),
        ..Lamp::default()
    }];
    let frame = Frame {
        camera: Camera::looking_at(DVec3::ZERO, DVec3::new(0.0, 5.0, 10.0)),
        sky: covered(0.5),
        fog: Fog {
            visibility: 1000.0,
            ..Fog::default()
        },
        lamps: &lamps,
        sky_volume: SkyVolumeInput {
            clouds: &layers,
            ..SkyVolumeInput::default()
        },
        ..Frame::default()
    };
    let mut last = settle(&mut stage, &frame, 60);
    for _ in 0..8 {
        stage.draw(&frame);
        let now = stage.read();
        assert!(
            now.difference(&last) <= 6,
            "it flickers by {}",
            now.difference(&last)
        );
        assert!(now.changed(&last, 3) < 100, "{} pixels", now.changed(&last, 3));
        last = now;
    }
}

#[test]
fn nothing_of_the_last_frames_is_left_after_a_cut() {
    let layers = layers_of(0.5);
    let day = Frame {
        camera: upwards(),
        sky: covered(0.5),
        sky_volume: SkyVolumeInput {
            clouds: &layers,
            ..SkyVolumeInput::default()
        },
        ..Frame::default()
    };
    let dark = Frame {
        sky: night(),
        cut: true,
        sky_volume: SkyVolumeInput::default(),
        ..day
    };
    // the stars twinkle
    let settings = Settings { stars: 0, ..deep() };
    let Some(mut stage) = Stage::new(SIZE, settings) else {
        return;
    };
    stage.draw(&dark);
    let fresh = stage.read();
    settle(&mut stage, &day, 10);
    stage.draw(&dark);
    let after = stage.read();
    // the number of the frame turns the grain of the picture
    assert!(fresh.difference(&after) <= 3, "{}", fresh.difference(&after));
}

#[test]
fn a_card_with_few_textures_keeps_the_plain_sky() {
    let options = GpuOptions {
        modest: true,
        ..GpuOptions::default()
    };
    let (Some(mut plain), Ok(modest)) = (Stage::new(SIZE, off()), Gpu::headless(&options)) else {
        return;
    };
    let layers = layers_of(0.5);
    let frame = Frame {
        camera: upwards(),
        sky: covered(0.5),
        fog: Fog {
            visibility: 3000.0,
            ..Fog::default()
        },
        sky_volume: SkyVolumeInput {
            clouds: &layers,
            ..SkyVolumeInput::default()
        },
        ..Frame::default()
    };
    let mut stage = Stage {
        renderer: Renderer::new(&modest, deep()),
        target: rsz_render::capture::Offscreen::new(&modest, SIZE.0, SIZE.1),
        time: 50.0,
    };
    let pictures = [settle(&mut stage, &frame, 3), settle(&mut plain, &frame, 3)];
    assert!(pictures[0].difference(&pictures[1]) <= 2);
}

#[test]
#[ignore = "measures for some seconds"]
fn what_it_costs() {
    let layers = layers_of(0.7);
    let lamps: Vec<Lamp> = (0..60)
        .map(|index| Lamp {
            position: DVec3::new(
                f64::from(index % 6) * 8.0 - 20.0,
                4.0,
                f64::from(index / 6) * 15.0 + 5.0,
            ),
            colour: Vec3::splat(5.0),
            range: 25.0,
            ..Lamp::default()
        })
        .collect();
    let frame = Frame {
        camera: Camera::looking_at(DVec3::new(0.0, 2.0, 0.0), DVec3::new(0.0, 5.0, 10.0)),
        sky: covered(0.7),
        lamps: &lamps,
        fog: Fog {
            visibility: 3000.0,
            ..Fog::default()
        },
        sky_volume: SkyVolumeInput {
            clouds: &layers,
            wind: Vec2::new(8.0, 3.0),
            patchiness: 0.5,
            ..SkyVolumeInput::default()
        },
        ..Frame::default()
    };
    for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
        let mut medians = Vec::new();
        for on in [false, true] {
            let mut settings = Settings::of(quality);
            settings.render_scale = 1.0;
            if !on {
                (settings.sky_volume.fog, settings.sky_volume.clouds) = (false, false);
            }
            let Some(mut stage) = Stage::new((1920, 1080), settings) else {
                return;
            };
            if !stage.renderer.measure(true) {
                return println!("SKIPPED, the card has no clock");
            }
            let mut times: std::collections::BTreeMap<&str, Vec<f32>> = Default::default();
            for number in 0..80 {
                stage.draw(&Frame {
                    cut: number == 0,
                    ..frame
                });
                stage
                    .renderer
                    .gpu
                    .device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .expect("the card goes on");
                if let Some(measured) = stage.renderer.times().filter(|_| number > 20) {
                    times.entry("whole frame").or_default().push(measured.whole);
                    for pass in &measured.passes {
                        times.entry(pass.name).or_default().push(pass.milliseconds);
                    }
                }
            }
            medians.push(
                times
                    .into_iter()
                    .map(|(name, mut times)| {
                        times.sort_by(f32::total_cmp);
                        (name, times[times.len() / 2])
                    })
                    .collect::<std::collections::BTreeMap<_, _>>(),
            );
        }
        let of = |on: usize, name: &str| medians[on].get(name).copied().unwrap_or(0.0);
        println!(
            "{quality:?}: shade and map {:.2}, view {:.2}, fog {:.2} ms; whole frame {:.2}, without {:.2}",
            of(1, "clouds: shade and map"),
            of(1, "clouds: view"),
            of(1, "fog in depth"),
            of(1, "whole frame"),
            of(0, "whole frame"),
        );
    }
}

#[test]
fn clear_air_takes_the_formula_without_a_jump() {
    // on both sides of the border between air which is worked out cell by cell and air which is not worth it
    let Some(mut stage) = Stage::new((160, 90), deep()) else {
        return;
    };
    let ground = stage.colour([120, 130, 110, 255]);
    let ground = stage.model("ground", floor(6000.0), ground);
    let board = stage.plate(Vec2::new(60.0, 40.0), [90, 90, 90, 255]);
    let instances = [
        thing(1, ground, at(0.0, -2.0, 0.0)),
        thing(2, board, at(120.0, 0.0, 900.0)),
    ];
    let mut shoot = |visibility: f32| {
        for number in 0..24 {
            stage.draw(&Frame {
                camera: north(),
                sky: noon(),
                fog: Fog {
                    visibility,
                    ..Fog::default()
                },
                instances: &instances,
                cut: number == 0,
                ..Frame::default()
            });
        }
        stage.read()
    };
    let (cells, formula) = (shoot(9_000.0), shoot(12_000.0));
    formula.save("air by the formula");
    cells.save("air by cells");
    for (what, y) in [("sky", 0..30), ("horizon", 38..44), ("ground", 60..90)] {
        let (a, b) = (cells.average(0..160, y.clone()), formula.average(0..160, y));
        assert!(
            (a / b - 1.0).abs() < 0.05,
            "{what}: {a} in cells, {b} by the formula"
        );
    }
}

/// Frames which follow each other fast take the clouds and the fog of a frame some frames ago. When the camera turns, both are to stay where they
/// are in the world.
#[test]
fn fast_frames_show_the_clouds_and_the_fog_where_slow_ones_do() {
    let layers = layers_of(0.5);
    let lamps = [Lamp {
        position: DVec3::new(0.0, 2.0, 14.0),
        colour: Vec3::splat(300.0),
        ..Lamp::default()
    }];
    let clouds = Frame {
        sky: covered(0.5),
        sky_volume: SkyVolumeInput {
            clouds: &layers,
            ..SkyVolumeInput::default()
        },
        ..Frame::default()
    };
    // the halo of a lamp
    let fog = Frame {
        sky: night(),
        lamps: &lamps,
        fog: Fog {
            visibility: 300.0,
            ..Fog::default()
        },
        ..Frame::default()
    };
    // the last five frames of a turn of 23 degrees a second at 300 frames a second, so that the picture goes four pixels in four of them
    let turning = |frame: &Frame<'_>, elapsed: f32| {
        let mut stage = Stage::new((960, 540), Settings { stars: 0, ..deep() })?;
        let mut pictures = Vec::new();
        for number in 0..65 {
            let turn = DQuat::from_rotation_y((f64::from(number) - 62.0) * 0.4 / 300.0);
            stage.draw(&Frame {
                camera: Camera::looking_at(DVec3::ZERO, turn * DVec3::new(0.0, 4.0, 10.0)),
                elapsed,
                cut: number == 0,
                ..*frame
            });
            if number >= 60 {
                pictures.push(stage.read());
            }
        }
        Some(pictures)
    };
    // The grain of the clouds is another one, for those of the slow frames were made five times as often. Without the turn the shaders take back,
    // five to eight times as many pixels differ
    for (name, frame, least, most) in [("clouds", clouds, 8, 4500), ("fog", fog, 3, 0)] {
        let (Some(fast), Some(slow)) = (turning(&frame, 1.0 / 300.0), turning(&frame, 1.0 / 60.0)) else {
            return;
        };
        for (number, (fast, slow)) in fast.iter().zip(&slow).enumerate() {
            fast.save(&format!("{name} fast {number}"));
            slow.save(&format!("{name} slow {number}"));
            let changed = fast.changed(slow, least);
            assert!(changed <= most, "{name} {number}: {changed} pixels");
        }
    }
}

/// What hangs over a track along x, so many metres before the camera, when a train of ten cars just went by on it.
fn after_a_train(away: f64) -> SnowHaze {
    let mut haze = SnowHaze::default();
    for frame in 0..90 {
        let train: Vec<Stir> = (0..10)
            .map(|number| Stir {
                middle: DVec3::new(f64::from(frame) - 65.0 + f64::from(number) * 20.0, 0.0, away),
                front: Vec3::X,
                speed: 30.0,
                size: Vec3::new(20.0, 3.0, 4.0),
                strength: 1.0,
            })
            .collect();
        haze.step(&train, Vec2::ZERO, 1.0 / 30.0);
    }
    haze
}

#[test]
fn a_train_leaves_its_snow_in_the_air() {
    let (haze, behind) = (after_a_train(40.0), after_a_train(-60.0));
    let shoot = |on: bool, haze: &SnowHaze, clear: Option<Shelter>| {
        let mut stage = Stage::new(SIZE, with(|it| it.snow_haze = if on { 256 } else { 0 }))?;
        let ground = stage.colour([110, 120, 90, 255]);
        let ground = stage.model("ground", floor(2000.0), ground);
        let instances = [thing(1, ground, DMat4::IDENTITY)];
        let frame = Frame {
            camera: Camera::looking_at(DVec3::new(0.0, 2.0, 0.0), DVec3::new(0.0, 2.0, 40.0)),
            sky: noon(),
            instances: &instances,
            sky_volume: SkyVolumeInput {
                snow: Some(haze),
                snow_clear: clear,
                ..SkyVolumeInput::default()
            },
            ..Frame::default()
        };
        Some(settle(&mut stage, &frame, 40))
    };
    let Some(formula) = shoot(false, &haze, None) else {
        return;
    };
    // the air is worked out cell by cell here too, but the snow is behind the camera
    let without = shoot(true, &behind, None).expect("there is a card");
    let seen = shoot(true, &haze, None).expect("there is a card");
    let around = Shelter {
        centre: DVec3::new(0.0, 0.0, 40.0),
        rotation: DQuat::IDENTITY,
        half: Vec3::new(300.0, 30.0, 30.0),
    };
    let clear = shoot(true, &haze, Some(around)).expect("there is a card");
    without.save("snow of a train, none");
    seen.save("snow of a train");
    let (low, high) = (40..120, 45..49);
    let changed =
        (seen.average(low.clone(), high.clone()) - without.average(low.clone(), high.clone())).abs();
    assert!(changed > 8.0, "{changed}");
    // high above the train nothing hangs
    let above = (seen.average(40..120, 0..8) - without.average(40..120, 0..8)).abs();
    assert!(above < 3.0, "{above}");
    // the sky doesn't jump when a train comes by
    let (sky, before) = (without.average(0..160, 0..30), formula.average(0..160, 0..30));
    assert!((sky / before - 1.0).abs() < 0.05, "{sky} {before}");
    let inside = (clear.average(low.clone(), high.clone()) - without.average(low, high)).abs();
    assert!(inside < 0.35 * changed, "{inside} {changed}");
}

#[test]
#[ignore = "measures for some seconds"]
fn what_the_snow_of_a_train_costs() {
    let mut haze = after_a_train(40.0);
    let layers = layers_of(0.9);
    for quality in [Quality::Medium, Quality::High, Quality::Ultra] {
        for side in [0, 256, 512] {
            let mut settings = Settings::of(quality);
            settings.render_scale = 1.0;
            settings.sky_volume.snow_haze = side;
            let Some(mut stage) = Stage::new((1920, 1080), settings) else {
                return;
            };
            if !stage.renderer.measure(true) {
                return println!("SKIPPED, the card has no clock");
            }
            let (mut fog, mut own) = (Vec::new(), Vec::new());
            for number in 0..120 {
                // so that it is another one in every frame
                haze.step(&[], Vec2::ZERO, 0.001);
                let start = std::time::Instant::now();
                stage.draw(&Frame {
                    camera: Camera::looking_at(DVec3::new(0.0, 2.0, 0.0), DVec3::new(0.0, 2.0, 40.0)),
                    sky: covered(0.9),
                    cut: number == 0,
                    fog: Fog {
                        visibility: 3000.0,
                        ..Fog::default()
                    },
                    sky_volume: SkyVolumeInput {
                        clouds: &layers,
                        snow: Some(&haze),
                        ..SkyVolumeInput::default()
                    },
                    ..Frame::default()
                });
                own.push(start.elapsed().as_secs_f32() * 1000.0);
                let device = &stage.renderer.gpu.device;
                device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .expect("the card goes on");
                if let Some(measured) = stage.renderer.times().filter(|_| number > 20) {
                    let passes = measured.passes.iter().filter(|pass| pass.name == "fog in depth");
                    fog.push(passes.map(|pass| pass.milliseconds).sum::<f32>());
                }
            }
            for times in [&mut fog, &mut own] {
                times.sort_by(f32::total_cmp);
            }
            println!(
                "{quality:?}, map of {side}: fog {:.3} ms, processor {:.3} ms",
                fog[fog.len() / 2],
                own[own.len() / 2]
            );
        }
    }
}
