// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): local_light_shadow() and cab_probe_*() of shaders/vk14/light_common.glsl,
// shaders/vk14/sky_occlusion.glsl
// Shadows of all lamps, dark places, and light which goes from wall to wall in a cab.

const LAMP_PLACES = 16u;

struct LampPlace {
    // from the camera; the first of its six maps
    place_layer: vec4f,
    // to the axes of the maps, by rows; half of the width of a map 1 m away
    x_wide: vec4f,
    // the depth of the maps is y_depth.w - z_depth.w / distance
    y_depth: vec4f,
    z_depth: vec4f,
    // metres of a texel 1 m away, the least distance, how much of the shadows is there, the range
    texel_near: vec4f,
}

struct LampsData {
    places: array<LampPlace, LAMP_PLACES>,
    // a byte for each lamp: 1 + its place, 0 for none
    numbers: array<vec4u, 256>,
    // softness of the shadows in texels, lookups; 0 0: hard
    softness: vec4f,
    // the maps of what is over the ground: place of the camera in them, 1 / their size in metres, their size in texels
    dark_origin: vec4f,
    // height of the camera over the height the maps count from, distance at which they begin to fade, 1 / the way they fade in, 1: they are there
    dark_height: vec4f,
    // to the frame of the cab, whose origin is the middle of the cab, by rows
    cab_rows: array<vec4f, 3>,
    // half of its box; share of the light which goes from wall to wall, 0: there is none
    cab_half: vec4f,
    // levels of the picture of the cab, 1: it is mirrored, how many lamps it has
    cab_more: vec4f,
    // their numbers
    cab_lamps: array<vec4u, 4>,
    // the light the walls give, by direction, in the frame of the cab
    cab_light: array<vec4f, 9>,
}

@group(1) @binding(4) var<uniform> lamps_data: LampsData;

fn lamp_number(lamp: u32) -> u32 {
    if (lamp >= 4096u) {
        return 0u;
    }
    return (lamps_data.numbers[lamp >> 4u][(lamp >> 2u) & 3u] >> ((lamp & 3u) * 8u)) & 255u;
}

// whether light gets to a place from the lamp, both in the axes of its maps
fn lamp_tap(number: u32, to: vec3f, bias: f32) -> f32 {
    let far = abs(to);
    // the side of the cube, in the order +x -x +y -y +z -z
    var side = 0u;
    var along = to.x;
    var across = to.yz;
    if (far.y > far.x && far.y >= far.z) {
        side = 2u;
        along = to.y;
        across = to.zx;
    } else if (far.z > far.x) {
        side = 4u;
        along = to.z;
        across = to.xy;
    }
    if (along < 0.0) {
        side += 1u;
    }
    let distance = max(abs(along), 1e-4);
    let spot = across / (distance * lamps_data.places[number].x_wide.w);
    let near = lamps_data.places[number].texel_near.y;
    let depth = lamps_data.places[number].y_depth.w - lamps_data.places[number].z_depth.w / max(distance - bias, near);
    let layer = i32(lamps_data.places[number].place_layer.w) + i32(side);
    return textureSampleCompareLevel(lamp_shadow_maps, shadow_sampler, spot * vec2f(0.5, -0.5) + 0.5, layer, depth);
}

const LAMP_DISC = array<vec2f, 8>(vec2f(-0.326, -0.406), vec2f(0.962, -0.195), vec2f(-0.203, 0.621), vec2f(0.473, -0.480),
                                  vec2f(-0.696, 0.457), vec2f(0.519, 0.767), vec2f(-0.840, -0.074), vec2f(0.185, -0.893));

