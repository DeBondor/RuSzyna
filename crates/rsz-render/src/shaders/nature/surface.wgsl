// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/tree_sway.glsl, shaders/vk14/trackblend.glsl,
// world/trees/treeexport.cpp (how far a corner goes, by its height in place of numbers kept in the corners)
// Trees which sway, and tracks whose texture passes into that of their neighbours.

// a track passes into its neighbour at an end
struct TrackEnd {
    // how far a place is into the track from the end, in lengths of the passing: dot(place, xyz) + w
    into: vec4f,
    // the layer of the neighbour's texture, below 0 where nothing passes; 1 when the neighbour doesn't pass into this track
    // too, so that this one goes all the way into it; 1 when it is described by roughness and occlusion, and the factor of its roughness
    neighbour: vec4f,
}

struct NatureData {
    // direction along x and z, strength of the lean, strength of the flutter; now and in the last picture
    wind: vec4f,
    last_wind: vec4f,
    // how far the gusts were carried: now, in the last picture
    carried: vec4f,
    // turns of the swing, of its hurrying, of the flutter, of the branches
    turns: vec4f,
    last_turns: vec4f,
    // for the number of each passing its place in the list and 1, 8 bits each; 0: it is not there
    places: array<vec4u, 256>,
    passings: array<array<TrackEnd, 3>, 64>,
}

@group(1) @binding(2) var<uniform> nature: NatureData;

const SWAYS = 32768u;
const PASSES = 65536u;

// how far a corner of a tree goes. `root`: place of the tree in the world, `up`: height over it, `phase`: of the corner's flutter
fn sway_shift(root: vec2f, up: f32, phase: f32, wind: vec4f, carried: vec2f, turns: vec4f) -> vec3f {
    // the waves repeat every 64 m, so the place in the box of the camera is enough, and go smoothly from place to place
    let turn = 6.2831853 / 64.0;
    let apart = dot(root, vec2f(17.0, 23.0) * turn) + 1.7 * sin(dot(root, vec2f(-29.0, 13.0) * turn));
    let pace = dot(root, vec2f(11.0, -31.0) * turn);
    // a lull bends the crown a third as far as a gust
    let gust = 0.3 + 0.7 * gust_at(root, carried);
    let swing = sin(turns.x + apart + 0.9 * sin(turns.y + pace));
    let along = vec3f(wind.x, 0.0, wind.y);
    let across = vec3f(wind.y, 0.0, -wind.x);
    let height = clamp(up, 0.0, material.effect_c);
    // the crown leans with the wind, the more the higher it is, and swings about the lean
    var shift = along * (material.effect_a * height * height * wind.z * gust * (0.6 + 0.4 * swing));
    // the leaves and twigs flutter fast, across the wind and up and down, each in its own phase; none at the root
    let loose = material.effect_b * smoothstep(0.1, 0.5, height / max(material.effect_c, 0.1));
    let flutter = loose * wind.w * gust * sin(turns.z + phase + apart);
    shift += (across * 0.6 + vec3f(0.0, 0.8, 0.0)) * flutter;
    // and the branches swing on their own, slower than the leaves
    shift += (along * 0.7 + across * 0.4 + vec3f(0.0, 0.25, 0.0)) * (loose * wind.z * gust * sin(turns.w + phase * 0.31 + apart));
    return shift;
}

// how the corners of the generated trees go in the wind: `Swaying` in trees.rs
@group(0) @binding(15) var<storage, read> tree_corners: array<vec2u>;

// how far a corner of a generated tree goes, which was told that when the tree was made: `rsz_trees::sway_shift`
fn grown_shift(root: vec2f, own: vec2u, wind: vec4f, carried: vec2f, turns: vec4f) -> vec3f {
    let turn = 6.2831853 / 64.0;
    let apart = dot(root, vec2f(17.0, 23.0) * turn) + 1.7 * sin(dot(root, vec2f(-29.0, 13.0) * turn));
    let pace = dot(root, vec2f(11.0, -31.0) * turn);
    let gust = 0.3 + 0.7 * gust_at(root, carried);
    let swing = sin(turns.x + apart + 0.9 * sin(turns.y + pace));
    let along = vec3f(wind.x, 0.0, wind.y);
    let across = vec3f(wind.y, 0.0, -wind.x);
    // metres along a wind of 10 m/s, and metres of the flutter
    let far = unpack2x16float(own.x);
    var shift = along * (far.x * wind.z * gust * (0.6 + 0.4 * swing));
    let phase = f32(own.y & 1023u) / 1024.0;
    shift += (across * 0.6 + vec3f(0.0, 0.8, 0.0)) * (far.y * wind.w * gust * sin(turns.z + 18.849556 * phase + apart));
    let branch = f32((own.y >> 10u) & 1023u) / 1024.0;
    let metres = f32(own.y >> 20u) * 0.01;
    shift += (along * 0.7 + across * 0.4 + vec3f(0.0, 0.25, 0.0))
        * (metres * wind.z * gust * sin(turns.w + 6.2831853 * branch + apart));
    return shift;
}

