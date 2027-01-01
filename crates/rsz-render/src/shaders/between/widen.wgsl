// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_frameinterpolation_reconstruct_dilated_velocity_and_previous_depth.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the
// licence is in between.wgsl.
// The movement and the depth of the nearest thing around each pixel, and where that thing was in the last frame.

@group(0) @binding(1) var depth_map: texture_depth_2d;
@group(0) @binding(2) var motion_map: texture_2d<f32>;
@group(0) @binding(3) var moves: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var nearest_depth: texture_storage_2d<r32float, write>;
// the nearest depth of all that was at a pixel in the last frame, as bits: they have the order of the numbers
@group(0) @binding(5) var<storage, read_write> depth_before: array<atomic<u32>>;

@compute @workgroup_size(8, 8)
fn widen(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    let size = vec2i(between.drawn);
    if (!on_screen(pixel, size)) {
        return;
    }
    var nearest = textureLoad(depth_map, pixel, 0);
    var nearest_pixel = pixel;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let other = pixel + vec2i(x, y);
            if (on_screen(other, size)) {
                let depth = textureLoad(depth_map, other, 0);
                if (depth > nearest) {
                    nearest = depth;
                    nearest_pixel = other;
                }
            }
        }
    }
    let motion = textureLoad(motion_map, nearest_pixel, 0).rg;
    textureStore(moves, pixel, vec4f(motion, 0.0, 0.0));
    textureStore(nearest_depth, pixel, vec4f(nearest, 0.0, 0.0, 0.0));

    let sure = select(vec2f(0.0), motion, length(motion * between.shown) > 0.1);
    let four = four_around((vec2f(pixel) + 0.5) / between.drawn + sure, between.drawn);
    for (var index = 0; index < 4; index++) {
        let place = four.first + step_of(index);
        if (four.shares[index] > SMALL && on_screen(place, size)) {
            atomicMax(&depth_before[place_of(place)], bitcast<u32>(nearest));
        }
    }
}
