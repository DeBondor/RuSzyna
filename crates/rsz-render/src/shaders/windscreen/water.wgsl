// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/water_sim.glsl, shaders/vk14/water_trail.comp, shaders/vk14/water_spawn.comp,
// shaders/vk14/water_move.comp, shaders/vk14/water_clear.comp, shaders/vk14/water_grid.comp, shaders/vk14/water_merge.comp, shaders/vk14/water_gather.comp, shaders/vk14/water_settle.comp
// The drops on the glass of a cab: they land, slide, are taken along by the blades, and flow together.

@group(0) @binding(0) var<uniform> rules: GlassRules;
@group(0) @binding(1) var<storage, read_write> drops: array<Drop>;
// for each drop: its state, the drop it flows into, and what flows into it: water (1e-4 mm3) and the moment of its place (1e-3 mm mm3). Then the
// number of the drops.
// The state: bit 0 the place is taken, bits 1 to 3 the blade which carries it and 1, bit 4 on which side of the blade
@group(0) @binding(2) var<storage, read_write> marks: array<atomic<i32>>;
// for each cell how many drops reach into it, then their numbers
@group(0) @binding(3) var<storage, read_write> grid: array<atomic<u32>>;
// when water went there last: half seconds and 1 in the upper 24 bits, how near the middle of its way in the lower 8
@group(0) @binding(4) var<storage, read_write> trail: array<atomic<u32>>;
// what of the wipers' way is where, and which pane and 1
@group(0) @binding(5) var wiper_map: texture_2d<f32>;
@group(0) @binding(6) var pane_map: texture_2d<u32>;

const PER_DROP = 5u;

fn count_place() -> u32 {
    return rules.counts.x * PER_DROP;
}

fn cover_texel(place: vec2f) -> vec2i {
    return vec2i(floor(place * rules.size.z / COVER_STEP));
}

// the pane at a place, 16: there is none
fn pane_at(place: vec2f) -> u32 {
    let texel = cover_texel(place);
    if (any(texel < vec2i(0)) || any(texel >= vec2i(rules.more.zw))) {
        return 16u;
    }
    let found = textureLoad(pane_map, texel, 0).r;
    return select(found - 1u, 16u, found == 0u);
}

fn field_texel(texel: vec2i, blade: u32) -> f32 {
    let inner = clamp(texel, vec2i(0), vec2i(rules.more.zw) - 1);
    return textureLoad(wiper_map, inner, 0)[blade];
}

fn field(place: vec2f, blade: u32) -> f32 {
    let p = place * rules.size.z / COVER_STEP - 0.5;
    let i = vec2i(floor(p));
    let f = p - floor(p);
    return mix(mix(field_texel(i, blade), field_texel(i + vec2i(1, 0), blade), f.x),
               mix(field_texel(i + vec2i(0, 1), blade), field_texel(i + vec2i(1, 1), blade), f.x), f.y);
}

struct Blade {
    there: bool,
    // how far before the blade the place is, in the step before and now, in units of its own; the sides have different signs
    before: f32,
    now: f32,
    // the way it grows, by the metre
    slope: vec2f,
}

fn off_line(place: vec2f, line: vec4f) -> vec3f {
    let along = line.zw - line.xy;
    let length2 = max(dot(along, along), 1e-8);
    let across = vec2f(-along.y, along.x) / sqrt(length2);
    return vec3f(dot(place - line.xy, across), across);
}

fn on_line(place: vec2f, line: vec4f) -> bool {
    let along = line.zw - line.xy;
    let share = dot(place - line.xy, along) / max(dot(along, along), 1e-8);
    return share >= 0.0 && share <= 1.0;
}

