// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/bloom_downsample.frag, shaders/ogl46/bloom_upsample.frag
// Pictures made smaller, larger and softer.

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;

struct Whole {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> Whole {
    let at = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    return Whole(vec4f(at, 0.0, 1.0), at * vec2f(0.5, -0.5) + 0.5);
}

@fragment
fn fs_copy(in: Whole) -> @location(0) vec4f {
    return textureSampleLevel(source, smooth_sampler, in.uv, 0.0);
}

// the next smaller level of the map of the sky, softer than a plain average so that it fits a rough surface
@fragment
fn fs_soften(in: Whole) -> @location(0) vec4f {
    let texel = 1.0 / vec2f(textureDimensions(source));
    var sum = vec4f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let weight = f32((2 - abs(x)) * (2 - abs(y)));
            sum += textureSampleLevel(source, smooth_sampler, in.uv + vec2f(f32(x), f32(y)) * texel * 1.5, 0.0) * weight;
        }
    }
    return sum / 16.0;
}

fn clean(colour: vec3f) -> vec3f {
    return clamp(colour, vec3f(0.0), vec3f(65000.0));
}

fn at(uv: vec2f, x: f32, y: f32, texel: vec2f) -> vec3f {
    return clean(textureSampleLevel(source, smooth_sampler, uv + vec2f(x, y) * texel, 0.0).rgb);
}

fn calm(colour: vec3f) -> vec4f {
    // single very bright pixels would make the glow flicker (Karis 2013)
    let weight = 1.0 / (1.0 + dot(colour, vec3f(0.2126, 0.7152, 0.0722)));
    return vec4f(colour * weight, weight);
}

struct Taps {
    corners: array<vec3f, 4>,
    middle: array<vec3f, 4>,
    edges: array<vec3f, 4>,
    centre: vec3f,
}

fn taps(uv: vec2f) -> Taps {
    let t = 1.0 / vec2f(textureDimensions(source));
    var out: Taps;
    out.corners = array<vec3f, 4>(at(uv, -2.0, -2.0, t), at(uv, 2.0, -2.0, t), at(uv, -2.0, 2.0, t), at(uv, 2.0, 2.0, t));
    out.middle = array<vec3f, 4>(at(uv, -1.0, -1.0, t), at(uv, 1.0, -1.0, t), at(uv, -1.0, 1.0, t), at(uv, 1.0, 1.0, t));
    out.edges = array<vec3f, 4>(at(uv, 0.0, -2.0, t), at(uv, -2.0, 0.0, t), at(uv, 2.0, 0.0, t), at(uv, 0.0, 2.0, t));
    out.centre = at(uv, 0.0, 0.0, t);
    return out;
}

@fragment
fn fs_bloom_first(in: Whole) -> @location(0) vec4f {
    let t = taps(in.uv);
    var sum = calm((t.middle[0] + t.middle[1] + t.middle[2] + t.middle[3]) * 0.25) * 0.5;
    sum += calm((t.corners[0] + t.edges[0] + t.edges[1] + t.centre) * 0.25) * 0.125;
    sum += calm((t.corners[1] + t.edges[0] + t.edges[2] + t.centre) * 0.25) * 0.125;
    sum += calm((t.corners[2] + t.edges[3] + t.edges[1] + t.centre) * 0.25) * 0.125;
    sum += calm((t.corners[3] + t.edges[3] + t.edges[2] + t.centre) * 0.25) * 0.125;
    return vec4f(sum.rgb / max(sum.a, 1e-4), 1.0);
}

@fragment
fn fs_bloom_down(in: Whole) -> @location(0) vec4f {
    let t = taps(in.uv);
    let colour = t.centre * 0.125 + (t.corners[0] + t.corners[1] + t.corners[2] + t.corners[3]) * 0.03125
        + (t.edges[0] + t.edges[1] + t.edges[2] + t.edges[3]) * 0.0625
        + (t.middle[0] + t.middle[1] + t.middle[2] + t.middle[3]) * 0.125;
    return vec4f(colour, 1.0);
}

// added to the level it is drawn into
@fragment
fn fs_bloom_up(in: Whole) -> @location(0) vec4f {
    let texel = 1.0 / vec2f(textureDimensions(source));
    var sum = vec3f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            sum += at(in.uv, f32(x), f32(y), texel) * f32((2 - abs(x)) * (2 - abs(y)));
        }
    }
    return vec4f(sum / 16.0, 1.0);
}
