// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/snow_drift.comp, shaders/vk14/snow_settle.comp, and
// `filter` of rendering/common/skyocclusion.cpp
// The snow around the camera: from the scenery seen from above to how deep it lies once the wind has worked it. The wind takes it off
// the places open to it and lays it where it slows down: behind whatever stands in its way, less before it, and into hollows. The
// shelter of a place is the steepest angle up to the scenery upwind of it (the Sx of Winstral, Elder and Davis 2002).

struct DriftRules {
    // texels along the map, the first row to work out
    size: vec4u,
    // height of the depth 0 over the base of the map, metres down to the depth 1, metres of a texel
    space: vec4f,
    // depth on open level ground
    snow: vec4f,
    // where the wind which made the drifts blew to, how far they are made, its speed
    drift: vec4f,
}

@group(0) @binding(0) var<uniform> rules: DriftRules;
@group(0) @binding(1) var top_depth: texture_depth_2d;
@group(0) @binding(2) var ceiling_depth: texture_depth_2d;
@group(0) @binding(3) var way_depth: texture_depth_2d;
@group(0) @binding(4) var way_snow: texture_2d<f32>;
// top, ceiling, height a way keeps the snow under, snow which came onto the way; a kind of way is added to the last times 100
@group(0) @binding(5) var tops: texture_2d<f32>;
// depth, exposure, whether it is kept by a way, unevenness
@group(0) @binding(6) var drifted: texture_2d<f32>;
@group(0) @binding(7) var into: texture_storage_2d<rgba32float, write>;
@group(0) @binding(8) var cells: texture_storage_2d_array<rgba32float, write>;

// heights beyond these are none
const NONE = -5000.0;
const HIGHEST = 5000.0;
const NO_TOP = -10000.0;
const NO_CEILING = 10000.0;

const UPWIND_SAMPLES = 20;
const UPWIND_FIRST = 1.0;
const UPWIND_REACH = 80.0;
// a drift doesn't get higher than what stands before it within this distance
const LEE_REACH = 40.0;
const DOWNWIND_SAMPLES = 12;
const DOWNWIND_REACH = 15.0;
// what stands behind a place and is higher than this piles the snow before it
const OBSTACLE = 0.5;
// a surface may stand so much over the height a way keeps the snow under and still be a part of it; higher is a platform or a wall
const WAY_OVER = 0.3;
// a step the smoothing does not cross
const STEP = 0.6;
// from the bed by the sleepers to the heads of the rails, and what of it is over the snow kept
const RAIL_BURIED = 0.17;
const RAIL_KEPT = 0.14;

fn last() -> i32 {
    return i32(rules.size.x) - 1;
}

fn inside(texel: vec2i) -> vec2i {
    return clamp(texel, vec2i(0), vec2i(last()));
}

fn row_of(id: vec3u) -> vec2i {
    return vec2i(i32(id.x), i32(id.y + rules.size.y));
}

// ---- the heights, without what is narrower than three texels: poles, masts, fences

fn raw_top(texel: vec2i) -> f32 {
    let depth = textureLoad(top_depth, inside(texel), 0);
    return select(rules.space.x - depth * rules.space.y, NO_TOP, depth >= 1.0);
}

fn raw_ceiling(texel: vec2i) -> f32 {
    let depth = textureLoad(ceiling_depth, inside(texel), 0);
    return select(rules.space.x - (1.0 - depth) * rules.space.y, NO_CEILING, depth >= 1.0);
}