fn blade_of(pane: u32, blade: u32, place: vec2f) -> Blade {
    var out = Blade(false, 0.0, 0.0, vec2f(0.0));
    if (rules.panes[pane].splash.w > 0.5) {
        let now = rules.panes[pane].phases_now[blade];
        let before = rules.panes[pane].phases_before[blade];
        // where a blade goes the picture has at least 1 of 255
        if (now < 0.0 || before < 0.0 || field_texel(cover_texel(place), blade) < 0.002) {
            return out;
        }
        let here = field(place, blade);
        let h = COVER_STEP * rules.size.w;
        out.there = true;
        out.before = here - before;
        out.now = here - now;
        out.slope = vec2f(field(place + vec2f(h, 0.0), blade) - field(place - vec2f(h, 0.0), blade),
                          field(place + vec2f(0.0, h), blade) - field(place - vec2f(0.0, h), blade)) / (2.0 * h);
        return out;
    }
    let now = rules.panes[pane].blades_now[blade];
    let before = rules.panes[pane].blades_before[blade];
    if (all(now.xy == now.zw) || !(on_line(place, now) || on_line(place, before))) {
        return out;
    }
    let off = off_line(place, now);
    out.there = true;
    out.before = off_line(place, before).x;
    out.now = off.x;
    out.slope = off.yz;
    return out;
}

// ---- the wetted paths

fn trail_size() -> vec2i {
    return vec2i(rules.size.xy / TRAIL_STEP);
}

fn wetted(texel: vec2i, lasting: f32) -> f32 {
    let size = trail_size();
    let inner = clamp(texel, vec2i(0), size - 1);
    let value = atomicLoad(&trail[u32(inner.y * size.x + inner.x)]);
    let stamp = value >> 8u;
    if (stamp == 0u) {
        return 0.0;
    }
    let age = max(rules.step.y - f32(stamp - 1u) * 0.5, 0.0);
    return exp(-age / lasting) * f32(value & 255u) / 255.0;
}

fn fresh(place: vec2f) -> f32 {
    return wetted(vec2i(floor(place * rules.size.z / TRAIL_STEP)), 8.0);
}

fn wet_path(from_place: vec2f, to_place: vec2f, half_width: f32) {
    let size = trail_size();
    let stamp = (u32(rules.step.y * 2.0) + 1u) << 8u;
    let scale = rules.size.z / TRAIL_STEP;
    let reach = half_width * scale + 1.0;
    let spread = clamp(i32(ceil(reach)), 1, 3);
    let a = from_place * scale - 0.5;
    let b = to_place * scale - 0.5;
    let steps = clamp(i32(ceil(length(b - a))), 1, 16);
    for (var s = 1; s <= steps; s++) {
        let point = mix(a, b, f32(s) / f32(steps));
        let centre = vec2i(floor(point + 0.5));
        for (var y = -spread; y <= spread; y++) {
            for (var x = -spread; x <= spread; x++) {
                let texel = centre + vec2i(x, y);
                let near = 1.0 - length(vec2f(texel) - point) / reach;
                if (near > 0.0 && all(texel >= vec2i(0)) && all(texel < size)) {
                    atomicMax(&trail[u32(texel.y * size.x + texel.x)], stamp | u32(near * 255.0));
                }
            }
        }
    }
}

// what the blades went over is no path any more
@compute @workgroup_size(8, 8, 1)
fn wipe(@builtin(global_invocation_id) id: vec3u) {
    let size = trail_size();
    if (any(vec2i(id.xy) >= size)) {
        return;
    }
    let index = id.y * u32(size.x) + id.x;
    if (atomicLoad(&trail[index]) == 0u) {
        return;
    }
    let place = (vec2f(id.xy) + 0.5) * TRAIL_STEP * rules.size.w;
    let pane = pane_at(place);
    if (pane >= 16u) {
        return;
    }
    for (var k = 0u; k < 4u; k++) {
        let blade = blade_of(pane, k, place);
        if (blade.there && blade.before * blade.now <= 0.0 && blade.before != blade.now) {
            atomicStore(&trail[index], 0u);
            return;
        }
    }
}

// ---- new drops

