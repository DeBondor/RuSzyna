// SPDX-License-Identifier: MPL-2.0
//! The picture between two drawn ones: src/between.

mod common;
#[path = "between/scenes.rs"]
mod scenes;
#[path = "upscaling/scenes.rs"]
#[allow(dead_code, reason = "the tests of the upscaler take the rest")]
mod subjects;

use common::*;
use glam::{Vec2, Vec4};
use rsz_render::capture::{Offscreen, read_texture};
use rsz_render::overlay::{Overlay, Rect};
use rsz_render::*;
use scenes::{Moving, SCENES, Scene};
use subjects::Subject;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Whether Apple's MetalFX makes the pictures: each way this system may have. It isn't on every Mac, and ours takes its place there.
const WAYS: &[bool] = if cfg!(target_os = "macos") {
    &[false, true]
} else {
    &[false]
};

fn with_pairs(metalfx: bool) -> Settings {
    Settings {
        anti_aliasing: AntiAliasing::Samples(4),
        frame_generation: true,
        metalfx_frames: metalfx,
        ..plain_settings()
    }
}

/// Draws a frame into the pair. Returns whether there is a picture between.
fn draw(stage: &mut Stage, size: (u32, u32), wanted: bool, frame: &Frame<'_>) -> bool {
    let pair = stage.renderer.pair(size, FORMAT, wanted).expect("the card can");
    let target = Target {
        view: &pair.drawn,
        format: pair.format,
        size: pair.size,
    };
    stage.renderer.render(frame, &target);
    stage.renderer.has_made()
}

/// Both pictures of the pair: the made one and the drawn one.
fn read(stage: &mut Stage, size: (u32, u32)) -> [Picture; 2] {
    stage.renderer.settle();
    // to ask for it again only names the next target
    let pair = stage.renderer.pair(size, FORMAT, false).expect("the card can");
    [&pair.made, &pair.drawn].map(|view| Picture {
        width: size.0 as usize,
        height: size.1 as usize,
        rgba: read_texture(&stage.renderer.gpu, view.texture(), 4).expect("a page is read back"),
    })
}

/// A red plate on grey, `x` metres to the west.
fn with_plate<R>(models: [ModelId; 2], x: f64, cut: bool, then: impl FnOnce(&Frame<'_>) -> R) -> R {
    let instances = [
        thing(1, models[0], at(0.0, 0.0, 14.0)),
        thing(2, models[1], at(x, 0.0, 10.0)),
    ];
    then(&Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        cut,
        ..Frame::default()
    })
}

fn plates(stage: &mut Stage) -> [ModelId; 2] {
    [
        stage.plate(Vec2::new(40.0, 20.0), [120, 120, 120, 255]),
        stage.plate(Vec2::new(1.0, 1.0), [230, 20, 20, 255]),
    ]
}

/// Where the middle of the red things is, pixels, and how many pixels they have.
fn red_middle(picture: &Picture) -> (Vec2, usize) {
    let all = (0..picture.height).flat_map(|y| (0..picture.width).map(move |x| (x, y)));
    let reds: Vec<Vec2> = all
        .filter(|&(x, y)| is_red(picture.pixel(x, y)))
        .map(|(x, y)| Vec2::new(x as f32, y as f32))
        .collect();
    (reds.iter().sum::<Vec2>() / reds.len().max(1) as f32, reds.len())
}

#[test]
fn what_moves_evenly_stands_in_the_middle() {
    WAYS.iter().for_each(|&metalfx| moves_evenly(metalfx));
}

