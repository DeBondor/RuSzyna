// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): the thread of rendering/common/skyocclusion.cpp
// Dark places: from the scenery seen from above to the share of the sky and of the sun each place of the ground gets. The maps repeat: the
// place of a texel of the world is its number modulo the size of the map. They are worked on in tiles; a kernel does one or more tiles,
// a layer of its groups for each.

struct DarkRules {
    // texels along a tile, tiles along the map, directions the sky is looked for in, steps in each
    sizes: vec4u,
    // steps towards the sun, 1: the sun is up
    sun: vec4u,
    // metres of a texel, how far the sky is looked for, how far the sun is, height the pictures count from
    scale: vec4f,
    // towards the sun over the ground, its rise in a metre of it
    way: vec4f,
    // height of the top of what is seen from above, how deep that is
    seen: vec4f,
    // the tiles of the world which are in the map, and whether what stands there is known
    tiles: array<vec4i, 64>,
    // the tiles to work on: number of the tile in the map, layer of the pictures from above, 1: it is emptied
    jobs: array<vec4u, 64>,
}

@group(0) @binding(0) var<uniform> rules: DarkRules;
// the highest surface and the lowest one which faces down, as drawn, and without what is narrower than three texels
@group(0) @binding(1) var<storage, read_write> raw: array<vec2f>;
@group(0) @binding(2) var<storage, read_write> opened: array<vec2f>;
// eight numbers: top, ceiling, height under which the sun comes in, height the deep share of the sky is taken at; the shares of the sky over the top,
// near the ceiling and deep under it
@group(0) @binding(3) var<storage, read_write> results: array<array<vec4f, 2>>;
@group(0) @binding(4) var tops_seen: texture_depth_2d_array;
@group(0) @binding(5) var ceilings_seen: texture_depth_2d_array;
@group(0) @binding(6) var dark_out: texture_storage_2d_array<rgba16float, write>;

// places of the world whose light is asked for (w: 1), and the shares of the sky and of the sun there
@group(0) @binding(7) var<uniform> asked: array<vec4f, 32>;
@group(0) @binding(8) var<storage, read_write> answers: array<vec4f, 32>;

const NOTHING_UP = 1.0e4;
const ABOVE_TOP = 1.0;
const NEAR_CEILING = 2.5;
const DEEPEST = 30.0;
const DEEP_UNKNOWN = 6.0;

fn has_top(top: f32) -> bool {
    return top > -0.5 * NOTHING_UP;
}

fn has_ceiling(ceiling: f32) -> bool {
    return ceiling < 0.5 * NOTHING_UP;
}

fn wrapped(value: vec2i, size: i32) -> vec2i {
    return ((value % size) + size) % size;
}

fn side() -> i32 {
    return i32(rules.sizes.x * rules.sizes.y);
}

fn place_of(texel: vec2i) -> u32 {
    let at = wrapped(texel, side());
    return u32(at.y * side() + at.x);
}

// whether the tile of a texel of the world is in the map and known
fn known(texel: vec2i) -> bool {
    let size = i32(rules.sizes.x);
    let tile = vec2i(floor(vec2f(texel) / f32(size)));
    let slot = wrapped(tile, i32(rules.sizes.y));
    let entry = rules.tiles[u32(slot.y) * rules.sizes.y + u32(slot.x)];
    return entry.z != 0 && all(entry.xy == tile);
}

fn raw_at(texel: vec2i) -> vec2f {
    if (!known(texel)) {
        return vec2f(-NOTHING_UP, NOTHING_UP);
    }
    return raw[place_of(texel)];
}

// texel of the world a kernel works on
fn texel_of(id: vec3u) -> vec2i {
    let slot = rules.jobs[id.z].x;
    return rules.tiles[slot].xy * i32(rules.sizes.x) + vec2i(id.xy);
}

// the pictures from above into the map
@compute @workgroup_size(8, 8, 1)
fn lay(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(rules.sizes.x))) {
        return;
    }
    let layer = i32(rules.jobs[id.z].y);
    let top = textureLoad(tops_seen, id.xy, layer, 0);
    let low = textureLoad(ceilings_seen, id.xy, layer, 0);
    var found = vec2f(-NOTHING_UP, NOTHING_UP);
    if (top < 1.0) {
        found.x = rules.seen.x - top * rules.seen.y;
    }
    if (low < 1.0) {
        found.y = rules.seen.x - (1.0 - low) * rules.seen.y;
    }
    raw[place_of(texel_of(id))] = found;
}

