// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/exposure_histogram.comp,
// shaders/ogl46/exposure_average.comp
// How bright the picture is, and the exposure which follows from that slowly, as an eye does.

struct Rules {
    // seconds since the last picture, correction in steps, the least and the most steps
    pace: vec4f,
    // 1: at once, the exposure when it doesn't follow the picture or 0, -, -
    more: vec4f,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> counts: array<atomic<u32>, 256>;
// the exposure without the correction
@group(0) @binding(2) var<storage, read_write> state: array<f32, 4>;
@group(0) @binding(3) var result: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var<uniform> rules: Rules;

const LEAST = -12.0;
const MOST = 6.0;
const KEY = 0.3;

@compute @workgroup_size(16, 16)
fn count(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(source);
    // the middle of a square of four pixels: a sixteenth of the picture tells its brightness as well as all of it
    let pixel = id.xy * 4u + 2u;
    if (pixel.x >= size.x || pixel.y >= size.y) {
        return;
    }
    let light = dot(textureLoad(source, pixel, 0).rgb, vec3f(0.2126, 0.7152, 0.0722));
    var bin = 0u;
    if (light > 0.000244) {
        bin = u32(clamp((log2(light) - LEAST) / (MOST - LEAST), 0.0, 1.0) * 254.0 + 1.0);
    }
    atomicAdd(&counts[min(bin, 255u)], 1u);
}

@compute @workgroup_size(1)
fn settle() {
    // black pixels don't count
    atomicStore(&counts[0], 0u);
    var total = 0u;
    for (var bin = 1u; bin < 256u; bin++) {
        total += atomicLoad(&counts[bin]);
    }
    // the darkest four tenths and the brightest twentieth don't count: neither a dark cab nor the sun sets the exposure
    let from_ = f32(total) * 0.4;
    let to = f32(total) * 0.95;
    var seen = 0.0;
    var sum = 0.0;
    var weight = 0.0;
    for (var bin = 1u; bin < 256u; bin++) {
        let here = f32(atomicLoad(&counts[bin]));
        let share = max(min(seen + here, to) - max(seen, from_), 0.0);
        seen += here;
        sum += share * ((f32(bin) - 0.5) / 254.0 * (MOST - LEAST) + LEAST);
        weight += share;
        atomicStore(&counts[bin], 0u);
    }
    // a black picture leaves the exposure as it was
    var wanted = select(1.0, state[0], state[0] > 0.0);
    if (weight > 0.0) {
        wanted = KEY / exp2(sum / weight);
    }
    wanted = exp2(clamp(log2(max(wanted, 1e-6)), rules.pace.z, rules.pace.w));
    if (rules.more.y > 0.0) {
        wanted = rules.more.y;
    }
    var now = state[0];
    if (rules.more.x > 0.5 || !(now > 0.0)) {
        now = wanted;
    } else {
        // an eye gets used to bright light faster than to the dark
        let speed = select(1.0, 3.0, wanted < now);
        now = exp2(mix(log2(now), log2(wanted), 1.0 - exp(-rules.pace.x * speed)));
    }
    state[0] = now;
    textureStore(result, vec2i(0), vec4f(now * exp2(rules.pace.y), 0.0, 0.0, 0.0));
}
