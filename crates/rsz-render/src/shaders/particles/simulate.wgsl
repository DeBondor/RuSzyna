// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/particles_smoke_simulate.comp,
// shaders/vk14/particles_smoke_prepare.comp, shaders/vk14/particle_common.glsl, world/catenary_arcing.cpp (the sparks).
// The push of passing trains, the leaves and the sorting are our own.
//
// The particles once a frame: the new ones get their places, all go on by the time of the frame, and those which are seen are put into
// the order they are drawn in, the farthest first. The order is exact and depends on nothing but the depth, so nothing flickers.

struct Particle {
    // from the origin of the store, metres
    place: vec3f,
    rotation: f32,
    velocity: vec3f,
    size: f32,
    opacity: f32,
    // seconds; below zero: born in this frame, so long ago
    age: f32,
    // it is gone, or was never there, when it is as old as this
    life: f32,
    // change of the velocity upwards in a second, for smoke of the old kind
    damping: f32,
    // least velocity upwards of that; height of the ground for leaves and sparks
    ground: f32,
    strength: f32,
    // the root of it
    colour: u32,
    style: u32,
}

struct Birth {
    particle: Particle,
    place: u32,
}

struct Style {
    // in a second, the least, the most, for a metre of the way
    size: vec4f,
    // in a second, the least, the most, seconds to show up
    opacity: vec4f,
    // terminal velocity, drag, 1 if it has them, kind
    motion: vec4f,
    // brightness, how much trains push it
    more: vec4f,
}

struct Train {
    // from the origin; half of its length
    middle: vec4f,
    // half of its width
    front: vec4f,
    // half of its height
    velocity: vec4f,
}

struct Step {
    // seconds, how the origin moved
    step: vec4f,
    // metres per second, seconds since some moment
    wind: vec4f,
    // places to look through, births, the first of the sparks among what is drawn, trains
    counts: vec4u,
    // of the store from the camera; how long a spark leaves its streak, seconds
    origin: vec4f,
    // of what is seen: a place is inside when dot(xyz, place) + w >= 0. The last one looks along the view
    planes: array<vec4f, 5>,
    trains: array<Train, 16>,
    // of the sparks of an arc from hot to dying
    glow: array<vec4f, 4>,
}

// what is drawn of a particle, as attributes of an instance
struct Shown {
    // from the camera, width
    place: vec4f,
    // a puff or a leaf: rotation, how old it is (0 to 1), its random number, kind (1.5 a leaf which lies). A spark: the way of its streak, 0
    shape: vec4f,
    // linear, opacity
    colour: vec4f,
}

@group(0) @binding(0) var<uniform> now: Step;
@group(0) @binding(1) var<uniform> styles: array<Style, 128>;
@group(0) @binding(2) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(3) var<storage, read> births: array<Birth>;
// of each place: how far away what is in it is seen, 0 if it isn't, below zero for a spark
@group(0) @binding(4) var<storage, read_write> depths: array<f32>;
// how many are in each step of the depth, then where the next of them goes
@group(0) @binding(5) var<storage, read_write> buckets: array<atomic<u32>, 2048>;
// place and depth, sorted by the steps
@group(0) @binding(6) var<storage, read_write> sorted: array<vec2u>;
@group(0) @binding(7) var<storage, read_write> shown: array<Shown>;
// how many to draw: puffs with leaves, sparks
@group(0) @binding(8) var<storage, read_write> draws: array<u32, 8>;

const LEAF = 1.0;
const SPARK = 2.0;
// the last step holds the sparks: light on light needs no order
const SPARKS = 2047u;

@compute @workgroup_size(64)
fn cs_bear(@builtin(global_invocation_id) id: vec3u) {
    if (id.x < now.counts.y) {
        let birth = births[id.x];
        particles[birth.place] = birth.particle;
    }
}

// the air a train drags along and pushes aside at a place. w: how strongly it takes things with it
fn draught(place: vec3f) -> vec4f {
    var sum = vec4f(0.0);
    for (var index = 0u; index < now.counts.w; index++) {
        let train = now.trains[index];
        let speed = length(train.velocity.xyz);
        let way = place - train.middle.xyz;
        let front = train.front.xyz;
        let left = vec3f(front.z, 0.0, -front.x);
        let along = dot(way, train.velocity.xyz) / max(speed, 0.1);
        let across = dot(way, left);
        // how far outside of it
        let beside = max(abs(across) - train.front.w, 0.0);
        let above = max(abs(way.y) - train.velocity.w, 0.0);
        let behind = max(-along - train.middle.w, 0.0);
        let ahead = max(along - train.middle.w, 0.0);
        let near = exp(-(beside * beside + above * above) / 2.6 - ahead / 1.2 - behind / 9.0);
        let weight = near * smoothstep(1.0, 9.0, speed);
        if (weight < 0.004) {
            continue;
        }
        let time = now.wind.w;
        let p = place * vec3f(1.3, 1.7, 1.3);
        let eddies = vec3f(sin(p.y + p.z * 1.7 + time * 3.1), 0.55 * sin(p.x * 1.9 + p.z + time * 4.3) + 0.15,
                           sin(p.x + p.y * 1.3 - time * 3.7));
        // aside, the most at its head
        let head = exp(-abs(along - train.middle.w) / 3.0);
        let aside = left * (sign(across) * speed * (0.05 + 0.16 * head));
        sum += vec4f(train.velocity.xyz * 0.42 + aside + eddies * (speed * 0.11), 1.0) * weight;
    }
    return sum;
}

