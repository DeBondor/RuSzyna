// SPDX-License-Identifier: MPL-2.0
//! What flies through the air: src/particles.

mod common;

use common::*;
use glam::{DVec3, Vec2, Vec3};
use rsz_render::frame::{Instance, Lamp, Weather};
use rsz_render::particles::{
    ElectricArc, Emitter, EmitterTemplate, ParticleInput, ParticleSettings, Passing,
};
use rsz_render::*;

const STEP: f32 = 1.0 / 30.0;

/// Plain settings with all that flies, the other effects doing as little as they can.
fn airy() -> Settings {
    let low = Settings::of(Quality::Low);
    Settings {
        particles: ParticleSettings::default(),
        sky_volume: low.sky_volume,
        nature: low.nature,
        lamp_effects: low.lamp_effects,
        windscreen: low.windscreen,
        ..plain_settings()
    }
}

/// Draws the frame again and again for so many seconds.
fn run(stage: &mut Stage, frame: &Frame<'_>, seconds: f32) -> Picture {
    stage.draw(&Frame {
        cut: true,
        elapsed: STEP,
        ..*frame
    });
    go_on(stage, frame, seconds)
}

/// Leaves nothing in the air of what was there: the camera goes far away for a frame.
fn blow_away(stage: &mut Stage, frame: &Frame<'_>) {
    stage.draw(&Frame {
        camera: Camera::looking_at(DVec3::X * 1e5, DVec3::ZERO),
        particles: ParticleInput::default(),
        cut: true,
        ..*frame
    });
}

fn go_on(stage: &mut Stage, frame: &Frame<'_>, seconds: f32) -> Picture {
    for _ in 0..(seconds / STEP).round() as u32 {
        stage.draw(&Frame {
            elapsed: STEP,
            ..*frame
        });
    }
    stage.read()
}

/// Smoke which stands where it is born, so that a picture can be reckoned with.
fn still(colour: Vec3) -> EmitterTemplate {
    EmitterTemplate {
        spawn_rate: 60.0,
        velocity: [0.0; 2],
        size: [1.4, 1.4],
        opacity: [0.8, 0.8],
        colour,
        terminal_velocity: Some(0.0),
        spread: 0.0,
        size_change: rsz_render::particles::Change {
            step: 0.0,
            min: 0.0,
            max: 9.0,
        },
        opacity_change: rsz_render::particles::Change {
            step: -0.8,
            min: 0.0,
            max: 1.0,
        },
        ..EmitterTemplate::STEAM
    }
}

fn from<'a>(emitters: &'a [Emitter<'a>]) -> ParticleInput<'a> {
    ParticleInput {
        emitters,
        ..ParticleInput::default()
    }
}

/// A template for as long as the test program runs.
fn kept(template: EmitterTemplate) -> &'static EmitterTemplate {
    Box::leak(Box::new(template))
}

fn north_at(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

/// The middle of what has changed, in pixels, and how many pixels have.
fn change(picture: &Picture, before: &Picture, by: i32) -> (Vec2, usize) {
    let (mut sum, mut count) = (Vec2::ZERO, 0);
    for y in 0..picture.height {
        for x in 0..picture.width {
            if (picture.brightness(x, y) - before.brightness(x, y)).abs() > by {
                sum += Vec2::new(x as f32, y as f32);
                count += 1;
            }
        }
    }
    (sum / (count.max(1) as f32), count)
}

/// Drops have no movement an upscaler could know, so they mark the mask, the more of them the harder it rains.
#[test]
fn drops_mark_the_reactive_mask() {
    let Some(mut stage) = Stage::new((128, 128), airy()) else {
        return;
    };
    let wall = stage.plate(Vec2::splat(30.0), [30, 30, 30, 255]);
    let instances = [thing(1, wall, at(0.0, 0.0, 15.0))];
    let mut marked = |rain, snow| {
        stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            weather: Weather {
                rain,
                snow,
                ..Weather::default()
            },
            ..Frame::default()
        });
        let pictures = stage.renderer.pictures().expect("frames were drawn");
        let mask = stage.layer(pictures.reactive, 1);
        mask.iter().filter(|share| **share > 2).count()
    };
    let (dry, drizzle, downpour, snow) = (
        marked(0.0, 0.0),
        marked(0.2, 0.0),
        marked(1.0, 0.0),
        marked(0.0, 1.0),
    );
    assert_eq!(dry, 0);
    assert!(drizzle > 20 && downpour > 2 * drizzle, "{drizzle} {downpour}");
    assert!(snow > 100, "{snow}");
}

