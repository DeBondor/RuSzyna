// SPDX-License-Identifier: MPL-2.0
//! From the size a scene is drawn at to the size it is shown at: src/upscaling.

mod common;
#[path = "upscaling/scenes.rs"]
mod scenes;

use common::*;
use glam::Vec2;
use rsz_render::upscale::{UpscaleInputs, Upscaler};
use rsz_render::upscaling::{Method, UpscalingSettings};
use rsz_render::*;
use scenes::{SUBJECTS, Subject, World};

#[test]
fn a_smaller_scene_fills_the_same_picture() {
    let sizes = |anti_aliasing, scale| {
        let settings = Settings {
            anti_aliasing,
            render_scale: scale,
            ..plain_settings()
        };
        let mut stage = Stage::new((160, 90), settings)?;
        let red = stage.plate(Vec2::splat(1.5), [220, 20, 20, 255]);
        let green = stage.plate(Vec2::splat(1.5), [20, 200, 20, 255]);
        let instances = [
            thing(1, red, at(4.0, 0.0, 10.0)),
            thing(2, green, at(-4.0, 1.0, 10.0)),
        ];
        let frame = Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        };
        let drawn = stage.draw(&Frame { cut: true, ..frame }).drawn;
        for _ in 0..12 {
            stage.draw(&frame);
        }
        Some((drawn, stage.read()))
    };
    for anti_aliasing in [
        AntiAliasing::None,
        AntiAliasing::Samples(4),
        AntiAliasing::Temporal,
    ] {
        let Some((drawn, whole)) = sizes(anti_aliasing, 1.0) else {
            return;
        };
        assert_eq!(drawn, (160, 90));
        for scale in [0.5, 0.67] {
            let (drawn, small) = sizes(anti_aliasing, scale).expect("there is a card");
            assert_eq!(
                drawn,
                ((160.0 * scale).round() as u32, (90.0 * scale).round() as u32)
            );
            let count = |picture: &Picture, is: fn([i32; 3]) -> bool| {
                let pixels = (0..90).flat_map(|y| (0..160).map(move |x| (x, y)));
                pixels.filter(|&(x, y)| is(picture.pixel(x, y))).count() as f32
            };
            for is in [is_red, is_green] {
                let (a, b) = (count(&whole, is), count(&small, is));
                // the edges are softer, so some of the pixels on them don't count
                assert!(
                    a > 500.0 && (b / a - 1.0).abs() < 0.2,
                    "{anti_aliasing:?} {scale}: {a} {b}"
                );
            }
        }
    }
}

/// Moves the picture by 16 offsets and leaves it as it is: the mean of 16 frames has 16 samples a pixel.
#[derive(Debug)]
struct Sixteen;

impl Upscaler for Sixteen {
    fn jitter_length(&self, _: (u32, u32), _: (u32, u32)) -> u32 {
        16
    }

    fn always(&self) -> bool {
        false
    }

    fn upscale(
        &mut self,
        _: &Gpu,
        _: &mut wgpu::CommandEncoder,
        _: &UpscaleInputs<'_>,
        _: &wgpu::TextureView,
    ) {
    }
}

/// The picture of a frame, as light between 0 and 1.
fn light(picture: &Picture) -> Vec<f32> {
    let table: Vec<f32> = (0..256)
        .map(|value| {
            let value = value as f32 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        })
        .collect();
    let texels = picture.rgba.as_chunks::<4>().0.iter();
    texels
        .flat_map(|texel| [0, 1, 2].map(|channel| table[usize::from(texel[channel])]))
        .collect()
}

fn encoded(light: f32) -> f32 {
    if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * light.powf(1.0 / 2.4) - 0.055
    }
}

/// Frames with 16 samples a pixel, as they are seen: 0 to 1, three numbers a pixel.
fn references(size: (u32, u32), subject: Subject, times: &[f64]) -> Option<Vec<Vec<f32>>> {
    let mut stage = Stage::new(size, plain_settings())?;
    let world = World::new(&mut stage, subject);
    stage.renderer.set_upscaler(Some(Box::new(Sixteen)));
    for _ in 0..4 {
        world.with(times[0], true, |frame| draw(&mut stage, frame));
    }
    let pictures = times.iter().map(|&time| {
        let mut sum = vec![0.0; size.0 as usize * size.1 as usize * 3];
        for _ in 0..16 {
            world.with(time, false, |frame| draw(&mut stage, frame));
            for (sum, light) in sum.iter_mut().zip(light(&stage.read())) {
                *sum += light / 16.0;
            }
        }
        sum.into_iter().map(encoded).collect()
    });
    Some(pictures.collect())
}

