// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/tonemapping.glsl, shaders/ogl46/postfx_tonemapping.frag
// From light to the picture on the screen.

override ENCODE: bool = false;

struct Look {
    // share of the glow, scale of the glow, number of the picture, -
    bloom: vec4f,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var bloom_map: texture_2d<f32>;
@group(0) @binding(3) var exposure_map: texture_2d<f32>;
@group(0) @binding(4) var<uniform> look: Look;

struct Whole {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> Whole {
    let at = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    return Whole(vec4f(at, 0.0, 1.0), at * vec2f(0.5, -0.5) + 0.5);
}

fn encoded(c: vec3f) -> vec3f {
    return select(1.055 * pow(max(c, vec3f(0.0031308)), vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308));
}

fn decoded(c: vec3f) -> vec3f {
    return select(pow((max(c, vec3f(0.04045)) + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

@fragment
fn fs_tone(in: Whole) -> @location(0) vec4f {
    var light = textureSampleLevel(source, smooth_sampler, in.uv, 0.0).rgb;
    if (look.bloom.x > 0.0) {
        light = mix(light, textureSampleLevel(bloom_map, smooth_sampler, in.uv, 0.0).rgb * look.bloom.y, look.bloom.x);
    }
    light *= textureLoad(exposure_map, vec2i(0), 0).r;
    var shown = encoded(clamp(agx(light), vec3f(0.0), vec3f(1.0)));
    // half a step of noise hides the steps of 8 bits in the sky
    let pixel = in.clip.xy + 5.588238 * f32(u32(look.bloom.z) % 64u);
    let noise = fract(52.9829189 * fract(dot(pixel, vec2f(0.06711056, 0.00583715)))) - 0.5;
    shown = clamp(shown + noise / 255.0, vec3f(0.0), vec3f(1.0));
    if (!ENCODE) {
        shown = decoded(shown);
    }
    return vec4f(shown, 1.0);
}