// a new drop in a free place. What lands gets only nine tenths of the places, so that some are left for droplets of moving drops
fn add_drop(seed: u32, pane: u32, place: vec2f, volume: f32, melted: f32, shape: f32, landing: bool) -> bool {
    let most = rules.counts.x;
    if (volume < LEAST || pane_at(place) != pane) {
        return false;
    }
    if (landing && atomicLoad(&marks[count_place()]) >= i32(most / 10u * 9u)) {
        return false;
    }
    for (var k = 0u; k < 8u; k++) {
        let index = pcg4d(vec4u(seed, k, pane, 77u)).x % most;
        let taken = atomicCompareExchangeWeak(&marks[index * PER_DROP], 0, 1);
        if (taken.exchanged) {
            atomicAdd(&marks[count_place()], 1);
            drops[index].place = vec4f(place, volume, 0.0);
            drops[index].motion = vec4f(0.0, 0.0, shape, melted);
            drops[index].extra = vec4f(0.0, 0.004 * (0.6 + 0.8 * shape), f32(pane), 0.0);
            atomicStore(&marks[index * PER_DROP + 1u], i32(index));
            for (var part = 2u; part < PER_DROP; part++) {
                atomicStore(&marks[index * PER_DROP + part], 0);
            }
            return true;
        }
    }
    return false;
}

fn remove_drop(index: u32) {
    drops[index].place.z = 0.0;
    atomicStore(&marks[index * PER_DROP], 0);
    atomicSub(&marks[count_place()], 1);
    for (var part = 2u; part < PER_DROP; part++) {
        atomicStore(&marks[index * PER_DROP + part], 0);
    }
}

fn pour(index: u32, volume: f32, offset: vec2f) {
    atomicAdd(&marks[index * PER_DROP + 2u], i32(volume * 1e4));
    atomicAdd(&marks[index * PER_DROP + 3u], i32(offset.x * volume * 1e6));
    atomicAdd(&marks[index * PER_DROP + 4u], i32(offset.y * volume * 1e6));
}

fn grid_cell(place: vec2f) -> u32 {
    let cell = clamp(vec2i(floor(place / GRID_CELL)), vec2i(0), vec2i(rules.counts.yz) - 1);
    return u32(cell.y) * rules.counts.y + u32(cell.x);
}

fn grid_list(cell: u32) -> u32 {
    return rules.counts.y * rules.counts.z + cell * CELL_DROPS;
}

// water that lands flows into the largest drop it touches, or is a new one if it can be seen
fn land(seed: u32, pane: u32, place: vec2f, volume: f32, shape: f32) {
    let radius = drop_radius(volume);
    let cell = grid_cell(place);
    let count = min(atomicLoad(&grid[cell]), CELL_DROPS);
    var best = 0xffffffffu;
    var most = 0.0;
    for (var k = 0u; k < count; k++) {
        let other = atomicLoad(&grid[grid_list(cell) + k]);
        let drop = drops[other];
        if (drop.place.z > most && drop.motion.w >= 1.0
            && distance(drop.place.xy, place) < 0.9 * (radius + drop_radius(drop.place.z))) {
            best = other;
            most = drop.place.z;
        }
    }
    if (best != 0xffffffffu) {
        pour(best, volume, place - drops[best].place.xy);
    } else if (volume >= SEEN) {
        add_drop(seed, pane, place, volume, 1.0, shape, true);
    }
}

@compute @workgroup_size(64)
fn spawn(@builtin(global_invocation_id) id: vec3u) {
    let landing = id.x;
    if (landing >= rules.counts.w) {
        return;
    }
    var pane = 0u;
    for (var index = 0u; index < rules.more.y; index++) {
        let range = rules.panes[index].landings;
        if (landing >= range.x && landing < range.x + range.y) {
            pane = index;
        }
    }
    let r = chance(rules.more.x, pane, landing, 0u);
    let corner_size = rules.panes[pane].corner_size;
    let place = corner_size.xy + r.xy * corner_size.zw;
    if (pane_at(place) != pane) {
        return;
    }
    let s = chance(rules.more.x, pane, landing, 1u);
    let seed = pcg4d(vec4u(rules.more.x, pane, landing, 2u)).x;
    // the diameters go as Marshall and Palmer found them
    let diameter = min(rules.rain.x - log(max(r.w, 1e-6)) / max(rules.rain.y, 0.1), 5.0);
    let volume = 0.5235988 * diameter * diameter * diameter;
    let kept = mix(0.55, 0.85, s.x);
    land(seed, pane, place, volume * kept, s.y);
    let forward = rules.panes[pane].splash.xy;
    let flat_share = rules.panes[pane].splash.z;
    let radius = drop_radius(volume * kept);
    let splash = 2u + u32(s.z * 4.0);
    for (var k = 0u; k < splash; k++) {
        let e = chance(rules.more.x, pane, landing, 3u + k);
        let angle = e.x * 6.2831853;
        let way = normalize(vec2f(cos(angle), sin(angle)) + forward * (1.5 * flat_share) + vec2f(1e-5, 0.0));
        let far = radius * (1.3 + 2.5 * e.y) * (1.0 + flat_share);
        land(seed + 101u * (k + 1u), pane, place + way * far, volume * (1.0 - kept) / f32(splash) * mix(0.4, 1.6, e.z), e.w);
    }
}