@compute @workgroup_size(8, 8)
fn gather(@builtin(global_invocation_id) id: vec3u) {
    let texel = vec2i(id.xy);
    if (any(id.xy >= rules.size.xx)) {
        return;
    }
    var top: array<f32, 25>;
    var ceiling: array<f32, 25>;
    for (var index = 0; index < 25; index++) {
        let at = texel + vec2i(index % 5 - 2, index / 5 - 2);
        top[index] = raw_top(at);
        ceiling[index] = raw_ceiling(at);
    }
    // the lowest around, then the highest of those; for the ceilings the other way round
    var opened = NO_TOP;
    var lowest = NO_CEILING;
    for (var middle = 0; middle < 9; middle++) {
        let first = middle % 3 + (middle / 3) * 5;
        var least = 1e6;
        var most = -1e6;
        for (var index = 0; index < 9; index++) {
            let at = first + index % 3 + (index / 3) * 5;
            least = min(least, top[at]);
            most = max(most, ceiling[at]);
        }
        opened = max(opened, least);
        lowest = min(lowest, most);
    }
    let height = min(opened, top[12]);
    var under = NO_CEILING;
    if (height > NONE && lowest < HIGHEST) {
        under = min(max(lowest, ceiling[12]), height);
    }
    let kept = textureLoad(way_depth, texel, 0);
    var way = vec2f(NO_CEILING, -1.0);
    if (kept > 0.0) {
        let snow_kind = textureLoad(way_snow, texel, 0).rg;
        way = vec2f(rules.space.x - kept * rules.space.y, clamp(snow_kind.x, -1.0, 9.0) + round(snow_kind.y) * 100.0);
    }
    textureStore(into, texel, vec4f(height, under, way));
}

// ---- the wind

fn rise(texel: vec2i, height: f32) -> f32 {
    let top = textureLoad(tops, inside(texel), 0).x;
    // where nothing is known nothing shelters
    return select(top - height, 0.0, top < NONE);
}

fn off(direction: vec2f, distance: f32) -> vec2i {
    return vec2i(round(direction * (distance / rules.space.z)));
}

// the steepest angle up to the scenery the wind comes over, and the highest thing near
fn shelter(texel: vec2i, height: f32, upwind: vec2f) -> vec2f {
    var steepest = -1.5;
    var highest = 0.0;
    let ratio = pow(UPWIND_REACH / UPWIND_FIRST, 1.0 / f32(UPWIND_SAMPLES - 1));
    var distance = UPWIND_FIRST;
    for (var index = 0; index < UPWIND_SAMPLES; index++) {
        let r = rise(texel + off(upwind, distance), height);
        steepest = max(steepest, atan2(r, distance));
        if (distance <= LEE_REACH) {
            highest = max(highest, r);
        }
        distance *= ratio;
    }
    return vec2f(steepest, highest);
}

// the nearest thing the wind blows against behind the place: its distance and height
fn obstacle(texel: vec2i, height: f32, downwind: vec2f) -> vec2f {
    for (var index = 1; index <= DOWNWIND_SAMPLES; index++) {
        let distance = DOWNWIND_REACH * f32(index) / f32(DOWNWIND_SAMPLES);
        let r = rise(texel + off(downwind, distance), height);
        if (r > OBSTACLE) {
            return vec2f(distance, r);
        }
    }
    return vec2f(0.0);
}

fn spoke(index: i32) -> vec2f {
    let angle = f32(index) * 0.7853982;
    return vec2f(cos(angle), sin(angle));
}

// how far a place lies under the ground around it: a ditch, a cutting
fn hollow(texel: vec2i, height: f32) -> f32 {
    var sum = 0.0;
    for (var index = 0; index < 8; index++) {
        sum += rise(texel + off(spoke(index), 3.0), height) + rise(texel + off(spoke(index), 6.0), height);
    }
    return clamp(sum / 16.0, 0.0, 3.0);
}

// share of the sky seen from under a ceiling, for the snow blown in at the edge of a roof
fn opening(texel: vec2i) -> f32 {
    var open = 0.0;
    for (var index = 0; index < 8; index++) {
        if (textureLoad(tops, inside(texel + off(spoke(index), 2.0)), 0).y > HIGHEST) {
            open += 1.0;
        }
        if (textureLoad(tops, inside(texel + off(spoke(index), 4.0)), 0).y > HIGHEST) {
            open += 0.5;
        }
    }
    return clamp(open / 12.0, 0.0, 1.0);
}