#[test]
fn smoke_rises_and_is_gone_after_a_while() {
    for anti_aliasing in [
        AntiAliasing::None,
        AntiAliasing::Samples(4),
        AntiAliasing::Temporal,
    ] {
        let Some(mut stage) = Stage::new(
            (160, 160),
            Settings {
                anti_aliasing,
                ..airy()
            },
        ) else {
            return;
        };
        let wall = stage.plate(Vec2::splat(60.0), [40, 40, 40, 255]);
        let instances = [thing(1, wall, at(0.0, 0.0, 40.0))];
        let emitters = [Emitter::new(
            1,
            &EmitterTemplate::STEAM,
            north_at(0.0, -4.0, 20.0),
        )];
        let frame = Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        };
        let clean = run(&mut stage, &frame, 0.2);
        let smoking = Frame {
            particles: from(&emitters),
            ..frame
        };
        let early = run(&mut stage, &smoking, 0.4);
        let late = go_on(&mut stage, &smoking, 1.6);
        late.save(&format!("steam {anti_aliasing:?}"));
        let (early, late) = (change(&early, &clean, 12), change(&late, &clean, 12));
        assert!(early.1 > 30 && late.1 > 2 * early.1, "{early:?} {late:?}");
        assert!(late.0.y < early.0.y - 5.0, "it rises: {early:?} {late:?}");
        assert!((late.0.x - 80.0).abs() < 12.0, "{late:?}");
        // the valve is closed: the last puff is gone after 4 s
        let after = go_on(&mut stage, &frame, 4.3);
        assert!(
            change(&after, &clean, 6).1 < 20,
            "{:?}",
            change(&after, &clean, 6)
        );
    }
}

#[test]
fn the_nearer_smoke_hides_the_farther_whoever_is_told_of_first() {
    let Some(mut stage) = Stage::new((96, 96), airy()) else {
        return;
    };
    let (red, blue) = (
        kept(still(Vec3::new(0.9, 0.05, 0.05))),
        kept(still(Vec3::new(0.05, 0.05, 0.9))),
    );
    let mut middle = |first: (&'static EmitterTemplate, f64), second: (&'static EmitterTemplate, f64)| {
        let emitters = [
            Emitter::new(1, first.0, north_at(0.0, 0.0, first.1)),
            Emitter::new(2, second.0, north_at(0.0, 0.0, second.1)),
        ];
        let frame = Frame {
            camera: north(),
            sky: noon(),
            particles: from(&emitters),
            ..Frame::default()
        };
        run(&mut stage, &frame, 1.0).middle()
    };
    assert!(is_red(middle((red, 5.0), (blue, 7.0))));
    assert!(is_red(middle((blue, 7.0), (red, 5.0))));
    assert!(is_blue(middle((red, 7.0), (blue, 5.0))));
}

#[test]
fn a_pause_stands_still() {
    let Some(mut stage) = Stage::new((96, 96), airy()) else {
        return;
    };
    let emitters = [Emitter::new(
        1,
        &EmitterTemplate::STEAM,
        north_at(0.0, -3.0, 12.0),
    )];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        particles: from(&emitters),
        ..Frame::default()
    };
    run(&mut stage, &frame, 1.5);
    let mut paused = || {
        // the clock stands too
        let time = stage.time;
        stage.renderer.render(
            &Frame {
                time,
                elapsed: 0.0,
                ..frame
            },
            &stage.target.target(),
        );
        // before the tone mapping, which has a noise of its own in every frame
        let pictures = stage.renderer.pictures().expect("a frame was drawn");
        (stage.layer(pictures.colour, 8), stage.layer(pictures.reactive, 1))
    };
    let first = paused();
    assert!(
        first.1.iter().filter(|share| **share > 10).count() > 100,
        "there is smoke"
    );
    for _ in 0..5 {
        assert!(paused() == first, "neither the places nor the order change");
    }
}