// ---- moving

@compute @workgroup_size(64)
fn move_drops(@builtin(global_invocation_id) id: vec3u) {
    let index = id.x;
    if (index >= rules.counts.x) {
        return;
    }
    var drop = drops[index];
    if (drop.place.z <= 0.0) {
        return;
    }
    let seconds = rules.step.x;
    let state = u32(atomicLoad(&marks[index * PER_DROP]));
    var place = drop.place.xy;
    let pane = u32(drop.extra.z);
    if (pane_at(place) != pane) {
        remove_drop(index);
        return;
    }
    let seed = pcg4d(vec4u(rules.more.x, pane, index, 9u)).x;

    // the blades: one that goes over the drop takes it along
    var carried = (state >> 1u) & 7u;
    var way = select(-1.0, 1.0, ((state >> 4u) & 1u) != 0u);
    for (var k = 0u; k < 4u; k++) {
        let blade = blade_of(pane, k, place);
        if (carried == k + 1u) {
            // it turned round or stopped, or the drop is past its end: the water stays where it was brought
            if (!blade.there || (blade.before - blade.now) * way <= 0.0) {
                carried = 0u;
            }
        } else if (carried == 0u && blade.there && blade.before != blade.now) {
            let steep = max(length(blade.slope), 1e-6);
            // what it left at the end of its way is not taken back at once
            if (blade.before * blade.now <= 0.0 && abs(blade.before) / steep > 0.0015) {
                carried = k + 1u;
                way = sign(blade.before);
                let r = chance(seed, 5u, index, pane);
                // it doesn't take all of it
                if (drop.place.z > 1.0 && r.x < 0.35) {
                    let left = mix(0.02, 0.08, r.y);
                    if (add_drop(seed ^ 0x9e3779b9u, pane, place, left, 1.0, r.z, false)) {
                        drop.place.z -= left;
                    }
                }
            }
        }
    }

    var velocity = drop.motion.xy;
    let volume = drop.place.z;
    let radius = drop_radius(volume);
    if (carried != 0u) {
        // before the blade by its own size and the lip of the bead
        for (var step = 0; step < 4; step++) {
            let blade = blade_of(pane, carried - 1u, place);
            if (!blade.there) {
                // pushed out at the end of the blade
                carried = 0u;
                break;
            }
            let steep2 = dot(blade.slope, blade.slope);
            if (steep2 < 1e-6) {
                break;
            }
            var delta = blade.slope * ((way * (0.0015 + radius) * sqrt(steep2) - blade.now) / steep2);
            let far = length(delta);
            delta *= min(1.0, 0.03 / max(far, 1e-9));
            place += delta;
            if (far < 1e-5) {
                break;
            }
        }
        velocity = vec2f(0.0);
    } else {
        let weight_rise = rules.panes[pane].weight_rise;
        let flow_rules = rules.panes[pane].flow;
        var force = weight_rise.xy * (1000.0 * GRAVITY * volume * 1e-9);
        let flow = (flow_rules.xy + weight_rise.zw * (max(flow_rules.z, 0.0) * HEAD_ON)) * BOUNDARY;
        let area = 2.0 * radius * (0.364 * radius) * 0.8;
        force += flow * (DRAG_GAIN * 0.6 * area * length(flow));
        let uneven = mix(0.55, 1.45, value_noise(place / 0.003, 3u));
        let hold = TENSION * 2.0 * radius * HOLD * uneven * mix(1.0, 0.3, fresh(place)) * mix(0.85, 1.15, drop.motion.z);
        let pull = length(force);
        var target_velocity = vec2f(0.0);
        if (pull > hold) {
            var direction = force / pull;
            // it bends to the side which holds it less: the wetter one, or where the glass is cleaner
            let side = vec2f(-direction.y, direction.x);
            let offset = max(radius, 0.0015);
            let left = place + side * offset;
            let right = place - side * offset;
            let wetter = fresh(left) - fresh(right);
            let cleaner = value_noise(right / 0.003, 3u) - value_noise(left / 0.003, 3u);
            let wander = value_noise(place / 0.02 + vec2f(17.0 * drop.motion.z), 11u) - 0.5;
            direction = normalize(direction + side * (wetter * 0.6 + cleaner * 0.5 + wander * 0.35));
            target_velocity = direction * min((pull - hold) / (VISCOUS * radius), 1.5);
        }
        velocity += (target_velocity - velocity) * (1.0 - exp(-seconds / select(0.015, 0.05, pull > hold)));
        let moved = velocity * seconds;
        let travel = length(moved);
        if (travel > 1e-7) {
            let next = place + moved;
            wet_path(place, next, 0.4 * radius);
            // it leaves droplets behind and gets thinner; a large one breaks up faster
            drop.extra.x += travel;
            if (drop.extra.x >= drop.extra.y && volume > 1.5) {
                let r = chance(seed, 6u, index, pane);
                let left = clamp(volume * mix(0.01, 0.03, r.x) * (1.0 + volume / 40.0), 0.01, 0.25 * volume);
                let behind = -velocity / max(length(velocity), 1e-6) * ((radius + 1.2 * drop_radius(left)) * 1.05);
                if (add_drop(seed ^ 0x85ebca6bu, pane, place + behind, left, 1.0, r.y, false)) {
                    drop.place.z -= left;
                }
                drop.extra.x = 0.0;
                drop.extra.y = mix(0.002, 0.005, r.z) / (1.0 + volume / 100.0);
            }
            place = next;
        }
        if (rules.step.z <= 0.0) {
            drop.place.z -= seconds * 0.004 * radius * 1000.0;
        }
    }
    if (drop.place.z < LEAST || pane_at(place) != pane) {
        // over the edge it falls off
        remove_drop(index);
        return;
    }
    drops[index].place = vec4f(place, drop.place.z, drop.place.w + seconds);
    drops[index].motion = vec4f(velocity, drop.motion.zw);
    drops[index].extra = drop.extra;
    atomicStore(&marks[index * PER_DROP], i32(1u | (carried << 1u) | select(0u, 16u, way > 0.0)));
}

