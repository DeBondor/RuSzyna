// SPDX-License-Identifier: MPL-2.0
//! The drops as the card has them: they land, flow together, run down, are blown up, and go with the blades.

use crate::common;

use std::sync::{Arc, Mutex};

use glam::{DMat4, DVec3, Vec2, Vec3};

use super::*;
use crate::effects::Effects;
use crate::frame::Weather;
use crate::{Camera, Frame, Gpu, Renderer};
use common::{Stage, gpu, plain_settings};

/// The buffers of the drops of a renderer and of what covers the glass.
#[derive(Debug, Default)]
pub(super) struct Watch(Mutex<Option<[wgpu::Buffer; 2]>>);

impl Watch {
    pub fn look(&self, drops: &wgpu::Buffer, cover: &wgpu::Buffer) {
        *self.0.lock().expect("nobody has failed with it") = Some([drops.clone(), cover.clone()]);
    }
}

/// A drop: where in the pictures (m), how much water (mm3), how fast (m/s).
#[derive(Clone, Copy, Debug)]
struct Drop {
    place: Vec2,
    volume: f32,
    velocity: Vec2,
}

struct Glasshouse {
    stage: Stage,
    watch: Arc<Watch>,
    gpu: Gpu,
    panes: Panes,
}

const WIDTH: f32 = 1.0;
const HEIGHT: f32 = 0.7;

impl Glasshouse {
    /// One pane which looks to the north, leaning back a little.
    fn new() -> Option<Self> {
        let gpu = gpu()?;
        let watch = Arc::new(Watch::default());
        let effects = Effects {
            windscreen: Windscreen {
                watch: Some(Arc::clone(&watch)),
                ..Windscreen::default()
            },
            ..Effects::default()
        };
        let settings = Settings {
            windscreen: WindscreenSettings::default(),
            ..plain_settings()
        };
        let stage = Stage {
            renderer: Renderer::with(&gpu, settings, effects),
            target: crate::capture::Offscreen::new(&gpu, 32, 32),
            time: 50.0,
        };
        let up = Vec3::new(0.0, 0.97, -0.24).normalize() * HEIGHT;
        let corner = Vec3::new(-WIDTH / 2.0, -HEIGHT / 2.0, 1.0);
        let right = Vec3::X * WIDTH;
        let corners = [corner, corner + right, corner + right + up, corner + up];
        let triangles = [[0, 1, 2], [0, 2, 3]].map(|which| {
            let uv = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
            (which.map(|at| corners[at]), which.map(|at| uv[at]))
        });
        Some(Self {
            stage,
            watch,
            gpu,
            panes: Panes::of_mesh(triangles, Vec3::ZERO, None),
        })
    }

    /// So many frames of a 30th of a second, at a speed, with the places of a blade in each of them, if there is one.
    fn go(&mut self, frames: u32, rain: f32, speed: f32, blades: &[[Blade; 1]]) {
        for number in 0..frames {
            let cab = WetCab {
                velocity: Vec3::Z * speed,
                blades: blades.get(number as usize).map_or(&[], |blade| blade),
                ..WetCab::new(DMat4::IDENTITY, &self.panes)
            };
            self.stage.renderer.render(
                &Frame {
                    camera: Camera::looking_at(DVec3::ZERO, DVec3::Z),
                    elapsed: 1.0 / 30.0,
                    weather: Weather {
                        rain,
                        ..Weather::default()
                    },
                    windscreen: WindscreenInput { cab: Some(cab) },
                    ..Frame::default()
                },
                &self.stage.target.target(),
            );
        }
    }

    /// So many seconds of weather at a speed, in so many frames a second. It snows in the frost.
    fn pass(&mut self, seconds: f32, rate: f32, speed: f32, weather: &Weather<'_>) {
        for _ in 0..(seconds * rate).round() as u32 {
            let cab = WetCab {
                velocity: Vec3::Z * speed,
                temperature: if weather.snow > 0.0 { -6.0 } else { 10.0 },
                ..WetCab::new(DMat4::IDENTITY, &self.panes)
            };
            self.stage.renderer.render(
                &Frame {
                    camera: Camera::looking_at(DVec3::ZERO, DVec3::Z),
                    elapsed: 1.0 / rate,
                    weather: *weather,
                    windscreen: WindscreenInput { cab: Some(cab) },
                    ..Frame::default()
                },
                &self.stage.target.target(),
            );
        }
    }

