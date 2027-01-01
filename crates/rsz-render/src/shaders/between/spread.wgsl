// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_frameinterpolation_reconstruct_previous_depth.h and
// ffx_frameinterpolation_game_motion_vector_field.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the
// licence is in between.wgsl.
// Takes each pixel half of its way back: the depth there, and the field of the movements of what is there half a frame ago.

@group(0) @binding(1) var last_picture: texture_2d<f32>;
@group(0) @binding(2) var new_picture: texture_2d<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;
@group(0) @binding(4) var moves: texture_2d<f32>;
@group(0) @binding(5) var nearest_depth: texture_2d<f32>;
@group(0) @binding(6) var<storage, read_write> depth_between: array<atomic<u32>>;
// both coordinates of an entry after each other
@group(0) @binding(7) var<storage, read_write> field: array<atomic<u32>>;

// gives what was there
fn write(pixel: vec2i, entry: vec2u) -> u32 {
    let place = place_of(pixel) * 2u;
    let x = atomicMax(&field[place], entry.x);
    let y = atomicMax(&field[place + 1u], entry.y);
    return max(x, y);
}

fn nearness_of(far: f32) -> u32 {
    let root = pow(far, 0.33);
    return max(1u, u32((1.0 - root / (1.0 + root)) * f32(NEARNESS)));
}

@compute @workgroup_size(8, 8)
fn spread(@builtin(global_invocation_id) id: vec3u) {
    let pixel = vec2i(id.xy);
    let size = vec2i(between.drawn);
    if (!on_screen(pixel, size)) {
        return;
    }
    let uv = (vec2f(pixel) + 0.5) / between.drawn;
    let motion = textureLoad(moves, pixel, 0).rg;
    let depth = textureLoad(nearest_depth, pixel, 0).r;
    let half_way = motion * 0.5;
    let nearness = nearness_of(view_depth(depth));

    let last = 0.001 + light_of(textureSampleLevel(last_picture, smooth_sampler, uv + motion, 0.0).rgb);
    let fresh = 0.001 + light_of(textureSampleLevel(new_picture, smooth_sampler, uv, 0.0).rgb);
    let likeness = select(0u, u32(round(less_by_more(last, fresh) * f32(LIKENESS))), inside(uv + motion));

    let own = packed(OWN, nearness, likeness, half_way);
    let there = uv + half_way;
    let four = four_around(there, between.drawn);
    for (var index = 0; index < 4; index++) {
        let place = four.first + step_of(index);
        if (on_screen(place, size)) {
            if (four.shares[index] > SMALL) {
                atomicMax(&depth_between[place_of(place)], bitcast<u32>(depth));
            }
            write(place, own);
        }
    }

    // What comes free behind a moving thing has no movement of its own. It gets that of the thing, in an order which is turned round, so that
    // the farthest one wins; the gaps are filled with it.
    if (length(half_way * between.drawn) <= SMALL) {
        return;
    }
    let along = normalize(motion);
    let step_length = length(1.0 / between.drawn);
    // never farther than half of the picture, and never past so many pixels
    let steps = i32(min(min(length(half_way), length(vec2f(0.5))) / step_length, 8192.0));
    let turned = max(1u, NEARNESS - nearness);
    var hits = 0;
    for (var count = 1; count <= steps && hits <= 3; count++) {
        let spot = there - along * (f32(count) * step_length);
        let place = four_around(spot, between.drawn).first;
        if (!on_screen(place, size)) {
            break;
        }
        let inward = dot(normalize(vec2f(0.5) - spot), along);
        let before = write(place, packed(0u, turned, u32(max(0.0, inward) * f32(LIKENESS)), half_way));
        hits += i32((before & OWN) != 0u);
    }
}
