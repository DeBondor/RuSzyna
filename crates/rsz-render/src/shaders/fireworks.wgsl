// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/common/fireworks.vert, shaders/common/fireworks.frag
// A shell of the fireworks: its trail as it rises, the flash of its burst and the sparks with their trails, all of it worked out of the
// seed, the kind and the age of the shell. It is light added to what is behind it.

struct Shell {
    // where it is let off, from the camera; w: metres of a pixel a metre away
    @location(0) place: vec4f,
    // its age and the time up to the burst, seconds; height of the burst and its radius, metres
    @location(1) shape: vec4f,
    // seed, kind (`ShellKind`)
    @location(2) look: vec2u,
}

struct FireworkShown {
    @builtin(position) clip: vec4f,
    // x across -1 to 1, y along the trail in its half widths; of the flash both -1 to 1
    @location(0) at: vec2f,
    @location(1) place: vec3f,
    // rgb: the light; a: 1 the flash, a round spot, 0 a piece of a trail
    @location(2) colour: vec4f,
}

const CHRYSANTHEMUM = 1u;
const WILLOW = 2u;
const RING = 3u;
const CRACKLE = 4u;
const PALM = 5u;

// the pieces of a trail and the sparks of a burst: `Shell::corners` counts with them
const PIECES = 4u;
const SPARKS = 140u;
const TURN = 6.28318530718;
// how bright they are beside the night
const BRIGHTNESS = 2.6;

