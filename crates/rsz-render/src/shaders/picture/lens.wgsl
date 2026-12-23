// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/postfx_chromaticaberration.frag,
// shaders/vk14/tonemapping.glsl (white_balance)
// What a camera does to the colours: fringes towards the edges of the picture, and the light it takes for white.

struct Lens {
    // rows of the matrix of the white balance
    white: array<vec4f, 3>,
    // how far the colours part, as a share of the way from the middle in the corner
    fringes: vec4f,
}

@group(0) @binding(0) var<uniform> lens: Lens;
@group(0) @binding(1) var colour_map: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;

struct Whole {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> Whole {
    let at = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    return Whole(vec4f(at, 0.0, 1.0), at * vec2f(0.5, -0.5) + 0.5);
}

const SAMPLES = 9;

// from red over green to blue
fn spectrum(t: f32) -> vec3f {
    let green = 1.0 - abs(clamp((t - 1.0 / 6.0) * 1.5, 0.0, 1.0) * 2.0 - 1.0);
    return vec3f(select(0.0, 1.0 - green, t <= 0.5), green, select(1.0 - green, 0.0, t < 0.5));
}

@fragment
fn fs_lens(in: Whole) -> @location(0) vec4f {
    var colour = vec3f(0.0);
    if (lens.fringes.x > 0.0) {
        let way = in.uv - 0.5;
        // green stays where it is, so that nothing seems to move
        let stretch = way * (dot(way, way) * 2.0 * lens.fringes.x);
        var weights = vec3f(0.0);
        for (var index = 0; index < SAMPLES; index++) {
            let t = f32(index) / f32(SAMPLES - 1);
            let weight = spectrum(t);
            weights += weight;
            colour += weight * textureSampleLevel(colour_map, smooth_sampler, in.uv + stretch * (t - 0.5), 0.0).rgb;
        }
        colour /= weights;
    } else {
        colour = textureLoad(colour_map, vec2i(in.clip.xy), 0).rgb;
    }
    let white = vec3f(dot(lens.white[0].xyz, colour), dot(lens.white[1].xyz, colour), dot(lens.white[2].xyz, colour));
    return vec4f(max(white, vec3f(0.0)), 1.0);
}