// back from the world to the frame of a model, for a way and not for a place
fn turn_back(rows: array<vec4f, 3>, way: vec3f) -> vec3f {
    let a = cross(rows[1].xyz, rows[2].xyz);
    let b = cross(rows[2].xyz, rows[0].xyz);
    let c = cross(rows[0].xyz, rows[1].xyz);
    let size = dot(rows[0].xyz, a);
    if (abs(size) < 1e-12) {
        return vec3f(0.0);
    }
    return (a * way.x + b * way.y + c * way.z) / size;
}

// a corner of a model moved by the wind, now and in the last picture, before it goes from the model to the world. The shadows and
// the early depth ask for it too
fn sway(at: Moved, corner: Corner, instance: Instance) -> Moved {
    if ((features_of() & SWAYS) == 0u || nature.wind.z + nature.wind.w + nature.last_wind.z + nature.last_wind.w <= 0.0) {
        return at;
    }
    let root = vec2f(instance.now[0].w, instance.now[2].w) + frame.anchor.xz;
    var out = at;
    if (material.effect_c < 0.0) {
        // the number of a corner counts from the first one of its page, which is taken off the place already, in 30 bits
        let number = ((instance.flags >> 2u) + corner.number) & 0x3fffffffu;
        if (material.effect_a > 0.0 && number < arrayLength(&tree_corners)) {
            let own = tree_corners[number];
            out.position += turn_back(instance.now, grown_shift(root, own, nature.wind, nature.carried.xy, nature.turns));
            out.last += turn_back(instance.now, grown_shift(root, own, nature.last_wind, nature.carried.zw, nature.last_turns));
        }
        return out;
    }
    let from_root = turn(instance.now, at.position);
    // corners which lie together move together: no picture is torn
    let phase = dot(from_root, vec3f(2.3, 1.7, 2.9));
    out.position += turn_back(instance.now, sway_shift(root, from_root.y, phase, nature.wind, nature.carried.xy, nature.turns));
    out.last += turn_back(instance.now,
                          sway_shift(root, from_root.y, phase, nature.last_wind, nature.carried.zw, nature.last_turns));
    return out;
}

// the ballast or the rails of a track with those of the tracks joined to it, near its ends
fn track_blend(given: Surface, spot: Spot) -> Surface {
    if ((features_of() & PASSES) == 0u) {
        return given;
    }
    let number = min(u32(max(material.effect_a, 0.0)), 4095u);
    let found = (nature.places[number >> 4u][(number >> 2u) & 3u] >> ((number & 3u) * 8u)) & 255u;
    if (found == 0u || found > 64u) {
        return given;
    }
    var weights = vec3f(0.0);
    for (var end = 0u; end < 3u; end++) {
        let passing = nature.passings[found - 1u][end];
        if (passing.neighbour.x >= 0.0) {
            let into = dot(given.place, passing.into.xyz) + passing.into.w;
            weights[end] = clamp(1.0 - into, 0.0, 1.0) * mix(0.5, 1.0, passing.neighbour.y);
        }
    }
    let total = weights.x + weights.y + weights.z;
    if (total <= 0.001) {
        return given;
    }
    weights /= max(total, 1.0);
    let own = 1.0 - min(total, 1.0);
    var s = given;
    var albedo = given.albedo * own;
    var normal = given.normal * own;
    // roughness, occlusion, metal
    var rough = vec3f(given.roughness, given.occlusion, given.metal);
    for (var end = 0u; end < 3u; end++) {
        if (weights[end] <= 0.0) {
            continue;
        }
        let neighbour = nature.passings[found - 1u][end].neighbour;
        let layer = i32(neighbour.x);
        // colours are kept as their roots, for the dark ones to have enough steps
        let colour = textureSampleGrad(track_maps, round_sampler, spot.uv, layer, spot.uv_dx, spot.uv_dy).rgb;
        let relief = textureSampleGrad(track_maps, round_sampler, spot.uv, layer + 1, spot.uv_dx, spot.uv_dy);
        let bumps = relief.rg * 2.0 - 1.0;
        let up = sqrt(max(1.0 - dot(bumps, bumps), 0.0));
        albedo += colour * colour * weights[end];
        normal += (spot.tangent * bumps.x + spot.across * bumps.y + given.flat_normal * up) * weights[end];
        if (given.physical && neighbour.z > 0.5) {
            // ballast and roads have no metal
            let theirs = vec3f(clamp(relief.b * neighbour.w, 0.0, 1.0), relief.a, 0.0);
            rough += (theirs - vec3f(given.roughness, given.occlusion, given.metal)) * weights[end];
        }
    }
    s.roughness = rough.x;
    s.occlusion = rough.y;
    s.metal = rough.z;
    s.albedo = albedo;
    s.normal = normalize(normal + given.flat_normal * 1e-4);
    return s;
}