    /// What lies on the glass, over all cells: the snow, mm, the mist, and in how many there is snow.
    fn cover(&self) -> [f32; 3] {
        let bytes = self.read(1);
        let cells = bytes.as_chunks::<16>().0.iter().map(|cell| {
            let snow = f32::from_le_bytes([cell[0], cell[1], cell[2], cell[3]]);
            let mist = f32::from(u16::from_le_bytes([cell[4], cell[5]])) / 65535.0;
            [snow, mist, f32::from(u8::from(snow > 0.0))]
        });
        let cells: Vec<[f32; 3]> = cells.collect();
        [0, 1, 2].map(|part| cells.iter().map(|cell| cell[part]).sum())
    }

    fn drops(&self) -> Vec<Drop> {
        let numbers: Vec<f32> = self
            .read(0)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect();
        numbers
            .as_chunks::<12>()
            .0
            .iter()
            .filter(|drop| drop[2] > 0.0)
            .map(|drop| Drop {
                place: Vec2::new(drop[0], drop[1]),
                volume: drop[2],
                velocity: Vec2::new(drop[4], drop[5]),
            })
            .collect()
    }

    /// The bytes of one of the buffers which are watched.
    fn read(&self, which: usize) -> Vec<u8> {
        let buffers = self.watch.0.lock().expect("nobody has failed with it");
        let buffer = &buffers.as_ref().expect("a frame was drawn")[which];
        let copy = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: buffer.size(),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(buffer, 0, &copy, 0, buffer.size());
        self.gpu.queue.submit([encoder.finish()]);
        copy.slice(..)
            .map_async(wgpu::MapMode::Read, |result| result.expect("it is read"));
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the card goes on");
        copy.slice(..).get_mapped_range().expect("it is there").to_vec()
    }
}

fn water(drops: &[Drop]) -> f32 {
    drops.iter().map(|drop| drop.volume).sum()
}

/// Millimetres of water that cross the pane upwards in a second.
fn flow(drops: &[Drop]) -> f32 {
    drops.iter().map(|drop| drop.volume * drop.velocity.y).sum()
}

#[test]
fn drops_land_grow_and_run_down() {
    let Some(mut house) = Glasshouse::new() else {
        return;
    };
    house.go(3, 0.0, 0.0, &[]);
    assert!(house.drops().is_empty(), "it is dry");
    house.go(90, 1.0, 0.0, &[]);
    let early = house.drops();
    house.go(400, 1.0, 0.0, &[]);
    let late = house.drops();
    let largest = |drops: &[Drop]| drops.iter().map(|drop| drop.volume).fold(0.0, f32::max);
    println!(
        "{} drops of {:.0} mm3, then {} of {:.0} mm3, the largest {:.1} and {:.1}",
        early.len(),
        water(&early),
        late.len(),
        water(&late),
        largest(&early),
        largest(&late)
    );
    assert!(
        early.len() > 300 && late.len() > early.len(),
        "{} {}",
        early.len(),
        late.len()
    );
    assert!(water(&late) > water(&early) && largest(&late) > 20.0);
    for drop in &late {
        assert!(drop.volume.is_finite() && drop.velocity.is_finite());
        assert!(
            drop.place.cmpgt(Vec2::ZERO).all() && drop.place.x < WIDTH + 0.02 && drop.place.y < HEIGHT + 0.02
        );
    }
    // small ones are held, large ones go down
    let moving = |drop: &&Drop| drop.velocity.length() > 0.002;
    let small: Vec<_> = late.iter().filter(|drop| drop.volume < 5.0).collect();
    let stuck = small.iter().filter(|drop| !moving(drop)).count();
    assert!(stuck * 10 > small.len() * 9, "{stuck} of {}", small.len());
    assert!(flow(&late) < 0.0);
    let up = late
        .iter()
        .filter(moving)
        .filter(|drop| drop.velocity.y > 0.0)
        .count();
    assert!(up * 5 < late.iter().filter(moving).count(), "{up} go up");
}

