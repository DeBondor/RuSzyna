// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/taa_resolve.glsl
// The last pictures blended into this one, at the size of the output. Thin things far away, like rails and wires, are hit by some of
// the offsets only: a pixel where a line was seen keeps its history for some pictures.
//
// Unlike the original it takes the range the history is kept in from samples weighted by their distance, and lets it be wider: compared
// with 16 samples a pixel that is up to 4 dB nearer (tests/upscaling.rs).

struct Way {
    // from the clip space of this picture, without the jitter, to that of the last one
    back: mat4x4f,
    // sizes of the picture drawn and of the output
    sizes: vec4f,
    // offset of this picture in pixels of the picture drawn, 1 when the history holds something, the near plane
    more: vec4f,
}

@group(0) @binding(0) var colour_map: texture_2d<f32>;
@group(0) @binding(1) var motion_map: texture_2d<f32>;
@group(0) @binding(2) var reactive_map: texture_2d<f32>;
@group(0) @binding(3) var depth_map: texture_depth_2d;
@group(0) @binding(4) var history_map: texture_2d<f32>;
@group(0) @binding(5) var smooth_sampler: sampler;
@group(0) @binding(6) var<uniform> way: Way;

const CURRENT = 0.1;
const LOCK_DECAY = 0.125;

struct Whole {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_whole(@builtin(vertex_index) index: u32) -> Whole {
    let at = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    return Whole(vec4f(at, 0.0, 1.0), at * vec2f(0.5, -0.5) + 0.5);
}

fn clean(c: vec3f) -> vec3f {
    // a number which isn't one fails the comparison
    return select(vec3f(0.0), clamp(c, vec3f(0.0), vec3f(65000.0)), c >= vec3f(0.0));
}

fn squeeze(c: vec3f) -> vec3f {
    return c / (1.0 + max(c.r, max(c.g, c.b)));
}

fn release(c: vec3f) -> vec3f {
    return c / max(1.0 - max(c.r, max(c.g, c.b)), 1.0 / 65000.0);
}

fn ycocg(c: vec3f) -> vec3f {
    return vec3f(0.25 * c.r + 0.5 * c.g + 0.25 * c.b, 0.5 * c.r - 0.5 * c.b, -0.25 * c.r + 0.5 * c.g - 0.25 * c.b);
}

fn rgb(c: vec3f) -> vec3f {
    return vec3f(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

// a Catmull-Rom spline through the texels in five bilinear lookups
fn history(uv: vec2f) -> vec3f {
    let size = way.sizes.zw;
    let position = uv * size;
    let texel1 = floor(position - 0.5) + 0.5;
    let f = position - texel1;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let uv0 = (texel1 - 1.0) / size;
    let uv3 = (texel1 + 2.0) / size;
    let uv12 = (texel1 + w2 / w12) / size;
    var sum = textureSampleLevel(history_map, smooth_sampler, vec2f(uv12.x, uv0.y), 0.0).rgb * (w12.x * w0.y);
    sum += textureSampleLevel(history_map, smooth_sampler, vec2f(uv0.x, uv12.y), 0.0).rgb * (w0.x * w12.y);
    sum += textureSampleLevel(history_map, smooth_sampler, uv12, 0.0).rgb * (w12.x * w12.y);
    sum += textureSampleLevel(history_map, smooth_sampler, vec2f(uv3.x, uv12.y), 0.0).rgb * (w3.x * w12.y);
    sum += textureSampleLevel(history_map, smooth_sampler, vec2f(uv12.x, uv3.y), 0.0).rgb * (w12.x * w3.y);
    let weight = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return clean(sum / weight);
}

// a pixel against its neighbours on both sides (a, b) and along (c, d): is there a line across?
fn line(centre: f32, a: f32, b: f32, c: f32, d: f32) -> bool {
    let da = a - centre;
    let db = b - centre;
    let across = min(abs(da), abs(db));
    let contrast = max(0.01, 0.1 * max(centre, max(a, b)));
    return da * db > 0.0 && across > contrast && max(abs(c - centre), abs(d - centre)) < 0.5 * across;
}

@fragment
fn fs_temporal(in: Whole) -> @location(0) vec4f {
    let drawn = way.sizes.xy;
    let shown = way.sizes.zw;
    // the pixel of the output lies here in the picture drawn, which was moved by the jitter
    let spot = in.uv * drawn + way.more.xy;
    let pixel = clamp(vec2i(floor(spot)), vec2i(0), vec2i(drawn) - 1);
    var m1 = vec3f(0.0);
    var m2 = vec3f(0.0);
    var shares = 0.0;
    var luma: array<f32, 9>;
    var nearest = -1.0;
    var nearest_pixel = pixel;
    var sum = vec3f(0.0);
    var weights = 0.0;
    var reactive = 0.0;
    // the samples reach a little less far when there are enough of them
    let narrow = mix(3.5, 2.29, saturate((shown.x / drawn.x - 1.0) * 2.0));
    // how much the samples of this picture say about this very pixel: little, when they are few and far
    var trust = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let p = clamp(pixel + vec2i(x, y), vec2i(0), vec2i(drawn) - 1);
            let c = ycocg(squeeze(clean(textureLoad(colour_map, p, 0).rgb)));
            // the range of the colours goes by the samples near the place: what is a pixel away says little about it
            let near = vec2f(p) + 0.5 - spot;
            let share = exp(-2.3 * dot(near, near));
            m1 += c * share;
            m2 += c * c * share;
            shares += share;
            luma[(y + 1) * 3 + x + 1] = c.x;
            let depth = textureLoad(depth_map, p, 0);
            if (depth > nearest) {
                nearest = depth;
                nearest_pixel = p;
            }
            reactive = max(reactive, textureLoad(reactive_map, p, 0).r);
            let away = (vec2f(p) + 0.5 - spot) * (shown / drawn);
            let weight = exp(-narrow * dot(away, away)) + 1e-5;
            sum += c * weight;
            weights += weight;
            trust = max(trust, weight);
        }
    }
    let current = sum / weights;
    if (way.more.z < 0.5) {
        return vec4f(release(clamp(rgb(current), vec3f(0.0), vec3f(0.99998))), 0.0);
    }
    let depth = textureLoad(depth_map, pixel, 0);
    let moved = in.uv + textureLoad(motion_map, nearest_pixel, 0).rg;
    let before = way.back * vec4f(in.uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), depth, 1.0);
    var world = vec2f(-1.0);
    if (before.w > 0.0) {
        world = before.xy / before.w * vec2f(0.5, -0.5) + 0.5;
    }
    let difference = length((moved - world) * shown);
    let still = before.w > 0.0 && (depth <= 0.0 || difference < max(0.25, 0.01 * length((moved - in.uv) * shown)));
    let uv = select(moved, world, still);
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
        return vec4f(release(clamp(rgb(current), vec3f(0.0), vec3f(0.99998))), 0.0);
    }
    let speed = length((uv - in.uv) * shown);
    var past = ycocg(squeeze(history(uv)));
    var lock = clamp(textureSampleLevel(history_map, smooth_sampler, uv, 0.0).a, 0.0, 1.0);
    let thin = line(luma[4], luma[3], luma[5], luma[1], luma[7]) || line(luma[4], luma[1], luma[7], luma[3], luma[5])
        || line(luma[4], luma[0], luma[8], luma[2], luma[6]) || line(luma[4], luma[2], luma[6], luma[0], luma[8]);
    lock = max(lock - LOCK_DECAY, select(0.0, 1.0, thin));
    var far = 40.0;
    if (depth > 0.0) {
        far = way.more.w / depth;
    }
    lock *= select(0.0, 1.0, still) * (1.0 - smoothstep(2.0, 6.0, speed)) * smoothstep(20.0, 40.0, far) * (1.0 - reactive);

    let mean = m1 / shares;
    let deviation = sqrt(max(m2 / shares - mean * mean, vec3f(0.0)));
    let extent = max(deviation * mix(2.5, 1.0, clamp(speed / 8.0, 0.0, 1.0)), vec3f(1.0 / 65504.0));
    let offset = past - mean;
    let units = abs(offset / extent);
    let largest = max(units.x, max(units.y, units.z));
    let clipped = select(past, mean + offset / largest, largest > 1.0);
    past = mix(clipped, past, lock);

    let share = mix(CURRENT * clamp(trust, 0.1, 1.0), 0.6, reactive * reactive);
    let result = mix(past, current, share);
    return vec4f(release(clamp(rgb(result), vec3f(0.0), vec3f(0.99998))), lock);
}
