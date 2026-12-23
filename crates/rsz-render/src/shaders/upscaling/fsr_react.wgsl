// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_fsr3upscaler_prepare_reactivity.h, ffx_fsr3upscaler_shading_change.h.
// Copyright (C) 2024 Advanced Micro Devices, Inc.; the licence is in fsr.wgsl.
// How far the history can be trusted at each pixel: what was hidden before, what changes, what reacts, how much has been gathered;
// and the thin things which are to be kept.

@group(0) @binding(1) var known: texture_2d<f32>;
@group(0) @binding(2) var nearest_depth: texture_2d<f32>;
@group(0) @binding(3) var<storage, read> depth_before: array<u32>;
@group(0) @binding(4) var changes: texture_2d<f32>;
@group(0) @binding(5) var reactive_map: texture_2d<f32>;
@group(0) @binding(6) var gathered_before: texture_2d<f32>;
@group(0) @binding(7) var exposure_map: texture_2d<f32>;
@group(0) @binding(8) var smooth_sampler: sampler;
// reacts, was hidden, changes, gathered
@group(0) @binding(9) var trust: texture_storage_2d<rgba8unorm, write>;
// gathered for the next frame, thin thing
@group(0) @binding(10) var gathered: texture_storage_2d<rgba8unorm, write>;

fn hidden_before(uv: vec2f, motion: vec2f, depth: f32) -> f32 {
    let far = view_depth(depth);
    let four = four_around(uv + sure_motion(motion, far), upscale.drawn);
    var seen = 0.0;
    var shares = 0.0;
    for (var index = 0; index < 4; index++) {
        let share = four.shares[index];
        if (share <= LEAST_SHARE) {
            continue;
        }
        let place = within(four.first + step_of(index), upscale.drawn);
        let bits = depth_before[u32(place.y) * u32(upscale.drawn.x) + u32(place.x)];
        let far_before = view_depth(bitcast<f32>(bits));
        let farther = far - far_before;
        // one place as near as this one is enough
        if (farther <= TINY) {
            return 0.0;
        }
        let apart = 1.37e-05 * length(upscale.drawn * 0.5) * max(far, far_before);
        seen += saturate(apart / farther) * share;
        shares += share;
    }
    if (shares <= 0.0) {
        return 0.0;
    }
    return saturate(1.0 - seen / shares);
}

// neighbours which do not move alike
fn parted(uv: vec2f, motion: vec2f, depth: f32) -> f32 {
    let speed = speed_4k(motion);
    let place = vec2i((uv + motion) * upscale.drawn);
    if (speed <= 0.0 || !on_screen(place, upscale.drawn)) {
        return 0.0;
    }
    let other = speed_4k(textureLoad(known, place, 0).rg);
    let near_far = less_by_more(view_depth(textureLoad(nearest_depth, place, 0).r), view_depth(depth), 0.0);
    return (1.0 - saturate(other / speed)) * near_far * saturate(speed / 10.0);
}

fn change_at(uv: vec2f) -> f32 {
    var most = 0.0;
    for (var level = 0; level < 3; level++) {
        let change = textureSampleLevel(changes, smooth_sampler, uv, f32(level)).rg;
        most = max(most, abs(change.x * change.y));
    }
    return saturate(most);
}

fn ring(index: i32) -> vec2i {
    // 0 is the pixel itself, then
    // 1 2 3
    // 4 0 5
    // 6 7 8
    let place = select(index, index - 1, index < 5);
    return select(vec2i(place % 3, place / 3) - 1, vec2i(0), index == 0);
}

// a ridge of light or shade no wider than a pixel
fn thin(pixel: vec2i, exposure: f32) -> f32 {
    var luma: array<f32, 9>;
    var least = 3.0e38;
    var most = TINY;
    for (var index = 0; index < 9; index++) {
        luma[index] = textureLoad(known, within(pixel + ring(index), upscale.drawn), 0).a * exposure;
        least = min(least, luma[index]);
        most = max(most, luma[index]);
    }
    if (most <= least) {
        return 0.0;
    }
    var others_least = 3.0e38;
    var others_most = 0.0;
    var alike = 1u;
    for (var index = 1; index < 9; index++) {
        if (abs(luma[index] - luma[0]) < 0.9 * (most - least)) {
            alike |= 1u << u32(index);
        } else {
            others_least = min(others_least, luma[index]);
            others_most = max(others_most, luma[index]);
        }
    }
    if (luma[0] <= others_most && luma[0] >= others_least) {
        return 0.0;
    }
    // three alike in a corner with the pixel: an edge and not a ridge
    for (var corner = 0; corner < 4; corner++) {
        var mask = 0x17u;
        switch corner {
            case 1: { mask = 0x2Du; }
            case 2: { mask = 0xD1u; }
            case 3: { mask = 0x1A1u; }
            default: {}
        }
        if ((alike & mask) == mask) {
            return 0.0;
        }
    }
    return 1.0 - least / most;
}

@compute @workgroup_size(8, 8)
fn react(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    if (!on_screen(pixel, upscale.drawn)) {
        return;
    }
    let uv = (vec2f(pixel) + 0.5) / upscale.drawn;
    let motion = textureLoad(known, pixel, 0).rg;
    let depth = textureLoad(nearest_depth, pixel, 0).r;
    var reacts = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            reacts = max(reacts, textureLoad(reactive_map, within(pixel + vec2i(x, y), upscale.drawn), 0).r);
        }
    }
    let was_hidden = hidden_before(uv, motion, depth);
    let changed = max(change_at(uv), reacts);

    let before = uv + motion;
    var count = 0.0;
    if (inside(before) && upscale.age > 0.5) {
        count = textureSampleLevel(gathered_before, smooth_sampler, before, 0.0).r;
    }
    // whole after three frames: a change begins at nothing, and what was hidden a frame before that
    count *= 1.0 - changed;
    count = mix(count, min(-1.0 / 3.0, count), was_hidden);
    // below nothing counts as nothing, as it does in the original in spite of its comments
    count *= select(0.0, 1.0, round(count * 100.0) > 1.0);

    textureStore(trust, pixel, vec4f(parted(uv, motion, depth), was_hidden, changed, saturate(count)));
    let ridge = thin(pixel, textureLoad(exposure_map, vec2i(0), 0).r);
    textureStore(gathered, pixel, vec4f(saturate(count + 1.0 / 3.0), select(0.0, ridge, ridge > 0.01), 0.0, 1.0));
}