#[test]
fn no_water_is_lost_when_drops_flow_together() {
    let Some(mut house) = Glasshouse::new() else {
        return;
    };
    // so little that nothing runs over the edge yet
    house.go(100, 0.4, 0.0, &[]);
    house.go(1, 0.0, 0.0, &[]);
    let before = house.drops();
    house.go(60, 0.0, 0.0, &[]);
    let after = house.drops();
    // drops of a few mm lose about 0.01 mm3 a second
    let dried = before.len() as f32 * 0.01 * 2.0;
    let (a, b) = (water(&before), water(&after));
    assert!(
        b <= a * 1.001 && b > a - dried - 0.05 * a,
        "{a} to {b}, {dried} dried"
    );
}

#[test]
fn the_wind_of_the_speed_drives_the_water_up() {
    let Some(mut house) = Glasshouse::new() else {
        return;
    };
    // it gets wet standing, then the train goes: slowly, and with 160 km/h
    house.go(250, 1.0, 0.0, &[]);
    let standing = flow(&house.drops());
    house.go(30, 1.0, 10.0, &[]);
    let slow = flow(&house.drops());
    house.go(30, 1.0, 45.0, &[]);
    let fast = flow(&house.drops());
    println!("standing {standing:.1}, at 36 km/h {slow:.1}, at 160 km/h {fast:.1} mm3 m/s");
    assert!(standing < -1.0 && slow < 0.0, "{standing} {slow}");
    assert!(fast > standing.abs(), "{standing} {fast}");
}

#[test]
fn a_blade_takes_the_drops_along() {
    let Some(mut house) = Glasshouse::new() else {
        return;
    };
    house.go(200, 1.0, 0.0, &[]);
    let before = house.drops();
    // an upright blade over the middle half of the height, from the left edge to the middle, as seen from outside
    let pane = house.panes.list()[0].clone();
    let blade = |share: f32| {
        let at = |x: f32, y: f32| pane.centre + pane.right * (x * pane.half.x) + pane.up * (y * pane.half.y);
        let x = -1.0 + share;
        Blade {
            from: at(x, -0.5),
            to: at(x, 0.5),
        }
    };
    let blades: Vec<[Blade; 1]> = (0..=20).map(|step| [blade(step as f32 / 20.0)]).collect();
    house.go(21, 0.0, 0.0, &blades);
    let after = house.drops();
    let gap = 8.0 / 1000.0;
    let within = |drops: &[Drop], x: std::ops::Range<f32>| {
        let inside = |drop: &&Drop| {
            x.contains(&((drop.place.x - gap) / WIDTH))
                && (0.3..0.7).contains(&((drop.place.y - gap) / HEIGHT))
        };
        drops.iter().filter(inside).map(|drop| drop.volume).sum::<f32>()
    };
    let (wiped, was) = (within(&after, 0.06..0.44), within(&before, 0.06..0.44));
    let (edge, edge_was) = (within(&after, 0.49..0.56), within(&before, 0.49..0.56));
    println!("wiped: {was:.0} to {wiped:.0} mm3, before the blade: {edge_was:.0} to {edge:.0} mm3");
    assert!(wiped < 0.12 * was, "{was} {wiped}");
    assert!(
        edge > 1.5 * edge_was,
        "the water is before the blade: {edge_was} {edge}"
    );
    let beside = |drops: &[Drop]| within(drops, 0.62..0.98);
    assert!(beside(&after) > 0.7 * beside(&before), "elsewhere it stays");
}

#[test]
fn as_much_snow_and_mist_gathers_with_many_pictures_a_second_as_with_few() {
    let snows = Weather {
        snow: 0.85,
        ..Weather::default()
    };
    let rains = Weather {
        rain: 0.3,
        ..Weather::default()
    };
    let mut found = Vec::new();
    for rate in [30.0, 60.0, 240.0] {
        let Some(mut house) = Glasshouse::new() else {
            return;
        };
        // on the glass of a train which stands the snow comes slowest
        house.pass(4.0, rate, 0.0, &snows);
        let standing = house.cover();
        house.pass(4.0, rate, 28.0, &snows);
        let fast = house.cover();
        let Some(mut house) = Glasshouse::new() else {
            return;
        };
        house.pass(8.0, rate, 0.0, &rains);
        let mist = house.cover()[1];
        println!("{rate} a second: standing {standing:?}, fast {fast:?}, mist {mist}");
        found.push([standing[0], standing[2], fast[0], fast[2], mist]);
    }
    for (few, many) in found.iter().zip(&found[1..]) {
        for (few, many) in few.iter().zip(many) {
            assert!(*few > 0.0 && (many / few - 1.0).abs() < 0.12, "{found:?}");
        }
    }
}