fn moves_evenly(metalfx: bool) {
    let size = (320, 180);
    // metres from frame to frame: 2, 6 and 22 pixels at that distance, and nothing
    for step in [0.0, 0.1, 0.28, 1.0] {
        let Some(mut stage) = Stage::new((8, 8), with_pairs(metalfx)) else {
            return;
        };
        let models = plates(&mut stage);
        let mut last = None;
        // with a cut in the middle, and later a frame before which none is wanted
        for number in 0..16 {
            let (x, cut) = (3.0 - f64::from(number % 8) * step, number % 8 == 0);
            let wanted = number != 10;
            let made = with_plate(models, x, cut, |frame| draw(&mut stage, size, wanted, frame));
            assert_eq!(made, wanted && !cut, "the first frame has nothing to go on from");
            let [between, drawn] = read(&mut stage, size);
            let here = red_middle(&drawn);
            if let Some((before, count)) = last
                && made
            {
                let (middle, size) = red_middle(&between);
                let wanted = (before + here.0) * 0.5;
                println!(
                    "{metalfx} step {step} m: from {before} to {}, made at {middle}, wanted {wanted}; {size} pixels for {count}",
                    here.0
                );
                assert!(middle.distance(wanted) < 0.35, "{middle} {wanted}");
                assert!(size.abs_diff(count) * 20 < count, "{size} for {count}");
            }
            last = Some(here);
        }
    }
}

/// Decibels: higher is more alike.
fn likeness(one: &Picture, other: &Picture) -> f64 {
    let squares: f64 = one
        .rgba
        .iter()
        .zip(&other.rgba)
        .map(|(a, b)| (f64::from(*a) - f64::from(*b)).powi(2))
        .sum();
    // the opacity is the same everywhere
    let count = (one.width * one.height * 3) as f64;
    -10.0 * (squares / count / 255.0_f64.powi(2)).max(1e-10).log10()
}

fn mean(one: &Picture, other: &Picture) -> Picture {
    let half = |(a, b): (&u8, &u8)| (u16::from(*a) + u16::from(*b)).div_ceil(2) as u8;
    Picture {
        rgba: one.rgba.iter().zip(&other.rgba).map(half).collect(),
        ..one.clone()
    }
}

/// What came of a scene, decibels against the picture which was truly drawn for the moment between.
#[derive(Debug)]
struct Verdict {
    made: f64,
    /// The last drawn picture, shown once more.
    again: f64,
    /// Both drawn pictures laid over each other.
    mixed: f64,
}

/// Draws a scene at so many frames a second, and judges the pictures between.
fn judge(metalfx: bool, scene: Scene, size: (u32, u32), rate: f64, frames: u32) -> Option<Verdict> {
    let plain = Settings {
        frame_generation: false,
        ..with_pairs(metalfx)
    };
    let mut truth = Stage::new(size, plain)?;
    let mut stage = Stage::new((8, 8), with_pairs(metalfx))?;
    let worlds = [&mut truth, &mut stage].map(|stage| Moving::new(stage, scene));
    let mut sums = [0.0; 3];
    let mut last: Option<Picture> = None;
    let first = 12;
    for number in 0..first + frames {
        let time = f64::from(number) / rate;
        let made = worlds[1].with(time, number == 0, |frame| {
            let frame = Frame {
                elapsed: (1.0 / rate) as f32,
                ..*frame
            };
            draw(&mut stage, size, true, &frame)
        });
        worlds[0].with(time - 0.5 / rate, number == 0, |frame| {
            let frame = Frame {
                elapsed: (1.0 / rate) as f32,
                ..*frame
            };
            truth.renderer.render(&frame, &truth.target.target());
        });
        if number + 1 < first {
            continue;
        }
        let [between, drawn] = read(&mut stage, size);
        if let Some(last) = &last {
            assert!(made);
            let wanted = truth.read();
            for (sum, picture) in sums.iter_mut().zip([&between, last, &mean(last, &drawn)]) {
                *sum += likeness(picture, &wanted) / f64::from(frames);
            }
            if number == first + frames - 1 {
                for (picture, name) in [(&between, "made"), (&wanted, "drawn"), (last, "last")] {
                    picture.save(&format!(
                        "between {scene:?} {name}{}",
                        if metalfx { " metalfx" } else { "" }
                    ));
                }
            }
        }
        last = Some(drawn);
    }
    let [made, again, mixed] = sums;
    Some(Verdict { made, again, mixed })
}

#[test]
fn a_made_picture_is_near_the_one_which_would_have_been_drawn() {
    let scenes = SCENES.into_iter().chain([Scene::Shadow]);
    for (scene, &metalfx) in scenes.flat_map(|scene| WAYS.iter().map(move |way| (scene, way))) {
        let Some(verdict) = judge(metalfx, scene, (480, 270), 30.0, 4) else {
            return;
        };
        let name = if metalfx { "MetalFX" } else { "ours" };
        println!("{scene:?}, {name}: {verdict:.1?}");
        assert!(verdict.made > verdict.again + 1.0, "{scene:?} {verdict:?}");
        // nobody tells how a shadow moves: it lies in both places there, half as dark
        let least = verdict.mixed + if scene == Scene::Shadow { -0.2 } else { 3.0 };
        assert!(verdict.made > least, "{scene:?} {verdict:?}");
    }
}

