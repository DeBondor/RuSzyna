// SPDX-License-Identifier: MPL-2.0
// From several samples a pixel to one, for all the pictures of the scene at once.

@group(0) @binding(0) var colours: texture_multisampled_2d<f32>;
@group(0) @binding(1) var motions: texture_multisampled_2d<f32>;
@group(0) @binding(2) var reactives: texture_multisampled_2d<f32>;
@group(0) @binding(3) var depths: texture_depth_multisampled_2d;
// only when they are drawn
@group(0) @binding(4) var normals: texture_multisampled_2d<f32>;
@group(0) @binding(5) var albedos: texture_multisampled_2d<f32>;

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

struct Resolved {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @builtin(frag_depth) depth: f32,
}

struct ResolvedNormals {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
    @location(3) normal: vec4f,
    @builtin(frag_depth) depth: f32,
}

struct ResolvedSurface {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
    @location(3) normal: vec4f,
    @location(4) albedo: vec4f,
    @builtin(frag_depth) depth: f32,
}

struct Nearest {
    all: Resolved,
    sample: i32,
}

// the nearest of the samples, and how near it is
fn nearest_of(pixel: vec2i, count: i32) -> vec2f {
    var nearest = -1.0;
    var which = 0;
    for (var sample = 0; sample < count; sample++) {
        let depth = textureLoad(depths, pixel, sample);
        if (depth > nearest) {
            nearest = depth;
            which = sample;
        }
    }
    return vec2f(max(nearest, 0.0), f32(which));
}

fn mean_colour(pixel: vec2i, count: i32) -> vec4f {
    var sum = vec4f(0.0);
    var weights = 0.0;
    for (var sample = 0; sample < count; sample++) {
        let colour = textureLoad(colours, pixel, sample);
        // a very bright sample must not take the whole pixel, or bright edges would have stairs after the tone mapping
        let weight = 1.0 / (1.0 + max(colour.r, max(colour.g, colour.b)));
        sum += colour * weight;
        weights += weight;
    }
    return sum / weights;
}

// the colour is a mean; the rest is that of the nearest sample, for a mean of two depths or normals is nowhere in the scene
fn resolved(pixel: vec2i) -> Nearest {
    let count = i32(textureNumSamples(colours));
    let nearest = nearest_of(pixel, count);
    let which = i32(nearest.y);
    var out: Resolved;
    out.colour = mean_colour(pixel, count);
    out.motion = textureLoad(motions, pixel, which).rg;
    out.depth = nearest.x;
    return Nearest(out, which);
}

fn most_reactive(pixel: vec2i) -> f32 {
    var most = 0.0;
    for (var sample = 0; sample < i32(textureNumSamples(reactives)); sample++) {
        most = max(most, textureLoad(reactives, pixel, sample).r);
    }
    return most;
}

@fragment
fn fs_resolve(@builtin(position) clip: vec4f) -> Resolved {
    return resolved(vec2i(clip.xy)).all;
}

// the colour alone, at the end
@fragment
fn fs_resolve_colour(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    return mean_colour(vec2i(clip.xy), i32(textureNumSamples(colours)));
}

// the mean as the card makes it itself
@fragment
fn fs_resolve_mean(@builtin(position) clip: vec4f) -> @location(0) vec4f {
    let count = i32(textureNumSamples(colours));
    var sum = vec4f(0.0);
    for (var sample = 0; sample < count; sample++) {
        sum += textureLoad(colours, vec2i(clip.xy), sample);
    }
    return sum / f32(count);
}

@fragment
fn fs_resolve_normals(@builtin(position) clip: vec4f) -> ResolvedNormals {
    let pixel = vec2i(clip.xy);
    let found = resolved(pixel);
    let all = found.all;
    return ResolvedNormals(all.colour, all.motion, most_reactive(pixel), textureLoad(normals, pixel, found.sample), all.depth);
}

@fragment
fn fs_resolve_surface(@builtin(position) clip: vec4f) -> ResolvedSurface {
    let pixel = vec2i(clip.xy);
    let found = resolved(pixel);
    let all = found.all;
    return ResolvedSurface(all.colour, all.motion, most_reactive(pixel), textureLoad(normals, pixel, found.sample),
                           textureLoad(albedos, pixel, found.sample), all.depth);
}

// the early depth, before anything has a colour
@group(0) @binding(6) var early: texture_depth_multisampled_2d;

@fragment
fn fs_resolve_depth(@builtin(position) clip: vec4f) -> @builtin(frag_depth) f32 {
    var nearest = 0.0;
    for (var sample = 0; sample < i32(textureNumSamples(early)); sample++) {
        nearest = max(nearest, textureLoad(early, vec2i(clip.xy), sample));
    }
    return nearest;
}