/// Draws a frame with its own time.
fn draw(stage: &mut Stage, frame: &Frame<'_>) -> Stats {
    stage.renderer.render(frame, &stage.target.target())
}

/// How far the frames of an upscaler are from what they should be.
#[derive(Clone, Copy, Debug, Default)]
struct Verdict {
    /// Peak signal to noise, decibels: higher is better.
    likeness: f32,
    /// How much more or less than it should the picture changes from frame to frame, thousandths: lower is better.
    flicker: f32,
    /// Contrast of neighbouring pixels against that of the reference: 1 is best, below is soft.
    sharpness: f32,
}

/// Judges the part of the pictures that shows the subject.
fn judge(size: (u32, u32), subject: Subject, frames: &[Vec<f32>], references: &[Vec<f32>]) -> Verdict {
    let rows = match subject {
        // the grass under the wires rushes by, and there is much more of it than of the wires
        Subject::Wires => size.1 as usize * 6 / 10,
        _ => size.1 as usize,
    };
    let part = |pictures: &[Vec<f32>]| -> Vec<Vec<f32>> {
        let end = rows * size.0 as usize * 3;
        pictures.iter().map(|picture| picture[..end].to_vec()).collect()
    };
    let (frames, references) = (&part(frames), &part(references));
    let mut verdict = Verdict::default();
    let row = size.0 as usize * 3;
    let (mut squares, mut contrast) = (0.0_f64, [0.0_f64; 2]);
    for (frame, reference) in frames.iter().zip(references) {
        squares += frame
            .iter()
            .zip(reference)
            .map(|(a, b)| f64::from(a - b).powi(2))
            .sum::<f64>();
        for (sum, picture) in contrast.iter_mut().zip([frame, reference]) {
            *sum += picture
                .windows(4)
                .map(|w| f64::from(w[3] - w[0]).abs())
                .sum::<f64>();
            *sum += picture
                .windows(row + 1)
                .map(|w| f64::from(w[row] - w[0]).abs())
                .sum::<f64>();
        }
    }
    let count = (frames.len() * frames[0].len()) as f64;
    verdict.likeness = (-10.0 * (squares / count).log10()) as f32;
    verdict.sharpness = (contrast[0] / contrast[1]) as f32;
    let mut change = 0.0_f64;
    for (pair, wanted) in frames.windows(2).zip(references.windows(2)) {
        for index in 0..pair[0].len() {
            change +=
                f64::from((pair[1][index] - pair[0][index]) - (wanted[1][index] - wanted[0][index])).abs();
        }
    }
    verdict.flicker = (change / (count - frames[0].len() as f64) * 1000.0) as f32;
    verdict
}

/// Frames drawn for the history to fill, and those judged after them.
const WARM: u32 = 40;
const JUDGED: u32 = 6;

fn moment(number: u32) -> f64 {
    f64::from(number) / 60.0
}

/// The judged frames of some settings.
fn frames(size: (u32, u32), subject: Subject, settings: Settings) -> Option<Vec<Vec<f32>>> {
    let mut stage = Stage::new(size, settings)?;
    let world = World::new(&mut stage, subject);
    world.with(0.0, true, |frame| draw(&mut stage, frame));
    let mut pictures = Vec::new();
    for number in 0..WARM + JUDGED {
        world.with(moment(number), number == 1, |frame| draw(&mut stage, frame));
        if number >= WARM {
            pictures.push(light(&stage.read()).into_iter().map(encoded).collect());
        }
    }
    Some(pictures)
}

fn save(size: (u32, u32), picture: &[f32], name: &str) {
    let rgba = picture
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|texel| {
            let [r, g, b] = texel.map(|value| (value * 255.0).round() as u8);
            [r, g, b, 255]
        })
        .collect();
    Picture {
        width: size.0 as usize,
        height: size.1 as usize,
        rgba,
    }
    .save(name);
}

