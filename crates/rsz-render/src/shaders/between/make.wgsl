// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_frameinterpolation.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the
// licence is in between.wgsl.
// The picture between: both pictures moved half of the way towards each other. Its alpha says how much of a pixel has to be filled.

@group(0) @binding(3) var last_picture: texture_2d<f32>;
@group(0) @binding(4) var new_picture: texture_2d<f32>;
@group(0) @binding(5) var smooth_sampler: sampler;
@group(0) @binding(6) var seen: texture_2d<f32>;
@group(0) @binding(7) var made: texture_storage_2d<rgba8unorm, write>;

// a colour, and whether the place has any part in the picture
struct Found {
    colour: vec3f,
    any: bool,
}

fn find(picture: texture_2d<f32>, uv: vec2f) -> Found {
    let spot = floor(uv * between.shown - 0.5);
    let any = all(spot >= vec2f(-1.0)) && all(spot < between.shown);
    return Found(select(vec3f(0.0), textureSampleLevel(picture, smooth_sampler, uv, 0.0).rgb, any), any);
}

// so much two colours may differ and still be the same
const ALIKE = 0.015;

fn colours_apart(last: vec2f, fresh: vec2f) -> f32 {
    return distance(
        textureSampleLevel(last_picture, smooth_sampler, last, 0.0).rgb,
        textureSampleLevel(new_picture, smooth_sampler, fresh, 0.0).rgb,
    );
}

// How far both pictures are from each other around two places. Single pixels are alike by chance where a pattern comes again and again.
fn apart(last: vec2f, fresh: vec2f) -> f32 {
    let one = 1.0 / between.shown;
    let other = vec2f(one.x, -one.y);
    return (colours_apart(last, fresh)
        + colours_apart(last + one, fresh + one)
        + colours_apart(last - one, fresh - one)
        + colours_apart(last + other, fresh + other)
        + colours_apart(last - other, fresh - other)) * 0.2;
}

@compute @workgroup_size(8, 8)
fn make(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    if (!on_screen(pixel, vec2i(between.shown))) {
        return;
    }
    let uv = (vec2f(pixel) + 0.5) / between.shown;
    let motion = motion_at(uv);
    let last = find(last_picture, uv + motion);
    let fresh = find(new_picture, uv - motion);
    // all four texels have to agree
    var free = vec2f(textureSampleLevel(seen, smooth_sampler, uv, 0.0).rg >= vec2f(0.999));
    free *= vec2f(f32(inside(uv + motion)), f32(inside(uv - motion)));

    var fill = f32(free.x + free.y == 0.0);
    var colour = mix(last.colour, fresh.colour, saturate(0.5 + 0.5 * (1.0 - free.x) - 0.5 * (1.0 - free.y)));
    if (!last.any) {
        colour = fresh.colour;
    } else if (!fresh.any) {
        colour = last.colour;
    }
    if (!last.any && !fresh.any) {
        fill = 1.0;
    }

    // Where both pictures agree far better about a thing which stands still on the screen, its movement was told wrong: dirt on a window.
    // AMD's own looks at the movement found in the pictures here, and at one pixel (see the README of this folder).
    if (between.age >= 10.0 && min(free.x, free.y) > 0.5) {
        let still = apart(uv, uv) + ALIKE;
        let moved = apart(uv + motion, uv - motion);
        let share = saturate(2.0 * still / max(moved, ALIKE));
        let stays = mix(textureLoad(last_picture, pixel, 0).rgb, textureLoad(new_picture, pixel, 0).rgb, 0.5);
        colour = mix(stays, colour, share * share);
    }
    textureStore(made, pixel, vec4f(colour, fill));
}