// ---- flowing together

@compute @workgroup_size(64)
fn clear_grid(@builtin(global_invocation_id) id: vec3u) {
    let row = id.y * rules.counts.y;
    if (id.x < rules.counts.y && id.y < rules.counts.z) {
        atomicStore(&grid[row + id.x], 0u);
    }
}

@compute @workgroup_size(64)
fn fill_grid(@builtin(global_invocation_id) id: vec3u) {
    let index = id.x;
    if (index >= rules.counts.x) {
        return;
    }
    let drop = drops[index];
    if (drop.place.z <= 0.0) {
        return;
    }
    let reach = drop_radius(drop.place.z) * 2.2;
    let size = vec2i(rules.counts.yz);
    let lower = clamp(vec2i(floor((drop.place.xy - reach) / GRID_CELL)), vec2i(0), size - 1);
    var upper = clamp(vec2i(floor((drop.place.xy + reach) / GRID_CELL)), vec2i(0), size - 1);
    upper = min(upper, lower + 5);
    for (var y = lower.y; y <= upper.y; y++) {
        for (var x = lower.x; x <= upper.x; x++) {
            let cell = u32(y * size.x + x);
            let count = atomicAdd(&grid[cell], 1u);
            if (count < CELL_DROPS) {
                atomicStore(&grid[grid_list(cell) + count], index);
            }
        }
    }
}

