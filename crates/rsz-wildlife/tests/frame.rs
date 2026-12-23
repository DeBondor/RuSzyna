// SPDX-License-Identifier: MPL-2.0
//! A frame allocates nothing and stays within its budget; and what it costs (ignored).
#![allow(unsafe_code, reason = "an allocator which counts has to be one")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::time::Instant;

use rsz_core::End;
use rsz_core::glam::DVec3;
use rsz_wildlife::glass::{GlassInsects, Pane, Wiper, splats};
use rsz_wildlife::insects::{Cover, Lamp, Soil, Tuft};
use rsz_wildlife::*;

thread_local!(static COUNT: Cell<u64> = const { Cell::new(0) });

struct Counting;

// SAFETY: everything is handed on to the allocator of the system
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|count| count.set(count.get() + 1));
        // SAFETY: as the caller promised
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: as the caller promised
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const DT: f64 = 1.0 / 60.0;

fn soil(x: f64, _: f64) -> Option<Soil> {
    let cover = if x > 0.0 { Cover::Grass(1.0) } else { Cover::Water };
    Some(Soil {
        height: 0.0,
        normal: DVec3::Y,
        cover,
    })
}

/// Seconds of a warm day which is light and dark at a time, so that everything flies. Returns microseconds a frame.
fn fly(level: Level, frames: u32) -> f64 {
    let budget = Budget::of(level);
    let points: Vec<DVec3> = (0..2000).map(|i| DVec3::Z * f64::from(i) * 10.0).collect();
    let wires: Vec<Wire> = (0..300)
        .map(|i| Wire {
            start: DVec3::new(0.0, 5.7, f64::from(i) * 60.0),
            end: DVec3::new(0.0, 5.7, f64::from(i + 1) * 60.0),
        })
        .collect();
    let lamps: Vec<Lamp> = (0..500)
        .map(|i| Lamp {
            position: DVec3::new(4.0, 6.0, f64::from(i) * 20.0),
            direction: DVec3::NEG_Y,
        })
        .collect();
    let tufts: Vec<Tuft> = (0..1000)
        .map(|i| Tuft {
            position: DVec3::new(-3.0, 0.0, f64::from(i) * 5.0),
            reeds: i % 2 == 0,
        })
        .collect();
    let sky = Sky::default();
    let mut ambient = Ambient::new(3, &budget);
    let mut shown = Vec::with_capacity(budget.instances());
    let (mut most, mut time) = (0, 0.0);
    for frame in 0..frames {
        let z = f64::from(frame) * 20.0 * DT;
        let begun = COUNT.get();
        let start = Instant::now();
        let first = (z / 10.0) as usize;
        let way = Points {
            points: &points[first..],
            step: 10.0,
            plain: 1e9,
        };
        let position = DVec3::Z * z;
        let train = Train {
            horn: frame % 600 < 60,
            ..Train::new(1, position, DVec3::Z, 20.0, &way)
        };
        let first = (z / 60.0) as usize;
        let nearby = Nearby {
            camera: position + DVec3::Y * 3.0,
            sky: &sky,
            train: Some(&train),
            wires: &wires[first..first + 5],
            lamps: &lamps,
            tufts: &tufts,
            soil: &soil,
        };
        ambient.update(DT, &nearby);
        shown.clear();
        ambient.show(&mut shown);
        time += start.elapsed().as_secs_f64();
        assert_eq!(COUNT.get(), begun, "frame {frame} allocates");
        most = most.max(shown.len());
        black_box(&shown);
    }
    assert!(most <= budget.instances(), "{most} of {}", budget.instances());
    assert!(most * 6 > budget.instances(), "{most} of {}", budget.instances());
    let each = time / f64::from(frames) * 1e6;
    println!(
        "{level:?}: {each:.1} us a frame, {most} instances at most of {}",
        budget.instances()
    );
    each
}

#[test]
fn a_frame_allocates_nothing() {
    for level in [Level::Low, Level::Medium, Level::High, Level::Ultra] {
        fly(level, 60 * 40);
    }
}

#[test]
fn animals_at_the_line_allocate_only_when_something_is_decided() {
    let points: Vec<DVec3> = (0..700).map(|i| DVec3::Z * f64::from(i) * 10.0).collect();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: 1e9,
    };
    let land = |_: DVec3, _: f64| {
        Some(Ground {
            height: -0.3,
            water: false,
        })
    };
    let sky = Sky::default();
    let mut keeper = Keeper::new(
        1,
        Settings {
            interval: 0.0,
            ..Settings::default()
        },
    );
    let train = |z: f64| Train::new(1, DVec3::Z * z, DVec3::Z, 25.0, &way);
    for (distance, boars) in [(400.0, true), (900.0, false), (1500.0, true)] {
        keeper.put(0.0, &train(0.0), boars, distance, &land).unwrap();
    }
    let mut changes: Vec<Change> = keeper.take_changes().collect();
    changes.reserve(200);
    let mut shown = Vec::with_capacity(20);
    let mut quiet = 0;
    for step in 1..4000 {
        let now = f64::from(step) * 0.02;
        let trains = [train(25.0 * now)];
        let (begun, before) = (COUNT.get(), changes.len());
        keeper.update(
            now,
            0.02,
            &Around {
                trains: &trains,
                walkers: &[],
                land: &land,
                sky: &sky,
            },
        );
        changes.extend(keeper.take_changes());
        shown.clear();
        keeper.herds().show(now, &mut shown);
        if changes.len() == before {
            // a boar which found no way off yet isn't quiet, but there is none here
            assert_eq!(COUNT.get(), begun, "step {step}");
            quiet += 1;
        }
    }
    assert!(quiet > 3900);
    assert_eq!(keeper.herds().count(), 0);
}

#[test]
#[ignore = "measures; run it alone with --release"]
fn cost() {
    for level in [Level::Low, Level::Medium, Level::High, Level::Ultra] {
        fly(level, 60 * 60);
    }
    let mut mesh = figure::Mesh::default();
    for (kind, clip) in [
        (Kind::Deer, Clip::DeerFlight),
        (Kind::Boar, Clip::BoarGallop),
        (Kind::Sparrow, Clip::SparrowBeating),
    ] {
        let start = Instant::now();
        for i in 0..10_000_u16 {
            let seconds = f32::from(i) * 0.0005;
            figure::shape(
                kind,
                Stance::Clip {
                    clip,
                    variant: 0,
                    seconds,
                },
                &mut mesh,
            );
            black_box(&mesh);
        }
        let each = start.elapsed().as_secs_f64() * 1e2;
        println!(
            "{kind:?}: {each:.1} us a shape, {} triangles",
            mesh.indices.len() / 3
        );
    }
    let mut glasses = GlassInsects::new();
    glasses.drive(true, 100.0 / 3.6, 3600.0);
    glasses.wipe(
        1.0,
        Some(End::Front),
        &[Wiper::default()],
        [Some(0), None, None, None],
    );
    for grid in [60.0, 150.0] {
        let mask = |x: f32, y: f32| [x * y, 0.0, 0.0, 0.0];
        let pane = Pane {
            end: Some(End::Front),
            facing: 1.0,
            grid,
            mask: &mask,
        };
        let mut out = Vec::with_capacity(2000);
        let start = Instant::now();
        for _ in 0..100 {
            out.clear();
            splats(&glasses, End::Front, &pane, 2000, &mut out);
        }
        let each = start.elapsed().as_secs_f64() * 1e4;
        println!("a pane of {grid} cells: {each:.0} us, {} marks", out.len());
    }
}
