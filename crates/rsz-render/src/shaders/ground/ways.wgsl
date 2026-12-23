// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): `stamp_tracks` of rendering/common/skyocclusion.cpp
// Tracks and roads seen from above: the height each keeps the snow under. The lowest wins, which is
// the largest depth; a depth of 0 is no way.

struct WayRules {
    // side of the map in metres; height of the depth 0 over the base of the map, metres down to the depth 1; metres of a texel
    space: vec4f,
}

@group(0) @binding(0) var<uniform> rules: WayRules;

// the trains and the ploughs clear a track to 3 cm under the heads of the rails, from 1.3 m beside its middle the snow rises as they
// leave it; a road keeps a packed layer of 3 cm over its whole width
const RAILS_UNDER = 0.03;
const RAILS_RISE = 0.6;
const ROAD_OVER = 0.03;
const ROAD_RISE = 0.8;
const REACH = 1.6;

struct Stretch {
    // from the corner and the base of the map; w: half of the width which is kept level
    @location(0) from_half: vec4f,
    // w: 1 rails, 2 a road
    @location(1) to_kind: vec4f,
    // depth of the snow which came since the way was cleared; below 0: not known
    @location(2) snow: f32,
}

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) place: vec2f,
    @location(1) @interpolate(flat) from_half: vec4f,
    @location(2) @interpolate(flat) to_kind: vec4f,
    @location(3) @interpolate(flat) snow: f32,
}

@vertex
fn vs_way(@builtin(vertex_index) index: u32, way: Stretch) -> Corner {
    let run = way.to_kind.xz - way.from_half.xz;
    let long = length(run);
    let along = select(vec2f(1.0, 0.0), run / max(long, 1e-6), long > 1e-4);
    let across = vec2f(-along.y, along.x);
    let wide = way.from_half.w + REACH + rules.space.w;
    let side = f32(index & 1u) * 2.0 - 1.0;
    let end = f32(index >> 1u);
    let place = mix(way.from_half.xz, way.to_kind.xz, end) + along * ((end * 2.0 - 1.0) * wide) + across * (side * wide);
    let share = place / rules.space.x;
    return Corner(vec4f(share.x * 2.0 - 1.0, 1.0 - share.y * 2.0, 0.0, 1.0), place, way.from_half, way.to_kind, way.snow);
}

struct Kept {
    @builtin(frag_depth) depth: f32,
    @location(0) snow_kind: vec2f,
}

@fragment
fn fs_way(in: Corner) -> Kept {
    let run = in.to_kind.xz - in.from_half.xz;
    let part = clamp(dot(in.place - in.from_half.xz, run) / max(dot(run, run), 1e-8), 0.0, 1.0);
    let beside = length(in.place - mix(in.from_half.xz, in.to_kind.xz, part));
    let half = in.from_half.w;
    if (beside > half + REACH) {
        discard;
    }
    let top = mix(in.from_half.y, in.to_kind.y, part);
    let road = in.to_kind.w > 1.5;
    let height = top + select(-RAILS_UNDER, ROAD_OVER, road)
        + max(beside - half, 0.0) * select(RAILS_RISE, ROAD_RISE, road);
    let snow = select(-1.0, in.snow, beside <= half);
    return Kept(clamp((rules.space.y - height) / rules.space.z, 0.00001, 1.0), vec2f(snow, in.to_kind.w));
}