// each drop looks for the largest of the larger ones it touches
@compute @workgroup_size(64)
fn merge(@builtin(global_invocation_id) id: vec3u) {
    let index = id.x;
    if (index >= rules.counts.x) {
        return;
    }
    let drop = drops[index];
    var best = index;
    if (drop.place.z > 0.0) {
        let radius = drop_radius(drop.place.z);
        let cell = grid_cell(drop.place.xy);
        let count = min(atomicLoad(&grid[cell]), CELL_DROPS);
        var most = drop.place.z;
        for (var k = 0u; k < count; k++) {
            let other = atomicLoad(&grid[grid_list(cell) + k]);
            let there = drops[other];
            let volume = there.place.z;
            if (other == index || volume < most || (volume == most && other > best) || volume <= 0.0
                || there.extra.z != drop.extra.z) {
                continue;
            }
            if (distance(there.place.xy, drop.place.xy) < 0.92 * (radius + drop_radius(volume))) {
                best = other;
                most = volume;
            }
        }
    }
    atomicStore(&marks[index * PER_DROP + 1u], i32(best));
}

@compute @workgroup_size(64)
fn gather(@builtin(global_invocation_id) id: vec3u) {
    let index = id.x;
    if (index >= rules.counts.x) {
        return;
    }
    let into = u32(atomicLoad(&marks[index * PER_DROP + 1u]));
    // one that flows on itself is waited for
    if (into == index || into >= rules.counts.x || u32(atomicLoad(&marks[into * PER_DROP + 1u])) != into) {
        return;
    }
    let drop = drops[index];
    if (drop.place.z <= 0.0 || drops[into].place.z <= 0.0) {
        return;
    }
    let landed = f32(atomicLoad(&marks[index * PER_DROP + 2u])) * 1e-4;
    let moment = vec2f(f32(atomicLoad(&marks[index * PER_DROP + 3u])), f32(atomicLoad(&marks[index * PER_DROP + 4u]))) * 1e-6;
    let volume = drop.place.z + landed;
    let offset = drop.place.xy - drops[into].place.xy;
    atomicAdd(&marks[into * PER_DROP + 2u], i32(volume * 1e4));
    atomicAdd(&marks[into * PER_DROP + 3u], i32((offset.x * volume + moment.x) * 1e6));
    atomicAdd(&marks[into * PER_DROP + 4u], i32((offset.y * volume + moment.y) * 1e6));
    // a blade which carries it carries what it flows into
    let carried = atomicLoad(&marks[index * PER_DROP]) & 0x1e;
    if (carried != 0 && (atomicLoad(&marks[into * PER_DROP]) & 0x0e) == 0) {
        atomicOr(&marks[into * PER_DROP], carried);
    }
    remove_drop(index);
}

@compute @workgroup_size(64)
fn settle(@builtin(global_invocation_id) id: vec3u) {
    let index = id.x;
    if (index >= rules.counts.x) {
        return;
    }
    let gathered = atomicLoad(&marks[index * PER_DROP + 2u]);
    if (gathered == 0) {
        return;
    }
    let moment = vec2f(f32(atomicLoad(&marks[index * PER_DROP + 3u])), f32(atomicLoad(&marks[index * PER_DROP + 4u]))) * 1e-6;
    for (var part = 2u; part < PER_DROP; part++) {
        atomicStore(&marks[index * PER_DROP + part], 0);
    }
    let old = drops[index].place;
    if (old.z <= 0.0) {
        return;
    }
    let volume = old.z + f32(gathered) * 1e-4;
    drops[index].place = vec4f(old.xy + moment / volume, volume, old.w);
    drops[index].motion = vec4f(drops[index].motion.xy * (old.z / volume), drops[index].motion.zw);
}