#[test]
fn another_size_of_the_scene_leaves_no_gap() {
    let size = (320, 180);
    for &metalfx in WAYS {
        let Some(mut stage) = Stage::new((8, 8), with_pairs(metalfx)) else {
            return;
        };
        let models = plates(&mut stage);
        let mut last = Vec2::ZERO;
        for (number, scale) in [1.0, 1.0, 1.0, 1.0, 0.8, 0.8, 0.8, 0.8, 1.0, 0.9]
            .into_iter()
            .enumerate()
        {
            let mut settings = with_pairs(metalfx);
            settings.render_scale = scale;
            stage.renderer.set_settings(settings);
            let x = 2.0 - number as f64 * 0.28;
            let made = with_plate(models, x, number == 0, |frame| {
                draw(&mut stage, size, true, frame)
            });
            assert_eq!(made, number > 0);
            let [between, drawn] = read(&mut stage, size);
            let here = red_middle(&drawn).0;
            if made {
                let (middle, wanted) = (red_middle(&between).0, (last + here) * 0.5);
                assert!(
                    middle.distance(wanted) < 0.7,
                    "{metalfx} {number}: {middle} {wanted}"
                );
            }
            last = here;
        }
    }
}

#[test]
fn nothing_of_the_last_picture_is_left_after_a_cut() {
    WAYS.iter().for_each(|&metalfx| nothing_is_left(metalfx));
}

fn nothing_is_left(metalfx: bool) {
    let size = (160, 90);
    let Some(mut stage) = Stage::new((8, 8), with_pairs(metalfx)) else {
        return;
    };
    let models = plates(&mut stage);
    for number in 0..4 {
        let x = 3.0 - 0.1 * f64::from(number);
        with_plate(models, x, number == 0, |frame| {
            draw(&mut stage, size, true, frame)
        });
    }
    let made = with_plate(models, -3.0, true, |frame| draw(&mut stage, size, true, frame));
    assert!(!made, "a cut has nothing between");
    let [_, drawn] = read(&mut stage, size);
    let (middle, _) = red_middle(&drawn);
    assert!(middle.x > 100.0, "{middle}");
    // and the next one is made of what came after it
    let made = with_plate(models, -3.1, false, |frame| draw(&mut stage, size, true, frame));
    assert!(made);
    let [between, _] = read(&mut stage, size);
    let left = (0..90).flat_map(|y| (0..80).map(move |x| (x, y)));
    assert_eq!(left.filter(|&(x, y)| is_red(between.pixel(x, y))).count(), 0);
    // no picture is made where nobody wants one, and the next one goes on from that
    for (wanted, x) in [(false, -3.2), (true, -3.3)] {
        let made = with_plate(models, x, false, |frame| draw(&mut stage, size, wanted, frame));
        assert_eq!(made, wanted);
    }
    // a picture in between for somebody else, and another size: nothing is made from them
    with_plate(models, 3.0, false, |frame| {
        stage.renderer.render(frame, &stage.target.target())
    });
    let made = with_plate(models, -3.4, false, |frame| draw(&mut stage, size, true, frame));
    assert!(!made, "the last frame was drawn for somebody else");
    for (size, wanted) in [(size, true), ((200, 100), false), ((200, 100), true)] {
        let made = with_plate(models, -3.4, false, |frame| draw(&mut stage, size, true, frame));
        assert_eq!(made, wanted, "{size:?}");
    }
}

#[test]
fn the_interface_lies_on_both_as_it_is() {
    WAYS.iter().for_each(|&metalfx| interface_lies_on_both(metalfx));
}

