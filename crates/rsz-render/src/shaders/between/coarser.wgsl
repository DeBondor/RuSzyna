// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4: ffx_frameinterpolation_compute_game_vector_field_inpainting_pyramid.h and
// ffx_frameinterpolation_compute_inpainting_pyramid.h. Copyright (C) 2024 Advanced Micro Devices, Inc.; the
// licence is in between.wgsl.
// The smaller levels of the field of the movements and of the picture, out of what is known: the gaps are filled from them.

@group(0) @binding(1) var finer: texture_2d<f32>;
@group(0) @binding(2) var coarser: texture_storage_2d<rgba16float, write>;
// only the first level of the field is made of it
@group(0) @binding(3) var<storage, read> field: array<u32>;

fn entry_at(pixel: vec2i) -> vec4f {
    let place = place_of(pixel) * 2u;
    let entry = unpacked(vec2u(field[place], field[place + 1u]));
    return vec4f(entry.motion, entry.nearness, entry.likeness);
}

fn mean_of_known(these: array<vec4f, 4>) -> vec4f {
    var texels = these;
    var sum = vec4f(0.0);
    var shares = 0.0;
    for (var index = 0; index < 4; index++) {
        if (texels[index].z > 0.0) {
            sum += texels[index];
            shares += 1.0;
        }
    }
    return sum / max(shares, 1.0);
}

@compute @workgroup_size(8, 8)
fn first_moves(@builtin(global_invocation_id) id: vec3u) {
    let size = vec2i(between.drawn);
    let pixel = vec2i(id.xy) * 2;
    if (any(vec2i(id.xy) >= max(size / 2, vec2i(1)))) {
        return;
    }
    let most = size - 1;
    textureStore(coarser, id.xy, mean_of_known(array(
        entry_at(min(pixel, most)),
        entry_at(min(pixel + vec2i(1, 0), most)),
        entry_at(min(pixel + vec2i(0, 1), most)),
        entry_at(min(pixel + vec2i(1, 1), most)),
    )));
}

fn four_of(pixel: vec2i) -> array<vec4f, 4> {
    let most = vec2i(textureDimensions(finer)) - 1;
    return array(
        textureLoad(finer, min(pixel, most), 0),
        textureLoad(finer, min(pixel + vec2i(1, 0), most), 0),
        textureLoad(finer, min(pixel + vec2i(0, 1), most), 0),
        textureLoad(finer, min(pixel + vec2i(1, 1), most), 0),
    );
}

@compute @workgroup_size(8, 8)
fn next_moves(@builtin(global_invocation_id) id: vec3u) {
    textureStore(coarser, id.xy, mean_of_known(four_of(vec2i(id.xy) * 2)));
}

fn mean_of_sure(these: array<vec4f, 4>) -> vec4f {
    var texels = these;
    var sum = vec4f(0.0);
    var shares = 0.0;
    for (var index = 0; index < 4; index++) {
        sum += texels[index] * texels[index].w;
        shares += texels[index].w;
    }
    return select(vec4f(0.0), sum / shares, shares > 0.0);
}

@compute @workgroup_size(8, 8)
fn first_colours(@builtin(global_invocation_id) id: vec3u) {
    var four = four_of(vec2i(id.xy) * 2);
    for (var index = 0; index < 4; index++) {
        // what has to be filled doesn't count
        four[index].w = saturate(1.0 - four[index].w);
    }
    textureStore(coarser, id.xy, mean_of_sure(four));
}

@compute @workgroup_size(8, 8)
fn next_colours(@builtin(global_invocation_id) id: vec3u) {
    textureStore(coarser, id.xy, mean_of_sure(four_of(vec2i(id.xy) * 2)));
}
