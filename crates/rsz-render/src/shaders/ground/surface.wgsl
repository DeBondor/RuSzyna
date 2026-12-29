// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/snow.glsl, and `apply_wet` of
// shaders/vk14/light_common.glsl. The marks, the puddles, the rings of the rain and the drying are our own.
// Snow, water and ice by a map of the ground around the camera (ground/drifts.wgsl makes it).

struct GroundData {
    // what makes of a place from the camera one in the map: metres from its corner along x and z, metres over its base; w: 1 when
    // there is a map
    origin: vec4f,
    // texels along the map, metres of a texel, metres from the camera the map is used to, metres it fades over before
    map: vec4f,
    // depth of the snow on open level ground in metres, share which is loose, how wet it is; m of the pattern of thin snow
    snow: vec4f,
    // where the wind which made the drifts blew to, how far they are made
    drift: vec4f,
    // the wind now along x and z, the snow it carries, the snow stuck to walls
    wind: vec4f,
    // where the wind which stuck it there blew to
    plaster: vec4f,
    // the film of water, the standing water, the ice, the rain as it draws rings
    water: vec4f,
    // what makes of a place from the camera one in the box of the marks, which repeats; its side; how far from the camera there are
    // marks. All in metres
    marks: vec4f,
    // metres of a texel of the marks, steps of the search for their bottom
    marks_more: vec4f,
    // ice on lakes, height of the waves, foam at the bank, 1 when the bottom is seen bent
    lakes: vec4f,
    flags: vec4u,
}

const GROUND_COVER = 1u;
const GROUND_LAKES = 2u;
const GROUND_GLINTS = 4u;

// heights in the cells beyond these are none
const NO_GROUND = -5000.0;
const NO_CEILING = 5000.0;
// a cell is that of a track or a road, which are kept clear
const WAY_RAILS = 1.0;
const WAY_ROAD = 2.0;

@group(1) @binding(3) var<uniform> ground: GroundData;

// What the functions of lake.wgsl leave for `ground_cover`: share of a leaf covered with snow, and of a water covered with ice which
// holds snow. So the snow is laid in one place only: a second one took the compiler of DirectX 12 twice as long
var<private> snow_on_leaf: f32;
var<private> ice_for_snow: f32;

// ---- noise. The place of the camera is known within a box of 1024 m, so all of it repeats within that

fn ground_noise(p: vec2f, side: f32, spot: Spot) -> vec3f {
    return textureSampleGrad(noise_map, noise_sampler, p / side, spot.place_dx.xz / side, spot.place_dy.xz / side).rgb;
}

fn ground_hash(cell: vec3i) -> vec3f {
    // pcg3d of Jarzynski and Olano, "Hash Functions for GPU Rendering", 2020, from the description
    var v = vec3u(cell) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v = v ^ (v >> vec3u(16u));
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return vec3f(v >> vec3u(8u)) / 16777216.0;
}

// ---- marks of wheels, feet and ploughs

// x: no snow lies higher than this over the ground, y: what was pushed there
fn snow_marks(place: vec2f) -> vec2f {
    if (ground.marks.w <= 0.0) {
        return vec2f(100.0, 0.0);
    }
    let away = max(abs(place.x), abs(place.y));
    if (away >= ground.marks.w) {
        return vec2f(100.0, 0.0);
    }
    let kept = textureSampleLevel(ground_maps, round_sampler, (place + ground.marks.xy) / ground.marks.z, 0, 0.0).rg;
    // they end softly
    let end = smoothstep(ground.marks.w * 0.85, ground.marks.w, away);
    return vec2f(kept.x + end * 4.0, max(-kept.y, 0.0) * (1.0 - end));
}

// marks are as deep in a drift as in the open: who walks over it does not sink to the ground
fn marked_depth(depth: f32, marks: vec2f) -> f32 {
    let sunk = min(depth, ground.snow.x * 1.1) - marks.x;
    return select(depth + marks.y, depth - sunk, sunk > -marks.y);
}

// ---- what lies where

struct Ground {
    // share covered with snow
    cover: f32,
    depth: f32,
    // blown off -1, blown in 1
    exposure: f32,
    // share of tracks and roads
    tracked: f32,
    // share under something which keeps rain and snow away
    roofed: f32,
    // height over the ground around, slope
    relief: f32,
    slope: f32,
    rails: f32,
    road: f32,
}

