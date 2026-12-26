// SPDX-License-Identifier: MPL-2.0
//! An effect which asks for everything and does nothing but look: the places are visited in their order, everything promised is
//! there in every kind of anti-aliasing, and the picture stays what it was.

use crate::common;

use std::sync::{Arc, Mutex};

use glam::{DVec3, Mat4, Vec2, Vec3};

use super::slots::{Uniform, uniform_buffer};
use super::*;
use crate::frame::{Lamp, Weather};
use crate::shadows;
use crate::targets::{DEPTH, depth_attachment};
use crate::upscale::{Filter, fill};
use crate::{AntiAliasing, Gpu, GpuOptions, Renderer};
use common::{Picture as Image, Stage, at, floor, noon, north, plain_settings, thing};

/// What is seen of the probe from outside.
#[derive(Debug, Default)]
struct Seen {
    places: Mutex<Vec<&'static str>>,
    own_view: Mutex<Option<wgpu::TextureView>>,
}

#[derive(Debug)]
struct Probe {
    needs: Needs,
    seen: Arc<Seen>,
    /// It asks for a view of its own, puts the picture into another texture twice, and gives buffers.
    works: bool,
    own_view: Option<wgpu::TextureView>,
    buffers: Vec<wgpu::Buffer>,
    copy: Option<(Filter, wgpu::RenderPipeline)>,
}

const VIEW: u32 = 64;

impl Probe {
    fn new(needs: Needs, works: bool) -> (Box<Self>, Arc<Seen>) {
        let seen = Arc::new(Seen::default());
        let probe = Self {
            needs,
            seen: Arc::clone(&seen),
            works,
            own_view: None,
            buffers: Vec::new(),
            copy: None,
        };
        (Box::new(probe), seen)
    }

    fn note(&self, place: &'static str) {
        let mut log = self.seen.places.lock().expect("nobody has failed with it");
        // shadows are cast into several maps, and what is bound is asked for again and again
        if log.last() != Some(&place) {
            log.push(place);
        }
    }

    fn step(&self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>) {
        if let Some((filter, pipeline)) = &self.copy {
            let (from, to) = picture.step(work.scene.gpu());
            let group = filter.group(work.scene.gpu(), from);
            fill(
                work.encoder,
                pipeline,
                &group,
                to,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            );
        }
    }
}

impl Effect for Probe {
    fn name(&self) -> &'static str {
        "probe"
    }

    fn needs(&self, _: &Gpu, _: &Settings) -> Needs {
        self.needs
    }

    fn set(&mut self, setup: &Setup<'_>) {
        self.note("set");
        if self.works {
            self.own_view = Some(picture(&setup.gpu.device, "probe", (VIEW, VIEW), DEPTH, 1));
            *self.seen.own_view.lock().expect("nobody has failed with it") = self.own_view.clone();
            self.buffers = (0..6)
                .map(|_| uniform_buffer::<[Mat4; 16]>(setup.gpu, "probe"))
                .collect();
            let filter = Filter::new(setup.gpu);
            let pipeline = filter.pipeline(setup.gpu, "fs_copy", COLOUR.into());
            self.copy = Some((filter, pipeline));
        }
    }

    fn on(&self, _: &Look<'_>) -> bool {
        true
    }

    fn views(&mut self, _: &Look<'_>, lamps: &[LampData], views: &mut Vec<ShadowMap>) {
        self.note("views");
        assert_eq!(lamps.len(), 1);
        if self.works {
            // from above, to the plate ahead
            let map = shadows::of_lamp(Vec3::new(0.0, 8.0, 8.0), Vec3::NEG_Y, 0.5, 40.0, VIEW);
            views.extend(map);
        }
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        self.note("prepare");
        let scene = work.scene;
        assert!(!scene.opaque().is_empty());
        assert_eq!(scene.lamps().len(), 1);
        if let Some(view) = &self.own_view {
            let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("probe"),
                depth_stencil_attachment: Some(depth_attachment(view, 1.0)),
                ..wgpu::RenderPassDescriptor::default()
            });
            scene.bind(&mut pass);
            scene.painter.casters(&mut pass, scene.first_view);
        }
    }

    fn cast(&self, _: &Scene<'_>, _: usize, _: &mut wgpu::RenderPass<'_>) {
        self.note("cast");
    }

    fn depth(&self, _: &Scene<'_>, _: &mut wgpu::RenderPass<'_>) {
        self.note("depth");
    }

    fn before_opaque(&mut self, _: &mut Work<'_, '_>) {
        self.note("before opaque");
    }

    fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        use Uniform as U;
        let all = [
            U::Picture,
            U::SkyVolume,
            U::Nature,
            U::Ground,
            U::Lamps,
            U::Windscreen,
        ];
        for (which, buffer) in all.into_iter().zip(&self.buffers) {
            slots.uniform(which, buffer);
        }
    }

    fn opaque(&self, _: &Scene<'_>, _: &mut wgpu::RenderPass<'_>) {
        self.note("opaque");
    }

    fn after_opaque(&mut self, work: &mut Work<'_, '_>) {
        self.note("after opaque");
        assert_eq!(work.kept.copy().is_some(), self.needs.copy);
        assert_eq!(work.layers.normal.is_some(), self.needs.normals);
    }

    fn over_opaque(&self, _: &Scene<'_>, _: &mut wgpu::RenderPass<'_>) {
        self.note("over opaque");
    }

    fn transparent(&self, _: &Scene<'_>, _: &mut wgpu::RenderPass<'_>) {
        self.note("transparent");
    }

    fn before_upscaler(&mut self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>) {
        self.note("before upscaler");
        // an odd number of them, so that the two pictures change places
        self.step(work, picture);
    }

    fn after_upscaler(&mut self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>) {
        self.note("after upscaler");
        self.step(work, picture);
    }
}