// something is over the place and keeps the snow off. A ceiling at or under the surface, the lower side of a platform, roofs nothing
fn is_roofed(here: vec4f) -> bool {
    return here.y < HIGHEST && here.y > here.x && here.y - here.x < 25.0;
}

// the snow on a way: under what it is kept at, and what came since on top of that. y: 1 while the way keeps it, 0 once it is buried
fn on_way(texel: vec2i, here: vec4f, depth: f32) -> vec2f {
    let kind = round(here.w / 100.0);
    let came = here.w - kind * 100.0;
    let kept = here.z - here.x;
    if (came < 0.0) {
        return vec2f(clamp(kept, 0.0, max(depth, 0.0)), 1.0);
    }
    // under a roof lies only what blows in at its edge (the original lets as much fall there as in the open)
    var share = 1.0;
    if (is_roofed(here)) {
        share = opening(texel) * 0.5;
    }
    // it lies from the sleepers up, which are lower than what is kept
    let fallen = (kept - RAIL_KEPT + came) * share;
    return vec2f(max(clamp(kept, 0.0, max(depth, 0.0)), fallen), select(0.0, 1.0, came * share <= RAIL_BURIED));
}

fn is_way(here: vec4f) -> bool {
    return here.z < HIGHEST && here.x < here.z + WAY_OVER;
}

@compute @workgroup_size(8, 8)
fn drift(@builtin(global_invocation_id) id: vec3u) {
    let texel = row_of(id);
    if (any(texel > vec2i(last()))) {
        return;
    }
    let here = textureLoad(tops, texel, 0);
    let height = here.x;
    let base = rules.snow.x;
    if (height < NONE) {
        textureStore(into, texel, vec4f(-1.0, 0.0, 0.0, 0.0));
        return;
    }
    // how far the ground lies over the ground around, for the water; walls and kerbs are not a part of it
    var uneven = 0.0;
    var count = 0.0;
    for (var index = 0; index < 8; index++) {
        for (var ring = 1; ring <= 2; ring++) {
            let r = rise(texel + off(spoke(index), f32(ring) * 1.5), height);
            if (abs(r) < 0.5) {
                uneven -= r;
                count += 1.0;
            }
        }
    }
    uneven /= max(count, 1.0);

    var depth = base;
    var exposure = 0.0;
    let worked = rules.drift.z * smoothstep(2.0, 10.0, rules.drift.w);
    if (base > 0.0 && worked > 0.001) {
        let downwind = rules.drift.xy;
        let upwind = -downwind;
        // the wind wanders a little to both sides
        let c = cos(0.21);
        let s = sin(0.21);
        let left = vec2f(upwind.x * c - upwind.y * s, upwind.x * s + upwind.y * c);
        let right = vec2f(upwind.x * c + upwind.y * s, -upwind.x * s + upwind.y * c);
        let middle = shelter(texel, height, upwind);
        let sides = 0.5 * (shelter(texel, height, left) + shelter(texel, height, right));
        let angle = 0.5 * middle.x + 0.5 * sides.x;
        let highest = max(middle.y, sides.y);
        let lee = smoothstep(0.02, 0.30, angle);
        let exposed = 1.0 - smoothstep(-0.12, -0.01, angle);
        // open ground gives a little to the drifts, crests and slopes against the wind much, the lee takes it
        var gain = 1.0 - 0.25 * worked - 0.75 * worked * exposed + 7.0 * worked * lee * (1.0 - exposed);
        // before an obstacle the snow piles up at some distance, and is swept off right at its foot
        let ahead = obstacle(texel, height, downwind);
        var pile = 0.0;
        if (ahead.x > 0.0) {
            let place = max(1.0, 0.8 * ahead.y);
            let spread = max(0.7 * ahead.y, 0.8);
            let from_there = (ahead.x - place) / spread;
            pile = ahead.y * 0.35 * exp(-from_there * from_there) * worked * min(1.0, base * 5.0);
            if (ahead.x < 0.6 + 0.2 * ahead.y) {
                gain *= mix(1.0, 0.3, worked);
            }
        }
        let fill = hollow(texel, height) * 0.6 * worked * min(1.0, base * 4.0);
        depth = base * max(gain, 0.0) + pile + fill;
        depth = min(depth, max(base * 1.2, base + highest * 0.9 + fill));
        exposure = clamp(lee * 2.0 - exposed, -1.0, 1.0) * worked;
    }
    // under a roof lies only what blows in at its edge
    if (is_roofed(here)) {
        depth *= opening(texel) * 0.5;
    }
    var way = 0.0;
    if (is_way(here) && base > 0.0) {
        let kept = on_way(texel, here, depth);
        depth = kept.x;
        way = kept.y;
    }
    textureStore(into, texel, vec4f(max(depth, 0.0), exposure, way, uneven));
}