// how much a depth of snow covers a surface by the upward part of its normal: the deeper, the steeper the slopes it lies on; thin
// snow lies in patches, between which the ground shows
fn snow_lying(depth: f32, up: f32, spots: f32) -> f32 {
    let deep = clamp(depth / 0.12, 0.0, 1.0);
    let slope = smoothstep(mix(0.80, 0.30, deep), mix(0.92, 0.55, deep), up);
    return slope * smoothstep(spots * 0.035, spots * 0.035 + 0.015, depth);
}

// the snow stuck to a face turned to the wind, in streaks
fn snow_stuck(normal: vec3f, stable: vec3f, spot: Spot) -> f32 {
    let stuck = ground.wind.w;
    if (stuck <= 0.01) {
        return 0.0;
    }
    let to_wind = -ground.plaster.xy;
    let facing = smoothstep(0.15, 0.65, dot(normal.xz, to_wind)) * (1.0 - smoothstep(0.6, 0.95, abs(normal.y)));
    if (facing <= 0.0) {
        return 0.0;
    }
    // along the wall and up it; upright streaks. The steps to the next pixels are those of the place
    let across = vec2f(-to_wind.y, to_wind.x);
    let uv = vec2f(dot(stable.xz, across) / 5.0, stable.y / 20.0);
    let dx = vec2f(dot(spot.place_dx.xz, across) / 5.0, spot.place_dx.y / 20.0);
    let dy = vec2f(dot(spot.place_dy.xz, across) / 5.0, spot.place_dy.y / 20.0);
    let streaks = smoothstep(0.3, 0.7, textureSampleGrad(noise_map, noise_sampler, uv, dx, dy).b);
    return clamp(stuck * 1.4, 0.0, 1.0) * facing * mix(0.5, 1.0, streaks);
}

