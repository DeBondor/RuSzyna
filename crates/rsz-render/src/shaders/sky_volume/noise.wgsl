// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/clouds_noise.comp; the random numbers are after
// Jarzynski and Olano 2020
// The noises the clouds and the patches of the fog are made of. They repeat, and are made once.

struct Making {
    // size, and the number of layers for the smaller levels
    size: vec4u,
}

@group(3) @binding(0) var<uniform> making: Making;
@group(3) @binding(1) var solid: texture_storage_3d<rgba8unorm, write>;
@group(3) @binding(2) var flat_out: texture_storage_2d<rgba8unorm, write>;
@group(3) @binding(3) var solid_before: texture_3d<f32>;
@group(3) @binding(4) var flat_before: texture_2d<f32>;

fn random3(cell: vec3i, period: i32, seed: u32) -> vec3f {
    let wrapped = vec3u((cell % period + period) % period);
    var v = (wrapped + vec3u(seed * 977u, 0u, 0u)) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3u(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return vec3f(v >> vec3u(8u)) / 16777215.0;
}

fn slope(cell: vec3i, corner: vec3i, inside: vec3f, period: i32, seed: u32) -> f32 {
    let way = normalize(random3(cell + corner, period, seed) * 2.0 - 1.0 + 1e-4);
    return dot(way, inside - vec3f(corner));
}

// smooth noise, about -1 to 1, which repeats after `period` cells
fn waves(place: vec3f, period: i32, seed: u32) -> f32 {
    let cell = vec3i(floor(place));
    let p = fract(place);
    let ease = p * p * p * (p * (p * 6.0 - 15.0) + 10.0);
    let x0 = mix(slope(cell, vec3i(0, 0, 0), p, period, seed), slope(cell, vec3i(1, 0, 0), p, period, seed), ease.x);
    let x1 = mix(slope(cell, vec3i(0, 1, 0), p, period, seed), slope(cell, vec3i(1, 1, 0), p, period, seed), ease.x);
    let x2 = mix(slope(cell, vec3i(0, 0, 1), p, period, seed), slope(cell, vec3i(1, 0, 1), p, period, seed), ease.x);
    let x3 = mix(slope(cell, vec3i(0, 1, 1), p, period, seed), slope(cell, vec3i(1, 1, 1), p, period, seed), ease.x);
    return mix(mix(x0, x1, ease.y), mix(x2, x3, ease.y), ease.z) * 1.6;
}

// how near the nearest of points is, one of which lies in each cell: 1 at the point
fn cells(place: vec3f, period: i32, seed: u32) -> f32 {
    let cell = vec3i(floor(place));
    let p = fract(place);
    var nearest = 1.0;
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let offset = vec3i(x, y, z);
                nearest = min(nearest, length(vec3f(offset) + random3(cell + offset, period, seed) - p));
            }
        }
    }
    return 1.0 - nearest;
}

fn many_waves(place: vec3f, first: i32, octaves: u32, seed: u32) -> f32 {
    var sum = 0.0;
    var weight = 0.5;
    var total = 0.0;
    var period = first;
    for (var octave = 0u; octave < octaves; octave++) {
        sum += waves(place * f32(period), period, seed + octave) * weight;
        total += weight;
        weight *= 0.5;
        period *= 2;
    }
    return sum / total;
}

fn many_cells(place: vec3f, period: i32, seed: u32) -> f32 {
    return cells(place * f32(period), period, seed) * 0.625
        + cells(place * f32(period * 2), period * 2, seed + 1u) * 0.25
        + cells(place * f32(period * 4), period * 4, seed + 2u) * 0.125;
}

// a sum of noises is about normally distributed: spread evenly over 0 to 1
fn evenly(value: f32) -> f32 {
    return clamp(0.5 + 0.5 * tanh(value / 0.22 * 1.1), 0.0, 1.0);
}

// red: waves with the cells carved in; the rest: cells, each twice as fine as the one before
@compute @workgroup_size(4, 4, 4)
fn make_shape(@builtin(global_invocation_id) id: vec3u) {
    let place = (vec3f(id) + 0.5) / f32(making.size.x);
    let low = evenly(many_waves(place, 4, 4u, 3u));
    let coarse = many_cells(place, 4, 5u);
    let spread = clamp((coarse - 0.30) / 0.35, 0.0, 1.0);
    let limit = (1.0 - spread) * 0.6;
    let heaps = clamp((low - limit) / (1.0 - limit), 0.0, 1.0);
    textureStore(solid, id, vec4f(heaps, coarse, many_cells(place, 8, 7u), many_cells(place, 16, 9u)));
}

@compute @workgroup_size(4, 4, 4)
fn make_detail(@builtin(global_invocation_id) id: vec3u) {
    let place = (vec3f(id) + 0.5) / f32(making.size.x);
    textureStore(solid, id, vec4f(many_cells(place, 4, 13u), many_cells(place, 8, 15u), many_cells(place, 16, 17u), 1.0));
}

// three noises spread evenly over 0 to 1, so that a share c lies above 1 - c. The first one has few octaves: it is the same at each
// height, and finer ones would stand as grooves in the sides of the clouds
@compute @workgroup_size(8, 8)
fn make_cover(@builtin(global_invocation_id) id: vec3u) {
    let place = vec3f((vec2f(id.xy) + 0.5) / f32(making.size.x), 0.0);
    let first = evenly(many_waves(place, 4, 4u, 11u));
    let second = evenly(many_waves(place + vec3f(0.0, 0.0, 0.5), 8, 5u, 23u));
    let third = evenly(many_waves(place + vec3f(0.0, 0.0, 0.25), 8, 5u, 29u));
    textureStore(flat_out, id.xy, vec4f(first, second, third, 1.0));
}

// the next smaller level
@compute @workgroup_size(4, 4, 4)
fn halve_solid(@builtin(global_invocation_id) id: vec3u) {
    var sum = vec4f(0.0);
    for (var corner = 0u; corner < 8u; corner++) {
        let texel = id * 2u + vec3u(corner & 1u, (corner >> 1u) & 1u, corner >> 2u);
        sum += textureLoad(solid_before, texel, 0);
    }
    textureStore(solid, id, sum * 0.125);
}

@compute @workgroup_size(8, 8)
fn halve_flat(@builtin(global_invocation_id) id: vec3u) {
    var sum = vec4f(0.0);
    for (var corner = 0u; corner < 4u; corner++) {
        sum += textureLoad(flat_before, id.xy * 2u + vec2u(corner & 1u, corner >> 1u), 0);
    }
    textureStore(flat_out, id.xy, sum * 0.25);
}
