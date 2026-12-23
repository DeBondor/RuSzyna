// SPDX-License-Identifier: MPL-2.0
//! What only the crate can see of the effects of lamps: the numbers the dark places are made of, against those of the C++, and how many maps
//! are drawn.

#[path = "../../tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex};

use glam::{DMat4, DVec3, Vec2, Vec3};

use super::*;
use crate::effects::Effects;
use crate::frame::{Instance, Lamp};
use crate::mesh::MeshVertex;
use crate::{Camera, Frame, Gpu, Renderer};
use common::{Stage, at, floor, gpu, night, plain_settings, thing};

/// What a test sees of the effects inside of a renderer.
#[derive(Debug)]
pub(super) struct Watch {
    /// The sun, in place of that of the sky.
    pub sun: Vec3,
    seen: Mutex<(Option<wgpu::Buffer>, u64)>,
}

impl Watch {
    pub fn look(&self, results: Option<&wgpu::Buffer>, drawn: u64) {
        *self.seen.lock().expect("nobody has failed with it") = (results.cloned(), drawn);
    }

    fn drawn(&self) -> u64 {
        self.seen.lock().expect("nobody has failed with it").1
    }
}

fn stage(gpu: &Gpu, sun: Vec3, lamp_effects: LampEffectSettings) -> (Stage, Arc<Watch>) {
    let watch = Arc::new(Watch {
        sun,
        seen: Mutex::default(),
    });
    let effects = Effects {
        lamps: Lamps {
            watch: Some(Arc::clone(&watch)),
            ..Lamps::default()
        },
        ..Effects::default()
    };
    let settings = Settings {
        lamp_effects,
        ..plain_settings()
    };
    let stage = Stage {
        renderer: Renderer::with(gpu, settings, effects),
        target: crate::capture::Offscreen::new(gpu, 64, 64),
        time: 50.0,
    };
    (stage, watch)
}

