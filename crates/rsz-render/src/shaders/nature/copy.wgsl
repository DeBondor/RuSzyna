// SPDX-License-Identifier: MPL-2.0
// Pictures of any size and format drawn into a layer of an array, and its smaller levels.

struct Copy {
    // 1: there is a picture; 1: what is written is the root of the colour; texels along a side of the target; 1: blue and alpha are the
    // roughness and the occlusion of another picture, 2: as where there is no such picture
    there: f32,
    root: f32,
    side: f32,
    surface: f32,
    // what is written where there is no picture
    otherwise: vec4f,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> how: Copy;
// red: occlusion, green: roughness
@group(0) @binding(3) var surface: texture_2d<f32>;

struct Whole {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_copy(@builtin(vertex_index) index: u32) -> Whole {
    let at = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    return Whole(vec4f(at, 0.0, 1.0), at * vec2f(0.5, -0.5) + 0.5);
}

// a picture at the size of the target. Of a larger one the level which fits; one which still arrives begins at a smaller level
fn sized(picture: texture_2d<f32>, uv: vec2f) -> vec4f {
    let size = textureDimensions(picture);
    // a level read half way between four texels is their average already
    let level = max(log2(f32(max(size.x, size.y)) / how.side) - 1.0, 0.0);
    return textureSampleLevel(picture, source_sampler, uv, level);
}

@fragment
fn fs_copy(in: Whole) -> @location(0) vec4f {
    var texel = how.otherwise;
    if (how.there > 0.5) {
        texel = sized(source, in.uv);
        texel = vec4f(mix(texel.rgb, sqrt(max(texel.rgb, vec3f(0.0))), how.root), texel.a);
    }
    if (how.surface > 1.5) {
        return vec4f(texel.rg, 1.0, 1.0);
    }
    if (how.surface > 0.5) {
        return vec4f(texel.rg, sized(surface, in.uv).gr);
    }
    return texel;
}
