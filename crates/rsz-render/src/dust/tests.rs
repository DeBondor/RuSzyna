// SPDX-License-Identifier: MPL-2.0
//! The card works out the same dust and snow as `rsz-track` does, whose numbers are compared with the original.

use glam::{DVec3, Vec3};
use rsz_track::catenary::dust::Dust as Numbers;

use super::*;
use crate::pipelines::module;
use crate::shaders::{Base, Program, wgsl};

/// Asks the shader at many places. In and out are groups of four numbers: the place from the camera and the height over the rails, the
/// normal and the bend; then the dust and the snow.
const ASK: &str = "
@group(0) @binding(0) var<storage, read> asked: array<vec4f>;
@group(0) @binding(1) var<storage, read_write> told: array<vec4f>;

@compute @workgroup_size(1)
fn ask(@builtin(global_invocation_id) id: vec3u) {
    let place = asked[2u * id.x];
    let up = asked[2u * id.x + 1u];
    told[id.x] = vec4f(dust_amount(place.xyz, up.xyz, place.w, 1.0), line_snow_amount(place.xyz, up.xyz, place.w, up.w, 1.0), 0.0, 0.0);
}
";

const PROGRAM: Program = Program::new("line dust by numbers", Base::None, &[wgsl!("dust/amount"), ASK]);

fn of(numbers: &Numbers) -> LineDust {
    let frame = numbers.frame(DVec3::ZERO, true);
    LineDust {
        colour: frame.colour,
        params: frame.params,
        params2: frame.params2,
        profile: frame.profile,
        snow_colour: frame.snow_colour,
        snow_params: frame.snow_params,
        snow_params2: frame.snow_params2,
    }
}

/// What the card says of places.
fn told(gpu: &Gpu, camera: DVec3, dust: &LineDust, asked: &[[Vec4; 2]]) -> Vec<[f32; 2]> {
    let device = &gpu.device;
    let buffer = |usage, size| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let size = size_of_val(asked) as u64;
    let places = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, size);
    let answers = buffer(
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        size / 2,
    );
    let copy = buffer(
        wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        size / 2,
    );
    let numbers = uniform_buffer::<Block>(gpu, "line dust");
    gpu.queue
        .write_buffer(&places, 0, bytemuck::cast_slice(asked.as_flattened()));
    gpu.queue
        .write_buffer(&numbers, 0, bytemuck::bytes_of(&block(camera, dust, true)));
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module(gpu, &PROGRAM),
        entry_point: Some("ask"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let group = |number: u32, entries: &[(u32, &wgpu::Buffer)]| {
        let entries: Vec<_> = entries
            .iter()
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(number),
            entries: &entries,
        })
    };
    let groups = [
        group(0, &[(0, &places), (1, &answers)]),
        group(1, &[(Uniform::LineDust.binding(), &numbers)]),
    ];
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(&pipeline);
        for (number, group) in (0..).zip(&groups) {
            pass.set_bind_group(number, group, &[]);
        }
        pass.dispatch_workgroups(asked.len() as u32, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&answers, 0, &copy, 0, size / 2);
    gpu.queue.submit([encoder.finish()]);
    copy.slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.expect("it is read"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the card goes on");
    let bytes = copy.slice(..).get_mapped_range().expect("it is there").to_vec();
    let number = |at: usize| f32::from_le_bytes([0, 1, 2, 3].map(|byte| bytes[at + byte]));
    (0..asked.len())
        .map(|index| [number(16 * index), number(16 * index + 4)])
        .collect()
}

#[test]
fn the_card_works_out_the_dust_and_the_snow_of_rsz_track() {
    let Some(gpu) = crate::common::gpu() else {
        return;
    };
    let mut numbers = Numbers::default();
    (numbers.strength, numbers.snow_strength) = (numbers.strength.max(0.8), numbers.snow_strength.max(0.8));
    let camera = DVec3::new(-110_352.3, 11.6, 428.7);
    let rail = 9.25;
    let mut asked = Vec::new();
    let mut expected = Vec::new();
    for index in 0..600_u32 {
        // places all round, near and far, and surfaces of all directions
        let part = |by: f32| (index as f32 * by).fract();
        let far = 1.0 + 220.0 * part(0.137) * part(0.137);
        let (turn, tilt) = (
            part(0.618) * std::f32::consts::TAU,
            part(0.29) * std::f32::consts::PI,
        );
        let place = Vec3::new(turn.cos() * far, 9.0 * part(0.071) - 2.5, turn.sin() * far);
        let round = part(0.413) * std::f32::consts::TAU;
        let normal = Vec3::new(tilt.sin() * round.cos(), tilt.cos(), tilt.sin() * round.sin());
        let bend = if index % 3 == 0 { 0.0 } else { 40.0 * part(0.77) };
        let at = camera + place.as_dvec3();
        let (height, range) = ((at.y - rail) as f32, place.length());
        asked.push([place.extend(height), normal.extend(bend)]);
        expected.push([
            numbers.amount(at, normal, Some(rail), 0.0, range),
            numbers.snow(at, normal, Some(rail), 0.0, range, bend),
        ]);
    }
    let told = told(&gpu, camera, &of(&numbers), &asked);
    for (index, (told, expected)) in told.iter().zip(&expected).enumerate() {
        for part in 0..2 {
            let apart = (told[part] - expected[part]).abs();
            assert!(
                apart < 0.02,
                "{index}, {part}: {told:?}, not {expected:?} at {:?}",
                asked[index]
            );
        }
    }
    for part in 0..2 {
        let some = expected.iter().filter(|amounts| amounts[part] > 0.1).count();
        assert!(some > 100, "{part}: {some} places with something on them");
    }
}

#[test]
fn the_rails_of_a_part_fit_into_half_a_number() {
    let back = |rail: f64, camera: f64| {
        let bits = rail_bits(rail, camera);
        assert_eq!(bits & 0xffff, 0);
        (f64::from(bits >> 16) - RAIL_LEVEL) * RAIL_STEP + camera
    };
    for (rail, camera) in [(112.3, 115.9), (-4.0, 250.0), (80.0, 80.0)] {
        assert!((back(rail, camera) - rail).abs() <= 0.5 * RAIL_STEP + 1e-9);
    }
    // from an aeroplane: too far to see any dust, and never "no rails"
    assert!(rail_bits(0.0, 9000.0) >> 16 == 1 && rail_bits(9000.0, 0.0) >> 16 == 65535);
}

#[test]
fn nothing_is_there_while_it_is_off() {
    let Some(gpu) = crate::common::gpu() else {
        return;
    };
    let mut settings = Settings::default();
    assert!(!settings.line_dust.on, "off as the game comes");
    assert_eq!(Dust::default().needs(&gpu, &settings), Needs::default());
    settings.line_dust.on = true;
    assert_eq!(
        Dust::default().needs(&gpu, &settings).switches,
        Switches::LINE_DUST
    );
    assert_eq!(
        settings.without("line dust").line_dust,
        LineDustSettings::default()
    );
}