// ---- smoothed, but not over steps, into the cells the shaders read

@compute @workgroup_size(8, 8)
fn settle(@builtin(global_invocation_id) id: vec3u) {
    let texel = row_of(id);
    if (any(texel > vec2i(last()))) {
        return;
    }
    let here = textureLoad(tops, texel, 0);
    let own = textureLoad(drifted, texel, 0);
    let kind = round(here.w / 100.0);
    if (here.x < NONE || own.x < 0.0) {
        textureStore(cells, texel, 0, vec4f(NO_TOP, 0.0, here.y, 0.0));
        textureStore(cells, texel, 1, vec4f(NO_CEILING, 0.0, 0.0, 0.0));
        return;
    }
    // thin snow lies on both sides of a step, deep snow smooths it
    let step = clamp(own.x * 1.5, 0.03, STEP);
    var sum = 0.0;
    var weights = 0.0;
    var uneven = 0.0;
    // the radius is one of metres, so finer maps are smoothed over more texels
    let sharpness = 0.35 * rules.space.z * rules.space.z;
    let reach = clamp(i32(round(1.5 / rules.space.z)), 2, 3);
    for (var dz = -reach; dz <= reach; dz++) {
        for (var dx = -reach; dx <= reach; dx++) {
            let other = inside(texel + vec2i(dx, dz));
            let top = textureLoad(tops, other, 0).x;
            let there = textureLoad(drifted, other, 0);
            if (top < NONE || there.x < 0.0 || abs(top - here.x) > step) {
                continue;
            }
            let w = exp(-sharpness * f32(dx * dx + dz * dz));
            // the surface of the snow is smoothed, not its depth over a ground which changes
            sum += (top + there.x - here.x) * w;
            uneven += there.w * w;
            weights += w;
        }
    }
    var depth = max(select(own.x, sum / max(weights, 1e-6), weights > 0.0), 0.0);
    if (rules.snow.x <= 0.0) {
        depth = 0.0;
    }
    var kept_under = NO_CEILING;
    if (is_way(here)) {
        let kept = on_way(texel, here, depth);
        depth = select(0.0, kept.x, rules.snow.x > 0.0);
        if (kept.y > 0.5) {
            kept_under = here.z;
        }
    }
    let east = rise(texel + vec2i(1, 0), here.x) - rise(texel - vec2i(1, 0), here.x);
    let north = rise(texel + vec2i(0, 1), here.x) - rise(texel - vec2i(0, 1), here.x);
    let slope = length(clamp(vec2f(east, north), vec2f(-1.0), vec2f(1.0))) / (2.0 * rules.space.z);
    textureStore(cells, texel, 0, vec4f(here.x + depth, depth, here.y, own.y));
    textureStore(cells, texel, 1, vec4f(kept_under, uneven / max(weights, 1e-6), slope, select(0.0, kind, is_way(here))));
}
