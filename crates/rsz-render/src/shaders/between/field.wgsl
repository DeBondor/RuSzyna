// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_frameinterpolation_common.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the
// licence is in between.wgsl.
// Reads the field of the movements, with its gaps filled from the smaller levels.

@group(0) @binding(1) var<storage, read> field: array<u32>;
@group(0) @binding(2) var field_levels: texture_2d<f32>;

fn from_level(uv: vec2f, level: i32, size: vec2i) -> vec4f {
    let four = four_around(uv, vec2f(size));
    var sum = vec4f(0.0);
    var shares = 0.0;
    for (var index = 0; index < 4; index++) {
        let place = four.first + step_of(index);
        if (on_screen(place, size)) {
            let texel = textureLoad(field_levels, place, level);
            let share = four.shares[index] * max(texel.z, 0.0);
            sum += texel * share;
            shares += share;
        }
    }
    return sum / select(1.0, shares, shares > 0.0);
}

// half of the movement at a place of the picture between
fn motion_at(uv: vec2f) -> vec2f {
    var size = vec2i(between.drawn);
    let place = place_of(clamp(vec2i(uv * between.drawn), vec2i(0), size - 1)) * 2u;
    let entry = unpacked(vec2u(field[place], field[place + 1u]));
    if (entry.valid) {
        return entry.motion;
    }
    var filled = vec4f(0.0);
    let levels = i32(textureNumLevels(field_levels));
    for (var level = 0; level < levels && filled.w == 0.0; level++) {
        size /= 2;
        filled = from_level(uv, level, size);
    }
    return filled.xy;
}