/// Temporal anti-aliasing of a method.
fn temporal(method: Method, scale: f32, sharpness: f32) -> Settings {
    Settings {
        anti_aliasing: AntiAliasing::Temporal,
        render_scale: scale,
        upscaling: UpscalingSettings {
            method,
            sharpness,
            ..UpscalingSettings::default()
        },
        ..plain_settings()
    }
}

const SMALL: (u32, u32) = (320, 180);

/// The ways which put the last frames together on this system.
fn methods() -> Vec<Method> {
    let mut methods = vec![Method::Blend, Method::Fsr];
    if cfg!(target_os = "macos") {
        methods.push(Method::MetalFx);
    }
    methods
}

#[test]
fn half_the_size_looks_like_more_than_it_is() {
    let times: Vec<f64> = (WARM..WARM + JUDGED).map(moment).collect();
    // what each has to reach, decibels, a little below what it does
    for (subject, blend, fsr, metalfx) in [
        (Subject::Wires, 25.3, 29.3, 29.3),
        (Subject::Train, 24.2, 26.1, 26.1),
        (Subject::Text, 32.2, 32.4, 32.4),
    ] {
        let Some(references) = references(SMALL, subject, &times) else {
            return;
        };
        let verdict = |settings| {
            judge(
                SMALL,
                subject,
                &frames(SMALL, subject, settings).expect("a card"),
                &references,
            )
        };
        let stretched = verdict(Settings {
            render_scale: 0.5,
            ..plain_settings()
        });
        for (method, least) in methods().into_iter().zip([blend, fsr, metalfx]) {
            let upscaled = verdict(temporal(method, 0.5, 0.0));
            println!("{subject:?} {method:?}: {upscaled:?}, stretched {stretched:?}");
            assert!(upscaled.likeness > least, "{subject:?} {method:?} {upscaled:?}");
            // the cheap way makes wires paler
            if (subject, method) != (Subject::Wires, Method::Blend) {
                assert!(
                    upscaled.likeness > stretched.likeness + 0.5,
                    "{subject:?} {method:?} {upscaled:?} {stretched:?}"
                );
            }
        }
    }
}

#[test]
fn nothing_is_left_behind_a_moving_thing_or_after_a_cut() {
    for method in methods() {
        for scale in [1.0, 0.5] {
            let Some(mut stage) = Stage::new((160, 90), temporal(method, scale, 0.0)) else {
                return;
            };
            let red = stage.plate(Vec2::new(1.0, 1.0), [230, 20, 20, 255]);
            let grey = stage.plate(Vec2::new(40.0, 20.0), [120, 120, 120, 255]);
            let shoot = |stage: &mut Stage, x: f64, cut: bool| {
                let instances = [
                    thing(1, grey, at(0.0, 0.0, 14.0)),
                    thing(2, red, at(x, 0.0, 10.0)),
                ];
                stage.draw(&Frame {
                    camera: north(),
                    sky: noon(),
                    instances: &instances,
                    cut,
                    ..Frame::default()
                });
            };
            shoot(&mut stage, 5.0, true);
            for step in 0..60 {
                shoot(&mut stage, 5.0 - f64::from(step) / 60.0 * 8.0, false);
            }
            let picture = stage.read();
            let reds: Vec<usize> = (0..160).filter(|&x| is_red(picture.pixel(x, 45))).collect();
            // 2 m of the 14.7 m seen at that distance
            assert!(
                (18..=26).contains(&reds.len()) && reds[reds.len() - 1] - reds[0] < 26,
                "{method:?} {scale}: {reds:?}"
            );
            // where it was a tenth of a second ago
            let behind = picture.pixel(reds[0].saturating_sub(12), 45);
            let far = picture.pixel(5, 45);
            let off = (0..3).map(|channel| (behind[channel] - far[channel]).abs()).max();
            assert!(off < Some(14), "{method:?} {scale}: {behind:?} against {far:?}");

            shoot(&mut stage, 5.0, true);
            let cut = stage.read();
            assert!(
                (0..90).all(|y| (60..110).all(|x| !is_red(cut.pixel(x, y)))),
                "{method:?} {scale}: a cut forgets everything"
            );
        }
    }
}

