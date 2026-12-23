// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_fsr3upscaler_shading_change_pyramid.h, ffx_fsr3upscaler_shading_change.h and the depth of
// ffx_fsr3upscaler_luma_pyramid.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the licence is in fsr.wgsl.
// Where the light has changed since the last frame. The original makes all levels down to a pixel and reads three of them: those
// three fit into one group of invocations.

@group(0) @binding(1) var known: texture_2d<f32>;
@group(0) @binding(2) var known_before: texture_2d<f32>;
@group(0) @binding(3) var exposure_map: texture_2d<f32>;
// difference of the brightness, its sign, the distance
@group(0) @binding(4) var level0: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var level1: texture_storage_2d<rgba16float, write>;
@group(0) @binding(6) var level2: texture_storage_2d<rgba16float, write>;

alias Five = array<f32, 5>;

fn cross_step(index: i32) -> vec2i {
    return vec2i(select(0, index * 2 - 3, index == 1 || index == 2), select(0, index * 2 - 7, index >= 3));
}

fn put_in_order(five: ptr<function, Five>, a: i32, b: i32) {
    let least = min((*five)[a], (*five)[b]);
    (*five)[b] = max((*five)[a], (*five)[b]);
    (*five)[a] = least;
}

fn sort(five: ptr<function, Five>) {
    put_in_order(five, 0, 3);
    put_in_order(five, 1, 4);
    put_in_order(five, 0, 2);
    put_in_order(five, 1, 3);
    put_in_order(five, 0, 1);
    put_in_order(five, 2, 4);
    put_in_order(five, 1, 2);
    put_in_order(five, 3, 4);
    put_in_order(five, 2, 3);
}

// the smallest difference between two sets, with its sign, as a share
fn least_difference(now: ptr<function, Five>, then: ptr<function, Five>) -> f32 {
    sort(now);
    sort(then);
    if (min((*now)[4], (*then)[4]) <= TINY) {
        return 0.0;
    }
    var least = LARGE;
    var a = 0;
    var b = 0;
    for (var turn = 0; turn < 5; turn++) {
        let difference = (*now)[min(a, 4)] - (*then)[min(b, 4)];
        if (abs(difference) <= SMALL) {
            return 0.0;
        }
        let share = sign(difference) * (1.0 - less_by_more((*now)[min(a, 4)], (*then)[min(b, 4)], 0.0));
        if (abs(share) < abs(least)) {
            least = share;
        }
        a += select(0, 1, (*now)[min(a, 4)] < (*then)[min(b, 4)]);
        b += select(0, 1, (*now)[min(a, 4)] >= (*then)[min(b, 4)]);
    }
    return select(least, 0.0, least >= LARGE - 1.0);
}

fn difference_at(pixel: vec2i, motion: vec2f, exposure: f32) -> f32 {
    let uv = (vec2f(pixel) + 0.5) / upscale.drawn;
    let before = uv + upscale.last_jitter / upscale.last_drawn + motion;
    if (!inside(before) || upscale.age < 0.5) {
        return 0.0;
    }
    let now_pixel = vec2i(floor(uv * upscale.drawn + upscale.jitter));
    let then_pixel = vec2i(floor(before * upscale.last_drawn));
    var now: Five;
    var then: Five;
    for (var index = 0; index < 5; index++) {
        let around = cross_step(index);
        now[index] = max(textureLoad(known, within(now_pixel + around, upscale.drawn), 0).a * exposure, SMALL);
        then[index] = max(textureLoad(known_before, within(then_pixel + around, upscale.last_drawn), 0).a * exposure, SMALL);
    }
    return least_difference(&now, &then);
}

var<workgroup> gathered: array<vec4f, 64>;

@compute @workgroup_size(8, 8)
fn compare(@builtin(global_invocation_id) id: vec3u, @builtin(local_invocation_id) local: vec3u) {
    let exposure = textureLoad(exposure_map, vec2i(0), 0).r;
    var sum = vec4f(0.0);
    for (var index = 0; index < 4; index++) {
        let pixel = within(vec2i(id.xy) * 2 + step_of(index), upscale.drawn);
        let here = textureLoad(known, pixel, 0);
        let difference = difference_at(pixel, here.rg, exposure);
        sum += vec4f(difference, sign(difference), here.b, 0.0);
    }
    sum *= 0.25;
    textureStore(level0, vec2i(id.xy), sum);
    let own = local.y * 8u + local.x;
    gathered[own] = sum;
    workgroupBarrier();
    if (all((local.xy & vec2u(1u)) == vec2u(0u))) {
        let mean = (gathered[own] + gathered[own + 1u] + gathered[own + 8u] + gathered[own + 9u]) * 0.25;
        textureStore(level1, vec2i(id.xy / 2u), mean);
        gathered[own] = mean;
    }
    workgroupBarrier();
    if (all((local.xy & vec2u(3u)) == vec2u(0u))) {
        let mean = (gathered[own] + gathered[own + 2u] + gathered[own + 16u] + gathered[own + 18u]) * 0.25;
        textureStore(level2, vec2i(id.xy / 4u), mean);
    }
}