// what is narrower than three texels goes: poles, masts, fences. The least of 3 x 3 of the tops, then the greatest of those, and the other way
// round for the ceilings
@compute @workgroup_size(8, 8, 1)
fn open(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(rules.sizes.x))) {
        return;
    }
    let texel = texel_of(id);
    var window: array<vec2f, 25>;
    for (var index = 0; index < 25; index++) {
        window[index] = raw_at(texel + vec2i(index % 5 - 2, index / 5 - 2));
    }
    var highest = -NOTHING_UP;
    var lowest = NOTHING_UP;
    for (var middle = 0; middle < 9; middle++) {
        let corner = (middle / 3) * 5 + middle % 3;
        var least = NOTHING_UP;
        var most = -NOTHING_UP;
        for (var index = 0; index < 9; index++) {
            let value = window[corner + (index / 3) * 5 + index % 3];
            least = min(least, value.x);
            most = max(most, value.y);
        }
        highest = max(highest, least);
        lowest = min(lowest, most);
    }
    let own = window[12];
    let top = min(highest, own.x);
    var ceiling = NOTHING_UP;
    if (has_top(top) && has_ceiling(lowest)) {
        ceiling = min(max(lowest, own.y), top);
    }
    opened[place_of(texel)] = vec2f(top, ceiling);
}

fn opened_at(texel: vec2i) -> vec2f {
    if (!known(texel)) {
        return vec2f(-NOTHING_UP, NOTHING_UP);
    }
    return opened[place_of(texel)];
}

// steps of a texel, away from zero at the half of it
fn stepped(texel: vec2i, direction: vec2f, distance: f32) -> vec2i {
    let step = direction * distance / rules.scale.x;
    return texel + vec2i(sign(step) * floor(abs(step) + 0.5));
}

// distance of a step: the closer the denser
fn distance_of(step: u32, count: u32, reach: f32) -> f32 {
    let first = max(2.0, 1.5 * rules.scale.x);
    let share = f32(step + 1u) / f32(count);
    return first + (reach - first) * share * share;
}

// share of the sky under a height, by the tangent of its angle: all of the sky alike, for the light of it falls on walls too
fn sky_share(tangent: f32) -> f32 {
    if (tangent <= 0.0) {
        return 0.0;
    }
    if (tangent >= 1.0e6) {
        return 1.0;
    }
    return tangent / sqrt(1.0 + tangent * tangent);
}

// x: share of the sky seen from a height over a texel, y: the lowest top without a ceiling met below it
fn sky_from(texel: vec2i, origin: f32) -> vec2f {
    let directions = rules.sizes.z;
    let steps = rules.sizes.w;
    var sum = 0.0;
    var ground = 3.0e38;
    for (var a = 0u; a < directions; a++) {
        let angle = (f32(a) + 0.5) * 6.2831853 / f32(directions);
        let direction = vec2f(cos(angle), sin(angle));
        var low = 0.0;
        var high = 1.0e7;
        for (var k = 0u; k < steps; k++) {
            let distance = distance_of(k, steps, rules.scale.y);
            let there = opened_at(stepped(texel, direction, distance));
            if (has_ceiling(there.y) && there.y > origin + 0.05) {
                high = min(high, (there.y - origin) / distance);
            } else if (there.x > origin) {
                low = max(low, (there.x - origin) / distance);
            } else if (has_top(there.x) && !has_ceiling(there.y)) {
                ground = min(ground, there.x);
            }
        }
        sum += max(0.0, sky_share(high) - sky_share(low));
    }
    return vec2f(sum / f32(directions), ground);
}

// the height below which the sun shines in under the ceilings
fn sun_under(texel: vec2i, ceiling: f32) -> f32 {
    if (rules.sun.y == 0u) {
        return -NOTHING_UP;
    }
    let under = ceiling - NEAR_CEILING;
    var limit = ceiling;
    for (var k = 0u; k < rules.sun.x; k++) {
        let distance = distance_of(k, rules.sun.x, rules.scale.z);
        let there = opened_at(stepped(texel, rules.way.xy, distance));
        let drop = distance * rules.way.z;
        if (there.x <= under + drop) {
            return limit;
        }
        if (!has_ceiling(there.y) || under + drop >= there.y) {
            // into something solid
            return -NOTHING_UP;
        }
        limit = min(limit, there.y - drop);
    }
    // it stays in the tunnel
    return -NOTHING_UP;
}