#[test]
fn another_size_from_frame_to_frame_is_hardly_seen() {
    for method in methods() {
        // as where the size follows the load, at a limit which leaves no choice
        let at = |scale| {
            let mut settings = temporal(method, scale, 0.0);
            settings.upscaling.frame_time = Some(1000.0);
            settings.upscaling.least_scale = scale;
            settings
        };
        let Some(mut stage) = Stage::new(SMALL, at(0.7)) else {
            return;
        };
        let world = World::new(&mut stage, Subject::Text);
        world.with(0.0, true, |frame| draw(&mut stage, frame));
        for _ in 0..40 {
            world.with(0.0, false, |frame| draw(&mut stage, frame));
        }
        let before = stage.read();
        for (scale, most) in [(0.65, 90), (0.7, 90), (1.0, 90), (0.5, 90)] {
            stage.renderer.set_settings(at(scale));
            let drawn = world.with(0.0, false, |frame| draw(&mut stage, frame)).drawn;
            assert_eq!(drawn.0, (SMALL.0 as f32 * scale).round() as u32);
            let after = stage.read();
            let off = after.difference(&before);
            assert!(off < most, "{method:?} to {scale}: a pixel is off by {off}");
            // fewer than one of a hundred differ at all to speak of
            let changed = after.changed(&before, 24);
            assert!(changed < 576, "{method:?} to {scale}: {changed} pixels");
        }
    }
}

#[test]
fn sharpness_sets_off_edges_and_leaves_planes_alone() {
    for method in methods() {
        let shoot = |sharpness| {
            let mut stage = Stage::new((160, 90), temporal(method, 1.0, sharpness))?;
            let dark = stage.plate(Vec2::splat(40.0), [70, 70, 70, 255]);
            let light = stage.plate(Vec2::new(2.0, 0.12), [160, 160, 160, 255]);
            let instances = [
                thing(1, dark, at(0.0, 0.0, 14.0)),
                thing(2, light, at(0.0, 0.0, 10.0)),
            ];
            let frame = Frame {
                camera: north(),
                sky: noon(),
                instances: &instances,
                ..Frame::default()
            };
            stage.draw(&Frame { cut: true, ..frame });
            for _ in 0..24 {
                stage.draw(&frame);
            }
            Some(stage.read())
        };
        let (Some(plain), Some(sharp)) = (shoot(0.0), shoot(1.0)) else {
            return;
        };
        let column = |picture: &Picture| (38..52).map(|y| picture.brightness(80, y)).collect::<Vec<_>>();
        let steps = |picture: &Picture| {
            let column = column(picture);
            column
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).pow(2))
                .sum::<i32>()
        };
        assert!(
            steps(&sharp) > steps(&plain) * 11 / 10,
            "{method:?}: {:?} against {:?}",
            column(&sharp),
            column(&plain)
        );
        let (a, b) = (plain.brightness(20, 20), sharp.brightness(20, 20));
        assert!((a - b).abs() <= 6, "{method:?}: a plane stays as it is, {a} {b}");
    }
}

/// On a card of Apple a pass which only reads the clock is over long before the picture is.
#[test]
fn the_clock_of_the_card_goes_as_long_as_it_works() {
    for size in [(1280, 720), (2560, 1440)] {
        let mut settings = temporal(Method::Fsr, 0.67, 0.5);
        settings.upscaling.frame_time = Some(1000.0);
        let Some(mut stage) = Stage::new(size, settings) else {
            return;
        };
        if !stage.renderer.gpu.has(wgpu::Features::TIMESTAMP_QUERY) {
            println!("SKIPPED, the card has no clock");
            return;
        }
        let world = World::new(&mut stage, Subject::Train);
        // what else the card does makes it wait longer, and never shorter: the quickest quarter is the one to go by
        let (mut told, mut waited) = (Vec::new(), Vec::new());
        for number in 0..90 {
            let idle = |stage: &Stage| {
                let done = stage
                    .renderer
                    .gpu
                    .device
                    .poll(wgpu::PollType::wait_indefinitely());
                done.expect("the card answers");
            };
            world.with(moment(number), number == 0, |frame| draw(&mut stage, frame));
            let begun = std::time::Instant::now();
            idle(&stage);
            if number >= 30 {
                waited.push(begun.elapsed().as_secs_f32() * 1000.0);
                told.extend(stage.renderer.times().map(|times| times.whole));
            }
        }
        let middle = |times: &mut Vec<f32>| {
            times.sort_by(f32::total_cmp);
            times[times.len() / 2]
        };
        let quick = |times: &mut Vec<f32>| {
            times.sort_by(f32::total_cmp);
            times[times.len() / 4]
        };
        let (told, waited) = (quick(&mut told), quick(&mut waited));
        println!("{size:?}: the clock says {told:.2} ms, waited for {waited:.2} ms");
        assert!(
            told > 0.25 * waited && told < 1.2 * waited,
            "{size:?}: {told} against {waited}"
        );
        // one after the other without a pause: the card begins each beside the last one, and the time of that is not its own
        let mut told = Vec::new();
        let mut begun = std::time::Instant::now();
        for number in 90..210 {
            if number == 150 {
                begun = std::time::Instant::now();
            }
            world.with(moment(number), false, |frame| draw(&mut stage, frame));
            if number >= 150 {
                told.extend(stage.renderer.times().map(|times| times.whole));
            }
        }
        let each = begun.elapsed().as_secs_f32() * 1000.0 / 60.0;
        let told = middle(&mut told);
        println!("{size:?}: the clock says {told:.2} ms, one each {each:.2} ms");
        assert!(told < 1.2 * each, "{size:?}: {told} against {each}");
    }
}

