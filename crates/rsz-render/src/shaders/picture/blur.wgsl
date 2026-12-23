// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/postfx_motionblur.frag in what it does, written anew
// after McGuire, Hennessy, Bukowski and Osman, "A reconstruction filter for plausible motion blur", 2012
// Things are smeared along their movement while the shutter is open, over what is behind them too. So each pixel looks along the fastest
// movement around it, which is found for tiles of the picture first.

struct Shutter {
    // share of the way since the last picture, the near plane, pixels along the side of a tile, samples
    open: vec4f,
}

@group(0) @binding(0) var<uniform> shutter: Shutter;
@group(0) @binding(1) var colour_map: texture_2d<f32>;
@group(0) @binding(2) var motion_map: texture_2d<f32>;
@group(0) @binding(3) var depth_map: texture_depth_2d;
@group(0) @binding(4) var smooth_sampler: sampler;
// half of the smear in pixels, for each tile
@group(0) @binding(5) var tile_map: texture_2d<f32>;

struct Whole {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> Whole {
    let at = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    return Whole(vec4f(at, 0.0, 1.0), at * vec2f(0.5, -0.5) + 0.5);
}

// half of the smear of a pixel of the scene, in its pixels, no longer than a tile
fn smear(pixel: vec2i) -> vec2f {
    let size = vec2f(textureDimensions(motion_map));
    let way = textureLoad(motion_map, pixel, 0).rg * size * shutter.open.x * 0.5;
    return way * min(shutter.open.z / max(length(way), 1e-6), 1.0);
}

@fragment
fn fs_tiles(in: Whole) -> @location(0) vec4f {
    let side = i32(shutter.open.z);
    let first = vec2i(in.clip.xy) * side;
    let end = min(first + side, vec2i(textureDimensions(motion_map)));
    var most = vec2f(0.0);
    for (var y = first.y; y < end.y; y++) {
        for (var x = first.x; x < end.x; x++) {
            let way = smear(vec2i(x, y));
            most = select(most, way, dot(way, way) > dot(most, most));
        }
    }
    return vec4f(most, 0.0, 1.0);
}

// what moves in a tile may get into the next ones
@fragment
fn fs_around(in: Whole) -> @location(0) vec4f {
    let last = vec2i(textureDimensions(tile_map)) - 1;
    var most = vec2f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let way = textureLoad(tile_map, clamp(vec2i(in.clip.xy) + vec2i(x, y), vec2i(0), last), 0).rg;
            most = select(most, way, dot(way, way) > dot(most, most));
        }
    }
    return vec4f(most, 0.0, 1.0);
}

struct There {
    // pixels, at least half of one
    smear: f32,
    distance: f32,
}

fn there(pixel: vec2i) -> There {
    let depth = textureLoad(depth_map, pixel, 0);
    return There(max(length(smear(pixel)), 0.5), select(1e6, shutter.open.y / depth, depth > 0.0));
}

// 1 if a is not farther than b, softly to 0 where it is by a twentieth
fn before(a: f32, b: f32) -> f32 {
    return clamp(1.0 - (a - b) / (0.05 * min(a, b)), 0.0, 1.0);
}

@fragment
fn fs_blur(in: Whole) -> @location(0) vec4f {
    let shown = vec2f(textureDimensions(colour_map));
    // the scene may be drawn smaller than the picture is
    let size = vec2f(textureDimensions(motion_map));
    let pixel = clamp(vec2i(in.uv * size), vec2i(0), vec2i(size) - 1);
    let tile = min(pixel / i32(shutter.open.z), vec2i(textureDimensions(tile_map)) - 1);
    let way = textureLoad(tile_map, tile, 0).rg;
    let colour = textureLoad(colour_map, vec2i(in.clip.xy), 0).rgb;
    let long = length(way);
    if (long <= 0.5) {
        return vec4f(colour, 1.0);
    }
    let here = there(pixel);
    let count = i32(clamp(long * 2.0, 4.0, shutter.open.w));
    // the pixel itself counts the less the farther it is smeared
    let own = max(f32(count) / (2.0 * long), 1.0) * 0.5 / here.smear;
    var sum = vec4f(colour, 1.0) * own;
    for (var index = 0; index < count; index++) {
        let share = (f32(index) + 0.5) / f32(count) * 2.0 - 1.0;
        let uv = in.uv + way * share / size;
        // outside there is only the edge, again and again
        if (any(uv < 0.5 / shown) || any(uv > 1.0 - 0.5 / shown)) {
            continue;
        }
        let other = there(clamp(vec2i(uv * size), vec2i(0), vec2i(size) - 1));
        let off = long * abs(share);
        // something nearer which gets here, something behind which is seen while this one is elsewhere, and both smeared alike
        let over = before(other.distance, here.distance) * clamp(1.0 - off / other.smear, 0.0, 1.0);
        let under = before(here.distance, other.distance) * clamp(1.0 - off / here.smear, 0.0, 1.0);
        let alike = (1.0 - smoothstep(0.95 * other.smear, 1.05 * other.smear, off))
            * (1.0 - smoothstep(0.95 * here.smear, 1.05 * here.smear, off)) * 2.0;
        let weight = over + under + alike;
        sum += vec4f(textureSampleLevel(colour_map, smooth_sampler, uv, 0.0).rgb, 1.0) * weight;
    }
    return vec4f(sum.rgb / sum.a, 1.0);
}
