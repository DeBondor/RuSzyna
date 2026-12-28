// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/water_snow.comp; mist, frost and dirt are our own
// What covers the glass besides drops, in cells of a few millimetres: snow with the water it melts into, the mist of the finest droplets,
// frost and dirt. A step reads one map and writes the other, so that a cell sees its neighbours as they were.
//
// - wet and heavy snow slides down, loose snow is blown along the glass, water runs down as a film; what goes over the edge falls off
// - a blade takes the snow and the mist it goes over, a little stays; wet dirt goes too, frost is only scratched
// - now and then thick snow lets go in a slab and slides off
// - flakes land as many as come at the glass; the dry ones bounce off a fast train
// - the glass is a little warmer than the air: snow melts there, water dries, or freezes when it is cold

@group(0) @binding(0) var<uniform> rules: GlassRules;
// Snow (mm), mist and frost, water (mm) and how packed the snow is, dirt. In a hundredth of a second the snow grows by less than half a
// float of it has, so it has a whole one: else a game with many pictures a second would have none on its glass
@group(0) @binding(1) var<storage, read> before_map: array<vec4u>;
@group(0) @binding(2) var<storage, read_write> after_map: array<vec4u>;
@group(0) @binding(3) var<storage, read> trail: array<u32>;
@group(0) @binding(4) var wiper_map: texture_2d<f32>;
@group(0) @binding(5) var pane_map: texture_2d<u32>;
// red: mist, green: snow, blue: frost, alpha: dirt
@group(0) @binding(6) var cover_out: texture_storage_2d<rgba8unorm, write>;

// water in a mm of snow, mm: fresh flakes and those pressed by a blade
const FRESH = 0.1;
const PACKED = 0.4;
const FLAKE_MEAN: f32 = 1.03;
// snow comes at a glass turned away from it too, m/s; the most of the speed that counts
const EDDIES = 0.6;
const FACING_MOST = 6.0;
const FALL_SHARE = 1.5;
const MOST_SNOW = 40.0;

struct Cover {
    snow: f32,
    water: f32,
    packing: f32,
    mist: f32,
    frost: f32,
    dirt: f32,
}

const NOTHING = Cover(0.0, 0.0, 0.0, 0.0, 0.0, 0.0);

fn cells() -> vec2i {
    return vec2i(rules.more.zw);
}

fn pane_of(cell: vec2i) -> u32 {
    if (any(cell < vec2i(0)) || any(cell >= cells())) {
        return 16u;
    }
    let found = textureLoad(pane_map, cell, 0).r;
    return select(found - 1u, 16u, found == 0u);
}

fn cover_at(cell: vec2i, pane: u32) -> Cover {
    if (pane >= 16u || pane_of(cell) != pane || rules.cover.z > 0.5) {
        return NOTHING;
    }
    let packed = before_map[u32(cell.y * cells().x + cell.x)];
    let film = unpack2x16unorm(packed.y);
    let wet = unpack2x16float(packed.z);
    return Cover(bitcast<f32>(packed.x), wet.x, wet.y, film.x, film.y, bitcast<f32>(packed.w));
}

fn cell_size() -> f32 {
    return COVER_STEP * rules.size.w;
}

fn off_line(place: vec2f, line: vec4f) -> f32 {
    let along = line.zw - line.xy;
    return dot(place - line.xy, vec2f(-along.y, along.x)) / max(length(along), 1e-4);
}

fn on_line(place: vec2f, line: vec4f) -> bool {
    let along = line.zw - line.xy;
    let share = dot(place - line.xy, along) / max(dot(along, along), 1e-8);
    return share >= 0.0 && share <= 1.0;
}