fn interface_lies_on_both(metalfx: bool) {
    let size = (320, 180);
    let Some(mut stage) = Stage::new((8, 8), with_pairs(metalfx)) else {
        return;
    };
    let models = plates(&mut stage);
    let mut overlay = Overlay::new();
    let panel = Rect::new(100.0, 60.0, 120.0, 60.0);
    overlay.rect(panel, 0.0, Vec4::new(0.02, 0.03, 0.05, 1.0));
    overlay.text(Vec2::new(108.0, 70.0), 20.0, Vec4::ONE, "87 km/h");
    let mut moved = 0;
    for number in 0..14 {
        // the plate goes right behind it, where nothing of it is seen for a while
        with_plate(models, 2.4 - 0.35 * f64::from(number), number == 0, |frame| {
            let frame = Frame {
                overlay: Some(&overlay),
                ..*frame
            };
            draw(&mut stage, size, true, &frame)
        });
        if number == 0 {
            continue;
        }
        let [between, drawn] = read(&mut stage, size);
        for y in 62..118 {
            for x in 102..218 {
                assert_eq!(between.pixel(x, y), drawn.pixel(x, y), "{number}: {x} {y}");
            }
        }
        moved += usize::from(drawn.difference(&between) > 50);
    }
    assert!(moved > 2, "something moves beside it: {moved}");
}

