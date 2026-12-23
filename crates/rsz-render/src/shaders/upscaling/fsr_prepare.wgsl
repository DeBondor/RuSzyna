// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_fsr3upscaler_prepare_inputs.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the
// licence is in fsr.wgsl.
// The movement of the nearest thing around each pixel, and where that thing was in the last frame.

@group(0) @binding(1) var colour_map: texture_2d<f32>;
@group(0) @binding(2) var depth_map: texture_depth_2d;
@group(0) @binding(3) var motion_map: texture_2d<f32>;
// movement, the distance, the brightness
@group(0) @binding(4) var known: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var nearest_depth: texture_storage_2d<r32float, write>;
// the nearest depth of all that was at a pixel in the last frame, as bits: they have the order of the numbers
@group(0) @binding(6) var<storage, read_write> depth_before: array<atomic<u32>>;

@compute @workgroup_size(8, 8)
fn prepare(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    if (!on_screen(pixel, upscale.drawn)) {
        return;
    }
    // the original looks for the farthest depth too, but in the same loop and only among the nearer ones: it is always the pixel's own
    let own = textureLoad(depth_map, pixel, 0);
    var nearest = own;
    var nearest_pixel = pixel;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let other = pixel + vec2i(x, y);
            if (on_screen(other, upscale.drawn)) {
                let depth = textureLoad(depth_map, other, 0);
                if (depth > nearest) {
                    nearest = depth;
                    nearest_pixel = other;
                }
            }
        }
    }
    let motion = textureLoad(motion_map, nearest_pixel, 0).rg;

    let before = (vec2f(pixel) + 0.5) / upscale.drawn + sure_motion(motion, view_depth(nearest));
    let four = four_around(before, upscale.drawn);
    for (var index = 0; index < 4; index++) {
        let place = four.first + step_of(index);
        if (four.shares[index] > LEAST_SHARE && on_screen(place, upscale.drawn)) {
            atomicMax(&depth_before[u32(place.y) * u32(upscale.drawn.x) + u32(place.x)], bitcast<u32>(nearest));
        }
    }

    let luma = luma_of(finite(textureLoad(colour_map, pixel, 0).rgb));
    textureStore(known, pixel, vec4f(motion, min(view_depth(own), LARGE), min(luma, LARGE)));
    textureStore(nearest_depth, pixel, vec4f(nearest, 0.0, 0.0, 0.0));
}
