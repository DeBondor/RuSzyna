// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/grass_plant.glsl
// Sows the grass of a frame: works out every plant near the camera once, leaves out those not seen, and writes the others into
// lists by how finely they are drawn. The original did it again for each corner of each plant.
//
// A plant takes its place from a sequence which spreads any number of its first members evenly (R2, shifted for each patch), so fewer
// of them thin the grass out evenly. It picks its kind by the densities painted there and gets its height, its turn and its lean from its
// own number, so it is the same in every frame.

// a part of a square of the ground
struct Patch {
    // its corner in the square, its side, the plants on it where its densest kind grows fully
    corner: vec2f,
    side: f32,
    full: f32,
    // the share of the densest kind at its densest place; its number in the world; how many plants are looked at
    fill: f32,
    number_x: i32,
    number_z: i32,
    count: u32,
}

struct Square {
    // the corner from the camera, the height 0 of the world among them; the side
    corner: vec4f,
    // cells of the heights; samples along a side less one of the density and the holes; the first job
    sides: vec4f,
    // numbers of the kinds
    kinds: vec4u,
    // plants of each kind against the densest one
    share: vec4f,
    // the farthest of the distances of its kinds
    bound: vec4f,
    // place of the corner in the world, less whole 4096 m
    world: vec4f,
}

// a plant as the vertex shader takes it: 48 bytes
struct Plant {
    // the root from the camera, the height
    root: vec4f,
    // the lean now and in the last picture, the facing, the width with the height of the ground's normal
    bend: vec4u,
    // colours at the root and the tip as their roots, the normal of the ground, what kind it is and how it takes the light
    look: vec4u,
}

// as `draw_indexed_indirect` takes it
struct Draw {
    index_count: u32,
    count: atomic<u32>,
    first_index: u32,
    base_vertex: u32,
    first_instance: u32,
}

@group(0) @binding(0) var<uniform> growing: Growing;
@group(0) @binding(1) var<storage, read> patches: array<Patch>;
@group(0) @binding(2) var<storage, read> jobs: array<vec2u>;
@group(0) @binding(3) var<storage, read_write> plants: array<Plant>;
@group(0) @binding(4) var<storage, read_write> draws: array<Draw>;
@group(0) @binding(5) var pressed_map: texture_2d<f32>;
@group(0) @binding(6) var last_pressed_map: texture_2d<f32>;

@group(1) @binding(0) var<uniform> square: Square;
@group(1) @binding(1) var heights: texture_2d<f32>;
@group(1) @binding(2) var density: texture_2d<f32>;
@group(1) @binding(3) var holes: texture_2d<f32>;
@group(1) @binding(4) var smooth_sampler: sampler;
@group(1) @binding(5) var ground_a: texture_2d<f32>;
@group(1) @binding(6) var ground_b: texture_2d<f32>;
@group(1) @binding(7) var ground_c: texture_2d<f32>;
@group(1) @binding(8) var ground_d: texture_2d<f32>;

const JOB = 64u;

fn corner_noise(corner: vec2f) -> f32 {
    var state = grass_hash(bitcast<u32>(i32(corner.x)) * 0x8da6b343u ^ grass_hash(bitcast<u32>(i32(corner.y)) + 0x68e31da4u));
    return grass_random(&state);
}

// smooth noise of the ground, 0 to 1
fn patch_noise(p: vec2f) -> f32 {
    let cell = floor(p);
    var f = p - cell;
    f = f * f * (3.0 - 2.0 * f);
    let bottom = mix(corner_noise(cell), corner_noise(cell + vec2f(1.0, 0.0)), f.x);
    let top = mix(corner_noise(cell + vec2f(0.0, 1.0)), corner_noise(cell + vec2f(1.0, 1.0)), f.x);
    return mix(bottom, top, f.y);
}

fn thinned(reach: vec4f, far: f32) -> f32 {
    if (far <= reach.x) {
        return 1.0;
    }
    return pow(reach.x / far, 1.5);
}

// the share of the plants drawn at a distance: fewer farther away, each standing for more of them, and ever fewer up to the end
fn drawn_share(reach: vec4f, far: f32) -> f32 {
    return thinned(reach, far) * (1.0 - smoothstep(reach.y, reach.z, far));
}

struct Footing {
    height: f32,
    normal: vec3f,
}

