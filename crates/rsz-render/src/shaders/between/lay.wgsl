// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_frameinterpolation_inpainting.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the
// licence is in between.wgsl.
// Lays a picture on what is shown, and fills the gaps of the one which was made.

@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var levels: texture_2d<f32>;

// 1 if the card encodes what is written, so that it has to be given light
override DECODE: f32;

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 4.0 - 1.0;
    return vec4f(corner, 0.0, 1.0);
}

fn for_target(c: vec3f) -> vec4f {
    if (DECODE == 0.0) {
        return vec4f(c, 1.0);
    }
    return vec4f(select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045)), 1.0);
}

@fragment
fn fs_lay(@builtin(position) spot: vec4f) -> @location(0) vec4f {
    return for_target(textureLoad(picture, vec2i(spot.xy), 0).rgb);
}

fn from_level(uv: vec2f, level: i32, size: vec2i) -> vec4f {
    let four = four_around(uv, vec2f(size));
    var sum = vec4f(0.0);
    for (var index = 0; index < 4; index++) {
        let place = four.first + step_of(index);
        if (on_screen(place, size)) {
            let texel = textureLoad(levels, place, level);
            sum += vec4f(texel.rgb, 1.0) * select(0.0, four.shares[index], texel.w > 0.0);
        }
    }
    return sum;
}

fn filling(uv: vec2f) -> vec4f {
    var sum = vec4f(0.0);
    var size = vec2i(between.shown);
    let count = min(i32(textureNumLevels(levels)), 10);
    for (var level = 0; level < count; level++) {
        size /= 2;
        let found = from_level(uv, level, size);
        if (found.w > 0.0) {
            let share = pow(1.0 - f32(level) / 10.0, 3.0) * found.w;
            sum += vec4f(found.rgb / found.w, 1.0) * share;
        }
    }
    return sum;
}

@fragment
fn fs_mend(@builtin(position) spot: vec4f) -> @location(0) vec4f {
    let made = textureLoad(picture, vec2i(spot.xy), 0);
    var colour = made.rgb;
    if (made.a > SMALL) {
        let found = filling(spot.xy / between.shown);
        if (found.w > 0.0) {
            colour = mix(colour, found.rgb / found.w, made.a);
        }
    }
    return for_target(colour);
}
