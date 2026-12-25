// SPDX-License-Identifier: MPL-2.0
//! Several pictures in one frame, and going on without what the driver crashed on.

mod common;

use std::sync::{Arc, Mutex};

use common::*;
use glam::{DQuat, DVec3, Vec2, Vec3};
use rsz_render::capture::Offscreen;
use rsz_render::frame::{Instance, Lamp, SubmodelState, Weather};
use rsz_render::*;

/// Ground, a red plate to the north and a green one to the south, each with a shadow, and a blue one to the west.
fn around(stage: &mut Stage) -> Vec<Instance> {
    let ground = stage.colour([130, 130, 130, 255]);
    let ground = stage.model("ground", floor(300.0), ground);
    let red = stage.plate(Vec2::new(1.5, 1.5), [220, 40, 40, 255]);
    let green = stage.plate(Vec2::new(1.5, 1.5), [40, 200, 40, 255]);
    let blue = stage.plate(Vec2::new(1.5, 1.5), [40, 40, 220, 255]);
    let turned = |angle: f64, x: f64, z: f64| at(x, 0.0, z) * glam::DMat4::from_rotation_y(angle);
    vec![
        thing(1, ground, at(0.0, -2.0, 0.0)),
        thing(2, red, turned(0.0, 0.0, 10.0)),
        thing(3, green, turned(std::f64::consts::PI, 0.0, -10.0)),
        thing(4, blue, turned(std::f64::consts::FRAC_PI_2, 10.0, 0.0)),
    ]
}

fn image(target: &Offscreen, gpu: &Gpu) -> Picture {
    let image = target.read(gpu).expect("the picture is read back");
    Picture {
        width: image.width as usize,
        height: image.height as usize,
        rgba: image.rgba,
    }
}

fn south() -> Camera {
    Camera::looking_at(DVec3::ZERO, DVec3::NEG_Z)
}

/// Draws frames with two more pictures: to the south, and to the west in half of the size.
fn three(stage: &mut Stage, instances: &[Instance], frames: usize) -> [Picture; 3] {
    let gpu = stage.renderer.gpu.clone();
    let others = [Offscreen::new(&gpu, 160, 90), Offscreen::new(&gpu, 80, 80)];
    for number in 0..frames {
        stage.time += 1.0 / 60.0;
        let frame = Frame {
            camera: north(),
            sky: noon(),
            time: stage.time,
            instances,
            cut: number == 0,
            ..Frame::default()
        };
        let views = [
            ExtraView::new(1, south(), ViewTarget::Picture(others[0].target())),
            ExtraView::new(
                2,
                Camera::looking_at(DVec3::ZERO, DVec3::X),
                ViewTarget::Picture(others[1].target()),
            ),
        ];
        stage
            .renderer
            .render_views(&frame, &stage.target.target(), &views);
    }
    [stage.read(), image(&others[0], &gpu), image(&others[1], &gpu)]
}

#[test]
fn each_picture_shows_its_side_of_the_world_with_its_shadows() {
    for anti_aliasing in [
        AntiAliasing::None,
        AntiAliasing::Samples(4),
        AntiAliasing::Temporal,
    ] {
        let settings = Settings {
            anti_aliasing,
            ..plain_settings()
        };
        let Some(mut stage) = Stage::new((160, 90), settings) else {
            return;
        };
        let instances = around(&mut stage);
        let [front, back, side] = three(&mut stage, &instances, 6);
        for (name, picture) in [("front", &front), ("back", &back), ("side", &side)] {
            picture.save(&format!("views {anti_aliasing:?} {name}"));
        }
        assert!(is_red(front.middle()), "{:?}", front.middle());
        assert!(is_green(back.middle()), "{:?}", back.middle());
        assert!(is_blue(side.middle()), "{:?}", side.middle());
        // the pictures of one place alone are the same, but for their maps of the shadows
        let alone = |stage: &mut Stage, camera: Camera| {
            for number in 0..6 {
                stage.draw(&Frame {
                    camera,
                    sky: noon(),
                    instances: &instances,
                    cut: number == 0,
                    ..Frame::default()
                });
            }
            stage.read()
        };
        for (camera, picture) in [(north(), &front), (south(), &back)] {
            let own = alone(&mut stage, camera);
            let off = own.changed(picture, 12);
            assert!(off < 160 * 90 / 60, "{anti_aliasing:?}: {off} pixels differ");
        }
    }
}

