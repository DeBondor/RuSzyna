// SPDX-License-Identifier: MPL-2.0
// Marks in the snow seen from above, in a box around the camera which repeats. Red: no snow lies higher than this over the ground.
// Green: what was pushed up there, below zero. The lower of two marks wins in both.

struct MarkRules {
    // side of the box in metres, half of the side of what is around the camera, metres of a texel
    space: vec4f,
}

@group(0) @binding(0) var<uniform> rules: MarkRules;

const FOOT_LEFT = 0.0;
const FOOT_RIGHT = 1.0;
const TYRE = 2.0;
const WHEEL = 3.0;
const PLOUGH = 4.0;

struct Stroke {
    // from and to along x and z, metres from the middle of the box
    @location(0) from_to: vec4f,
    // half of the width, the kind, metres of snow left, metres pushed up beside it
    @location(1) shape: vec4f,
    // moves the stroke to its place in the box
    @location(2) shift: vec2f,
    // depth of the snow it is made in
    @location(3) deep: f32,
}

struct Corner {
    @builtin(position) clip: vec4f,
    @location(0) place: vec2f,
    @location(1) @interpolate(flat) from_to: vec4f,
    @location(2) @interpolate(flat) shape: vec4f,
    @location(3) @interpolate(flat) deep: f32,
}

fn to_clip(place: vec2f) -> vec4f {
    let share = place / rules.space.x;
    return vec4f(share.x * 2.0 - 1.0, 1.0 - share.y * 2.0, 0.0, 1.0);
}

// the walls of a mark rise so many metres for each metre
const WALL = 2.5;
const PLOUGH_BANK = 1.2;

@vertex
fn vs_mark(@builtin(vertex_index) index: u32, mark: Stroke) -> Corner {
    let run = mark.from_to.zw - mark.from_to.xy;
    let long = length(run);
    let along = select(vec2f(0.0, 1.0), run / max(long, 1e-6), long > 1e-5);
    let across = vec2f(-along.y, along.x);
    let beside = select(mark.shape.w * 3.0, PLOUGH_BANK, mark.shape.y == PLOUGH);
    let wide = mark.shape.x + max(beside, mark.deep / WALL) + 2.0 * rules.space.z;
    let side = f32(index & 1u) * 2.0 - 1.0;
    let end = f32(index >> 1u);
    let place = mix(mark.from_to.xy, mark.from_to.zw, end) + along * ((end * 2.0 - 1.0) * wide) + across * (side * wide);
    return Corner(to_clip(place + mark.shift), place, mark.from_to, mark.shape, mark.deep);
}

@fragment
fn fs_mark(in: Corner) -> @location(0) vec2f {
    // the box repeats: what is farther than half of it belongs to another place
    if (any(abs(in.place) > vec2f(rules.space.y))) {
        discard;
    }
    let texel = rules.space.z;
    let run = in.from_to.zw - in.from_to.xy;
    let long = length(run);
    let along = select(vec2f(0.0, 1.0), run / max(long, 1e-6), long > 1e-5);
    let way = in.place - in.from_to.xy;
    let u = dot(way, along);
    let v = dot(way, vec2f(-along.y, along.x));
    let kind = in.shape.y;
    let half = in.shape.x;
    let left = in.shape.z;
    var outside = 0.0;
    var pattern = 0.0;
    if (kind <= FOOT_RIGHT) {
        // a sole: the heel, the narrow middle, and the ball which leans to the inner side
        let inner = select(-1.0, 1.0, kind == FOOT_RIGHT);
        let share = clamp(u / max(long, 1e-3), 0.0, 1.0);
        let heel = length(vec2f(u, v)) - half * 0.80;
        let ball = length(vec2f((u - long) * 0.75, v - inner * half * 0.12)) - half;
        let middle = max(abs(v - inner * half * 0.06) - half * mix(0.66, 0.86, smoothstep(0.35, 0.9, share)), max(-u, u - long));
        outside = min(min(heel, ball), middle);
        // the tread: bars across, none under the arch
        let bar = smoothstep(0.35, 0.65, abs(fract(u / 0.022) - 0.5) * 2.0);
        pattern = bar * 0.012 * select(1.0, 0.0, share > 0.32 && share < 0.48);
    } else {
        // strokes follow each other, so the ends are cut straight, with a little over them
        let over = max(-u, u - long) - texel;
        outside = max(abs(v) - half, over);
        if (over > 0.0) {
            discard;
        }
        if (kind == TYRE) {
            // blocks of the tread, which lean to both sides
            let block = abs(fract((u + abs(v) * 0.8) / 0.05) - 0.5) * 2.0;
            let groove = 1.0 - smoothstep(0.004, 0.012, abs(abs(v) - half * 0.4));
            pattern = max(smoothstep(0.55, 0.85, block), groove) * 0.010;
        }
    }
    // smaller patterns than the texels take would only make noise
    pattern *= 1.0 - smoothstep(0.02, 0.045, texel);
    if (outside <= 0.0) {
        return vec2f(left + pattern, 0.0);
    }
    let wall = left + outside * WALL;
    var pushed = 0.0;
    if (in.shape.w > 0.0) {
        if (kind == PLOUGH) {
            let t = outside / PLOUGH_BANK;
            pushed = in.shape.w * smoothstep(0.0, 0.35, t) * (1.0 - smoothstep(0.45, 1.0, t));
        } else {
            pushed = in.shape.w * (1.0 - smoothstep(0.0, in.shape.w * 3.0, outside));
        }
    }
    return vec2f(max(wall, left), -pushed);
}

// ---- a rectangle of one value: what comes into the box is empty, and all of it fills while it snows

struct Patch {
    // low and high corner in the box, metres
    @location(0) low_high: vec4f,
    @location(1) value: vec2f,
}

struct Even {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) value: vec2f,
}

@vertex
fn vs_patch(@builtin(vertex_index) index: u32, patch_of: Patch) -> Even {
    let share = vec2f(f32(index & 1u), f32(index >> 1u));
    return Even(to_clip(mix(patch_of.low_high.xy, patch_of.low_high.zw, share)), patch_of.value);
}

@fragment
fn fs_patch(in: Even) -> @location(0) vec2f {
    return in.value;
}
