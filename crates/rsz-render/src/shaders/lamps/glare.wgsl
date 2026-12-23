// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/glarefade.h; the counting of what is seen is our own
// How much of each lamp is seen: the depth of the scene is asked at some places of its lens, and the glare follows the answer in time.

struct GlareRules {
    clip: mat4x4f,
    // width and height of the picture, the near plane, seconds since the last frame
    size: vec4f,
    // points, pixels of a radius of 1 m seen 1 m away
    count: vec4u,
    lens: vec4f,
}

struct Point {
    // from the camera, radius of the lens
    place: vec4f,
    // where its share is kept, 1: it was not there before
    slot: vec4u,
}

@group(0) @binding(0) var<uniform> rules: GlareRules;
@group(0) @binding(1) var<storage, read> points: array<Point>;
@group(0) @binding(2) var<storage, read_write> shares: array<f32>;
@group(0) @binding(3) var depth_map: texture_depth_2d;

// seconds the glare takes to come and to go: a pole passing by doesn't make a signal blink
const RISE = 0.12;
const FALL = 0.6;
const TAPS = 16u;

@compute @workgroup_size(64)
fn see(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= rules.count.x) {
        return;
    }
    let point = points[id.x];
    let centre = rules.clip * vec4f(point.place.xyz, 1.0);
    let slot = point.slot.x;
    if (centre.w <= rules.size.z) {
        shares[slot] = 0.0;
        return;
    }
    let far = length(point.place.xyz);
    // what is nearer than the lens, and not the lens itself or the frame around it
    let front = centre.w * (1.0 - min(0.02, 0.15 / max(far, 0.2)));
    let limit = rules.size.z / front;
    let middle = (centre.xy / centre.w * vec2f(0.5, -0.5) + 0.5) * rules.size.xy;
    let radius = max(point.place.w * rules.lens.x / centre.w, 1.0);
    var seen = 0.0;
    var asked = 0.0;
    for (var index = 0u; index < TAPS; index++) {
        // even over a disc
        let r = sqrt((f32(index) + 0.5) / f32(TAPS)) * radius;
        let angle = f32(index) * 2.3999632;
        let at = vec2i(floor(middle + r * vec2f(cos(angle), sin(angle))));
        if (any(at < vec2i(0)) || any(at >= vec2i(rules.size.xy))) {
            continue;
        }
        asked += 1.0;
        seen += select(0.0, 1.0, textureLoad(depth_map, at, 0) <= limit);
    }
    // over the edge of the picture there is nothing to ask
    let now = select(shares[slot], seen / max(asked, 1.0), asked > 0.0);
    var share = shares[slot];
    if (point.slot.y != 0u) {
        share = now;
    } else if (now > share) {
        share = min(now, share + rules.size.w / RISE);
    } else {
        share = max(now, share - rules.size.w / FALL);
    }
    shares[slot] = clamp(share, 0.0, 1.0);
}