// share of the light of a lamp (its number in `lamps`) which gets to a place
fn lamp_shade(lamp: u32, place: vec3f, normal: vec3f) -> f32 {
    let found = lamp_number(lamp);
    if (found == 0u || found > LAMP_PLACES) {
        return 1.0;
    }
    let number = found - 1u;
    let away_from = place - lamps_data.places[number].place_layer.xyz;
    let x = lamps_data.places[number].x_wide.xyz;
    let y = lamps_data.places[number].y_depth.xyz;
    let z = lamps_data.places[number].z_depth.xyz;
    var to = vec3f(dot(x, away_from), dot(y, away_from), dot(z, away_from));
    let own = vec3f(dot(x, normal), dot(y, normal), dot(z, normal));
    let more = lamps_data.places[number].texel_near;
    let far = length(to);
    if (far >= more.w) {
        return 1.0;
    }
    // a texel is so large here. The place is moved off the surface by about that, so that a surface seen at an angle doesn't shade itself, and
    // the depth is taken a little nearer to the lamp
    let texel = more.x * far;
    let facing = clamp(-dot(own, to) / max(far, 1e-4), 0.0, 1.0);
    to += own * (texel * (0.5 + 1.5 * (1.0 - facing)));
    let bias = texel * 1.5;
    var passes = 0.0;
    let count = u32(lamps_data.softness.y);
    if (count == 0u) {
        passes = lamp_tap(number, to, bias);
    } else {
        // a disc in the plane of the surface, whose places have distances of their own. It is turned from pixel to pixel
        let turn = 6.2831853 * sieve(fract(place.xz * 7.13 + place.y * 3.7) * 1024.0);
        let turned = vec2f(cos(turn), sin(turn));
        let side = normalize(cross(own, select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), abs(own.y) < 0.9)));
        let up = cross(own, side);
        let spread = texel * lamps_data.softness.x;
        for (var index = 0u; index < count; index++) {
            let at = LAMP_DISC[index & 7u];
            let offset = vec2f(at.x * turned.x - at.y * turned.y, at.x * turned.y + at.y * turned.x) * spread;
            passes += lamp_tap(number, to + side * offset.x + up * offset.y, bias);
        }
        passes /= f32(count);
    }
    return mix(1.0, passes, more.z * (1.0 - smoothstep(0.85 * more.w, more.w, far)));
}

// ---- dark places

// a place this far under the top of what stands over it is under it, wholly so this much farther; the share of the sky near a ceiling is
// that so far below it; half of the height the edge of the sun is soft over
const DARK_START = 0.75;
const DARK_SPAN = 1.0;
const DARK_BELOW_CEILING = 2.5;
const DARK_SUN_SOFTNESS = 0.6;
const DARK_NO_CEILING = 5000.0;

// share of the light of the sky and of the sun which gets into a tunnel or a hall
fn darkness(place: vec3f, normal: vec3f) -> vec2f {
    if (lamps_data.dark_height.w <= 0.0) {
        return vec2f(1.0);
    }
    let away = max(abs(place.x), abs(place.z));
    let fade = clamp((away - lamps_data.dark_height.y) * lamps_data.dark_height.z, 0.0, 1.0);
    if (fade >= 1.0) {
        return vec2f(1.0);
    }
    let size = lamps_data.dark_origin.w;
    // a wall looks at the ground before it, not at the roof over it
    let point = place + normal * (0.75 / (lamps_data.dark_origin.z * size));
    let spot = (point.xz + lamps_data.dark_origin.xy) * lamps_data.dark_origin.z * size - 0.5;
    let base = floor(spot);
    let f = spot - base;
    // the texels in the order of a gather
    let weights = vec4f((1.0 - f.x) * f.y, f.x * f.y, f.x * (1.0 - f.y), (1.0 - f.x) * (1.0 - f.y));
    let uv = (base + 1.0) / size;
    let tops = textureGather(0, dark_maps, round_sampler, uv, 0);
    let height = vec4f(point.y + lamps_data.dark_height.x);
    let open = textureGather(0, dark_maps, round_sampler, uv, 1);
    let depth = clamp((tops - height - DARK_START) / DARK_SPAN, vec4f(0.0), vec4f(1.0));
    if (all(depth <= vec4f(0.0))) {
        return vec2f(mix(dot(open, weights), 1.0, fade), 1.0);
    }
    let ceilings = textureGather(1, dark_maps, round_sampler, uv, 0);
    let sunny = textureGather(2, dark_maps, round_sampler, uv, 0);
    let deeps = textureGather(3, dark_maps, round_sampler, uv, 0);
    let skynear = textureGather(1, dark_maps, round_sampler, uv, 1);
    let skydeep = textureGather(2, dark_maps, round_sampler, uv, 1);
    // under something only where a ceiling is over the place; without one it is taken as at the top, in the open
    let cover = depth * step(ceilings, vec4f(DARK_NO_CEILING)) * clamp(ceilings - height + 1.0, vec4f(0.0), vec4f(1.0));
    let up = clamp((height - deeps) / max(ceilings - DARK_BELOW_CEILING - deeps, vec4f(1e-3)), vec4f(0.0), vec4f(1.0));
    let sky = mix(open, mix(skydeep, skynear, up), cover);
    let below = smoothstep(vec4f(-DARK_SUN_SOFTNESS), vec4f(DARK_SUN_SOFTNESS), sunny - height);
    let sun = mix(vec4f(1.0), below, cover);
    // A texel which is solid at this height, such as the wall of the hall, tells nothing of a place beside it, as long as another one does. The
    // original takes it for open, which leaves bright dots at the foot of each wall
    var shares = weights * (1.0 - (depth - cover));
    let sum = dot(shares, vec4f(1.0));
    shares = select(weights, shares / max(sum, 1e-4), sum > 0.02);
    return mix(vec2f(dot(sky, shares), dot(sun, shares)), vec2f(1.0), fade);
}