fn mixed(seed: u32) -> u32 {
    var x = seed;
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

fn random(state: ptr<function, u32>) -> f32 {
    *state = mixed(*state);
    return f32(*state >> 8u) * (1.0 / 16777216.0);
}

fn random_direction(state: ptr<function, u32>) -> vec3f {
    let y = random(state) * 2.0 - 1.0;
    let angle = random(state) * TURN;
    let side = sqrt(1.0 - y * y);
    return vec3f(cos(angle) * side, y, sin(angle) * side);
}

fn palette(pick: f32) -> vec3f {
    switch u32(pick * 8.0) {
        case 0u: { return vec3f(1.0, 0.03, 0.02); }
        case 1u: { return vec3f(0.04, 0.85, 0.06); }
        case 2u: { return vec3f(0.06, 0.14, 1.0); }
        case 3u: { return vec3f(0.85, 0.88, 1.0); }
        case 4u: { return vec3f(0.55, 0.04, 1.0); }
        case 5u: { return vec3f(1.0, 0.20, 0.02); }
        case 6u: { return vec3f(0.03, 0.75, 0.60); }
        default: { return vec3f(1.0, 0.45, 0.09); }
    }
}

fn nothing() -> FireworkShown {
    return FireworkShown(vec4f(2.0, 2.0, 2.0, 1.0), vec2f(0.0), vec3f(0.0), vec4f(0.0));
}

// a corner of two triangles: x across -1 or 1, y along 0 or 1
fn corner_of(index: u32) -> vec2f {
    let c = index % 6u;
    return vec2f(select(-1.0, 1.0, c == 1u || c == 2u || c == 4u), select(0.0, 1.0, c == 2u || c == 4u || c == 5u));
}

// half the width of a point: not under a pixel, or it would flicker
fn half_width(size: f32, pixel: f32, place: vec3f) -> f32 {
    return max(size, 1.1 * pixel * length(place));
}

// a piece of a trail, turned to the camera; `first`: the end of the trail, which is round
fn trail_piece(index: u32, pixel: f32, head: vec3f, tail: vec3f, size: f32, first: bool, head_colour: vec3f, tail_colour: vec3f) -> FireworkShown {
    let corner = corner_of(index);
    let way = tail - head;
    let reach = length(way);
    var along = vec3f(0.0, -1.0, 0.0);
    if (reach > 1e-3) {
        along = way / reach;
    }
    var side = cross(along, head);
    if (dot(side, side) > 1e-6) {
        side = normalize(side);
    } else {
        side = vec3f(1.0, 0.0, 0.0);
    }
    let width = half_width(size, pixel, head);
    let along_it = mix(select(0.0, -width, first), reach, corner.y);
    let place = head + along * along_it + side * (corner.x * width);
    return FireworkShown(frame.clip * vec4f(place, 1.0), vec2f(corner.x, along_it / width), place,
                         vec4f(mix(head_colour, tail_colour, corner.y) * BRIGHTNESS, 0.0));
}

// the flash of the burst, lighting the smoke around it
fn flash(index: u32, pixel: f32, centre: vec3f, size: f32, colour: vec3f) -> FireworkShown {
    let corner = vec2f(corner_of(index).x, corner_of(index).y * 2.0 - 1.0);
    let right = vec3f(frame.view[0].x, frame.view[1].x, frame.view[2].x);
    let up = vec3f(frame.view[0].y, frame.view[1].y, frame.view[2].y);
    let place = centre + (right * corner.x + up * corner.y) * half_width(size, pixel, centre);
    return FireworkShown(frame.clip * vec4f(place, 1.0), corner, place, vec4f(colour * BRIGHTNESS, 1.0));
}

// where the rising shell is at an age: slower and slower up to the burst, swaying a little
fn rising(shape: vec4f, age: f32, sway: f32) -> vec3f {
    let left = 1.0 - clamp(age / shape.y, 0.0, 1.0);
    return vec3f(1.5 * sin(age * 7.0 + sway) * left, shape.z * (1.0 - left * left), 1.5 * cos(age * 6.0 + sway) * left);
}

struct Burst {
    // how fast the air slows the sparks down, 1/s
    drag: f32,
    // the speed they fall at in the end, m/s
    fall: f32,
    // length of their trails, seconds
    trail: f32,
    // how long they burn, seconds
    shortest: f32,
    longest: f32,
}

fn burst_of(kind: u32) -> Burst {
    switch kind {
        case CHRYSANTHEMUM: { return Burst(1.7, 5.0, 0.45, 1.6, 2.4); }
        case WILLOW: { return Burst(1.2, 9.0, 1.1, 3.2, 4.8); }
        case RING: { return Burst(2.0, 4.0, 0.12, 1.3, 1.7); }
        case CRACKLE: { return Burst(1.8, 5.0, 0.15, 1.6, 3.0); }
        case PALM: { return Burst(1.5, 8.0, 0.8, 2.0, 3.2); }
        default: { return Burst(1.9, 5.0, 0.12, 1.3, 2.1); }
    }
}

// where a spark is so long after the burst; `reach`: how far it would come without falling
fn spark_place(height: f32, reach: vec3f, burst: Burst, time: f32) -> vec3f {
    let gone = 1.0 - exp(-burst.drag * time);
    return vec3f(0.0, height, 0.0) + reach * gone - vec3f(0.0, burst.fall * (time - gone / burst.drag), 0.0);
}

// how far a spark is thrown out, as a share of the radius of the burst
fn spark_reach(look: vec2u, index: u32, state: ptr<function, u32>) -> vec3f {
    if (look.y == RING) {
        // on a circle, tilted the same way for all sparks
        var tilt = mixed(look.x ^ 0x3c6ef372u);
        let axis = random_direction(&tilt);
        let across = normalize(cross(axis, select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), abs(axis.y) < 0.9)));
        let angle = TURN * f32(index) / f32(SPARKS);
        return (across * cos(angle) + cross(axis, across) * sin(angle)) * mix(0.96, 1.0, random(state));
    }
    if (look.y == PALM) {
        // the sparks of a branch go one after another
        var branch = mixed(look.x ^ mixed((index % 12u) + 0x9e3779b9u));
        let thrown = random_direction(&branch);
        let direction = normalize(vec3f(thrown.x, abs(thrown.y) * 0.9 + 0.1, thrown.z));
        let far = mix(0.45, 1.0, random(state));
        return direction * far + random_direction(state) * 0.03;
    }
    // evenly over a ball
    let y = 1.0 - 2.0 * (f32(index) + 0.5) / f32(SPARKS);
    let angle = 2.39996323 * f32(index) + f32(look.x & 1023u);
    let side = sqrt(1.0 - y * y);
    let direction = normalize(vec3f(cos(angle) * side, y, sin(angle) * side) + random_direction(state) * 0.12);
    return direction * mix(0.85, 1.0, random(state));
}