fn ground_at(place: vec3f, normal: vec3f, spots: f32) -> Ground {
    // what a surface high over the snow holds, a roof of a vehicle, the top of a thin wall: what fell on it
    let open = snow_lying(min(ground.snow.x, 0.15), normal.y, spots);
    var found = Ground(open, ground.snow.x, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let marks = snow_marks(place.xz);
    if (ground.origin.w < 0.5) {
        return found;
    }
    let away = max(abs(place.x), abs(place.z));
    let fade = clamp((away - ground.map.z + ground.map.w) / max(ground.map.w, 1e-3), 0.0, 1.0);
    if (fade >= 1.0) {
        return found;
    }
    // a wall asks the ground before it, not the roof over it
    let upright = 1.0 - smoothstep(0.3, 0.7, abs(normal.y));
    let at = (place.xz + normal.xz * (0.75 * ground.map.y * upright) + ground.origin.xz) / ground.map.y - 0.5;
    let base = floor(at);
    let part = at - base;
    let last = i32(ground.map.x) - 1;
    let height = place.y + ground.origin.y;
    var sum = Ground(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (var index = 0; index < 4; index++) {
        let corner = vec2i(index & 1, index >> 1u);
        let texel = clamp(vec2i(base) + corner, vec2i(0), vec2i(last));
        let share = mix(1.0 - part, part, vec2f(corner));
        let w = share.x * share.y;
        // surface of the snow, its depth, ceiling, exposure; height a way keeps it under, relief, slope, kind of way
        let snow = textureLoad(ground_cells, texel, 0, 0);
        let shape = textureLoad(ground_cells, texel, 1, 0);
        if (snow.x < NO_GROUND) {
            sum.cover += open * w;
            sum.depth += ground.snow.x * w;
            continue;
        }
        let soil = snow.x - snow.y;
        let depth = marked_depth(snow.y, marks);
        let surface = soil + depth;
        let way = shape.x < NO_CEILING;
        // under a roof, a bridge, in a tunnel; also under a roof which has no lower side
        let roofed = (snow.z < NO_CEILING && height < max(snow.z - 0.1, soil - 0.05)) || height < soil - 2.5;
        // the heads of the rails, which the wheels keep clean
        let head = way && shape.w == WAY_RAILS && height > shape.x + 0.01 && height < shape.x + 0.06;
        var cover = 0.0;
        if (!roofed && !head && height > soil - 0.5) {
            // in the snow all is covered, the foot of a pole or the rails of a buried track, with an edge of some centimetres
            var inside = 0.0;
            if (depth > 0.005) {
                inside = 1.0 - smoothstep(surface - 0.05, surface + 0.005, height);
                // what faces up is covered as far as the snow on it goes: the map knows the height of a slope only roughly
                inside *= (1.0 - smoothstep(0.5, 0.9, normal.y)) * smoothstep(-0.6, -0.3, normal.y);
            }
            let on = snow_lying(depth, normal.y, spots);
            cover = max(inside, mix(on, open, smoothstep(0.3, 1.0, height - surface)));
        }
        sum.cover += cover * w;
        sum.depth += depth * w;
        sum.exposure += snow.w * w;
        sum.roofed += select(0.0, w, roofed);
        sum.relief += shape.y * w;
        sum.slope += shape.z * w;
        // the size of the kind says on what it lies also where the snow buried the way
        if (way) {
            sum.tracked += w;
        }
        if (shape.w == WAY_RAILS) {
            sum.rails += w;
        } else if (shape.w == WAY_ROAD) {
            sum.road += w;
        }
    }
    found.cover = mix(sum.cover, found.cover, fade);
    found.depth = mix(sum.depth, found.depth, fade);
    found.exposure = sum.exposure * (1.0 - fade);
    found.tracked = sum.tracked * (1.0 - fade);
    found.roofed = sum.roofed * (1.0 - fade);
    found.relief = sum.relief * (1.0 - fade);
    found.slope = sum.slope * (1.0 - fade);
    found.rails = sum.rails * (1.0 - fade);
    found.road = sum.road * (1.0 - fade);
    return found;
}

// ---- how snow looks

// a matt surface as one which may shine but does not yet, so that what lies on it begins without an edge
fn shining(given: Surface) -> Surface {
    var s = given;
    if (s.matte_surface) {
        s.matte_surface = false;
        s.varnish = false;
        s.roughness = 1.0;
        s.specularity = 0.0;
        s.reflectivity = 0.0;
        s.highlight = 0.0;
        s.metal = 0.0;
    }
    return s;
}

// `cover`: how much of the surface it takes. `pixel`: size of a pixel there, metres
fn snow_look(given: Surface, cover: f32, exposure: f32, tracked: f32, pixel: f32, stable: vec3f, spot: Spot) -> Surface {
    var s = shining(given);
    let fresh = ground.snow.y;
    let wet = ground.snow.z;
    // white when new and dry, greyer when old and wet, and soiled by trains and cars
    var white = mix(vec3f(0.80, 0.82, 0.86), vec3f(0.70, 0.72, 0.75), (1.0 - fresh) * 0.6);
    white = mix(white, vec3f(0.52, 0.55, 0.58), wet * 0.7);
    white = mix(white, vec3f(0.42, 0.40, 0.37), tracked * 0.55);
    // the crust the wind packs is greyer and smoother than the soft snow in the lee
    let crust = clamp(-exposure, 0.0, 1.0);
    white *= mix(1.0, 0.94, crust);
    let wide = ground_noise(stable.xz, 32.0, spot);
    white *= 0.95 + 0.1 * wide.g;

    // snow blown along the ground: brighter streaks running with the wind
    let speed = length(ground.wind.xy);
    if (ground.wind.z > 0.02 && speed > 0.1) {
        let along = ground.wind.xy / speed;
        let across = vec2f(-along.y, along.x);
        let scale = vec2f(1.0 / 90.0, 1.0 / 12.0);
        let run = fract(frame.time.x * speed * 0.6 * scale.x);
        let uv = vec2f(dot(stable.xz, along) * scale.x - run, dot(stable.xz, across) * scale.y);
        let dx = vec2f(dot(spot.place_dx.xz, along), dot(spot.place_dx.xz, across)) * scale;
        let dy = vec2f(dot(spot.place_dy.xz, along), dot(spot.place_dy.xz, across)) * scale;
        let streak = textureSampleGrad(noise_map, noise_sampler, uv, dx, dy).b;
        white = mix(white, vec3f(0.92, 0.94, 0.97), smoothstep(0.5, 0.8, streak) * ground.wind.z * 0.6);
    }

    // ripples across the wind, some centimetres high, seen from near
    var rippled = vec3f(0.0, 1.0, 0.0);
    let near = 1.0 - smoothstep(0.01, 0.06, pixel);
    if (near > 0.0 && ground.drift.z > 0.05) {
        let along = ground.drift.xy;
        let phase = dot(stable.xz, along) * 50.0 + wide.b * 9.0;
        let slope = cos(phase) * 0.12 * smoothstep(0.25, 0.6, wide.g) * ground.drift.z * (0.4 + 0.6 * crust) * near;
        rippled = normalize(vec3f(along.x * slope, 1.0, along.y * slope));
    }
    // snow smooths what is under it, the more of it there is
    let smoothed = normalize(mix(s.normal, rippled, 0.6 * cover));
    s.normal = normalize(mix(s.normal, smoothed, cover));
    s.albedo = mix(s.albedo, white, cover);

    // rough and dull but for the glints of the crystals; wet snow shines
    var glint = 0.0;
    if (pixel < 0.02 && (ground.flags.x & GROUND_GLINTS) != 0u) {
        // a crystal of a centimetre or less in each cell, tilted its own way. Only the few which send the sun to the eye are seen
        let chance = ground_hash(vec3i(floor(stable * 128.0)));
        let crystal = normalize(s.normal + (chance - 0.5) * vec3f(2.0, 0.3, 2.0));
        let between = normalize(frame.key_direction.xyz - normalize(s.place));
        glint = smoothstep(0.985, 0.995, dot(crystal, between)) * (1.0 - smoothstep(0.004, 0.02, pixel)) * (1.0 - wet);
        s.normal = normalize(mix(s.normal, crystal, glint * cover));
    }
    s.roughness = mix(s.roughness, mix(mix(0.62, 0.30, max(wet, crust * 0.4)), 0.08, glint), cover);
    s.specularity = mix(s.specularity, mix(0.25, 0.45, max(wet, glint)), cover);
    s.reflectivity = mix(s.reflectivity, mix(0.02, 0.12, wet), cover);
    s.metal *= 1.0 - cover;
    s.highlight = mix(s.highlight, 1.0, cover);
    s.leaves *= 1.0 - 0.7 * cover;
    s.varnish_weight *= 1.0 - cover;
    s.varnish = s.varnish && cover < 0.5;
    return s;
}

// ---- water and ice

// slope of the rings drops make in standing water. Each cell has a drop at a time, whose ring stays within it
fn rain_rings(p: vec2f, rain: f32) -> vec2f {
    var slope = vec2f(0.0);
    // whole numbers of cells to 1024 m
    var counts = array<f32, 3>(4096.0, 2560.0, 1600.0);
    for (var layer = 0; layer < 3; layer++) {
        let cells = counts[layer];
        let side = 1024.0 / cells;
        let q = p / side + f32(layer) * 0.37;
        let cell = floor(q);
        let wrapped = vec2i(cell - cells * floor(cell / cells));
        let own = ground_hash(vec3i(wrapped, layer * 7919));
        let time = frame.time.x * mix(1.1, 1.7, own.y) + own.x;
        let turn = floor(time);
        let age = time - turn;
        let drop = ground_hash(vec3i(wrapped, layer * 7919 + 1 + i32(turn)));
        if (drop.x > rain) {
            continue;
        }
        let way = (q - cell - mix(vec2f(0.35), vec2f(0.65), drop.yz)) * side;
        let far = length(way);
        let off = far - age * side * 0.33;
        let ring = side * 0.05;
        let wave = sin(off / ring * 3.0) * exp(-off * off / (ring * ring * 1.5)) * (1.0 - age) * (1.0 - age);
        slope += way / max(far, 1e-4) * wave;
    }
    return slope;
}

// how near a place is to a border between cells of ice, metres. `cells`: how many of them there are along 1024 m
fn ice_border(p: vec2f, cells: f32) -> f32 {
    let q = p * (cells / 1024.0);
    let cell = floor(q);
    var first = 9.0;
    var second = 9.0;
    for (var index = 0; index < 9; index++) {
        let other = cell + vec2f(f32(index % 3 - 1), f32(index / 3 - 1));
        let wrapped = vec2i(other - cells * floor(other / cells));
        let far = length(other + ground_hash(vec3i(wrapped, i32(cells))).xy - q);
        if (far < first) {
            second = first;
            first = far;
        } else if (far < second) {
            second = far;
        }
    }
    return (second - first) * 0.5 * 1024.0 / cells;
}

fn wetted(given: Surface, there: Ground, dry: f32, stable: vec3f, pixel: f32, spot: Spot) -> Surface {
    var s = shining(given);
    let film = ground.water.x;
    let standing = ground.water.y;
    let ice = select(ground.water.z, 0.0, MILD);
    // walls let the water run off
    let up = smoothstep(-0.2, 0.6, s.normal.y);
    let level = smoothstep(0.965, 0.995, s.flat_normal.y);

    // unevenness of the ground, metres: what the map knows, and what no scenery has, some centimetres over some metres
    let wide = ground_noise(stable.xz, 32.0, spot);
    let small = ground_noise(stable.zx + 7.0, 8.0, spot);
    let bump = clamp(there.relief * 0.6, -0.05, 0.05) + (wide.g - 0.5) * 0.055 + (wide.b - 0.5) * 0.016 + (small.b - 0.5) * 0.005;
    // water runs off slopes and seeps into ballast; on soil a part of it does
    let holds = level * (1.0 - there.rails) * (1.0 - smoothstep(0.02, 0.07, there.slope));
    let brim = mix(-0.032, mix(-0.012, 0.003, there.road), sqrt(standing)) - (1.0 - holds) * 0.2;
    let deep = brim - bump;
    let pool = smoothstep(0.0, 0.005, deep) * smoothstep(0.0, 0.03, standing);
    // high spots dry first and hollows last; the ground at the edge of a pool stays wet
    let height = mix(0.5, clamp(bump / 0.05 + 0.5 + (small.g - 0.5) * 0.3, 0.0, 1.0), smoothstep(0.4, 0.8, s.flat_normal.y));
    let damp = smoothstep(height * 0.75, height * 0.75 + 0.25, film);
    // it is dark, but no film stands on it: shining as well, it would be a white line around every pool
    let soaked = smoothstep(-0.007, 0.0, deep) * smoothstep(0.0, 0.03, standing) * dry * mix(0.35, 1.0, up);

    let wet = damp * dry * mix(0.35, 1.0, up);
    let puddle = pool * dry;
    let glazed = ice * dry * mix(0.5, 1.0, up);
    let covered = max(wet, glazed);
    if (max(max(covered, puddle), soaked) <= 0.001) {
        return given;
    }
    // water soaks into what isn't metal and darkens it; a glaze lightens it a little
    let porous = 1.0 - clamp(s.metal, 0.0, 1.0);
    s.albedo *= mix(1.0, 0.62, max(wet, soaked) * porous * 0.8);
    s.albedo = mix(s.albedo, s.albedo * 0.85 + vec3f(0.06, 0.07, 0.08), glazed * 0.5);
    // on soil, grass and ballast it does not close to a film
    let closed = mix(0.55, 1.0, max(there.road, 1.0 - up));
    // on the steep sides of its grains the film is thin: shining as the flat places do, each of them would be a white dot of sky
    let flat_place = smoothstep(0.86, 0.985, dot(s.normal, s.flat_normal));
    s.roughness = mix(s.roughness, min(s.roughness, mix(0.5, 0.25, flat_place)), wet * 0.85 * closed);
    s.roughness = mix(s.roughness, min(s.roughness, 0.12), glazed * 0.95);
    // a film lies smoother than the grains under it
    s.normal = normalize(mix(s.normal, s.flat_normal, wet * closed * 0.25));
    s.specularity = mix(s.specularity, max(s.specularity, 0.5), covered);
    s.reflectivity = mix(s.reflectivity, max(s.reflectivity, 0.25), max(wet * closed * mix(0.35, 1.0, flat_place), glazed) * 0.8);
    s.highlight = max(s.highlight, max(wet * mix(0.4, 1.0, flat_place), glazed));

    if (puddle > 0.001) {
        let frozen = smoothstep(0.15, 0.6, ice);
        // muddy water hides the ground the more the deeper it is
        let hidden = clamp(deep / 0.05, 0.0, 0.75) * puddle;
        s.albedo = mix(s.albedo, vec3f(0.055, 0.050, 0.042), hidden);
        var flat_water = vec3f(0.0, 1.0, 0.0);
        let near = 1.0 - smoothstep(0.012, 0.04, pixel);
        if (ground.water.w > 0.0 && near > 0.0 && frozen < 0.9) {
            let slope = rain_rings(stable.xz, ground.water.w) * (0.35 * near * (1.0 - frozen));
            flat_water = normalize(vec3f(-slope.x, 1.0, -slope.y));
        }
        var smoothness = 0.05;
        if (frozen > 0.0) {
            // the last water to freeze has pressed white stripes into the ice
            let hair = 1.0 - smoothstep(0.002, 0.01 + pixel, ice_border(stable.xz + (wide.rg - 0.5) * 1.5, 1024.0));
            let white = smoothstep(0.55, 0.85, small.r) * 0.5 + hair * 0.6 * (1.0 - smoothstep(0.01, 0.06, pixel));
            s.albedo = mix(s.albedo, vec3f(0.42, 0.47, 0.50), clamp(white, 0.0, 1.0) * frozen * puddle);
            smoothness = mix(smoothness, 0.14, frozen);
        }
        // at its edge the water fills the hollows between the grains before it lies as a mirror over them
        let mirror = smoothstep(0.3, 1.0, puddle);
        s.normal = normalize(mix(s.normal, flat_water, smoothstep(0.0, 0.5, puddle)));
        s.roughness = mix(s.roughness, smoothness, mirror);
        s.metal *= 1.0 - puddle;
        // of water
        s.specularity = mix(s.specularity, 0.25, puddle);
        s.reflectivity = mix(s.reflectivity, 1.0, mirror);
        s.highlight = mix(s.highlight, 1.0, mirror);
        s.varnish = s.varnish && puddle < 0.5;
    }
    return s;
}

// a surface with what lies on it, in the place of `plain_cover`
fn ground_cover(given: Surface, spot: Spot) -> Surface {
    if ((ground.flags.x & GROUND_COVER) == 0u) {
        return plain_cover(given, spot);
    }
    let on_ice = (spot.features & WATER) != 0u;
    // what has no sun is the inside of a cab, unless it is a tree of crossed planes
    if (given.inside || (given.sunless && snow_on_leaf <= 0.0) || (spot.features & WIPED) != 0u
        || (on_ice && ice_for_snow <= 0.0)) {
        return given;
    }
    let snowy = !MILD && (ground.snow.x > 0.0005 || ground.wind.w > 0.01);
    let wet = !on_ice && !given.sunless && max(max(ground.water.x, ground.water.y), ground.water.z) > 0.005;
    if (!snowy && !wet) {
        return given;
    }
    let stable = given.place + frame.anchor.xyz;
    let pixel = length(spot.place_dx) + length(spot.place_dy);
    var spots = 0.0;
    if (snowy) {
        let noise = ground_noise(stable.xz, 16.0, spot);
        let fine = ground_noise(stable.zx, 4.0, spot);
        spots = clamp(noise.b * 0.5 + noise.g * 0.35 + (fine.b - 0.5) * 0.45 + 0.08, 0.0, 1.0);
    }
    let there = ground_at(given.place, given.normal, spots);
    var s = given;
    var cover = 0.0;
    if (snowy) {
        cover = max(max(there.cover, snow_on_leaf), snow_stuck(given.normal, stable, spot) * (1.0 - there.roofed));
        cover *= select(1.0, ice_for_snow, on_ice);
        if (cover > 0.001) {
            s = snow_look(s, cover, there.exposure, there.tracked, pixel, stable, spot);
        }
    }
    let dry = (1.0 - there.roofed) * (1.0 - cover);
    if (wet && dry > 0.001) {
        s = wetted(s, there, dry, stable, pixel, spot);
    }
    return s;
}