#[test]
fn the_size_follows_the_load() {
    let shoot = |frame_time, scale| {
        let mut settings = temporal(Method::Blend, scale, 0.0);
        settings.upscaling.frame_time = frame_time;
        settings.upscaling.least_scale = 0.5;
        let mut stage = Stage::new((1280, 720), settings)?;
        if !stage.renderer.gpu.has(wgpu::Features::TIMESTAMP_QUERY) {
            println!("SKIPPED, the card has no clock");
            return None;
        }
        let world = World::new(&mut stage, Subject::Train);
        let mut widths = Vec::new();
        for number in 0..200 {
            let stats = world.with(moment(number), number == 0, |frame| draw(&mut stage, frame));
            widths.push(stats.drawn.0);
            let polled = stage
                .renderer
                .gpu
                .device
                .poll(wgpu::PollType::wait_indefinitely());
            polled.expect("the card answers");
        }
        let took = stage.renderer.times().map(|times| times.whole);
        println!("the last frame took {took:?} ms, {} wide", widths[199]);
        Some(widths)
    };
    // no card draws a frame of this size in a ten thousandth of a second. A fast one is near it with a picture as small as the others here
    let Some(hard) = shoot(Some(0.1), 1.0) else {
        return;
    };
    assert_eq!((hard[0], hard[199]), (1280, 640), "down to the limit: {hard:?}");
    let changes = hard.windows(2).filter(|pair| pair[0] != pair[1]).count();
    assert!(changes <= 4, "{changes} changes");
    let easy = shoot(Some(1000.0), 0.8).expect("there is a clock");
    assert!(
        easy.iter().all(|&width| width == 1024),
        "no larger than it may be"
    );
    let off = shoot(None, 0.8).expect("there is a clock");
    assert!(off.iter().all(|&width| width == 1024));
}

#[test]
fn what_a_card_lacks_is_replaced() {
    let Some(gpu) = gpu() else { return };
    assert!(Method::Blend.available(&gpu));
    // this device was not made for it
    assert!(!Method::Dlss.available(&gpu));
    let Some(mut stage) = Stage::new((160, 90), temporal(Method::Dlss, 0.5, 0.0)) else {
        return;
    };
    let red = stage.plate(Vec2::splat(2.0), [230, 20, 20, 255]);
    let instances = [thing(1, red, at(0.0, 0.0, 10.0))];
    let picture = stage.shoot(&Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    });
    assert!(is_red(picture.middle()), "{:?}", picture.middle());
}

