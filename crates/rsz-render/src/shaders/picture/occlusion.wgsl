// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/gtao_main.comp, shaders/vk14/gtao_denoise.comp
//
// The method is that of Jimenez, Wu, Pesce and Jarabo, "Practical real-time strategies for accurate indirect occlusion", 2016.
// The weight of far occluders and the form of the integral come from XeGTAO by way of MaSzyna, under this licence:
//
//   MIT License. Copyright (C) 2016-2021, Intel Corporation
//   Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files
//   (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify,
//   merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
//   furnished to do so, subject to the following conditions: The above copyright notice and this permission notice shall be included
//   in all copies or substantial portions of the Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//   IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN
//   NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
//   CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//
// How much of the light of all sides gets to each place that is seen, at half of the size of the picture. A few planes through the
// line of sight are searched on both sides for the highest thing in the depth; what is open between them counts, by the cosine.
// The directions repeat every 4 by 4 pixels, and the mean of as many takes the pattern out again.

struct Kernel {
    // from the clip space to slopes: 1 over the scales of the projection, then the jitter
    lens: vec4f,
    // size of the depth and 1 over it
    size: vec4f,
    // size of the half, the near plane, -
    small: vec4f,
    // radius in metres, texels of the half in a slope of 1, directions, steps to each side
    search: vec4f,
}

@group(0) @binding(0) var<uniform> kernel: Kernel;
@group(0) @binding(1) var depth_map: texture_depth_2d;
// distance along the view, 0: the sky
@group(0) @binding(2) var distance_map: texture_2d<f32>;
// share of the light, distance
@group(0) @binding(3) var rough_map: texture_2d<f32>;

const PI = 3.14159265;
const HALF_PI = 1.57079633;
// the part of the radius in which an occluder loses its weight
const FALLOFF = 0.615;
// the farthest a search goes, texels
const LONGEST = 256.0;
// a neighbour whose distance differs by this share is of another surface
const TOLERANCE = 0.05;

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

// each texel stands for the first of four pixels, so that a surface finds just the depth it was worked out for
@fragment
fn fs_distance(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let pixel = min(vec2i(at.xy) * 2, vec2i(kernel.size.xy) - 1);
    let depth = textureLoad(depth_map, pixel, 0);
    return vec4f(select(0.0, kernel.small.z / depth, depth > 0.0), 0.0, 0.0, 1.0);
}

fn distance_at(texel: vec2i) -> f32 {
    return textureLoad(distance_map, texel, 0).r;
}

fn within(texel: vec2i) -> bool {
    return all(texel >= vec2i(0)) && all(texel < vec2i(kernel.small.xy));
}

// in the frame of the camera: x to the right, y up, z backwards
fn place(texel: vec2i, distance: f32) -> vec3f {
    let uv = (vec2f(texel * 2) + 0.5) * kernel.size.zw;
    let slope = (vec2f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0) - kernel.lens.zw) * kernel.lens.xy;
    return vec3f(slope * distance, -distance);
}

// the way to the neighbour on an axis whose distance is nearer to the own one; nothing if both are in the sky or outside
fn neighbour(texel: vec2i, step: vec2i, here: vec3f) -> vec3f {
    var before = 0.0;
    var after = 0.0;
    if (within(texel - step)) {
        before = distance_at(texel - step);
    }
    if (within(texel + step)) {
        after = distance_at(texel + step);
    }
    let back = here - place(texel - step, before);
    let forth = place(texel + step, after) - here;
    if (before <= 0.0 && after <= 0.0) {
        return vec3f(0.0);
    }
    if (before <= 0.0 || (after > 0.0 && abs(forth.z) < abs(back.z))) {
        return forth;
    }
    return back;
}

// the numbers 0 to 15 so that neighbours differ the most
fn pattern(texel: vec2i) -> f32 {
    let x = u32(texel.x);
    let y = u32(texel.y);
    let low = (((x ^ y) & 1u) << 1u) | (y & 1u);
    let high = (((x >> 1u) ^ (y >> 1u)) & 1u) << 1u | ((y >> 1u) & 1u);
    return f32((low << 2u) | high);
}