@vertex
fn vs_firework(shell: Shell, @builtin(vertex_index) index: u32) -> FireworkShown {
    let origin = shell.place.xyz;
    let pixel = shell.place.w;
    let shape = shell.shape;
    let kind = shell.look.y;
    var quad = index / 6u;
    // since the burst
    let time = shape.x - shape.y;
    var look = mixed(shell.look.x);
    var first = palette(random(&look));
    let second = palette(random(&look));
    var two_colours = random(&look) < 0.45;
    let sway = random(&look) * TURN;
    if (kind == WILLOW || kind == PALM) {
        first = vec3f(1.0, 0.50, 0.14);
        two_colours = false;
    }

    if (quad == 0u) {
        if (time < 0.0 || time > 0.7) {
            return nothing();
        }
        return flash(index, pixel, origin + vec3f(0.0, shape.z, 0.0), shape.w * 0.6, mix(first, vec3f(1.0), 0.35) * exp(-time * 9.0));
    }
    quad -= 1u;
    if (quad < PIECES) {
        if (time >= 0.0) {
            return nothing();
        }
        let share = f32(quad) / f32(PIECES);
        let next = f32(quad + 1u) / f32(PIECES);
        let ember = vec3f(1.0, 0.55, 0.20) * 0.22;
        return trail_piece(index, pixel, origin + rising(shape, max(shape.x - 0.35 * share, 0.0), sway),
                           origin + rising(shape, max(shape.x - 0.35 * next, 0.0), sway), 0.25, quad == 0u,
                           ember * (1.0 - share), ember * (1.0 - next));
    }
    quad -= PIECES;

    let spark = quad / PIECES;
    let piece = quad % PIECES;
    var state = mixed(shell.look.x ^ mixed(spark * 0x9e3779b9u + 0x632be5abu));
    let burst = burst_of(kind);
    // the great shells burn longer
    let life = mix(burst.shortest, burst.longest, random(&state)) * mix(0.8, 1.2, clamp((shape.w - 25.0) / 70.0, 0.0, 1.0));
    if (spark >= SPARKS || time < 0.0 || time >= life) {
        return nothing();
    }
    var reach = spark_reach(shell.look, spark, &state) * shape.w;
    var colour = first;
    if (two_colours && spark % 4u == 0u) {
        // the heart of the ball in another colour
        reach *= 0.45;
        colour = second;
    }
    let burnt = time / life;
    var light = pow(1.0 - burnt, 1.3) * (1.0 + 2.0 * exp(-time * 6.0));
    colour = mix(colour, vec3f(1.0, 0.95, 0.85), 0.7 * exp(-time * 9.0));
    if (kind == CRACKLE && burnt > 0.45) {
        // the sparks break up: each flashes now and then
        var moment = mixed(state ^ u32(time * 18.0));
        light = select(0.06, 2.2 * (1.0 - burnt) + 0.3, random(&moment) < 0.3);
        colour = vec3f(1.0, 0.85, 0.60);
    }
    let trail = min(burst.trail, time) / f32(PIECES);
    let share = 1.0 - f32(piece) / f32(PIECES);
    let next = 1.0 - f32(piece + 1u) / f32(PIECES);
    return trail_piece(index, pixel, origin + spark_place(shape.z, reach, burst, time - trail * f32(piece)),
                       origin + spark_place(shape.z, reach, burst, time - trail * f32(piece + 1u)), 0.3 + 0.004 * shape.w, piece == 0u,
                       colour * (light * share * share), colour * (light * next * next));
}

@fragment
fn fs_firework(in: FireworkShown) -> @location(0) vec4f {
    // a trail fades to its sides and past its round end (y below 0), the flash all around
    let off = vec2f(in.at.x, select(min(in.at.y, 0.0), in.at.y, in.colour.a > 0.5));
    let glow = max(exp(-4.5 * dot(off, off)) - 0.011, 0.0);
    return vec4f(in.colour.rgb * (glow * air_share(in.place)), 0.0);
}