/// The bytes of a buffer on the card.
fn read(gpu: &Gpu, buffer: &wgpu::Buffer) -> Vec<f32> {
    let copy = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: buffer.size(),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_buffer_to_buffer(buffer, 0, &copy, 0, buffer.size());
    gpu.queue.submit([encoder.finish()]);
    copy.slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.expect("it is read"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the card goes on");
    let bytes = copy.slice(..).get_mapped_range().expect("it is there");
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect()
}

type Mesh = (Vec<MeshVertex>, Vec<u32>);

/// A flat piece of four corners in their order.
fn face(mesh: &mut Mesh, corners: [[f32; 3]; 4], normal: Vec3) {
    let first = mesh.0.len() as u32;
    mesh.0.extend(corners.map(|corner| MeshVertex {
        position: Vec3::from_array(corner),
        normal,
        uv: Vec2::ZERO,
    }));
    mesh.1.extend([0, 1, 2, 0, 2, 3].map(|index| first + index));
}

fn level(mesh: &mut Mesh, [x0, z0, x1, z1]: [f32; 4], height: f32, down: bool) {
    let corners = [
        [x0, height, z0],
        [x0, height, z1],
        [x1, height, z1],
        [x1, height, z0],
    ];
    face(mesh, corners, if down { Vec3::NEG_Y } else { Vec3::Y });
}

fn slab(mesh: &mut Mesh, sides: [f32; 4], bottom: f32, top: f32) {
    level(mesh, sides, top, false);
    level(mesh, sides, bottom, true);
}

/// The scenery of `tests/unit/test_sky_occlusion_characterisation.cpp`: the ground with a hill, the deck of a bridge, a mast, a wall seen
/// edge on, a long gallery and two slopes whose normals don't tell which side they are.
fn sky_scene() -> Mesh {
    let mut mesh = Mesh::default();
    level(&mut mesh, [-70.3, -75.7, 72.4, 66.1], 0.3, false);
    level(&mut mesh, [20.2, 18.7, 41.9, 47.3], 9.4, false);
    level(&mut mesh, [43.6, 20.1, 44.4, 20.9], 25.0, false);
    slab(&mut mesh, [-33.3, -14.6, 26.8, -5.2], 6.7, 7.9);
    face(
        &mut mesh,
        [
            [-50.2, 0.0, 12.3],
            [-50.2, 12.0, 12.3],
            [-50.2, 12.0, 30.3],
            [-50.2, 0.0, 30.3],
        ],
        Vec3::X,
    );
    slab(&mut mesh, [-61.7, -70.4, -52.1, 21.3], 4.6, 5.3);
    face(
        &mut mesh,
        [
            [50.3, 3.0, -40.2],
            [50.3, 3.0, -20.2],
            [63.3, 6.0, -20.2],
            [63.3, 6.0, -40.2],
        ],
        Vec3::X,
    );
    face(
        &mut mesh,
        [
            [50.3, 3.0, -60.2],
            [63.3, 6.0, -60.2],
            [63.3, 6.0, -44.2],
            [50.3, 3.0, -44.2],
        ],
        Vec3::X,
    );
    mesh
}

const SLANTING: Vec3 = Vec3::new(0.5, 0.6, 0.3);

/// The eight numbers of each texel, in rows.
fn dark_numbers(sun: Vec3) -> Option<Vec<[f32; 8]>> {
    let gpu = gpu()?;
    let settings = LampEffectSettings {
        dark_places: DarkPlaces::Near,
        ..LampEffectSettings::of(Quality::Low)
    };
    let (mut stage, watch) = stage(&gpu, sun, settings);
    let grey = stage.colour([128, 128, 128, 255]);
    let model = stage.model("sky scene", sky_scene(), grey);
    let gpu = stage.renderer.gpu.clone();
    stage
        .renderer
        .scenery
        .add(&gpu, vec![Instance::new(1, model, DMat4::IDENTITY)], &[]);
    let frame = Frame {
        camera: Camera {
            position: DVec3::new(3.0, 2.0, 5.0),
            ..Camera::default()
        },
        ..Frame::default()
    };
    for _ in 0..60 {
        stage.draw(&frame);
    }
    let results = watch.seen.lock().expect("nobody has failed with it").0.clone()?;
    let numbers = read(&gpu, &results);
    Some(numbers.as_chunks::<8>().0.to_vec())
}

/// Compares lines of the file of the C++, `x z : four heights / three shares ...`, with the numbers. Gives how many there were and how
/// many differ.
fn compared(numbers: &[[f32; 8]], lines: &str) -> (usize, Vec<String>) {
    let mut count = 0;
    let mut wrong = Vec::new();
    for line in lines.lines() {
        let words: Vec<f32> = line
            .split([' ', ':', '/'])
            .filter(|word| !word.is_empty())
            .filter_map(|word| word.parse().ok())
            .collect();
        let [x, z, expected @ ..] = &words[..] else {
            continue;
        };
        if expected.len() < 7 {
            continue;
        }
        count += 1;
        let found = &numbers[*z as usize * 256 + *x as usize];
        // shares were kept in halves there; steps of the search land on other texels where they are right between two
        let tolerances = [0.01, 0.01, 0.05, 0.05, 0.002, 0.002, 0.002];
        let same = expected
            .iter()
            .zip(found)
            .zip(tolerances)
            .all(|((a, b), tolerance)| (a - b).abs() <= tolerance);
        if !same {
            wrong.push(format!("{line}\n    {found:?}"));
        }
    }
    (count, wrong)
}

#[test]
fn dark_places_have_the_numbers_of_the_original() {
    let Some(numbers) = dark_numbers(SLANTING) else {
        return;
    };
    let (count, wrong) = compared(&numbers, GOLDEN);
    assert_eq!(count, 12);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Some lines of `tests/unit/data/skyocclusion/light.txt`, "slanting".
const GOLDEN: &str = "\
1 1 : 0.300000012 10000 -10000 -10000 / 0.638671875 0 0 -2.50195312
71 1 : 0.300000012 10000 -10000 -10000 / 0.979980469 0 0 -1000
191 1 : 0.300000012 10000 -10000 -10000 / 0.616210938 0 0 1.16992188
201 1 : 5.30000019 4.5999999 -10000 1.29999995 / 0.876464844 0.326171875 0.3984375 -2.50195312
41 41 : 9.39999962 10000 -10000 -10000 / 1 0 0 -11.6015625
11 41 : 0.300000012 10000 -10000 -10000 / 0.837890625 0 0 -2.50195312
51 201 : 3.27692342 3.27692342 1.23744035 0.776923418 / 0.760253906 0.572753906 0.572753906 -2.0390625
61 201 : 5.35384655 5.35384655 5.35384655 1.29999995 / 1 0.486572266 0.602050781 -7.5546875
201 211 : 5.30000019 4.5999999 -10000 1.29999995 / 1 0.397216797 0.477539062 -2.50195312
1 241 : 7.89999962 6.69999981 -10000 1.29999995 / 1 0.596679688 0.692382812 -2.50195312
21 241 : 7.9000001 6.70000029 -10000 1.29999995 / 1 0.647949219 0.751953125 -2.50195312
231 241 : 7.9000001 6.69999981 -10000 1.29999995 / 1 0.458251953 0.55859375 -2.50195312
";

#[test]
#[ignore = "needs the C++ in RSZ_CPP_DIR"]
fn dark_places_have_all_the_numbers_of_the_original() {
    let Ok(folder) = std::env::var("RSZ_CPP_DIR") else {
        return;
    };
    let path = std::path::Path::new(&folder).join("tests/unit/data/skyocclusion/light.txt");
    let text = std::fs::read_to_string(path).expect("the numbers of the C++");
    for (name, sun) in [
        ("slanting", SLANTING),
        ("low", Vec3::new(-0.7, 0.1, 0.2)),
        ("overhead", Vec3::Y),
        ("under the horizon", Vec3::new(0.4, -0.3, 0.1)),
    ] {
        let start = text
            .find(&format!("==== {name}\n"))
            .or_else(|| text.find(&format!("==== {name}\r\n")));
        let part = &text[start.expect("its part") + 5..];
        let part = &part[..part.find("====").unwrap_or(part.len())];
        let Some(numbers) = dark_numbers(sun) else { return };
        let (count, wrong) = compared(&numbers, part);
        println!("{name}: {} of {count} differ", wrong.len());
        for line in wrong.iter().take(12) {
            println!("{line}");
        }
        assert!(count > 200 && wrong.len() * 100 <= count, "{name}");
    }
}

#[test]
fn what_stands_still_is_drawn_once() {
    let Some(gpu) = gpu() else { return };
    let settings = LampEffectSettings {
        dark_places: DarkPlaces::Off,
        cab_light: 0,
        ..LampEffectSettings::default()
    };
    let (mut stage, watch) = stage(&gpu, Vec3::Y, settings);
    let grey = stage.colour([128, 128, 128, 255]);
    let ground = stage.model("ground", floor(20.0), grey);
    let post = stage.plate(Vec2::new(0.2, 1.0), [90, 90, 90, 255]);
    stage.renderer.scenery.add(
        &gpu,
        vec![
            Instance::new(1, ground, DMat4::IDENTITY),
            Instance::new(2, post, at(0.0, 1.0, 8.0)),
        ],
        &[],
    );
    let lamp = |x: f64| Lamp {
        position: DVec3::new(x, 5.0, 7.0),
        colour: Vec3::splat(20.0),
        shadows: true,
        ..Lamp::default()
    };
    let lamps = [lamp(-3.0), lamp(3.0)];
    let camera = Camera::looking_at(DVec3::new(0.0, 3.0, -4.0), DVec3::new(0.0, 0.0, 8.0));
    let mut draw = |instances: &[Instance], x: f64| {
        stage.draw(&Frame {
            camera: Camera {
                position: camera.position + DVec3::X * x,
                ..camera
            },
            sky: night(),
            lamps: &lamps,
            instances,
            ..Frame::default()
        });
        watch.drawn()
    };
    // a lamp is known to stand still from the second frame on
    let mut counts = Vec::new();
    for number in 0..40 {
        counts.push(draw(&[], f64::from(number) * 0.05));
    }
    let first = counts[8];
    assert_eq!(first, 12, "six maps for each: {counts:?}");
    assert_eq!(
        counts[39], first,
        "and no more, wherever the camera goes: {counts:?}"
    );
    // somebody walks by: only the sides that see him, every second frame
    let walker = thing(9, post, at(-3.0, 1.0, 9.0));
    let mut after = 0;
    for _ in 0..10 {
        after = draw(std::slice::from_ref(&walker), 2.0);
    }
    assert!((first + 5..first + 40).contains(&after), "{after}");
    let settled = draw(&[], 2.0);
    let mut gone = 0;
    for _ in 0..10 {
        gone = draw(&[], 2.0);
    }
    assert_eq!(gone, settled, "the old maps are taken back without drawing");
}