// whether a blade went over the cell in the step
fn crossed(cell: vec2i, pane: u32) -> bool {
    let place = (vec2f(cell) + 0.5) * cell_size();
    for (var k = 0u; k < 4u; k++) {
        var before = 0.0;
        var now = 0.0;
        if (rules.panes[pane].splash.w > 0.5) {
            let here = textureLoad(wiper_map, cell, 0)[k];
            let phases = vec2f(rules.panes[pane].phases_before[k], rules.panes[pane].phases_now[k]);
            if (here < 0.002 || any(phases < vec2f(0.0))) {
                continue;
            }
            before = here - phases.x;
            now = here - phases.y;
        } else {
            let to = rules.panes[pane].blades_now[k];
            let old = rules.panes[pane].blades_before[k];
            if (all(to.xy == to.zw) || !(on_line(place, to) || on_line(place, old))) {
                continue;
            }
            before = off_line(place, old);
            now = off_line(place, to);
        }
        if (before != now && before * now <= 0.0) {
            return true;
        }
    }
    return false;
}

// how snow (xy) and water (zw) move, cells a second
fn motion_of(c: Cover, pane: u32) -> vec4f {
    if (c.snow <= 0.001 && c.water <= 0.001) {
        return vec4f(0.0);
    }
    let slope = rules.panes[pane].weight_rise.xy;
    let air = rules.panes[pane].flow.xy;
    let density = mix(FRESH, PACKED, c.packing);
    let wet = c.water / (c.water + c.snow * density + 1e-4);
    let slide = 0.03 * smoothstep(0.25, 0.7, wet) * smoothstep(2.0, 8.0, c.snow);
    let blow = 0.0005 * smoothstep(10.0, 25.0, length(air)) * (1.0 - c.packing) * (1.0 - smoothstep(0.1, 0.3, wet))
        * (1.0 - smoothstep(0.08, 0.25, c.snow));
    let film = 1.0 - smoothstep(0.5, 3.0, c.snow);
    let water = (slope * (0.02 * smoothstep(0.03, 0.15, c.water)) + air * (0.002 * smoothstep(0.03, 0.1, c.water))) * film;
    return vec4f(slope * slide + air * blow, water) / cell_size();
}

const SIDES = array<vec2i, 4>(vec2i(1, 0), vec2i(-1, 0), vec2i(0, 1), vec2i(0, -1));

// ---- slabs of snow which slide off

const SLAB_EVERY = 3.0;
const SLAB_PERIOD = 10.0;
const SLAB_SLIDE = 1.2;
// metres
const SLAB_CELL = 0.11;

fn slides_off(cell: vec2i, pane: u32, glass: f32) -> bool {
    let down = rules.panes[pane].weight_rise.xy;
    if (dot(down, down) < 0.06) {
        return false;
    }
    let way = normalize(down);
    let place = (vec2f(cell) + 0.5) * cell_size();
    let period = u32(floor(rules.step.y / SLAB_PERIOD));
    let t = rules.step.y - f32(period) * SLAB_PERIOD;
    let here = floor(place / SLAB_CELL);
    let area = rules.panes[pane].corner_size.zw;
    let odds = SLAB_PERIOD / SLAB_EVERY / max(area.x * area.y / (SLAB_CELL * SLAB_CELL), 1.0) * mix(0.4, 1.0, smoothstep(-6.0, 0.0, glass));
    for (var k = 0; k < 9; k++) {
        let slab = here + vec2f(f32(k % 3 - 1), f32(k / 3 - 1));
        let key = vec2u(vec2i(slab) + 64);
        let draw = chance(key.x, key.y + 977u * pane, period, 0x51abu);
        if (draw.x >= odds) {
            continue;
        }
        let form = chance(key.x, key.y + 977u * pane, period, 0x51acu);
        let progress = (t - form.w * (SLAB_PERIOD - SLAB_SLIDE)) / SLAB_SLIDE;
        if (progress < 0.0 || progress > 1.0) {
            continue;
        }
        let centre = (slab + 0.2 + 0.6 * form.xy) * SLAB_CELL;
        let radius = mix(0.5, 0.9, form.z) * SLAB_CELL;
        let off = place - centre;
        let ragged = radius * mix(0.7, 1.15, value_noise(place / 0.022, 0x5a1bu + pane));
        if (length(off) < ragged && dot(off, way) < mix(-1.2, 1.2, progress * progress) * radius
            && cover_at(vec2i(floor(centre / cell_size())), pane).snow >= mix(0.4, 2.5, draw.y)) {
            return true;
        }
    }
    return false;
}