@compute @workgroup_size(8, 8, 1)
fn search(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(rules.sizes.x))) {
        return;
    }
    let texel = texel_of(id);
    let place = place_of(texel);
    var heights = vec4f(-NOTHING_UP, NOTHING_UP, NOTHING_UP, -NOTHING_UP);
    var shares = vec4f(1.0, 1.0, 1.0, 0.0);
    let here = opened_at(texel);
    if (rules.jobs[id.z].z == 0u && has_top(here.x)) {
        heights.x = here.x;
        // a surface on a slope is not held back by the slope
        shares.x = sky_from(texel, here.x + ABOVE_TOP).x;
        // under a top without a ceiling is something solid
        shares.y = 0.0;
        shares.z = 0.0;
        heights.z = -NOTHING_UP;
        if (has_ceiling(here.y)) {
            heights.y = here.y;
            let under = here.y - NEAR_CEILING;
            let near = sky_from(texel, under);
            shares.y = near.x;
            // the deeper under a ceiling, the more of the sky is seen at the sides: the second share is that a metre over the ground around
            var deep = here.y - DEEP_UNKNOWN;
            if (near.y < here.y) {
                deep = clamp(near.y + 1.0, here.y - DEEPEST, under);
            }
            heights.w = deep;
            shares.z = near.x;
            if (deep < under - 0.25) {
                shares.z = sky_from(texel, deep).x;
            }
            heights.z = sun_under(texel, here.y);
        }
    }
    results[place][0] = heights;
    results[place][1] = shares;
    write_out(place, texel);
}

// The height below which the sun shines in, as it is shown. The way to a high sun leaves the space under a ceiling before the first step of
// `sun_under`, which then finds the open sky over a thin roof. There the sun is held back: what of it comes in near the edge is for the maps
// of the shadows to tell
fn sun_limit(place: u32) -> f32 {
    if (rules.way.z * max(2.0, 1.5 * rules.scale.x) > NEAR_CEILING && has_ceiling(results[place][0].y)) {
        return -NOTHING_UP;
    }
    return results[place][0].z;
}

fn write_out(place: u32, texel: vec2i) {
    let at = wrapped(texel, side());
    let limit = vec4f(9000.0);
    var heights = results[place][0];
    heights.z = sun_limit(place);
    // what is not there stays as far away as it can
    let shown = select(heights - rules.scale.w, clamp(heights, -limit, limit), abs(heights) > vec4f(0.5 * NOTHING_UP));
    textureStore(dark_out, at, 0, shown);
    textureStore(dark_out, at, 1, results[place][1]);
}

// the pictures alone, when they count from another height
@compute @workgroup_size(8, 8, 1)
fn write_again(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(u32(side())))) {
        return;
    }
    let at = vec2i(id.xy);
    write_out(u32(at.y * side() + at.x), at);
}

// the same as `darkness` in lamps/surface.wgsl, for a place in the air
@compute @workgroup_size(32)
fn measure(@builtin(global_invocation_id) id: vec3u) {
    let place = asked[id.x];
    if (place.w <= 0.0) {
        answers[id.x] = vec4f(1.0, 1.0, 0.0, 0.0);
        return;
    }
    let spot = place.xz / rules.scale.x - 0.5;
    let base = floor(spot);
    let f = spot - base;
    var sum = vec2f(0.0);
    for (var index = 0; index < 4; index++) {
        let step = vec2i(index & 1, index >> 1u);
        let texel = vec2i(base) + step;
        var light = vec2f(1.0);
        if (known(texel)) {
            let heights = results[place_of(texel)][0];
            let shares = results[place_of(texel)][1];
            var cover = clamp(heights.x - place.y - 0.75, 0.0, 1.0);
            if (has_ceiling(heights.y)) {
                cover *= clamp(heights.y - place.y + 1.0, 0.0, 1.0);
            } else {
                cover = 0.0;
            }
            let up = clamp((place.y - heights.w) / max(heights.y - NEAR_CEILING - heights.w, 1e-3), 0.0, 1.0);
            let sun = smoothstep(-0.6, 0.6, sun_limit(place_of(texel)) - place.y);
            light = vec2f(mix(shares.x, mix(shares.z, shares.y, up), cover), mix(1.0, sun, cover));
        }
        let share = mix(vec2f(1.0) - f, f, vec2f(step));
        sum += light * (share.x * share.y);
    }
    answers[id.x] = vec4f(sum, 1.0, 0.0);
}