#[test]
fn both_eyes_see_the_same_exposure_and_what_moves() {
    let settings = Settings {
        auto_exposure: true,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((160, 160), settings) else {
        return;
    };
    let mut instances = around(&mut stage);
    let gpu = stage.renderer.gpu.clone();
    let right = Offscreen::new(&gpu, 160, 160);
    let eye = |x: f64| Camera {
        position: DVec3::new(x, 0.0, 0.0),
        ..north().of_slopes(-0.5, 0.5, -0.5, 0.5)
    };
    for number in 0..20 {
        instances[1].transform = at(f64::from(number) * 0.05, 0.0, 10.0);
        stage.time += 1.0 / 60.0;
        let frame = Frame {
            camera: eye(0.032),
            sky: noon(),
            time: stage.time,
            instances: &instances,
            cut: number == 0,
            ..Frame::default()
        };
        let other = ExtraView::new(7, eye(-0.032), ViewTarget::Picture(right.target()));
        stage
            .renderer
            .render_views(&frame, &stage.target.target(), &[other]);
    }
    let (left, right) = (stage.read(), image(&right, &gpu));
    left.save("eye left");
    right.save("eye right");
    // what is far looks the same to both
    let sky = |picture: &Picture| picture.average(0..160, 0..30);
    assert!(
        (sky(&left) - sky(&right)).abs() < 1.5,
        "{} {}",
        sky(&left),
        sky(&right)
    );
    // what is near lies elsewhere
    let edge = |picture: &Picture| (0..160).find(|&x| is_red(picture.pixel(x, 80)));
    let (a, b) = (edge(&left).expect("seen"), edge(&right).expect("seen"));
    assert!(a >= b && a - b <= 4, "{a} {b}");
    // the thing has moved in the picture of the first eye as it did in the frame
    let moved = stage.motion(70, 80);
    assert!(moved.x.abs() > 0.002, "{moved}");
}

#[test]
fn a_mirror_is_a_canvas_on_a_thing() {
    let Some(mut stage) = Stage::new((160, 160), plain_settings()) else {
        return;
    };
    let mut instances = around(&mut stage);
    // a mirror 2 m to the north, which looks back over the shoulder
    let canvas = stage.renderer.resources.canvas(128, 128);
    let black = stage.colour([5, 5, 5, 255]);
    let mut mesh = plate(Vec2::splat(0.4));
    for corner in &mut mesh.0 {
        // the picture is seen from behind the glass: turned round it is that of a mirror. Its first row is the top
        corner.uv = Vec2::new(1.0 - corner.uv.x, 1.0 - corner.uv.y);
    }
    let mirror = stage.model("mirror", mesh, black);
    let states = [SubmodelState {
        screen: Some(canvas),
        ..SubmodelState::default()
    }];
    let centre = DVec3::new(0.0, 0.0, 2.0);
    instances.push(Instance {
        states: states.into(),
        ..thing(9, mirror, at(centre.x, centre.y, centre.z))
    });
    let turned: DQuat = south().rotation;
    let camera = Camera::in_mirror(DVec3::ZERO, centre, turned, Vec2::splat(0.4)).expect("before it");
    for number in 0..5 {
        let frame = Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            cut: number == 0,
            ..Frame::default()
        };
        let view = ExtraView {
            scale: 1.0,
            range: 0.7,
            ..ExtraView::new(3, camera, ViewTarget::Canvas(canvas))
        };
        stage
            .renderer
            .render_views(&frame, &stage.target.target(), &[view]);
    }
    let picture = stage.read();
    picture.save("mirror");
    // the green plate 10 m behind the eye fills most of the mirror
    assert!(is_green(picture.middle()), "{:?}", picture.middle());
    assert!(
        is_red(picture.pixel(80 - 24, 80)) || is_red(picture.pixel(80 + 24, 80)) || !is_red(picture.middle())
    );
}