@compute @workgroup_size(8, 8, 1)
fn cover_step(@builtin(global_invocation_id) id: vec3u) {
    let cell = vec2i(id.xy);
    if (any(cell >= cells())) {
        return;
    }
    let index = id.y * u32(cells().x) + id.x;
    let pane = pane_of(cell);
    if (pane >= 16u) {
        after_map[index] = vec4u(0u);
        textureStore(cover_out, cell, vec4f(0.0));
        return;
    }
    let seconds = rules.step.x;
    var c = cover_at(cell, pane);
    let edge_place = (vec2f(cell) + 0.5) * cell_size() - rules.panes[pane].corner_size.xy;
    if (rules.cover.z > 0.5) {
        c.dirt = rules.cover.x;
        c.frost = rules.cover.y;
    }

    // what goes from cell to cell
    let own = motion_of(c, pane);
    let out_shares = min(abs(own) * seconds, vec4f(0.45));
    var snow = c.snow * (1.0 - out_shares.x - out_shares.y);
    var water = c.water * (1.0 - out_shares.z - out_shares.w);
    var packing = c.packing * snow;
    for (var k = 0; k < 4; k++) {
        let side = SIDES[k];
        let other = cover_at(cell + side, pane);
        if (other.snow <= 0.001 && other.water <= 0.001) {
            continue;
        }
        let motion = motion_of(other, pane);
        let shares = min(abs(motion) * seconds, vec4f(0.45));
        // the axis the neighbour lies on, and whether it moves this way along it
        let along = select(motion.yw, motion.xz, side.x != 0) * f32(side.x + side.y);
        let share = select(shares.yw, shares.xz, side.x != 0) * step(along, vec2f(-1e-9));
        snow += other.snow * share.x;
        packing += other.snow * share.x * other.packing;
        water += other.water * share.y;
    }
    c.snow = max(snow, 0.0);
    c.water = max(water, 0.0);
    c.packing = select(0.0, clamp(packing / max(snow, 1e-4), 0.0, 1.0), snow > 1e-4);

    let speed = rules.air.z;
    let glass = rules.air.x + rules.air.y / (1.0 + speed / 10.0);
    let falls = rules.step.z * rules.air.w;
    let rains = falls * (1.0 - rules.step.w);
    if (crossed(cell, pane)) {
        let left = min(c.snow * 0.03, 0.03);
        let trace = min((c.snow - left) * mix(FRESH, PACKED, c.packing) * 0.08, 0.015) * smoothstep(-1.0, 1.0, glass);
        // dirt goes with the water, dry it is only smeared
        let wet = clamp(c.mist * 2.0 + c.water * 4.0 + c.snow, 0.0, 1.0);
        c.dirt *= mix(0.96, 0.45, wet);
        c.frost *= mix(0.93, 0.6, smoothstep(-3.0, 1.0, glass));
        c.snow = left;
        c.water = c.water * 0.1 + trace;
        c.mist *= 0.04;
    }
    if (c.snow > 0.3 && slides_off(cell, pane, glass)) {
        c.snow *= 0.05;
    }

    // what lands
    var lands = false;
    let area = cell_size() * cell_size();
    var density = mix(FRESH, PACKED, c.packing);
    if (rules.step.w > 0.5 && falls > 0.0) {
        let wet = c.water / (c.water + c.snow * density + 1e-4);
        let dry = (1.0 - smoothstep(0.1, 0.4, wet)) * (1.0 - smoothstep(-3.0, 0.0, rules.air.x)) * (1.0 - smoothstep(0.05, 0.3, c.snow));
        let facing = min(max(rules.panes[pane].flow.w, 0.0), FACING_MOST) + EDDIES;
        let landings = rules.rain.z * FALL_SHARE / max(rules.rain.w, 0.1) * facing * area * seconds
            * (1.0 - 0.15 * smoothstep(5.0, 25.0, speed) * dry);
        // The original lets whole flakes land in single cells, which its sprites hide. The lumps of the pattern take their place here, so
        // the snow comes evenly, only thicker in some spots than in others
        if (landings > 0.0) {
            let thicker = 0.5 + value_noise(edge_place / 0.021, 0x5e1u + pane);
            let volume = landings * FLAKE_MEAN * thicker;
            let melting = 0.5 * smoothstep(-4.0, 0.5, rules.air.x);
            let added = volume * (1.0 - melting) / FRESH / (area * 1e6);
            c.water += volume * melting / (area * 1e6);
            c.packing *= c.snow / (c.snow + added);
            c.snow += added;
            lands = true;
        }
    }

    // melting, freezing, drying
    let frozen = min(c.water, 0.02 * smoothstep(0.0, -2.0, glass) * seconds);
    if (frozen > 0.0) {
        let ice = frozen / PACKED;
        c.packing = (c.packing * c.snow + ice) / max(c.snow + ice, 1e-4);
        c.snow += ice;
        c.water -= frozen;
    }
    density = mix(FRESH, PACKED, c.packing);
    let melted = min(0.0002 * max(glass, 0.0) * seconds, c.snow * density);
    c.snow = clamp(c.snow - melted / max(density, 1e-3), 0.0, MOST_SNOW);
    let film = c.water * (1.0 - smoothstep(0.5, 3.0, c.snow));
    c.water = min(max(c.water + melted - (0.0004 + 0.15 * film) * seconds, 0.0), 4.0);
    // what is hardly anything goes, but not while more comes: the first of it is always so thin
    if (c.snow < 0.002 && !lands) {
        c.snow = 0.0;
        c.packing = 0.0;
    }

    // the finest droplets: in any rain they fill the glass, in a light one more slowly. Streams wash them away
    // It takes 12 s of the heaviest rain while the train stands, whichever way the glass looks, and less the faster rain comes at it
    let facing_rain = clamp(1.0 + rules.panes[pane].flow.w / 7.0, 0.3, 6.0);
    c.mist = min(c.mist + rains * facing_rain * seconds / 12.0 * mix(0.7, 1.3, chance(index, 3u, 5u, 7u).x), 1.0);
    if (rains <= 0.0) {
        c.mist = max(c.mist - seconds * (0.012 + 0.0015 * max(glass, 0.0)), 0.0);
    }
    let scale = COVER_STEP / TRAIL_STEP;
    let wide = i32(rules.size.x / TRAIL_STEP);
    var washed = 0.0;
    for (var k = 0; k < 4; k++) {
        let at = vec2i(vec2f(cell) * scale) + vec2i(k & 1, k >> 1u);
        let value = trail[u32(at.y * wide + at.x)];
        if (value != 0u) {
            let age = max(rules.step.y - f32((value >> 8u) - 1u) * 0.5, 0.0);
            washed += 0.25 * f32(value & 255u) / 255.0 * exp(-age / 2.0);
        }
    }
    c.mist *= 1.0 - 0.9 * clamp(washed * 1.6, 0.0, 1.0);

    // frost grows from the edges, and no farther than it is cold enough for
    let size = rules.panes[pane].corner_size.zw;
    let to_edge = min(min(edge_place.x, size.x - edge_place.x), min(edge_place.y, size.y - edge_place.y));
    let wanted = rules.cover.y * mix(0.55, 1.0, exp(-to_edge / 0.12)) * smoothstep(1.0, -1.0, glass);
    if (c.frost < wanted) {
        c.frost = min(c.frost + seconds / 45.0, wanted);
    }
    c.frost = max(c.frost - seconds * 0.02 * max(glass, 0.0), 0.0);

    // dirt comes with the kilometres and is washed off by the rain where nothing wipes it, slowly
    if (c.dirt < rules.cover.x) {
        c.dirt = min(c.dirt + seconds * speed / 40000.0, rules.cover.x);
    }
    c.dirt = max(c.dirt - seconds * 0.002 * rains * facing_rain, 0.0);

    after_map[index] = vec4u(bitcast<u32>(c.snow), pack2x16unorm(vec2f(c.mist, c.frost)),
                             pack2x16float(vec2f(c.water, c.packing)), bitcast<u32>(c.dirt));
    let level = 1.0 - exp(-c.snow / 1.6);
    textureStore(cover_out, cell, vec4f(max(c.mist, min(c.water * 3.0, 0.6)), level, c.frost, c.dirt));
}