// cosine of the angle between the view and what is seen in a texel, or `lowest`, the more the farther it is away. The compiler of DirectX
// takes no loop over both sides which writes into a component by its number, so each side asks on its own
fn height_of(texel: vec2i, here: vec3f, view: vec3f, lowest: f32) -> f32 {
    let last = vec2i(kernel.small.xy) - 1;
    let distance = distance_at(clamp(texel, vec2i(0), last));
    let between = place(texel, distance) - here;
    let long = max(length(between), 1e-5);
    let weight = clamp((1.0 - long / kernel.search.x) / FALLOFF, 0.0, 1.0);
    return select(lowest, mix(lowest, dot(between, view) / long, weight), distance > 0.0 && within(texel));
}

@fragment
fn fs_search(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let texel = vec2i(at.xy);
    let distance = distance_at(texel);
    if (distance <= 0.0) {
        return vec4f(1.0, 0.0, 0.0, 1.0);
    }
    let radius = kernel.search.x;
    let reach = min(kernel.search.y * radius / distance, LONGEST);
    if (reach < 1.0) {
        return vec4f(1.0, distance, 0.0, 1.0);
    }
    let here = place(texel, distance);
    let view = normalize(-here);
    // a thin thing before the sky has no neighbours: it is taken to face the camera
    var normal = cross(neighbour(texel, vec2i(1, 0), here), neighbour(texel, vec2i(0, 1), here));
    normal = select(view, normalize(normal), dot(normal, normal) > 1e-24);
    if (dot(normal, view) < 0.0) {
        normal = -normal;
    }

    let number = pattern(texel);
    let turn = (number + 0.5) / 16.0;
    let shift = fract(number * 0.618034 + 0.25);
    let slices = max(i32(kernel.search.z), 1);
    let steps = max(i32(kernel.search.w), 1);
    var open = 0.0;
    for (var slice = 0; slice < slices; slice++) {
        let angle = (f32(slice) + turn) * PI / f32(slices);
        let way = vec2f(cos(angle), sin(angle));
        let flat_way = vec3f(way, 0.0) - dot(vec3f(way, 0.0), view) * view;
        let axis = normalize(cross(flat_way, view));
        let in_plane = normal - axis * dot(normal, axis);
        let share = length(in_plane);
        if (share < 1e-4) {
            continue;
        }
        let cosine = clamp(dot(in_plane, view) / share, 0.0, 1.0);
        let n = sign(dot(flat_way, in_plane)) * acos(cosine);
        let lowest = vec2f(cos(n + HALF_PI), cos(n - HALF_PI));
        var horizon = lowest;
        for (var step = 0; step < steps; step++) {
            // closer together near the pixel, where occluders count the most
            var s = (f32(step) + shift) / f32(steps);
            s *= s;
            // up is down in the rows of a picture
            let offset = vec2i(round(vec2f(way.x, -way.y) * max(s * reach, f32(step) + 1.0)));
            horizon.x = max(horizon.x, height_of(texel + offset, here, view, lowest.x));
            horizon.y = max(horizon.y, height_of(texel - offset, here, view, lowest.y));
        }
        let angles = vec2f(acos(clamp(horizon.x, -1.0, 1.0)), -acos(clamp(horizon.y, -1.0, 1.0)));
        let h = n + clamp(angles - n, vec2f(-HALF_PI), vec2f(HALF_PI));
        let arcs = (cosine + 2.0 * h * sin(n) - cos(2.0 * h - n)) * 0.25;
        open += share * (arcs.x + arcs.y);
    }
    return vec4f(clamp(open / f32(slices), 0.0, 1.0), distance, 0.0, 1.0);
}

@fragment
fn fs_smooth(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let texel = vec2i(at.xy);
    let distance = distance_at(texel);
    if (distance <= 0.0) {
        return vec4f(1.0, 0.0, 0.0, 1.0);
    }
    var sum = 0.0;
    var weights = 0.0;
    for (var y = -2; y < 2; y++) {
        for (var x = -2; x < 2; x++) {
            let other = clamp(texel + vec2i(x, y), vec2i(0), vec2i(kernel.small.xy) - 1);
            let found = textureLoad(rough_map, other, 0).rg;
            let weight = clamp(1.0 - abs(found.g - distance) / (TOLERANCE * distance), 0.0, 1.0);
            sum += found.r * weight;
            weights += weight;
        }
    }
    // the texel itself is among them
    return vec4f(sum / max(weights, 1e-3), distance, 0.0, 1.0);
}
