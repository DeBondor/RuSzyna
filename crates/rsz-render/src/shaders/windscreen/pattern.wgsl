// SPDX-License-Identifier: MPL-2.0
// The patterns of snow and frost on glass, made once: 0.25 m of glass which repeats.

@group(0) @binding(0) var pattern_out: texture_storage_2d<rgba8unorm, write>;

// texels, `PATTERN_SIDE` in windscreen/water.rs
const SIDE = 512u;
const LAYERS = 14u;
const PERIOD = 8;

// a grid of random numbers which repeats
fn random_of(cell: vec2i, period: i32, layer: u32) -> vec4f {
    let c = vec2u(((cell % period) + period) % period);
    return chance(c.x, c.y, layer, 0x5b0eu);
}

fn soft_noise(p: vec2f, period: i32, layer: u32) -> f32 {
    let i = vec2i(floor(p));
    let f = p - floor(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(random_of(i, period, layer).x, random_of(i + vec2i(1, 0), period, layer).x, u.x),
               mix(random_of(i + vec2i(0, 1), period, layer).x, random_of(i + vec2i(1, 1), period, layer).x, u.x), u.y);
}

// Lumps of flakes which come one after the other as the snow gets thicker. x: the thickness, 0 to 1, from which there is snow; yz: the tilt of
// what lies on top there
fn snow_at(p: vec2f) -> vec3f {
    var first = 1.0;
    var tilt = vec2f(0.0);
    for (var layer = 0u; layer < LAYERS; layer++) {
        let shift = chance(layer, 1u, 2u, 3u).xy;
        let q = p * f32(PERIOD) + shift;
        let cell = vec2i(floor(q));
        for (var k = 0; k < 9; k++) {
            let other = cell + vec2i(k % 3 - 1, k / 3 - 1);
            let r = random_of(other, PERIOD, layer + 10u);
            let off = q - vec2f(other) - 0.2 - 0.6 * r.xy;
            let angle = atan2(off.y, off.x);
            // the outline of a lump, ragged
            let ragged = 1.0 + 0.22 * sin(angle * 3.0 + r.z * 40.0) + 0.16 * sin(angle * 5.0 + r.x * 60.0)
                + 0.1 * sin(angle * 11.0 + r.y * 90.0);
            let size = mix(0.12, 0.62, r.w * r.w) * ragged;
            let far = length(off) / size;
            if (far >= 1.0) {
                continue;
            }
            // small ones come early, and the edge of a lump a little after its middle
            let order = (f32(layer) + r.z) / f32(LAYERS) * 0.9 + 0.1 * far * far;
            if (order < first) {
                first = order;
                tilt = off / size * far;
            }
        }
    }
    // A layer covers about a third of the glass, so the first ones would hide most of it. Bent like this, the share of the glass with snow
    // is about the number it is asked with
    return vec3f((1.0 - exp(-6.7 * first)) / (1.0 - exp(-6.7)), tilt);
}

// feathers of ice: ridges which branch
fn frost_at(p: vec2f) -> f32 {
    var bend = vec2f(soft_noise(p * 6.0, 6, 40u), soft_noise(p * 6.0 + 3.0, 6, 41u)) - 0.5;
    var sum = 0.0;
    var weight = 0.55;
    for (var octave = 0u; octave < 4u; octave++) {
        let period = 10 << octave;
        let n = soft_noise((p + bend * 0.12) * f32(period) + 0.5, period, 50u + octave);
        let ridge = 1.0 - abs(n * 2.0 - 1.0);
        sum += weight * ridge * ridge;
        weight *= 0.6;
        bend += (vec2f(n) - 0.5) * 0.3;
    }
    return clamp(sum, 0.0, 1.0);
}

@compute @workgroup_size(8, 8, 1)
fn make_pattern(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= vec2u(SIDE))) {
        return;
    }
    let p = (vec2f(id.xy) + 0.5) / f32(SIDE);
    let snow = snow_at(p);
    textureStore(pattern_out, id.xy, vec4f(snow.x, snow.yz * 0.5 + 0.5, frost_at(p)));
}