/// Prints how each way of anti-aliasing and upscaling does in each scene: `cargo test --test upscaling -- --ignored --nocapture`.
#[test]
#[ignore = "a comparison to read, not a check"]
fn all_ways_against_sixteen_samples() {
    let size = (960, 540);
    let times: Vec<f64> = (WARM..WARM + JUDGED).map(moment).collect();
    let only = std::env::var("RSZ_SUBJECT").ok();
    let way = std::env::var("RSZ_WAY").unwrap_or_default();
    for subject in SUBJECTS {
        if only.as_ref().is_some_and(|only| *only != format!("{subject:?}")) {
            continue;
        }
        let Some(references) = references(size, subject, &times) else {
            return;
        };
        save(size, &references[0], &format!("{subject:?} reference"));
        let line = |name: &str, settings: Settings| {
            let frames = frames(size, subject, settings).expect("there is a card");
            save(size, &frames[0], &format!("{subject:?} {name}"));
            let Verdict {
                likeness,
                flicker,
                sharpness,
            } = judge(size, subject, &frames, &references);
            println!(
                "{subject:?}: {name:<28} {likeness:6.2} dB, flicker {flicker:5.2}, sharpness {sharpness:.2}"
            );
        };
        for (name, settings) in ways().into_iter().filter(|(name, _)| name.contains(&way)) {
            line(&name, settings);
        }
    }
}

/// All settings worth a comparison.
fn ways() -> Vec<(String, Settings)> {
    let mut ways = vec![
        ("nothing".to_owned(), plain_settings()),
        (
            "4 samples".to_owned(),
            Settings {
                anti_aliasing: AntiAliasing::Samples(4),
                ..plain_settings()
            },
        ),
    ];
    for scale in [1.0, 0.67, 0.5] {
        if scale < 1.0 {
            ways.push((
                format!("stretched {scale}"),
                Settings {
                    render_scale: scale,
                    ..plain_settings()
                },
            ));
        }
        for method in methods() {
            for sharpness in [0.0, 0.3] {
                ways.push((
                    format!("{method:?} {scale} sharp {sharpness}"),
                    temporal(method, scale, sharpness),
                ));
            }
        }
    }
    ways
}

/// Prints what each way costs the card at 1920x1080: `cargo test --test upscaling cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn cost_of_each_way() {
    let size = (1920, 1080);
    for (name, settings) in ways() {
        let Some(mut stage) = Stage::new(size, settings) else {
            return;
        };
        if !stage.renderer.measure(true) {
            println!("the card has no clock");
            return;
        }
        let world = World::new(&mut stage, Subject::Train);
        let mut times = Vec::new();
        for number in 0..90 {
            world.with(moment(number), number == 0, |frame| draw(&mut stage, frame));
            stage
                .renderer
                .gpu
                .device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the card answers");
            if number > 30 {
                times.extend(
                    stage
                        .renderer
                        .times()
                        .map(|times| (times.of("upscaler"), times.whole)),
                );
            }
        }
        let middle = |pick: fn(&(f32, f32)) -> f32| {
            let mut sorted: Vec<f32> = times.iter().map(pick).collect();
            sorted.sort_by(f32::total_cmp);
            sorted.get(sorted.len() / 2).copied().unwrap_or(0.0)
        };
        println!(
            "{name:<28} upscaler {:.3} ms of {:.2} ms",
            middle(|it| it.0),
            middle(|it| it.1)
        );
    }
}

/// Prints how long the frames around a change of the size take at 1920x1080, processor and card together.
#[test]
#[ignore = "a measurement, not a check"]
fn cost_of_another_size() {
    for method in methods() {
        cost_of_another_size_with(method);
    }
}

fn cost_of_another_size_with(method: Method) {
    let Some(mut stage) = Stage::new((1920, 1080), temporal(method, 0.8, 0.3)) else {
        return;
    };
    let world = World::new(&mut stage, Subject::Train);
    let (mut usual, mut changing) = (Vec::new(), Vec::new());
    for number in 0..200 {
        let change = number > 20 && number % 10 == 0;
        if change {
            let scale = if number % 20 == 0 { 0.75 } else { 0.8 };
            stage.renderer.set_settings(temporal(method, scale, 0.3));
        }
        let start = std::time::Instant::now();
        world.with(moment(number), number == 0, |frame| draw(&mut stage, frame));
        let polled = stage
            .renderer
            .gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely());
        polled.expect("the card answers");
        let took = start.elapsed().as_secs_f32() * 1000.0;
        if number > 20 {
            if change { &mut changing } else { &mut usual }.push(took);
        }
    }
    for (name, times) in [("usual", &mut usual), ("with another size", &mut changing)] {
        times.sort_by(f32::total_cmp);
        println!(
            "{method:?}, {name}: {:.2} ms, the longest {:.2} ms",
            times[times.len() / 2],
            times[times.len() - 1]
        );
    }
}