#[test]
fn without_the_setting_nothing_is_there_and_every_byte_is_the_same() {
    let size = (320, 180);
    let pictures = |generation: Option<bool>| {
        let settings = Settings {
            frame_generation: generation.is_some(),
            picture: Settings::default().picture,
            ..with_pairs(true)
        };
        let mut stage = Stage::new(size, settings)?;
        if generation == Some(false) {
            // it was on, and is switched off
            let off = Settings {
                frame_generation: false,
                ..stage.renderer.settings().clone()
            };
            stage.renderer.set_settings(off);
        }
        stage.renderer.measure(true);
        let world = Moving::new(&mut stage, Scene::Of(Subject::Train));
        let mut pictures = Vec::new();
        for number in 0..8 {
            world.with(f64::from(number) / 30.0, number == 0, |frame| {
                stage.renderer.render(frame, &stage.target.target())
            });
            pictures.push(stage.read());
            // the programs for single kinds of surfaces come at any time, and round otherwise than the one for all: in each run they are
            // there from the same frame on
            while stage.renderer.is_preparing() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        if generation != Some(true) {
            assert!(stage.renderer.pair(size, FORMAT, true).is_none());
        }
        let times = stage.renderer.times().cloned().unwrap_or_default();
        assert!(times.passes.iter().all(|pass| pass.name != "between"));
        Some(pictures)
    };
    let Some(never) = pictures(None) else { return };
    for generation in [false, true] {
        let others = pictures(Some(generation)).expect("there is a card");
        for (one, other) in never.iter().zip(&others) {
            assert_eq!(one.difference(other), 0, "{generation}");
        }
    }
}

#[test]
fn a_page_comes_to_the_window_as_it_is() {
    WAYS.iter().for_each(|&metalfx| page_comes_as_it_is(metalfx));
}

fn page_comes_as_it_is(metalfx: bool) {
    let size = (160, 90);
    let Some(mut stage) = Stage::new(size, with_pairs(metalfx)) else {
        return;
    };
    let models = plates(&mut stage);
    for number in 0..3 {
        with_plate(models, 1.0 - 0.3 * f64::from(number), number == 0, |frame| {
            draw(&mut stage, size, true, frame)
        });
    }
    let pages = read(&mut stage, size);
    for (page, wanted) in [Page::Made, Page::Drawn].into_iter().zip(&pages) {
        let window = Offscreen::new(&stage.renderer.gpu, size.0, size.1);
        stage.renderer.show_page(page, window.target().view);
        let image = stage.renderer.read(&window).expect("the picture is read back");
        assert!(image.rgba == wanted.rgba, "{page:?}");
    }
}

/// `cargo test -p rsz-render --test between -- --ignored --nocapture cost`
#[test]
#[ignore = "measures the card, which has to have nothing else to do"]
fn the_cost() {
    WAYS.iter().for_each(|&metalfx| cost(metalfx));
}

fn cost(metalfx: bool) {
    for size in [(1920, 1080), (3840, 2160)] {
        for scene in [Scene::Of(Subject::Train), Scene::Cab, Scene::Of(Subject::Fence)] {
            let Some(mut stage) = Stage::new((8, 8), with_pairs(metalfx)) else {
                return;
            };
            let world = Moving::new(&mut stage, scene);
            stage.renderer.measure(true);
            let (mut card, mut processor) = (Vec::new(), Vec::new());
            for wanted in [false, true] {
                let mut own = Vec::new();
                for number in 0..90 {
                    let start = std::time::Instant::now();
                    world.with(f64::from(number) / 30.0, number == 0, |frame| {
                        draw(&mut stage, size, wanted, frame)
                    });
                    if number >= 30 {
                        own.push(start.elapsed().as_secs_f32() * 1000.0);
                        if let Some(times) = stage.renderer.times().filter(|_| wanted) {
                            card.push(times.of("between"));
                        }
                    }
                    stage.renderer.settle();
                    let _ = stage
                        .renderer
                        .gpu
                        .device
                        .poll(wgpu::PollType::wait_indefinitely());
                }
                own.sort_by(f32::total_cmp);
                processor.push(own[own.len() / 2]);
            }
            card.sort_by(f32::total_cmp);
            println!(
                "{scene:?} {size:?}, MetalFX {metalfx}: card {:.2} ms (best tenth {:.2}), processor {:.2} ms without and {:.2} ms with it",
                card[card.len() / 2],
                card[card.len() / 10],
                processor[0],
                processor[1]
            );
        }
    }
}

/// `cargo test -p rsz-render --test between -- --ignored --nocapture quicker`
#[test]
#[ignore = "measures the card, which has to have nothing else to do"]
fn how_much_quicker_the_answer_is() {
    use std::sync::{Arc, Mutex, atomic::AtomicBool, atomic::Ordering};
    use std::time::{Duration, Instant};
    let size = (3840, 2160);
    for processor in [0, 4, 12].map(Duration::from_millis) {
        for catch_up in [false, true, false, true] {
            let settings = Settings {
                frame_generation: false,
                upload_bytes: 1 << 30,
                upload_time: f32::INFINITY,
                ..Settings::of(Quality::Ultra)
            };
            let Some(mut stage) = Stage::new(size, settings) else {
                return;
            };
            let world = Moving::new(&mut stage, Scene::Of(Subject::Rain));
            let (delays, over) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
            // somebody has to ask the card all the time, or nobody hears that it is done
            let asks = {
                let (device, over) = (stage.renderer.gpu.device.clone(), over.clone());
                std::thread::spawn(move || {
                    while !over.load(Ordering::Relaxed) {
                        let _ = device.poll(wgpu::PollType::Poll);
                        std::thread::sleep(Duration::from_micros(200));
                    }
                })
            };
            let (first, frames) = (40, 160);
            let mut begun = Instant::now();
            for number in 0..frames {
                if number == first {
                    begun = Instant::now();
                }
                let controls = Instant::now();
                // the work of the game
                while controls.elapsed() < processor {
                    std::hint::spin_loop();
                }
                world.with(f64::from(number) / 60.0, number == 0, |frame| {
                    stage.renderer.render(frame, &stage.target.target())
                });
                let encoder = stage
                    .renderer
                    .gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                let delays = delays.clone();
                encoder.on_submitted_work_done(move || {
                    if number >= first {
                        delays
                            .lock()
                            .unwrap()
                            .push(controls.elapsed().as_secs_f32() * 1000.0);
                    }
                });
                stage.renderer.hand_in(encoder);
                if catch_up {
                    stage.renderer.catch_up();
                }
            }
            let each = begun.elapsed().as_secs_f32() * 1000.0 / (frames - first) as f32;
            stage.renderer.settle();
            let _ = stage
                .renderer
                .gpu
                .device
                .poll(wgpu::PollType::wait_indefinitely());
            over.store(true, Ordering::Relaxed);
            asks.join().unwrap();
            let mut delays = delays.lock().unwrap().clone();
            delays.sort_by(f32::total_cmp);
            println!(
                "{processor:?} of the game, catches up: {catch_up}; controls to picture {:.1} ms (worst tenth {:.1}), a frame each {each:.1} ms",
                delays[delays.len() / 2],
                delays[delays.len() * 9 / 10]
            );
        }
    }
}