#[test]
fn wind_and_trains_take_it_along() {
    let Some(mut stage) = Stage::new((160, 96), airy()) else {
        return;
    };
    let smoke = kept(EmitterTemplate {
        opacity_change: rsz_render::particles::Change {
            step: -0.2,
            min: 0.0,
            max: 1.0,
        },
        ..still(Vec3::splat(0.9))
    });
    let wall = stage.plate(Vec2::splat(60.0), [40, 40, 40, 255]);
    let instances = [thing(1, wall, at(0.0, 0.0, 30.0))];
    let emitters = [Emitter::new(1, smoke, north_at(0.0, 0.0, 20.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    let clean = run(&mut stage, &frame, 0.1);
    let mut middle = |wind: f32, passing: &[Passing]| {
        let picture = run(
            &mut stage,
            &Frame {
                weather: Weather {
                    wind: Vec2::new(wind, 0.0),
                    ..Weather::default()
                },
                particles: ParticleInput {
                    passing,
                    ..from(&emitters)
                },
                ..frame
            },
            3.0,
        );
        change(&picture, &clean, 12)
    };
    let calm = middle(0.0, &[]);
    assert!(calm.1 > 50 && (calm.0.x - 80.0).abs() < 4.0, "{calm:?}");
    // the wind blows to the west, which is on the left
    let windy = middle(6.0, &[]);
    assert!(windy.0.x < calm.0.x - 5.0, "{windy:?} {calm:?}");
    // a train goes to the east behind it
    let train = Passing::new(
        9,
        north_at(0.0, -2.0, 22.5),
        Vec3::NEG_X,
        25.0,
        Vec3::new(40.0, 3.0, 4.0),
    );
    let pushed = middle(0.0, &[train]);
    assert!(pushed.0.x > calm.0.x + 8.0, "{pushed:?} {calm:?}");
}

#[test]
fn it_is_lit_by_what_is_around() {
    let Some(mut stage) = Stage::new((96, 96), airy()) else {
        return;
    };
    let white = kept(still(Vec3::splat(0.9)));
    let roof = stage.colour([90, 90, 90, 255]);
    let roof = stage.model("roof", floor(30.0), roof);
    let emitters = [Emitter::new(1, white, north_at(0.0, 0.0, 6.0))];
    let mut shoot = |sky, lamps: &[Lamp], instances: &[Instance]| {
        let frame = Frame {
            camera: north(),
            sky,
            lamps,
            instances,
            particles: from(&emitters),
            ..Frame::default()
        };
        run(&mut stage, &frame, 1.0).middle()
    };
    let day = shoot(noon(), &[], &[]);
    let shaded = shoot(noon(), &[], &[thing(1, roof, at(0.0, 5.0, 6.0))]);
    let dark = shoot(night(), &[], &[]);
    let lamp = Lamp {
        position: DVec3::new(1.5, 1.0, 4.0),
        colour: Vec3::new(6.0, 0.4, 0.3),
        ..Lamp::default()
    };
    let lamplit = shoot(night(), &[lamp], &[]);
    let sum = |colour: [i32; 3]| colour.iter().sum::<i32>();
    println!("sun {day:?}, under a roof {shaded:?}, night {dark:?}, red lamp {lamplit:?}");
    assert!(sum(day) > sum(shaded) + 60, "{day:?} {shaded:?}");
    assert!(sum(shaded) > sum(dark) + 100, "{shaded:?} {dark:?}");
    assert!(is_red(lamplit), "{lamplit:?}");
}

/// Where a cloud goes through the ground there is no line.
#[test]
fn it_fades_where_it_meets_things() {
    let line = |soft: f32| {
        let settings = airy();
        let settings = Settings {
            particles: ParticleSettings {
                soft,
                ..settings.particles.clone()
            },
            ..settings
        };
        let mut stage = Stage::new((160, 160), settings)?;
        let ground = stage.plate(Vec2::new(60.0, 60.0), [40, 40, 40, 255]);
        // a wall on the left half of the picture which stands in the middle of the smoke
        let half = stage.plate(Vec2::new(20.0, 60.0), [40, 40, 40, 255]);
        let instances = [
            thing(1, ground, at(0.0, 0.0, 40.0)),
            thing(2, half, at(20.0, 0.0, 10.0)),
        ];
        let smoke = kept(EmitterTemplate {
            size: [4.0, 4.0],
            ..still(Vec3::splat(0.9))
        });
        let emitters = [Emitter::new(1, smoke, north_at(0.0, 0.0, 9.8))];
        let frame = Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            particles: from(&emitters),
            ..Frame::default()
        };
        let picture = run(&mut stage, &frame, 1.0);
        picture.save(&format!("soft {soft}"));
        // the smoke on the wall right behind it, against that in the open
        Some((picture.average(68..78, 75..85), picture.average(82..92, 75..85)))
    };
    let (Some(hard), Some(soft)) = (line(0.0), line(1.0)) else {
        return;
    };
    println!("on the wall and beside it: cut {hard:?}, soft {soft:?}");
    assert!(
        soft.0 < hard.0 * 0.85,
        "the wall comes through: {soft:?} {hard:?}"
    );
    assert!(
        (soft.1 - hard.1).abs() < 12.0,
        "far before what is behind nothing changes"
    );
}

#[test]
fn an_arc_lights_the_night_and_sparks_fall() {
    let Some(mut stage) = Stage::new((160, 160), airy()) else {
        return;
    };
    let wall = stage.plate(Vec2::splat(60.0), [150, 150, 150, 255]);
    let instances = [thing(1, wall, at(0.0, 0.0, 14.0))];
    let frame = Frame {
        camera: north(),
        sky: night(),
        instances: &instances,
        ..Frame::default()
    };
    let dark = run(&mut stage, &frame, 0.2);
    let arcs = [ElectricArc {
        id: 3,
        position: DVec3::new(0.0, 2.0, 12.0),
        velocity: Vec3::ZERO,
        strength: 1.0,
        sparks: None,
    }];
    let burning = run(
        &mut stage,
        &Frame {
            particles: ParticleInput {
                arcs: &arcs,
                ..ParticleInput::default()
            },
            ..frame
        },
        0.6,
    );
    burning.save("arc");
    // bluish light on the wall beside it
    let beside = burning.pixel(120, 80);
    assert!(burning.average(0..160, 0..160) > dark.average(0..160, 0..160) + 60.0);
    assert!(beside[2] > beside[0] + 10, "{beside:?}");
    // the arc is over: the sparks still fly for a moment, then nothing is left
    let after = go_on(&mut stage, &frame, 0.14);
    let (middle, count) = change(&after, &dark, 30);
    assert!(count > 10, "{count}");
    assert!(middle.y > 40.0, "they fall: {middle}");
    let end = go_on(&mut stage, &frame, 1.6);
    assert!(change(&end, &dark, 6).1 < 5);
}

#[test]
fn a_roof_keeps_the_rain_out_and_drops_splash_beside_it() {
    let changed = |cover: u32, roofed: bool, splashes: u32| {
        let settings = airy();
        let settings = Settings {
            precipitation: if splashes > 0 { 1 } else { 20_000 },
            particles: ParticleSettings {
                cover,
                splashes,
                ..settings.particles.clone()
            },
            ..settings
        };
        let mut stage = Stage::new((160, 160), settings)?;
        let grey = stage.colour([60, 60, 60, 255]);
        let wide = stage.model("floor", floor(100.0), grey);
        let roof = stage.model("roof", floor(40.0), grey);
        let mut instances = vec![thing(1, wide, at(0.0, -1.6, 0.0))];
        if roofed {
            instances.push(thing(2, roof, at(0.0, 6.0, 0.0)));
        }
        let frame = Frame {
            camera: Camera::looking_at(DVec3::ZERO, DVec3::new(0.0, -0.4, 1.0)),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        };
        let dry = run(&mut stage, &frame, 0.2);
        let wet = run(
            &mut stage,
            &Frame {
                weather: Weather {
                    rain: 1.0,
                    wind: Vec2::new(6.0, 0.0),
                    ..Weather::default()
                },
                ..frame
            },
            0.5,
        );
        wet.save(&format!("rain cover {cover} roof {roofed} splashes {splashes}"));
        Some(change(&wet, &dry, 5).1)
    };
    let Some(open) = changed(512, false, 0) else {
        return;
    };
    let (under, through) = (changed(512, true, 0), changed(0, true, 0));
    let (splashes, none) = (changed(512, false, 20_000), changed(512, true, 20_000));
    println!("open {open}, under a roof {under:?}, without the picture from above {through:?}");
    println!("splashes {splashes:?}, under a roof {none:?}");
    assert!(open > 500, "{open}");
    assert!(under.is_some_and(|count| count < 10), "{under:?}");
    assert!(through.is_some_and(|count| count > 300), "{through:?}");
    assert!(splashes.is_some_and(|count| count > 200), "{splashes:?}");
    assert!(none.is_some_and(|count| count < 10), "{none:?}");
}

#[test]
fn trains_whirl_up_snow_and_leaves() {
    let Some(mut stage) = Stage::new((160, 96), airy()) else {
        return;
    };
    let grey = stage.colour([60, 60, 60, 255]);
    let ground = stage.model("ground", floor(200.0), grey);
    let instances = [thing(1, ground, at(0.0, -2.0, 0.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    let clean = run(&mut stage, &frame, 0.1);
    let mut whirled = |speed: f32, snow: f32, leaves: f32| {
        let vehicle = Passing {
            snow,
            leaves,
            ..Passing::new(
                9,
                north_at(0.0, -1.8, 18.0),
                Vec3::X,
                speed,
                Vec3::new(20.0, 3.0, 4.0),
            )
        };
        let picture = run(
            &mut stage,
            &Frame {
                particles: ParticleInput {
                    passing: &[vehicle],
                    ..ParticleInput::default()
                },
                ..frame
            },
            1.5,
        );
        picture.save(&format!("whirled {speed} {snow} {leaves}"));
        change(&picture, &clean, 8).1
    };
    assert_eq!(whirled(0.0, 1.0, 1.0), 0, "a standing one doesn't");
    assert_eq!(whirled(30.0, 0.0, 0.0), 0, "nor on a clean track");
    let (snow, leaves) = (whirled(30.0, 1.0, 0.0), whirled(30.0, 0.0, 1.0));
    println!("snow {snow}, leaves {leaves}");
    assert!(snow > 800 && leaves > 40, "{snow} {leaves}");
}

#[test]
fn it_looks_the_same_far_from_the_origin_and_on_the_way_there() {
    let Some(mut stage) = Stage::new((96, 96), airy()) else {
        return;
    };
    let smoke = kept(still(Vec3::splat(0.9)));
    let mut shoot = |origin: DVec3, moving: f64| {
        let mut last = None;
        for step in 0..60 {
            // the camera and the smoke go past the place where the origin of the store moves
            let here = origin + DVec3::X * (moving * f64::from(step));
            let emitters = [Emitter {
                carried: Vec3::X * (moving as f32 / STEP),
                ..Emitter::new(1, smoke, here + DVec3::Z * 6.0)
            }];
            stage.draw(&Frame {
                camera: Camera {
                    position: here,
                    ..north()
                },
                sky: noon(),
                elapsed: STEP,
                cut: step == 0,
                particles: from(&emitters),
                ..Frame::default()
            });
            last = Some(stage.read());
        }
        last.expect("frames were drawn").average(38..58, 38..58)
    };
    let near = shoot(DVec3::ZERO, 0.0);
    let far = shoot(DVec3::new(120_000.0, 300.0, -90_000.0), 0.0);
    assert!((near - far).abs() < 12.0, "{near} {far}");
    let moving = shoot(DVec3::new(990.0, 0.0, 0.0), 1.0);
    assert!(moving > 0.6 * near, "{near} {moving}");
}

#[test]
fn nothing_is_drawn_when_it_is_off_or_there_is_nothing() {
    let settings = airy();
    let off = Settings {
        precipitation: 0,
        particles: ParticleSettings {
            puffs: 0,
            ..settings.particles.clone()
        },
        ..settings
    };
    let Some(mut stage) = Stage::new((64, 64), off) else {
        return;
    };
    let emitters = [Emitter::new(1, &EmitterTemplate::STEAM, north_at(0.0, -1.0, 6.0))];
    let quiet = Frame {
        camera: north(),
        sky: noon(),
        ..Frame::default()
    };
    let loud = Frame {
        particles: from(&emitters),
        weather: Weather {
            rain: 1.0,
            ..Weather::default()
        },
        ..quiet
    };
    let without = run(&mut stage, &quiet, 0.5);
    let with = run(&mut stage, &loud, 0.5);
    // the rain makes the air a little hazy, no more
    assert!(with.changed(&without, 12) < 5, "{}", with.changed(&without, 12));
    // on, but nothing smokes: no pass has its name
    stage.renderer.set_settings(airy());
    if stage.renderer.measure(true) {
        run(&mut stage, &quiet, 0.5);
        stage
            .renderer
            .gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the card answers");
        run(&mut stage, &quiet, 0.1);
        let times = stage.renderer.times().expect("the frames were measured");
        assert_eq!(times.of("particles"), 0.0, "{times:?}");
    }
    let smoking = run(&mut stage, &loud, 0.5);
    assert!(smoking.changed(&without, 12) > 100);
}

#[test]
fn a_card_which_takes_few_textures_draws_it_too() {
    let options = GpuOptions {
        modest: true,
        ..GpuOptions::default()
    };
    let Ok(gpu) = Gpu::headless(&options) else {
        println!("SKIPPED, there is no graphics card to draw on");
        return;
    };
    let mut stage = Stage {
        renderer: Renderer::new(&gpu, airy()),
        target: capture::Offscreen::new(&gpu, 96, 96),
        time: 5.0,
    };
    let emitters = [Emitter::new(
        1,
        kept(still(Vec3::splat(0.9))),
        north_at(0.0, 0.0, 6.0),
    )];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        ..Frame::default()
    };
    let clean = run(&mut stage, &frame, 0.1);
    let picture = run(
        &mut stage,
        &Frame {
            particles: from(&emitters),
            weather: Weather {
                rain: 0.5,
                ..Weather::default()
            },
            ..frame
        },
        1.0,
    );
    assert!(change(&picture, &clean, 10).1 > 200);
}

#[path = "particles/installation.rs"]
mod installation;
#[allow(dead_code, reason = "the example `view-model` takes the rest")]
#[path = "../examples/support/installation.rs"]
mod loader;
#[path = "particles/scenes.rs"]
mod scenes;

/// In a pause drops and smoke stay where they are, though there are pictures all the time.
#[test]
fn nothing_falls_or_rises_while_the_world_stands() {
    let Some(mut stage) = Stage::new((160, 90), airy()) else {
        return;
    };
    let wall = stage.plate(Vec2::splat(30.0), [30, 30, 30, 255]);
    let instances = [thing(1, wall, at(0.0, 0.0, 25.0))];
    let smoke = [Emitter::new(
        7,
        &EmitterTemplate::STEAM,
        DVec3::new(0.0, -3.0, 12.0),
    )];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        time: 100.0,
        elapsed: STEP,
        instances: &instances,
        weather: Weather {
            rain: 1.0,
            ..Weather::default()
        },
        particles: from(&smoke),
        ..Frame::default()
    };
    run(&mut stage, &frame, 3.0);
    // the clock of the world is the one of the application: it stands, too
    let mut pictures = |stands: bool, count: u32| {
        for _ in 0..count {
            let frame = Frame { stands, ..frame };
            stage.renderer.render(&frame, &stage.target.target());
        }
        stage.read()
    };
    let before = pictures(true, 2);
    let paused = pictures(true, 60);
    let after = pictures(false, 60);
    let [stood, went] = [&paused, &after].map(|picture| picture.changed(&before, 10));
    println!("{stood} pixels in a pause of 2 s, {went} in 2 s without one");
    assert!(went > 500, "it rains and smokes: {went}");
    assert!(stood < went / 50, "{stood} pixels in a pause, {went} without one");
}