const EVERYTHING: Needs = Needs {
    early_depth: true,
    normals: true,
    albedo: true,
    between: true,
    depth: true,
    pyramid: true,
    copy: true,
    copy_levels: true,
    copy_for_water: true,
    all_moves: true,
    times: false,
    switches: Switches::ALL,
};

const KINDS: [AntiAliasing; 3] = [
    AntiAliasing::None,
    AntiAliasing::Samples(4),
    AntiAliasing::Temporal,
];

const SIZE: (u32, u32) = (160, 90);

fn gpu(modest: bool) -> Option<Gpu> {
    let options = GpuOptions {
        modest,
        ..GpuOptions::default()
    };
    match Gpu::headless(&options) {
        Ok(gpu) => Some(gpu),
        Err(error) => {
            println!("SKIPPED, there is no graphics card to draw on: {error}");
            None
        }
    }
}

fn stage(gpu: &Gpu, settings: Settings, probe: Option<Box<Probe>>) -> Stage {
    let effects = Effects {
        probe: probe.map(|probe| probe as Box<dyn Effect>),
        ..Effects::default()
    };
    Stage {
        renderer: Renderer::with(gpu, settings, effects),
        target: crate::capture::Offscreen::new(gpu, SIZE.0, SIZE.1),
        time: 50.0,
    }
}

/// Ground, a red plate with a shadow, half of it behind blue glass, a headlight, rain. The camera goes to the west.
fn shoot(stage: &mut Stage, frames: usize) -> Image {
    let ground = stage.colour([120, 130, 110, 255]);
    let ground = stage.model("ground", floor(200.0), ground);
    let red = stage.plate(Vec2::new(2.0, 2.0), [220, 40, 40, 255]);
    let glass = stage.plate(Vec2::new(1.0, 3.0), [40, 40, 220, 128]);
    let instances = [
        thing(1, ground, at(0.0, -2.0, 0.0)),
        thing(2, red, at(0.0, 0.0, 12.0)),
        thing(3, glass, at(1.0, 0.0, 8.0)),
    ];
    let lamp = Lamp::headlight(
        DVec3::new(-6.0, 1.0, 2.0),
        Vec3::new(0.3, 0.0, 1.0),
        Vec3::ONE,
        1.0,
    );
    let wires = [crate::frame::Wire {
        from: DVec3::new(-9.0, 2.0, 11.0),
        to: DVec3::new(9.0, 3.0, 11.0),
        ..Default::default()
    }];
    for number in 0..frames {
        let mut camera = north();
        camera.position.x = number as f64 * 0.05;
        stage.draw(&Frame {
            camera,
            sky: noon(),
            instances: &instances,
            lamps: &[lamp],
            wires: &wires,
            weather: Weather {
                rain: 0.7,
                wetness: 0.8,
                snow_cover: 0.3,
                ..Weather::default()
            },
            cut: number == 0,
            ..Frame::default()
        });
    }
    stage.read()
}