// the ground at a place of the square, the way its finest mesh is cut
fn footing(point: vec2f) -> Footing {
    let cells = square.sides.x;
    let spacing = square.corner.w / cells;
    let place = clamp(point / spacing, vec2f(0.0), vec2f(cells));
    let cell = min(vec2i(place), vec2i(i32(cells) - 1));
    let t = place - vec2f(cell);
    // the picture has the points around the square too
    let h00 = textureLoad(heights, cell + vec2i(1, 1), 0).r;
    let h10 = textureLoad(heights, cell + vec2i(2, 1), 0).r;
    let h01 = textureLoad(heights, cell + vec2i(1, 2), 0).r;
    let h11 = textureLoad(heights, cell + vec2i(2, 2), 0).r;
    if (t.x + t.y <= 1.0) {
        return Footing(h00 + t.x * (h10 - h00) + t.y * (h01 - h00),
                       normalize(vec3f(-(h10 - h00) / spacing, 1.0, -(h01 - h00) / spacing)));
    }
    return Footing(h11 + (1.0 - t.x) * (h01 - h11) + (1.0 - t.y) * (h10 - h11),
                   normalize(vec3f(-(h11 - h01) / spacing, 1.0, -(h11 - h10) / spacing)));
}

// the average colour of the texture of the ground under a kind
fn ground_colour(slot: u32) -> vec3f {
    let middle = vec2f(0.5);
    switch slot {
        case 0u: { return textureSampleLevel(ground_a, smooth_sampler, middle, f32(textureNumLevels(ground_a)) - 1.0).rgb; }
        case 1u: { return textureSampleLevel(ground_b, smooth_sampler, middle, f32(textureNumLevels(ground_b)) - 1.0).rgb; }
        case 2u: { return textureSampleLevel(ground_c, smooth_sampler, middle, f32(textureNumLevels(ground_c)) - 1.0).rgb; }
        default: { return textureSampleLevel(ground_d, smooth_sampler, middle, f32(textureNumLevels(ground_d)) - 1.0).rgb; }
    }
}

// how the grass at a place is pushed: the lean, how flat it lies
fn pressed_at(map: texture_2d<f32>, where_: vec4f, root: vec3f) -> vec3f {
    if (where_.w < 0.5) {
        return vec3f(0.0);
    }
    let at = (root.xz - where_.xy) * where_.z;
    if (any(at <= vec2f(0.0)) || any(at >= vec2f(1.0))) {
        return vec3f(0.0);
    }
    let texel = textureSampleLevel(map, smooth_sampler, at, 0.0);
    // what passes high over the ground, on a bridge, doesn't touch it
    let near = 1.0 - smoothstep(2.0, 3.5, texel.w - (root.y + growing.camera.y));
    return texel.xyz * near;
}

// the lean of a plant by the wind and by what passes, as a share of its height
fn leaning(place: vec2f, lean: vec2f, carried: vec2f, seconds: f32, phase: f32, pressed: vec3f) -> vec2f {
    let gust = gust_at(place, carried);
    let flutter = sin(seconds * (2.0 + phase) + phase * 6.2831853);
    let wind = growing.wind.xy * (growing.wind.z * (0.15 + 0.45 * gust + 0.08 * flutter));
    // what is pressed down no longer goes with the wind
    return (lean + wind) * (1.0 - 0.8 * pressed.z) + pressed.xy;
}

fn seen(centre: vec3f, radius: f32) -> bool {
    for (var index = 0; index < 5; index++) {
        if (dot(growing.planes[index].xyz, centre) + growing.planes[index].w < -radius) {
            return false;
        }
    }
    return true;
}

