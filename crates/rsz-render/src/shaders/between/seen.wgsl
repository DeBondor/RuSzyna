// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_frameinterpolation_disocclusion_mask.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the
// licence is in between.wgsl.
// Whether what is at a pixel of the picture between is seen in the last picture (red) and in the new one (green).

@group(0) @binding(3) var<storage, read> depth_between: array<u32>;
@group(0) @binding(4) var<storage, read> depth_before: array<u32>;
@group(0) @binding(5) var nearest_depth: texture_2d<f32>;
@group(0) @binding(6) var seen: texture_storage_2d<rgba8unorm, write>;

fn depth_in(fresh: bool, pixel: vec2i) -> f32 {
    if (fresh) {
        return textureLoad(nearest_depth, pixel, 0).r;
    }
    return bitcast<f32>(depth_before[place_of(pixel)]);
}

// whether something nearer than `depth` was there
fn is_free(fresh: bool, uv: vec2f, depth: f32) -> bool {
    let far = view_depth(depth);
    let four = four_around(uv, between.drawn);
    let least = 1.37e-05 * between.corner * length(between.drawn);
    var alike = 0.0;
    var shares = 0.0;
    for (var index = 0; index < 4; index++) {
        let place = four.first + step_of(index);
        let share = four.shares[index];
        if (share > SMALL && on_screen(place, vec2i(between.drawn))) {
            let other = view_depth(depth_in(fresh, place));
            let behind = far - other;
            if (behind > 0.0) {
                alike += select(0.0, share, least * min(far, other) >= behind);
                shares += share;
            }
        }
    }
    let hidden = select(0.0, saturate(1.0 - alike / max(shares, SMALL * SMALL)), shares > 0.0);
    return 1.0 - hidden >= SMALL;
}

@compute @workgroup_size(8, 8)
fn look(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    let size = vec2i(between.drawn);
    if (!on_screen(pixel, size)) {
        return;
    }
    let depth = bitcast<f32>(depth_between[place_of(pixel)]);
    let uv = (vec2f(pixel) + 0.5) / between.drawn;
    let motion = motion_at(uv);
    // nothing is hidden by what lies outside of the picture
    let last = is_free(false, uv + motion, depth) || !on_screen(vec2i(floor((uv + motion * 2.0) * between.drawn)), size);
    let fresh = is_free(true, uv - motion, depth) || !on_screen(vec2i(floor((uv - motion * 2.0) * between.drawn)), size);
    textureStore(seen, pixel, vec4f(f32(last), f32(fresh), 0.0, 1.0));
}
