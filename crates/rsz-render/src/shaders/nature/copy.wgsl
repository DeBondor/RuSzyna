// SPDX-License-Identifier: MPL-2.0
// Pictures of any size and format drawn into a layer of an array, and its smaller levels.

struct Copy {
    // 1: there is a picture; 1: what is written is the root of the colour; texels along a side of the target
    there: f32,
    root: f32,
    side: f32,
    padding: f32,
    // what is written where there is no picture
    otherwise: vec4f,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> how: Copy;

struct Whole {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_copy(@builtin(vertex_index) index: u32) -> Whole {
    let at = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    return Whole(vec4f(at, 0.0, 1.0), at * vec2f(0.5, -0.5) + 0.5);
}

@fragment
fn fs_copy(in: Whole) -> @location(0) vec4f {
    if (how.there < 0.5) {
        return how.otherwise;
    }
    // of a larger picture the level which fits. One which still arrives begins at a smaller level
    let size = textureDimensions(source);
    // a level read half way between four texels is their average already
    let level = max(log2(f32(max(size.x, size.y)) / how.side) - 1.0, 0.0);
    let texel = textureSampleLevel(source, source_sampler, in.uv, level);
    return vec4f(mix(texel.rgb, sqrt(max(texel.rgb, vec3f(0.0))), how.root), texel.a);
}
