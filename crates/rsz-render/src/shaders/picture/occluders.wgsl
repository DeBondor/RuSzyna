// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/hiz_build.comp in what it does, written anew
// The farthest and the nearest depth of each square of pixels, for the processor, which leaves out what is behind them in the frames to
// come. A thing which moves by itself may be gone by then: a square with a pixel of one hides nothing, and neither does one with sky.

struct Way {
    // from the clip space to that of the last picture for what stands still, both without the jitter
    back: mat4x4f,
    // size of the picture, side of a square, squares in a row
    size: vec4u,
    // the jitter; pixels something may move without counting as moving
    jitter: vec4f,
}

@group(0) @binding(0) var<uniform> way: Way;
@group(0) @binding(1) var depth_map: texture_depth_2d;
@group(0) @binding(2) var motion_map: texture_2d<f32>;
@group(0) @binding(3) var<storage, read_write> squares: array<vec2f>;

fn moves(pixel: vec2u, depth: f32) -> bool {
    let size = vec2f(way.size.xy);
    let uv = (vec2f(pixel) + 0.5) / size;
    let now = vec2f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0) - way.jitter.xy;
    let before = way.back * vec4f(now, depth, 1.0);
    let still = (before.xy / before.w - now) * vec2f(0.5, -0.5);
    let motion = textureLoad(motion_map, pixel, 0).rg;
    let off = abs(motion - still) * size;
    // the movement is kept in few bits: with a fast turn its steps are larger
    let least = way.jitter.z + 0.002 * max(abs(motion.x) * size.x, abs(motion.y) * size.y);
    // false for what is no number, too
    return !(off.x <= least && off.y <= least);
}

@compute @workgroup_size(8, 8)
fn squares_of_depth(@builtin(global_invocation_id) id: vec3u) {
    let side = way.size.z;
    let first = id.xy * side;
    if (id.x >= way.size.w || first.y >= way.size.y) {
        return;
    }
    let end = min(first + side, way.size.xy);
    var both = vec2f(1.0, 0.0);
    for (var y = first.y; y < end.y && both.x > 0.0; y++) {
        for (var x = first.x; x < end.x; x++) {
            let depth = textureLoad(depth_map, vec2u(x, y), 0);
            if (depth <= 0.0 || moves(vec2u(x, y), depth)) {
                both = vec2f(0.0);
                break;
            }
            both = vec2f(min(both.x, depth), max(both.y, depth));
        }
    }
    squares[id.y * way.size.w + id.x] = both;
}