fn hash(value: u32) -> u32 {
    // pcg
    let state = value * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn advance(given: Particle, style: Style, seconds: f32) -> Particle {
    var it = given;
    let kind = style.motion.w;
    if (kind != SPARK) {
        it.opacity = clamp(it.opacity + style.opacity.x * seconds, style.opacity.y, style.opacity.z);
    }
    it.size = clamp(it.size + style.size.x * seconds, style.size.y, style.size.z);
    it.size = min(it.size + style.size.w * length(it.velocity) * seconds, style.size.z);
    let lies = kind == LEAF && it.place.y <= it.ground + 0.03;
    if (style.motion.z > 0.5) {
        // the drag of the air takes it towards the velocity it settles at
        it.velocity += (vec3f(0.0, style.motion.x, 0.0) - it.velocity) * (1.0 - exp(-style.motion.y * seconds));
    } else {
        it.velocity.y += it.damping * it.velocity.y * seconds;
        it.velocity.y = max(it.velocity.y, it.ground);
    }
    if (now.counts.w > 0u) {
        let air = draught(it.place);
        if (air.w > 0.0) {
            var taken = air.xyz / air.w;
            if (lies) {
                // off the ground again
                taken.y += 1.5 + 1.5 * fract(it.rotation * 7.3 + now.wind.w * 0.37);
            }
            it.velocity = mix(it.velocity, taken, 1.0 - exp(-min(air.w, 1.5) * style.more.y * seconds));
        }
    }
    var drift = now.wind.xyz * min(0.1 * it.age, 1.0);
    if (kind == LEAF) {
        // it swings from side to side as it falls, and turns
        let turn = it.rotation + now.wind.w * (2.0 + fract(it.rotation * 13.7) * 2.5);
        drift += vec3f(sin(turn), 0.0, cos(turn * 0.8)) * 0.55;
        if (lies && it.velocity.y <= 0.3) {
            it.place.y = it.ground + 0.02;
            it.velocity = vec3f(0.0);
            drift = vec3f(0.0);
        }
    } else if (kind == SPARK) {
        drift = vec3f(0.0);
        if (it.place.y <= it.ground && it.velocity.y < 0.0) {
            it.place.y = it.ground;
            it.velocity *= vec3f(0.6, -0.4, 0.6);
        }
    }
    it.place += (it.velocity + drift) * seconds;
    it.age += seconds;
    return it;
}

fn seen(place: vec3f, radius: f32) -> bool {
    for (var index = 0; index < 5; index++) {
        if (dot(now.planes[index].xyz, place) + now.planes[index].w < -radius) {
            return false;
        }
    }
    return true;
}

// 136 steps for each doubling of the distance, from 0.2 m to 6 km, the farthest first
fn bucket_of(depth: f32) -> u32 {
    if (depth < 0.0) {
        return SPARKS;
    }
    return SPARKS - 1u - u32(clamp(log2(depth * 5.0) * 136.0, 0.0, 2046.0));
}

@compute @workgroup_size(64)
fn cs_move(@builtin(global_invocation_id) id: vec3u) {
    let index = id.x;
    if (index >= now.counts.x) {
        return;
    }
    var it = particles[index];
    depths[index] = 0.0;
    if (it.age >= it.life) {
        return;
    }
    let style = styles[min(it.style, 127u)];
    if (it.age < 0.0) {
        let since = -it.age;
        it.age = 0.0;
        it = advance(it, style, since);
    } else {
        it.place += now.step.yzw;
        if (style.motion.w > 0.5) {
            it.ground += now.step.z;
        }
        if (now.step.x > 0.0) {
            it = advance(it, style, now.step.x);
        }
    }
    if (style.motion.w != SPARK && it.opacity <= 0.0) {
        it.age = it.life;
    }
    particles[index] = it;
    if (it.age >= it.life) {
        return;
    }
    let place = it.place + now.origin.xyz;
    let is_spark = style.motion.w == SPARK;
    let radius = select(it.size * 0.7072, length(it.velocity) * now.origin.w + 0.05, is_spark);
    if (seen(place, radius)) {
        let depth = max(dot(now.planes[4].xyz, place) + now.planes[4].w, 0.01);
        let signed = select(depth, -depth, is_spark);
        depths[index] = signed;
        atomicAdd(&buckets[bucket_of(signed)], 1u);
    }
}

var<workgroup> sums: array<u32, 256>;
var<workgroup> parts: array<u32, 256>;

// from how many are in each step to where the first of them goes
@compute @workgroup_size(256)
fn cs_sum(@builtin(local_invocation_index) index: u32) {
    var own = array<u32, 8>();
    var sum = 0u;
    for (var step = 0u; step < 8u; step++) {
        own[step] = sum;
        sum += atomicLoad(&buckets[index * 8u + step]);
    }
    sums[index] = sum;
    workgroupBarrier();
    // each adds what the one so far before it has gathered (Hillis and Steele)
    for (var far = 1u; far < 256u; far *= 2u) {
        parts[index] = 0u;
        if (index >= far) {
            parts[index] = sums[index - far];
        }
        workgroupBarrier();
        sums[index] += parts[index];
        workgroupBarrier();
    }
    let before = sums[index] - sum;
    for (var step = 0u; step < 8u; step++) {
        atomicStore(&buckets[index * 8u + step], before + own[step]);
    }
    if (index == 255u) {
        // a strip of four corners each
        let puffs = before + own[7];
        draws[0] = 4u;
        draws[1] = puffs;
        draws[2] = 0u;
        draws[3] = 0u;
        draws[4] = 4u;
        draws[5] = sums[index] - puffs;
        draws[6] = 0u;
        draws[7] = 0u;
    }
}

@compute @workgroup_size(64)
fn cs_sort(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= now.counts.x) {
        return;
    }
    let depth = depths[id.x];
    if (depth != 0.0) {
        let place = atomicAdd(&buckets[bucket_of(depth)], 1u);
        sorted[place] = vec2u(id.x, bitcast<u32>(depth));
    }
}