#[test]
fn effects_go_on_as_if_there_was_one_picture() {
    // all effects on, rain and lamps: a second picture must not hurry, stop or empty anything in the first
    let settings = Settings {
        anti_aliasing: AntiAliasing::Samples(4),
        upload_bytes: 1 << 30,
        auto_exposure: false,
        ..Settings::of(Quality::High)
    };
    let mut pictures = Vec::new();
    for with in [false, true] {
        let Some(mut stage) = Stage::new((240, 136), settings.clone()) else {
            return;
        };
        let instances = around(&mut stage);
        let gpu = stage.renderer.gpu.clone();
        let other = Offscreen::new(&gpu, 100, 100);
        let lamps: Vec<Lamp> = (0..4)
            .map(|number| Lamp {
                position: DVec3::new(f64::from(number) * 3.0 - 4.0, 3.0, 8.0),
                colour: Vec3::new(8.0, 6.0, 3.0),
                range: 15.0,
                shadows: true,
                ..Lamp::default()
            })
            .collect();
        for number in 0..40 {
            stage.time += 1.0 / 60.0;
            let frame = Frame {
                camera: north(),
                sky: night(),
                time: stage.time,
                instances: &instances,
                lamps: &lamps,
                weather: Weather {
                    rain: 0.6,
                    wetness: 0.8,
                    ..Weather::default()
                },
                cut: number == 0,
                ..Frame::default()
            };
            let view = ExtraView {
                own_exposure: true,
                ..ExtraView::new(5, south(), ViewTarget::Picture(other.target()))
            };
            let views = if with { &[view][..] } else { &[] };
            stage.renderer.render_views(&frame, &stage.target.target(), views);
        }
        pictures.push(stage.read());
    }
    pictures[0].save("one picture");
    pictures[1].save("one of two pictures");
    // the maps of the shadows lie around the camera with another one, so edges of shadows may differ
    let off = pictures[0].changed(&pictures[1], 25);
    assert!(off < 240 * 136 / 50, "{off} pixels differ");
}

/// A guard which remembers what it was asked for, and says of some things that the driver crashed on them.
#[derive(Debug)]
struct Watch {
    crashed: Vec<&'static str>,
    asked: Mutex<Vec<String>>,
    now: Mutex<Option<String>>,
}

impl DriverGuard for Watch {
    fn run(&self, key: &str, make: &mut dyn FnMut()) -> bool {
        self.asked
            .lock()
            .expect("no test failed with it")
            .push(key.to_owned());
        if self.crashed.iter().any(|name| key.starts_with(name)) {
            return false;
        }
        let mut now = self.now.lock().expect("no test failed with it");
        assert!(now.is_none(), "one thing at a time: {now:?} and {key}");
        *now = Some(key.to_owned());
        drop(now);
        make();
        *self.now.lock().expect("no test failed with it") = None;
        true
    }
}

fn guarded(crashed: Vec<&'static str>) -> Option<(Gpu, Arc<Watch>)> {
    let watch = Arc::new(Watch {
        crashed,
        asked: Mutex::default(),
        now: Mutex::default(),
    });
    let guard: Arc<dyn DriverGuard> = watch.clone();
    let options = GpuOptions {
        guard: Some(guard),
        ..GpuOptions::default()
    };
    Gpu::headless(&options).ok().map(|gpu| (gpu, watch))
}

/// A picture of the four plates in the rain.
fn drawn(gpu: &Gpu, settings: Settings) -> (Picture, Vec<&'static str>) {
    let mut stage = Stage {
        renderer: Renderer::new(gpu, settings),
        target: Offscreen::new(gpu, 120, 68),
        time: 50.0,
    };
    let instances = around(&mut stage);
    let picture = stage.shoot(&Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        weather: Weather {
            rain: 0.4,
            wetness: 0.5,
            ..Weather::default()
        },
        ..Frame::default()
    });
    (picture, stage.renderer.left_out().to_vec())
}