// ---- the light in a cab

fn cab_place(place: vec3f) -> vec3f {
    let q = vec4f(place, 1.0);
    return vec3f(dot(lamps_data.cab_rows[0], q), dot(lamps_data.cab_rows[1], q), dot(lamps_data.cab_rows[2], q));
}

fn cab_way(way: vec3f) -> vec3f {
    return vec3f(dot(lamps_data.cab_rows[0].xyz, way), dot(lamps_data.cab_rows[1].xyz, way),
                 dot(lamps_data.cab_rows[2].xyz, way));
}

fn in_cab(at: vec3f) -> f32 {
    if (lamps_data.cab_half.w <= 0.0) {
        return 0.0;
    }
    let out = max(abs(at) - lamps_data.cab_half.xyz, vec3f(0.0));
    return 1.0 - smoothstep(0.1, 0.4, max(out.x, max(out.y, out.z)));
}

// the light from all sides on a surface in a cab; `ambient` is that without the effect
fn cab_ambient(s: Surface, ambient: vec3f) -> vec3f {
    let share = in_cab(cab_place(s.place));
    if (share <= 0.0) {
        return ambient;
    }
    let n = cab_way(s.normal);
    let light = lamps_data.cab_light[0].rgb * 0.282095 + lamps_data.cab_light[1].rgb * (0.488603 * n.y)
        + lamps_data.cab_light[2].rgb * (0.488603 * n.z) + lamps_data.cab_light[3].rgb * (0.488603 * n.x)
        + lamps_data.cab_light[4].rgb * (1.092548 * n.x * n.y) + lamps_data.cab_light[5].rgb * (1.092548 * n.y * n.z)
        + lamps_data.cab_light[6].rgb * (0.315392 * (3.0 * n.z * n.z - 1.0))
        + lamps_data.cab_light[7].rgb * (1.092548 * n.x * n.z)
        + lamps_data.cab_light[8].rgb * (0.546274 * (n.x * n.x - n.y * n.y));
    return ambient + max(light, vec3f(0.0)) * (lamps_data.cab_half.w * share);
}

// rgb: what a surface in a cab mirrors, a: how sure it is
fn cab_reflection(s: Surface, direction: vec3f, roughness: f32) -> vec4f {
    let at = cab_place(s.place);
    let share = in_cab(at) * lamps_data.cab_more.y;
    if (share <= 0.0) {
        return vec4f(0.0);
    }
    // the box stands for the walls: the ray is followed to it, and what is there is seen from its middle
    let way = cab_way(direction);
    let half = lamps_data.cab_half.xyz;
    let inner = clamp(at, -half, half);
    let steps = (step(vec3f(0.0), way) * 2.0 - 1.0) / max(abs(way), vec3f(1e-5));
    let ends = max((half - inner) * steps, (-half - inner) * steps);
    let hit = inner + way * max(min(ends.x, min(ends.y, ends.z)), 0.0);
    let seen = textureSampleLevel(cab_map, edge_sampler, hit, roughness * lamps_data.cab_more.x);
    return vec4f(seen.rgb / max(seen.a, 1e-3), seen.a * share);
}