// the light of glowing copper or steel, from white over yellow to red
fn glow(heat: f32, of_arc: bool) -> vec3f {
    let hot = select(vec3f(3.7, 3.3, 2.5), now.glow[0].rgb, of_arc);
    let warm = select(vec3f(2.7, 1.27, 0.28), now.glow[1].rgb, of_arc);
    let cool = select(vec3f(1.57, 0.34, 0.036), now.glow[2].rgb, of_arc);
    let dying = select(vec3f(0.6, 0.06, 0.004), now.glow[3].rgb, of_arc);
    let x = clamp(1.0 - heat, 0.0, 1.0) * 3.0;
    return mix(mix(hot, warm, min(x, 1.0)), mix(cool, dying, clamp(x - 2.0, 0.0, 1.0)), clamp(x - 1.0, 0.0, 1.0));
}

@compute @workgroup_size(64)
fn cs_order(@builtin(global_invocation_id) id: vec3u) {
    let count = draws[1] + draws[5];
    if (id.x >= min(count, now.counts.x)) {
        return;
    }
    let own = sorted[id.x];
    let depth = bitcast<f32>(own.y);
    let it = particles[own.x];
    let style = styles[min(it.style, 127u)];
    var out: Shown;
    let root = unpack4x8unorm(it.colour).rgb;
    let part = clamp(it.age / max(it.life, 1e-3), 0.0, 1.0);
    let place = it.place + now.origin.xyz;
    if (depth < 0.0) {
        let heat = it.opacity * (1.0 - part);
        out.place = vec4f(place, it.size);
        out.shape = vec4f(-it.velocity * now.origin.w, 0.0);
        out.colour = vec4f(glow(heat, style.more.z > 0.5), 1.0);
        shown[now.counts.z + id.x - draws[1]] = out;
        return;
    }
    // its exact place among those of the same step
    let bucket = bucket_of(depth);
    var first = 0u;
    if (bucket > 0u) {
        // the steps now hold where the ones after them begin
        first = atomicLoad(&buckets[bucket - 1u]);
    }
    let last = atomicLoad(&buckets[bucket]);
    var target_place = id.x;
    if (last - first <= 96u) {
        target_place = first;
        for (var index = first; index < last; index++) {
            let other = sorted[index];
            let far = bitcast<f32>(other.y);
            if (far > depth || (far == depth && other.x < own.x)) {
                target_place++;
            }
        }
    }
    var kind = style.motion.w;
    var opacity = clamp(it.opacity * it.strength, 0.0, 0.96);
    if (style.opacity.w > 0.0) {
        opacity *= smoothstep(0.0, style.opacity.w, it.age);
    }
    // what is taken away before it has faded doesn't vanish at once
    opacity *= smoothstep(1.0, 0.9, part);
    let number = f32(hash(own.x ^ bitcast<u32>(it.rotation)) >> 8u) / 16777216.0;
    var turned = it.rotation;
    if (kind == LEAF) {
        opacity = smoothstep(1.0, 0.85, part);
        if (it.place.y > it.ground + 0.03) {
            turned += now.wind.w * (3.0 + 5.0 * number);
        } else {
            // it lies flat
            kind = 1.5;
        }
    } else {
        // slowly on, one this way and the other that
        turned += it.age * (number - 0.5) * 0.7;
    }
    out.place = vec4f(place, it.size);
    out.shape = vec4f(turned, part, number, kind);
    out.colour = vec4f(root * root * style.more.x, opacity);
    shown[target_place] = out;
}
