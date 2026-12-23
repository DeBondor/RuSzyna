// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/water.glsl, shaders/vk14/water_sim.glsl
// What all kernels of the water on the glass share.
//
// The water lies in the pictures of the panes (windscreen/panes.rs), measured in metres: x to the right as seen from outside, y up. The
// drops are caps of balls flat on the glass, 40 degrees at their edge:
// - a drop is held by the line it touches the glass at, and the hold grows with its width while its weight grows with the cube of it. On an upright
//   glass it slides once it is about 7 mm wide. The hold is uneven over the glass, so drops stop and go, and much less where water went lately:
//   the next drops follow and it becomes a stream
// - the air along the glass drags the drops, and a part of the air which meets the glass head on turns up along it: at speed the water goes up
// - drops which touch flow together, with all of their water
// - a drop of rain splashes: most of it stays, the rest is thrown around
// - a blade takes the drops along in front of itself and leaves them at the ends of its way or where the glass ends

struct PaneRules {
    // lower left corner in the pictures, size, metres
    corner_size: vec4f,
    // weight along the pane as a share of the whole; the way air turns to that meets it head on
    weight_rise: vec4f,
    // the air along it, the speed it meets the pane with, that of the rain or snow, m/s
    flow: vec4f,
    // the way splashes go, how flat the rain comes, 1: its field of wipers is in a picture
    splash: vec4f,
    // how far each blade is along its way, -1: there is none; now and in the step before
    phases_now: vec4f,
    phases_before: vec4f,
    // or its two ends, in metres from the lower left corner of the pictures; both the same: there is none
    blades_now: array<vec4f, 4>,
    blades_before: array<vec4f, 4>,
    // the first of its landings, how many
    landings: vec4u,
}

struct GlassRules {
    // size of the pictures in texels, texels of a metre, 1 over that
    size: vec4f,
    // seconds of the step, seconds all steps took, how heavy the rain or snow is, 1: it is snow
    step: vec4f,
    // degrees: of the air, how much warmer the glass is; speed of the train, m/s; share of what falls that gets here
    air: vec4f,
    // least drop of rain that is one of its own, mm; 1 / the mean of what is over that; flakes coming to a square metre of the ground in a second;
    // how fast it falls, m/s
    rain: vec4f,
    // how dirty and how frosted the glass gets, 1: all begins anew
    cover: vec4f,
    // the most drops; cells of the grid across and up; landings
    counts: vec4u,
    // for chance; panes; cells of the cover across and up
    more: vec4u,
    panes: array<PaneRules, 16>,
}

struct Drop {
    // where, mm3 of water (0: there is none), seconds it is there
    place: vec4f,
    // m/s; chance, its shape; 0 to 1 how far a flake has melted (1: water)
    motion: vec4f,
    // metres since it left a droplet behind, metres to the next, its pane
    extra: vec4f,
}

const GRAVITY = 9.81;
// N/m, and the share of it a drop is held by for its width
const TENSION = 0.072;
const HOLD = 0.5;
// N s/m2 for its radius and speed
const VISCOUS = 1.3;
// share of the speed of the air in the slow layer at the glass, and of the air that turns up
const BOUNDARY = 0.3;
const HEAD_ON = 0.35;
// how much harder the air pulls than on a ball of water: `wind_drag_gain` of mat_rain_windscreen.frag. With 1, as the simulation of the original
// has it, water would go up an upright windscreen only at 250 km/h
const DRAG_GAIN = 4.0;
// mm3: less dries at once; a droplet smaller than the second is mist
const LEAST = 0.004;
const SEEN = 0.075;
const GRID_CELL = 0.008;
const CELL_DROPS = 12u;
// texels of the pictures along a cell of the cover, and along one of the wetted paths
const COVER_STEP = 4.0;
const TRAIL_STEP = 2.0;

fn pcg4d(value: vec4u) -> vec4u {
    var v = value * 1664525u + 1013904223u;
    v.x += v.y * v.w;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v.w += v.y * v.z;
    v ^= v >> vec4u(16u);
    v.x += v.y * v.w;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v.w += v.y * v.z;
    return v;
}

fn chance(a: u32, b: u32, c: u32, d: u32) -> vec4f {
    return vec4f(pcg4d(vec4u(a, b, c, d))) * (1.0 / 4294967296.0);
}

fn value_noise(p: vec2f, layer: u32) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let c = vec2u(vec2i(i) + 65536);
    let a = chance(c.x, c.y, layer, 0u).x;
    let b = chance(c.x + 1u, c.y, layer, 0u).x;
    let d = chance(c.x, c.y + 1u, layer, 0u).x;
    let e = chance(c.x + 1u, c.y + 1u, layer, 0u).x;
    return mix(mix(a, b, u.x), mix(d, e, u.x), u.y);
}

// radius of the foot of a drop, metres
fn drop_radius(volume: f32) -> f32 {
    return 0.001 * pow(1.675 * max(volume, 0.0), 1.0 / 3.0);
}

// width of a flake of snow, metres
fn flake_width(volume: f32) -> f32 {
    return 0.006 * pow(max(volume, 0.0), 1.0 / 3.0);
}