#[test]
fn what_is_made_is_told_first() {
    let Some((gpu, watch)) = guarded(Vec::new()) else {
        return;
    };
    let mut stage = Stage {
        renderer: Renderer::new(&gpu, Settings::of(Quality::High)),
        target: Offscreen::new(&gpu, 64, 64),
        time: 0.0,
    };
    assert!(stage.renderer.left_out().is_empty());
    let count = || watch.asked.lock().expect("no test failed with it").len();
    let first = count();
    let asked = watch.asked.lock().expect("no test failed with it").clone();
    for name in ["scene ", "picture ", "ground ", "windscreen ", "sky volume "] {
        assert!(
            asked.iter().any(|key| key.starts_with(name)),
            "{name} in {asked:?}"
        );
    }
    // the same settings again make nothing, others only what is new
    let settings = stage.renderer.settings().clone();
    stage.renderer.set_settings(settings.clone());
    assert_eq!(count(), first);
    stage.renderer.set_settings(Settings {
        render_scale: 0.9,
        ..settings
    });
    assert_eq!(count(), first);
}

#[test]
fn what_crashed_is_left_out_and_the_rest_goes_on() {
    let settings = Settings {
        upload_bytes: 1 << 30,
        ..Settings::of(Quality::High)
    };
    for (crashed, expected) in [
        (vec!["windscreen", "ground"], vec!["ground", "windscreen"]),
        (vec!["upscaling"], vec!["upscaling"]),
        (vec!["picture"], vec!["picture"]),
    ] {
        let Some((gpu, _)) = guarded(crashed) else { return };
        let (picture, left_out) = drawn(&gpu, settings.clone());
        assert_eq!(left_out, expected);
        assert!(is_red(picture.middle()), "{expected:?}: {:?}", picture.middle());
    }
    // even when not a single program of the scene can be made with its effects
    let Some((gpu, _)) = guarded(vec!["scene"]) else {
        return;
    };
    let (picture, left_out) = drawn(&gpu, settings);
    assert!(left_out.len() >= 8, "{left_out:?}");
    assert!(is_red(picture.middle()), "{:?}", picture.middle());
}

#[test]
fn a_slow_frame_draws_less_far() {
    let mut settings = plain_settings();
    settings.upscaling.frame_time = Some(10.0);
    settings.upscaling.least_scale = 1.0;
    let Some(mut stage) = Stage::new((64, 64), settings) else {
        return;
    };
    let instances = around(&mut stage);
    let mut range = 1.0;
    let mut run = |work: f32, frames: usize| {
        for _ in 0..frames {
            let stats = stage.draw(&Frame {
                camera: north(),
                sky: noon(),
                elapsed: 0.5,
                instances: &instances,
                upscaling: rsz_render::upscaling::UpscalingInput {
                    work,
                    ..Default::default()
                },
                ..Frame::default()
            });
            range = stats.range;
        }
        range
    };
    assert!((run(50.0, 8) - 0.8).abs() < 0.06);
    assert_eq!(run(50.0, 60), 0.5);
}

#[test]
fn retry_effects_restores_left_out_effect() {
    #[derive(Debug)]
    struct SwitchGuard {
        block: Mutex<bool>,
    }
    impl DriverGuard for SwitchGuard {
        fn run(&self, key: &str, make: &mut dyn FnMut()) -> bool {
            if *self.block.lock().expect("lock") && key.starts_with("picture ") {
                return false;
            }
            make();
            true
        }
    }
    let guard = Arc::new(SwitchGuard {
        block: Mutex::new(true),
    });
    let options = GpuOptions {
        guard: Some(Arc::clone(&guard) as Arc<dyn DriverGuard>),
        ..GpuOptions::default()
    };
    let Ok(gpu) = Gpu::headless(&options) else {
        return;
    };
    let settings = Settings::of(Quality::High);
    let mut renderer = Renderer::new(&gpu, settings.clone());
    assert_eq!(renderer.left_out(), ["picture"]);
    *guard.block.lock().expect("lock") = false;
    renderer.retry_effects(settings);
    assert!(renderer.left_out().is_empty());
}