@compute @workgroup_size(64)
fn sow(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) index: u32) {
    let job = jobs[u32(square.sides.w) + group.x];
    let plot = patches[job.x];
    let number = job.y * JOB + index;
    if (number >= plot.count) {
        return;
    }
    // the numbers of the plant, drawn in the same order whatever becomes of them
    let here = bitcast<u32>(plot.number_x) * 0x85ebca6bu;
    var state = grass_hash(number * 0x9e3779b9u ^ grass_hash(here ^ grass_hash(bitcast<u32>(plot.number_z) + 0x27d4eb2fu)));
    var shifting = grass_hash(here ^ grass_hash(bitcast<u32>(plot.number_z) + 0x165667b1u));
    let shift = vec2f(grass_random(&shifting), grass_random(&shifting));
    let jitter = vec2f(grass_random(&state), grass_random(&state)) - 0.5;
    let pick = grass_random(&state);
    let height_random = grass_random(&state) * 2.0 - 1.0;
    let width_random = grass_random(&state);
    let turn_random = grass_random(&state) * 6.2831853;
    let lean_random = grass_random(&state) * 6.2831853;
    let lean_amount = grass_random(&state);
    let shade = grass_random(&state);
    let phase = grass_random(&state);
    let early = grass_random(&state);

    // the steps of R2 times 2^32, for whole numbers keep the plants of a dense patch out of rows
    let stride = vec2f(vec2u(number) * vec2u(3242174889u, 2447445414u)) * (1.0 / 4294967296.0);
    var point = plot.corner + fract(fract(shift + stride) + jitter * (0.7 / sqrt(plot.full))) * plot.side;
    // the plants grow in tufts, each drawn a quarter of the way to the middle of its tuft
    let tuft = floor((point + square.world.xy) / 0.25);
    var tuft_state = grass_hash(bitcast<u32>(i32(tuft.x)) * 0x9e3779b9u ^ grass_hash(bitcast<u32>(i32(tuft.y)) + 0x7f4a7c15u));
    let tuft_middle = (tuft + 0.2 + 0.6 * vec2f(grass_random(&tuft_state), grass_random(&tuft_state))) * 0.25 - square.world.xy;
    point = mix(point, tuft_middle, 0.25);
    if (any(point < vec2f(0.0)) || any(point >= vec2f(square.corner.w))) {
        return;
    }

    // a plant past the share drawn at its distance is left out before its ground is read
    let rank = (f32(number) + 0.5) / plot.full;
    let flat_way = point + square.corner.xz;
    let flat_far = length(flat_way);
    if (flat_far > square.bound.z || rank >= drawn_share(square.bound, flat_far)) {
        return;
    }
    let ground = footing(point);
    let root = vec3f(flat_way.x, ground.height + square.corner.y, flat_way.y);
    let far = length(root);
    if (far > square.bound.z || rank >= drawn_share(square.bound, far)) {
        return;
    }
    let local = point / square.corner.w;
    let hole = textureSampleLevel(holes, smooth_sampler, (local * square.sides.z + 0.5) / (square.sides.z + 1.0), 0.0).r;
    if (hole > 0.5) {
        return;
    }

    // the kind: the plants of the patch are shared among the kinds by their densities here
    let grown = textureSampleLevel(density, smooth_sampler, (local * square.sides.y + 0.5) / (square.sides.y + 1.0), 0.0);
    var cover = grown * square.share / max(plot.fill, 1e-3);
    let covered = cover.x + cover.y + cover.z + cover.w;
    if (covered > 1.0) {
        cover /= covered;
    }
    var slot = 4u;
    var sum = 0.0;
    for (var kind = 0u; kind < 4u; kind++) {
        sum += cover[kind];
        if (pick < sum) {
            slot = kind;
            break;
        }
    }
    if (slot > 3u) {
        return;
    }
    let kind_number = square.kinds[slot];
    let shape = growing.kinds[kind_number].shape;
    let reach = growing.kinds[kind_number].reach;
    let kind_dry = growing.kinds[kind_number].dry;
    let head = growing.kinds[kind_number].head;
    let light = growing.kinds[kind_number].light;
    let plant = u32(head.a + 0.5);
    let share = drawn_share(reach, far);
    if (rank >= share || far > reach.z) {
        return;
    }

    var height = shape.x * (1.0 + shape.y * height_random);
    // the last ones drawn at this distance grow in, so nothing pops up
    height *= 1.0 - smoothstep(share * 0.8, share, rank);
    // lower in winter, growing in spring
    height *= mix(1.0, growing.season.z, kind_dry.a);
    // where the paint thins out the blades get shorter; a crop sown sparser stands as tall
    height *= mix(0.5, 1.0, clamp(grown[slot] * select(3.0, 1.5, plant == BLADE), 0.0, 1.0));
    // the snow buries it
    let snow = growing.wind.w;
    height -= snow * 0.3;
    if (height < 0.015) {
        return;
    }

    let lean = vec2f(cos(lean_random), sin(lean_random)) * (shape.w * (0.4 + 0.6 * lean_amount) * (1.0 + 0.8 * lean_amount));
    let place = root.xz + growing.camera.xz;
    let pressed = pressed_at(pressed_map, growing.pressed, root);
    let bend = leaning(place, lean, growing.carried.xy, growing.time.x, phase, pressed);
    height *= 1.0 - 0.75 * pressed.z;
    if (!seen(root + vec3f(0.0, height * 0.5, 0.0), height * (0.6 + length(bend)) + 0.05)) {
        return;
    }
    var last_bend = bend;
    if (growing.last_pressed.w > 0.5 || growing.wind.z > 0.0) {
        let before = pressed_at(last_pressed_map, growing.last_pressed, root);
        last_bend = leaning(place, lean, growing.carried.zw, growing.time.y, phase, before);
    }

    // a plant drawn farther away stands for more of them, so it is wider
    let width = shape.z * (0.8 + 0.4 * width_random) / pow(thinned(reach, far), reach.w);
    // it turns its face to the camera farther away, or it would vanish edge on
    var facing = vec2f(cos(turn_random), sin(turn_random));
    let to_view = -root.xz / max(length(root.xz), 1e-3);
    facing = mix(facing, to_view, smoothstep(reach.x * 0.5, reach.x * 2.0, far));
    facing /= max(length(facing), 1e-3);

    // the seasons: some plants dry out and green up before others, so that a field turns gradually
    let dry = clamp(growing.season.x * kind_dry.a * (0.6 + 0.8 * early), 0.0, 1.0);
    var bottom = growing.kinds[kind_number].base.rgb;
    var top = growing.kinds[kind_number].tip.rgb;
    var seasonal = kind_dry.a;
    if (growing.kinds[kind_number].base.a > 0.5) {
        // the texture of the ground knows the season already
        let around = ground_colour(slot);
        bottom = around * 0.7;
        top = around * 1.25;
        seasonal = 0.0;
    } else {
        bottom = mix(bottom, kind_dry.rgb * 0.45, dry);
        top = mix(top, kind_dry.rgb, dry);
    }
    top *= mix(vec3f(1.0), vec3f(1.08, 1.22, 0.85), growing.season.y * seasonal * (1.0 - dry));
    var tint = vec3f(0.85 + 0.3 * shade);
    if (plant == BLADE) {
        // patches of lusher and of bleached grass, clumps of the other grasses of a meadow tens of metres across, yellower or bluer, and
        // each blade a little apart from the next
        let world = point + square.world.xy;
        let patches_ = patch_noise(world / 7.0) * 0.65 + patch_noise(world / 2.3 + 17.0) * 0.35;
        tint *= mix(vec3f(0.8, 0.9, 0.95), vec3f(1.2, 1.1, 1.0), patches_);
        let own = fract(shade * 13.7 + early * 7.3) * 2.0 - 1.0;
        let hue = 0.85 * (patch_noise(world / 23.0 + 41.0) * 2.0 - 1.0) + 0.15 * own;
        tint *= vec3f(1.0 + 0.16 * hue, 1.0 + 0.04 * hue, 1.0 - 0.22 * hue) * (1.0 + 0.05 * own);
    }
    // water darkens it
    tint *= 1.0 - 0.25 * growing.time.z;

    // how finely it is drawn
    var list = 0u;
    var segments = 3u;
    if (far > reach.x * 1.5) {
        list = 1u;
        segments = 2u;
    }
    if (far > reach.y * 0.5) {
        list = 2u;
        segments = 1u;
    }
    if (plant != BLADE) {
        // an ear or a bare stalk, or a head of cards; with fewer corners farther away
        let fine = far <= reach.x * 1.5;
        list = select(3u, 5u, plant == PANICLE || plant == RAPE) + select(1u, 0u, fine);
        segments = select(1u, 3u, fine);
    }
    let room = growing.lists[list];
    let slot_in_list = atomicAdd(&draws[list].count, 1u);
    if (slot_in_list >= room.y) {
        return;
    }
    var out: Plant;
    out.root = vec4f(root, height);
    out.bend = vec4u(pack2x16float(bend), pack2x16float(last_bend), pack2x16snorm(facing),
                     pack2x16float(vec2f(width, early)));
    // depth of the canopy of a crop, by how densely it is painted
    let leaves = select(3.5, 0.4, plant == STUBBLE || plant == STRAW) * clamp(grown[slot] * 1.5, 0.0, 1.0);
    out.look = vec4u(pack4x8unorm(vec4f(sqrt(clamp(bottom * tint, vec3f(0.0), vec3f(1.0))), light.x * (1.0 - 0.5 * dry))),
                     pack4x8unorm(vec4f(sqrt(clamp(top * tint, vec3f(0.0), vec3f(1.0))), light.y)),
                     pack4x8snorm(vec4f(ground.normal, 0.0)),
                     plant | (segments << 4u) | (kind_number << 8u) | (u32(clamp(leaves / 4.0, 0.0, 1.0) * 255.0) << 16u)
                         | (u32(shade * 255.0) << 24u));
    plants[room.x + slot_in_list] = out;
}

// no more are drawn than there was room for
@compute @workgroup_size(1)
fn count() {
    for (var list = 0u; list < 7u; list++) {
        atomicMin(&draws[list].count, growing.lists[list].y);
    }
}