fn settings(anti_aliasing: AntiAliasing) -> Settings {
    Settings {
        anti_aliasing,
        ..plain_settings()
    }
}

#[test]
fn the_places_come_in_their_order() {
    let Some(gpu) = gpu(false) else { return };
    let visit = |needs| {
        let (probe, seen) = Probe::new(needs, false);
        shoot(&mut stage(&gpu, settings(AntiAliasing::None), Some(probe)), 1);
        let places = seen.places.lock().expect("nobody has failed with it");
        places.clone()
    };
    let split = [
        "set",
        "views",
        "prepare",
        "cast",
        "depth",
        "before opaque",
        "opaque",
        "after opaque",
        "over opaque",
        "transparent",
        "before upscaler",
        "after upscaler",
    ];
    assert_eq!(visit(EVERYTHING), split);
    // who asks for nothing gets one pass, without the places between
    let whole: Vec<&str> = split
        .into_iter()
        .filter(|place| !["depth", "after opaque"].contains(place))
        .collect();
    assert_eq!(visit(Needs::default()), whole);
}

#[test]
fn room_for_effects_does_not_change_the_picture() {
    let Some(gpu) = gpu(false) else { return };
    assert!(gpu.takes_effects() || gpu.adapter.limits().max_sampled_textures_per_shader_stage < 32);
    for kind in KINDS {
        let plain = shoot(&mut stage(&gpu, settings(kind), None), 5);
        plain.save(&format!("room {kind:?}"));
        for needs in [
            EVERYTHING,
            Needs {
                switches: Switches::ALL,
                ..Needs::default()
            },
            Needs {
                early_depth: true,
                ..Needs::default()
            },
            Needs {
                between: true,
                ..Needs::default()
            },
        ] {
            let (probe, _) = Probe::new(needs, needs == EVERYTHING);
            let with = shoot(&mut stage(&gpu, settings(kind), Some(probe)), 5);
            with.save(&format!("room {kind:?} with"));
            assert!(
                plain.difference(&with) <= 1 && plain.changed(&with, 0) <= 30,
                "{kind:?} {needs:?}: by {}, {} pixels",
                plain.difference(&with),
                plain.changed(&with, 0)
            );
        }
    }
}

#[test]
fn a_card_with_few_textures_draws_the_same() {
    let (Some(strong), Some(modest)) = (gpu(false), gpu(true)) else {
        return;
    };
    assert!(!modest.takes_effects());
    let plain = shoot(&mut stage(&strong, settings(AntiAliasing::Samples(4)), None), 2);
    for needs in [Needs::default(), EVERYTHING] {
        let (probe, _) = Probe::new(needs, true);
        let mut stage = stage(&modest, settings(AntiAliasing::Samples(4)), Some(probe));
        assert!(!stage.renderer.measure(true), "it was not asked for a clock");
        let picture = shoot(&mut stage, 2);
        assert!(plain.difference(&picture) <= 1, "{}", plain.difference(&picture));
    }
}

/// Numbers of a layer, so many a pixel.
fn numbers(stage: &Stage, view: &wgpu::TextureView, channels: u32) -> Vec<f32> {
    let bytes = stage.layer(view, channels * 4);
    let numbers = bytes.as_chunks::<4>().0;
    numbers.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect()
}

fn halves(stage: &Stage, view: &wgpu::TextureView) -> Vec<Vec3> {
    let bytes = stage.layer(view, 8);
    let half =
        |texel: &[u8; 8], at: usize| common::half_float(u16::from_le_bytes([texel[at], texel[at + 1]]));
    let texels = bytes.as_chunks::<8>().0;
    texels
        .iter()
        .map(|texel| Vec3::new(half(texel, 0), half(texel, 2), half(texel, 4)))
        .collect()
}

