// SPDX-License-Identifier: MPL-2.0

use glam::Vec2;

use super::*;
use crate::common::*;
use crate::frame::{Frame, Instance};
use crate::gpu::GpuOptions;

/// With rays the programs ask for what a card needs for them and for nothing else, whether its maker has rays or not.
#[test]
fn the_programs_with_rays_are_valid() {
    let able = naga::valid::Capabilities::RAY_QUERY
        | naga::valid::Capabilities::TEXTURE_AND_SAMPLER_BINDING_ARRAY
        | naga::valid::Capabilities::TEXTURE_AND_SAMPLER_BINDING_ARRAY_NON_UNIFORM_INDEXING;
    for program in crate::shaders::ALL.iter().copied().flatten() {
        let text = program.text_with_rays();
        if program.base != On::Lit {
            assert_eq!(
                text,
                program.text(true),
                "{} has nothing to do with rays",
                program.name
            );
            continue;
        }
        let module = naga::front::wgsl::parse_str(&text)
            .unwrap_or_else(|error| panic!("{}: {}", program.name, error.emit_to_string(&text)));
        let valid = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), able).validate(&module);
        if let Err(error) = valid {
            panic!("{}: {}", program.name, error.emit_to_string(&text));
        }
    }
}

#[test]
fn nonsense_is_brought_into_range() {
    assert_eq!(RaySettings::nothing().checked(), RaySettings::nothing());
    let wrong = RaySettings {
        on: true,
        range: f32::NAN,
        fidelity: 99,
        scenery_range: -1.0,
        vehicle_range: f32::INFINITY,
    }
    .checked();
    assert_eq!((wrong.range, wrong.fidelity), (500.0, 2));
    assert_eq!((wrong.scenery_range, wrong.vehicle_range), (0.0, 250.0));
}

/// The card doesn't tell wgpu's users how large a structure is, so a number of bytes for each triangle stands for it. Here it is
/// compared with what was really taken.
#[test]
fn the_size_of_the_structures_is_about_right() {
    let gpu = Gpu::headless(&GpuOptions {
        rays: true,
        ..GpuOptions::default()
    });
    let Some(gpu) = gpu.ok().filter(|gpu| gpu.rays().is_there()) else {
        println!("SKIPPED, no card with rays");
        return;
    };
    let mut stage = Stage::on(
        &gpu,
        (64, 64),
        Settings {
            rays: RaySettings {
                on: true,
                ..RaySettings::nothing()
            },
            ..plain_settings()
        },
    );
    // hills of 20 000 triangles
    let side = 101_u32;
    let corners: Vec<_> = (0..side * side)
        .map(|index| {
            let (x, z) = ((index % side) as f32, (index / side) as f32);
            crate::mesh::MeshVertex {
                position: glam::Vec3::new(x - 50.0, (x * 0.7).sin() + (z * 0.4).cos(), z - 50.0),
                normal: glam::Vec3::Y,
                uv: Vec2::new(x, z),
            }
        })
        .collect();
    let indices: Vec<u32> = (0..side - 1)
        .flat_map(|row| (0..side - 1).map(move |column| row * side + column))
        .flat_map(|first| [0, side, side + 1, 0, side + 1, 1].map(|corner| first + corner))
        .collect();
    let grey = stage.colour([128, 128, 128, 255]);
    let things: Vec<Instance> = (0..8)
        .map(|number| {
            let model = stage.model(
                &format!("hills {number}"),
                (corners.clone(), indices.clone()),
                grey,
            );
            thing(number, model, at(number as f64, -5.0, 0.0))
        })
        .collect();
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &things,
        ..Frame::default()
    };
    stage.shoot(&frame);
    let world = stage.renderer.rays().world.as_ref().expect("the rays are on");
    assert_eq!(world.triangles(), 8 * 20_000);
    let Some(report) = gpu.device.generate_allocator_report() else {
        println!("SKIPPED, this interface doesn't tell what it has given away");
        return;
    };
    let taken: u64 = report
        .allocations
        .iter()
        .filter(|allocation| allocation.name.contains("part for rays"))
        .map(|allocation| allocation.size)
        .sum();
    let each = taken as f64 / world.triangles() as f64;
    println!("{each:.1} bytes a triangle");
    let about = structures::STRUCTURE as f64;
    assert!(each > about * 0.4 && each < about * 2.0, "{each}");
}
