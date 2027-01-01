// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::common::own_gpu;

fn unhalf(bits: u32) -> f32 {
    let (exponent, fraction) = ((bits >> 10 & 31) as i32, (bits & 1023) as f32 / 1024.0);
    if exponent == 0 {
        fraction * 2_f32.powi(-14)
    } else {
        (1.0 + fraction) * 2_f32.powi(exponent - 15)
    }
}

#[test]
fn a_corner_comes_back_out_of_its_bits() {
    for (bend, flutter, phase, swing, turn) in [
        (0.0, 0.0, 0.0, 0.0, 0.0),
        (0.168, 0.05, 0.37, 0.0, 0.0),
        (0.54, 0.0004, 0.99, 0.23, 0.61),
        (1.0, 0.25, 0.5, 0.5, 0.96),
    ] {
        let coded = 2.0 + if swing > 0.0 { swing * 100.0 + turn } else { 0.0 };
        for mark in [0.0, 2.0] {
            let [a, b] = packed(Vec4::new(bend, flutter, phase + mark, coded));
            assert!((unhalf(a & 0xffff) - bend).abs() <= bend * 1e-3);
            assert!((unhalf(a >> 16) - flutter).abs() <= flutter * 1e-3 + 1e-7);
            assert!(((b & 1023) as f32 / 1024.0 - phase).abs() < 2e-3);
            assert!(((b >> 10 & 1023) as f32 / 1024.0 - turn).abs() < 2e-3);
            assert_eq!(b >> 20, (swing * 100.0_f32).round() as u32);
        }
    }
}

fn part(nearest: f32, farthest: f32) -> Part {
    let mut model = crate::PreparedModel::default();
    model.add_mesh(
        &[crate::mesh::MeshVertex::default(); 3],
        &[0, 1, 2],
        crate::MaterialId(0),
    );
    Part {
        nearest: nearest * nearest,
        farthest: farthest * farthest,
        ..model.parts()[0].clone()
    }
}

#[test]
fn only_a_tree_with_leaves_shelters() {
    let of = |names: &[&str]| {
        let mut model = rsz_model::Model::default();
        for name in names {
            model.add(None, rsz_model::Submodel::new(*name, rsz_model::Kind::Group));
        }
        Tree::of(&model).shelters
    };
    assert!(of(&["lod2_bark", "lod2_leaves0"]));
    assert!(!of(&["lod2_bark", "lod2_twigs"]));
}

#[test]
fn of_two_levels_near_a_bound_each_pixel_shows_one() {
    // bark of the first level, its leaves near by and farther away, and the second level
    let parts = [
        part(0.0, 300.0),
        part(0.0, 60.0),
        part(60.0, 300.0),
        part(300.0, 700.0),
    ];
    let mut tree = Tree::default();
    tree.measure(&parts);
    assert_eq!(tree.bounds, [60.0_f32, 300.0, 700.0].map(|bound| bound * bound));
    assert_eq!(tree.shadow_level(100.0), 300.0 * 300.0);
    assert_eq!(tree.shadow_level(400.0 * 400.0), 400.0 * 400.0);
    assert_eq!(tree.passing(200.0 * 200.0), None);
    assert_eq!(tree.passing(701.0 * 701.0), None);

    let level = 285.0_f32 * 285.0;
    let passing = tree.passing(level).expect("it passes over");
    assert_eq!(passing.0, 300.0 * 300.0);
    assert!((passing.1 - 0.5).abs() < 1e-3, "{passing:?}");
    let there: Vec<_> = parts.iter().map(|part| thinned(part, level, passing)).collect();
    let [Some(bark), None, Some(leaves), Some(next)] = there[..] else {
        panic!("{there:?}");
    };
    assert_eq!(bark, leaves);
    // what the shader does with them
    let shows = |there: f32, noise: f32| {
        if there < 0.0 {
            noise >= -there
        } else {
            noise < there
        }
    };
    for step in 0..100 {
        let noise = step as f32 / 100.0;
        assert!(shows(bark, noise) != shows(next, noise), "{noise}");
    }
    // near the end of the leaves near by the bark stays whole
    let level = 58.0_f32 * 58.0;
    let passing = tree.passing(level).expect("it passes over");
    assert_eq!(thinned(&parts[0], level, passing), Some(1.0));
    assert!(thinned(&parts[2], level, passing).is_some_and(|there| there < 0.0));
}

#[test]
fn the_buffer_grows_and_keeps_what_is_in_it() {
    let Some(gpu) = own_gpu() else { return };
    let mut store = SwayStore::new(&gpu);
    assert_eq!(store.first(1), NOWHERE);
    store.take(&gpu, 1, 1000).expect("room");
    let write = |store: &SwayStore, model: u32, value: u32| {
        let at = u64::from(store.first(model)) * size_of::<Swaying>() as u64;
        gpu.queue
            .write_buffer(store.buffer(), at, bytemuck::cast_slice(&[[value, value]]));
    };
    write(&store, 1, 7);
    store.take(&gpu, 2, FIRST * 3).expect("room");
    write(&store, 2, 9);
    let read = |model: u32| {
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 8,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(store.buffer(), u64::from(store.first(model)) * 8, &buffer, 0, 8);
        gpu.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let bytes = buffer
            .slice(..)
            .get_mapped_range()
            .expect("it is mapped")
            .to_vec();
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    };
    assert_eq!((read(1), read(2)), (7, 9));
    store.give(1);
    assert!(!store.holds(1));
    store.take(&gpu, 3, 500).expect("room");
    assert_eq!(store.first(3), 0, "the place of the one which went");
}
