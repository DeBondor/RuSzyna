// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/water_bake.comp in what it does
// The panes laid out in the pictures: which one is where, and the way of the wipers there.

struct Laid {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) pane: u32,
}

@group(0) @binding(0) var mask_map: texture_2d<f32>;
@group(0) @binding(1) var mask_sampler: sampler;

// `at` goes from 0 to 1 over the pictures
@vertex
fn vs_lay(@location(0) at: vec2f, @location(1) uv: vec2f, @location(2) pane: u32) -> Laid {
    // the first row is the lowest
    return Laid(vec4f(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), uv, pane);
}

@fragment
fn fs_pane(in: Laid) -> @location(0) u32 {
    return in.pane + 1u;
}

fn linear(value: vec3f) -> vec3f {
    return select(pow((value + 0.055) / 1.055, vec3f(2.4)), value / 12.92, value <= vec3f(0.04045));
}

@fragment
fn fs_field(in: Laid) -> @location(0) vec4f {
    // the original reads the picture as one of colours
    let texel = textureSample(mask_map, mask_sampler, in.uv);
    return vec4f(linear(texel.rgb), texel.a);
}