#[test]
fn everything_promised_is_there_in_every_kind_of_anti_aliasing() {
    let Some(gpu) = gpu(false) else { return };
    for kind in KINDS {
        let (probe, _) = Probe::new(EVERYTHING, false);
        let mut stage = stage(&gpu, settings(kind), Some(probe));
        shoot(&mut stage, 3);
        let pictures = stage.renderer.pictures().expect("frames were drawn");
        let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
        let there = "it was asked for";
        let depth = numbers(&stage, pictures.depth_before_transparent.expect(there), 1);
        let after = numbers(&stage, pictures.depth, 1);
        // the ground hides more of the depth the nearer it is: 1 m away is `near`
        let camera = north().checked();
        let pixel = |x: usize, y: usize| y * width + x;
        let plate = pixel(width / 2 + 4, height / 2);
        assert!(
            (camera.near / depth[plate] - 12.0).abs() < 0.1,
            "{kind:?} {}",
            depth[plate]
        );
        assert_eq!(depth[pixel(3, 3)], 0.0, "{kind:?}: the sky is infinitely far");
        let wires = depth
            .iter()
            .zip(&after)
            .filter(|(before, after)| after > before)
            .count();
        assert!(
            (20..600).contains(&wires),
            "{kind:?}: {wires} pixels of the wire come later"
        );

        let normals = halves(&stage, pictures.normal.expect(there));
        let towards = normals[plate] * 2.0 - 1.0;
        assert!((towards - Vec3::NEG_Z).length() < 0.02, "{kind:?} {towards}");
        let up = normals[pixel(width / 2, height - 3)] * 2.0 - 1.0;
        assert!(up.y > 0.9, "{kind:?} {up}");
        let albedo = stage.layer(pictures.albedo.expect(there), 4);
        assert!(
            albedo[plate * 4] > 2 * albedo[plate * 4 + 1],
            "{kind:?}: it is red"
        );

        // the glass stands before the left half of the plate, but not in the copy
        let behind_glass = pixel(width / 2 - 7, height / 2);
        let copy = halves(&stage, pictures.before_transparent.expect(there))[behind_glass];
        let whole = halves(&stage, pictures.colour)[behind_glass];
        assert!(
            copy.x > 2.0 * copy.z && whole.z > 1.5 * copy.z,
            "{kind:?} {copy} {whole}"
        );
        assert_eq!(
            pictures
                .before_transparent
                .expect(there)
                .texture()
                .mip_level_count(),
            8
        );

        // the smallest and the largest number of each four pixels
        let pyramid = pictures.pyramid.expect(there);
        let half = pyramid.texture().width() as usize;
        assert_eq!((half, pyramid.texture().height()), (width / 2, SIZE.1 / 2));
        let texels = numbers(&stage, pyramid, 2);
        for (index, pair) in texels.as_chunks::<2>().0.iter().enumerate() {
            let (x, y) = (index % half * 2, index / half * 2);
            let four = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)].map(|(x, y)| depth[pixel(x, y)]);
            let least = four.iter().copied().fold(f32::INFINITY, f32::min);
            let most = four.iter().copied().fold(0.0, f32::max);
            assert_eq!(*pair, [least, most], "{kind:?} at {x} {y}");
        }
        let last = numbers(&stage, pictures.last_pyramid.expect(there), 2);
        assert_eq!(last.len(), texels.len());
        assert_ne!(last, texels, "{kind:?}: the camera has moved");
    }
}

#[test]
fn an_effect_can_draw_shadows_of_its_own() {
    let Some(gpu) = gpu(false) else { return };
    let (probe, seen) = Probe::new(Needs::default(), true);
    let mut stage = stage(&gpu, settings(AntiAliasing::None), Some(probe));
    shoot(&mut stage, 2);
    let view = seen.own_view.lock().expect("nobody has failed with it").clone();
    let depth = numbers(&stage, &view.expect("it was made"), 1);
    let (near, far) = depth
        .iter()
        .fold((1.0_f32, 0.0_f32), |(near, far), z| (near.min(*z), far.max(*z)));
    assert!(near < far && near > 0.0 && far <= 1.0, "{near} {far}");
}

