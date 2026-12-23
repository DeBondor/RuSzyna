// SPDX-License-Identifier: MPL-2.0
// From several samples a pixel to one, for the colour, the movement, the reactive mask and the depth at once.

@group(0) @binding(0) var colours: texture_multisampled_2d<f32>;
@group(0) @binding(1) var motions: texture_multisampled_2d<f32>;
@group(0) @binding(2) var reactives: texture_multisampled_2d<f32>;
@group(0) @binding(3) var depths: texture_depth_multisampled_2d;

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

struct Resolved {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_resolve(@builtin(position) clip: vec4f) -> Resolved {
    let pixel = vec2i(clip.xy);
    let count = i32(textureNumSamples(colours));
    var out: Resolved;
    var sum = vec4f(0.0);
    var weights = 0.0;
    var nearest = -1.0;
    for (var sample = 0; sample < count; sample++) {
        let colour = textureLoad(colours, pixel, sample);
        // a very bright sample must not take the whole pixel, or bright edges would have stairs after the tone mapping
        let weight = 1.0 / (1.0 + max(colour.r, max(colour.g, colour.b)));
        sum += colour * weight;
        weights += weight;
        out.reactive = max(out.reactive, textureLoad(reactives, pixel, sample).r);
        let depth = textureLoad(depths, pixel, sample);
        if (depth > nearest) {
            nearest = depth;
            out.motion = textureLoad(motions, pixel, sample).rg;
        }
    }
    out.colour = sum / weights;
    out.depth = max(nearest, 0.0);
    return out;
}
