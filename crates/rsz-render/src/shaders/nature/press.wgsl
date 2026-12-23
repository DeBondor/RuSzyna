// SPDX-License-Identifier: MPL-2.0
// The grass around the camera as it is pushed: by the air a train drags along, and by the feet and wheels which press it down. The map
// goes with the camera in whole cells and remembers what was pressed, so the grass gets up again slowly.

struct Pusher {
    // the middle of a box from the corner of the map along x and z, the height of its bottom in the world, half of its length
    middle: vec4f,
    // the direction of its length along x and z, half of its width, how strong the air around it is
    ahead: vec4f,
    // how it moves along x and z as a direction, how strongly it presses down what is under it
    moves: vec4f,
}

struct Pressing {
    // metres of a cell; cells the map went on since the last picture along x and z; 1 when the last map holds something
    map: vec4f,
    // what is left of the lean and of the pressing after this step; seconds; how many pushers there are
    left: vec4f,
    pushers: array<Pusher, 64>,
}

@group(0) @binding(0) var<uniform> pressing: Pressing;
@group(0) @binding(1) var last_map: texture_2d<f32>;
@group(0) @binding(2) var next_map: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8)
fn press(@builtin(global_invocation_id) id: vec3u) {
    let size = vec2i(textureDimensions(next_map));
    let cell = vec2i(id.xy);
    if (any(cell >= size)) {
        return;
    }
    // x and y the lean, z how flat it lies, w the height of what did it
    var now = vec4f(0.0);
    let before = cell + vec2i(pressing.map.yz);
    if (pressing.map.w > 0.5 && all(before >= vec2i(0)) && all(before < size)) {
        now = textureLoad(last_map, before, 0);
    }
    now = vec4f(now.xy * pressing.left.x, now.z * pressing.left.y, now.w);
    let place = (vec2f(cell) + 0.5) * pressing.map.x;
    let seconds = pressing.left.z;
    // where nothing was pressed the height is that of the nearest which passes, so that no height in between comes out at an edge
    let fresh = now.z < 0.02 && dot(now.xy, now.xy) < 0.0004;
    var nearest = 6.0;
    var lean = vec2f(0.0);
    var strongest = 0.0;
    for (var index = 0u; index < u32(pressing.left.w); index++) {
        let pusher = pressing.pushers[index];
        let ahead = pusher.ahead.xy;
        let way = place - pusher.middle.xy;
        // the place beside the box, and how far it is from it
        let local = vec2f(dot(way, ahead), dot(way, vec2f(-ahead.y, ahead.x)));
        let outside = max(abs(local) - vec2f(pusher.middle.w, pusher.ahead.z), vec2f(0.0));
        let far = length(outside);
        if (far > 6.0) {
            continue;
        }
        if (fresh && far < nearest) {
            nearest = far;
            now.w = pusher.middle.z;
        }
        let to_side = outside * sign(local);
        var outward = ahead * to_side.x + vec2f(-ahead.y, ahead.x) * to_side.y;
        outward = select(vec2f(0.0), outward / max(far, 1e-3), far > 1e-3);
        if (far < pressing.map.x * 0.75) {
            now.z = max(now.z, pusher.moves.z);
            now.w = pusher.middle.z;
        }
        // the air is dragged along and pushed aside, in whirls
        let whirl = 0.7 + 0.3 * sin(seconds * 11.0 + dot(place, vec2f(1.7, 2.3)));
        let air = pusher.ahead.w * exp(-far / 2.0) * whirl;
        // and what stands at the grass bends it away
        let touch = 0.6 * exp(-far / 0.18) * pusher.moves.z;
        lean += pusher.moves.xy * (air * 0.8) + outward * (air * 0.35 + touch);
        if (air + touch > strongest) {
            strongest = air + touch;
            if (air + touch > 0.02) {
                now.w = pusher.middle.z;
            }
        }
    }
    let most = 1.1;
    lean *= min(1.0, most / max(length(lean), 1e-3));
    if (dot(lean, lean) > dot(now.xy, now.xy)) {
        now = vec4f(lean, now.z, now.w);
    }
    textureStore(next_map, cell, now);
}
