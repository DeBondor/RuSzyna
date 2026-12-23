// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/postfx_motionblur.frag
// Things are smeared along their movement while the shutter is open.

struct Shutter {
    // share of the way since the last picture, the near plane, the longest way in heights of the picture, the most samples
    open: vec4f,
}

@group(0) @binding(0) var<uniform> shutter: Shutter;
@group(0) @binding(1) var colour_map: texture_2d<f32>;
@group(0) @binding(2) var motion_map: texture_2d<f32>;
@group(0) @binding(3) var depth_map: texture_depth_2d;
@group(0) @binding(4) var smooth_sampler: sampler;

struct Whole {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> Whole {
    let at = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    return Whole(vec4f(at, 0.0, 1.0), at * vec2f(0.5, -0.5) + 0.5);
}

struct There {
    way: vec2f,
    distance: f32,
}

fn there(uv: vec2f) -> There {
    // the scene may be drawn smaller than the picture is
    let size = vec2i(textureDimensions(motion_map));
    let pixel = clamp(vec2i(uv * vec2f(size)), vec2i(0), size - 1);
    let depth = textureLoad(depth_map, pixel, 0);
    return There(textureLoad(motion_map, pixel, 0).rg * shutter.open.x, select(1e9, shutter.open.y / depth, depth > 0.0));
}

@fragment
fn fs_blur(in: Whole) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(colour_map));
    let here = there(in.uv);
    var way = here.way;
    var long = length(way * size);
    let longest = shutter.open.z * size.y;
    way *= min(longest / max(long, 1e-6), 1.0);
    long = min(long, longest);
    var sum = vec4f(textureSampleLevel(colour_map, smooth_sampler, in.uv, 0.0).rgb, 1.0);
    let count = i32(clamp(long, 1.0, shutter.open.w));
    if (count < 2) {
        return vec4f(sum.rgb, 1.0);
    }
    for (var index = 0; index < count; index++) {
        let offset = way * ((f32(index) + 0.5) / f32(count) - 0.5);
        let uv = in.uv + offset;
        // outside there is only the edge, again and again
        if (any(uv < 0.5 / size) || any(uv > 1.0 - 0.5 / size)) {
            continue;
        }
        let other = there(uv);
        // something nearer covers this place only if it gets here itself: the frame of a window stays sharp before the land
        if (other.distance < here.distance * 0.95 && length(other.way * size) * 0.5 < length(offset * size)) {
            continue;
        }
        sum += vec4f(textureSampleLevel(colour_map, smooth_sampler, uv, 0.0).rgb, 1.0);
    }
    return vec4f(sum.rgb / sum.a, 1.0);
}