#[test]
fn each_time_is_of_its_own_frame() {
    let Some(gpu) = gpu(false) else { return };
    let mut stage = stage(&gpu, settings(AntiAliasing::None), None);
    if !stage.renderer.measure(true) {
        println!("SKIPPED, the card has no clock");
        return;
    }
    // one frame in four has an interface, the last pass of all: its time is written only then. A time taken from another frame would
    // be some pauses old
    let mut overlay = crate::Overlay::default();
    overlay.rect(
        crate::overlay::Rect::new(0.0, 0.0, 9.0, 9.0),
        0.0,
        glam::Vec4::ONE,
    );
    let pause = std::time::Duration::from_millis(40);
    let mut seen = [0; 2];
    for number in 0..16 {
        std::thread::sleep(pause);
        stage.draw(&Frame {
            camera: north(),
            sky: noon(),
            overlay: (number % 4 == 0).then_some(&overlay),
            ..Frame::default()
        });
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the card goes on");
        // what came back is of a frame shortly before this one
        if let Some(times) = stage.renderer.times() {
            let interface = times.passes.iter().any(|pass| pass.name == "interface");
            assert_eq!(interface, times.frame % 4 == 1, "{times:?}");
            assert!(times.whole < 2.0 * pause.as_secs_f32() * 1000.0, "{times:?}");
            seen[usize::from(interface)] += 1;
        }
    }
    assert!(seen[0] > 5 && seen[1] > 1, "{seen:?}");
}

#[test]
fn an_effect_can_have_the_time_of_the_frame_alone() {
    let Some(gpu) = gpu(false) else { return };
    let times = Needs {
        times: true,
        ..Needs::default()
    };
    let (probe, _) = Probe::new(times, false);
    let mut stage = stage(&gpu, settings(AntiAliasing::None), Some(probe));
    let known = |stage: &mut Stage| {
        shoot(stage, 3);
        shoot(stage, 3);
        stage.renderer.times().cloned()
    };
    let Some(whole) = known(&mut stage) else {
        println!("SKIPPED, the card has no clock");
        return;
    };
    assert!(whole.whole > 0.0 && whole.passes.is_empty(), "{whole:?}");
    assert!(stage.renderer.measure(true));
    let passes = known(&mut stage).expect("the clock is there");
    assert!(passes.passes.len() > 3, "{passes:?}");
    // the effect needs it still
    assert!(!stage.renderer.measure(false));
    let whole = known(&mut stage).expect("the clock is there");
    assert!(whole.whole > 0.0 && whole.passes.is_empty(), "{whole:?}");
}

#[test]
fn the_passes_are_timed() {
    let Some(gpu) = gpu(false) else { return };
    let (probe, _) = Probe::new(EVERYTHING, true);
    let mut stage = stage(&gpu, settings(AntiAliasing::Samples(4)), Some(probe));
    assert!(stage.renderer.times().is_none());
    if !stage.renderer.measure(true) {
        println!("SKIPPED, the card has no clock");
        return;
    }
    for _ in 0..4 {
        shoot(&mut stage, 3);
    }
    let times = stage.renderer.times().expect("some frames are done");
    println!("{times:#?}");
    assert!(times.frame > 3 && times.whole > 0.0 && times.whole < 1000.0);
    // the card works on several passes at a time, and a time goes to the one which ends last: some of the smallest get none
    for name in [
        "shadows",
        "early depth",
        "pyramid",
        "opaque",
        "transparent",
        "resolve",
        "tone",
    ] {
        assert!(times.passes.iter().any(|pass| pass.name == name), "{name}");
    }
    let sum: f32 = times
        .passes
        .iter()
        .filter(|pass| !pass.within)
        .map(|pass| pass.milliseconds)
        .sum();
    assert!(sum <= times.whole * 1.2, "{sum} of {}", times.whole);
    assert!(!stage.renderer.measure(false));
}
