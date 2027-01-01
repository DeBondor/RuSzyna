// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/dust.glsl, shaders/vk14/mat_normalmap_specgloss.frag
// Dust on the poles and the fittings of the overhead lines, and snow on them in winter. Both lie by the place in the world, so a pole and
// what is bolted to it have one layer. The same by numbers is in rsz-track, catenary/dust.rs; a test compares them.

struct LineDust {
    // the camera in the period of the noise, metres
    origin: vec4f,
    // the colour, and the strength
    colour: vec4f,
    // walls, underneath, contrast, the height without rails
    params: vec4f,
    // gloss, metal, reflection
    params2: vec4f,
    // heights and amounts, two in each
    profile: array<vec4f, 4>,
    snow_colour: vec4f,
    // tops, windward walls, lee, contrast
    snow_params: vec4f,
    // gloss, metal, reflection, the size of a region
    snow_params2: vec4f,
}

@group(1) @binding(23) var<uniform> line_dust: LineDust;

// the noise repeats after so many metres
const DUST_PERIOD = 4096.0;

fn dust_corner(corner: vec3f, period: f32) -> f32 {
    let wrapped = corner - floor(corner / period) * period;
    var v = vec3u(wrapped) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3u(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return f32((v.x ^ v.y ^ v.z) & 0xffffu) / 65535.0;
}

fn dust_noise(place: vec3f, period: f32) -> f32 {
    let cell = floor(place);
    let f = place - cell;
    let u = f * f * (3.0 - 2.0 * f);
    let o = vec2f(0.0, 1.0);
    let low = mix(
        mix(dust_corner(cell, period), dust_corner(cell + o.yxx, period), u.x),
        mix(dust_corner(cell + o.xyx, period), dust_corner(cell + o.yyx, period), u.x), u.y);
    let high = mix(
        mix(dust_corner(cell + o.xxy, period), dust_corner(cell + o.yxy, period), u.x),
        mix(dust_corner(cell + o.xyy, period), dust_corner(cell + o.yyy, period), u.x), u.y);
    return mix(low, high, u.z);
}

// patches from -1 to 1, of 4 m, 1 m and 0.25 m; the finer ones only near the camera
fn dust_patches(place: vec3f, range: f32) -> f32 {
    var medium = 0.5;
    if (range < 160.0) {
        medium = mix(dust_noise(place, DUST_PERIOD), 0.5, smoothstep(90.0, 160.0, range));
    }
    var fine = 0.5;
    if (range < 45.0) {
        fine = mix(dust_noise(place * 4.0, DUST_PERIOD * 4.0), 0.5, smoothstep(25.0, 45.0, range));
    }
    let sum = 0.5 * dust_noise(place * 0.25, DUST_PERIOD * 0.25) + 0.3 * medium + 0.2 * fine;
    return clamp((sum - 0.5) * 2.5, -1.0, 1.0);
}

fn dust_point(index: u32) -> vec2f {
    let pair = line_dust.profile[index / 2u];
    return select(pair.xy, pair.zw, (index & 1u) == 1u);
}

// how much there is so high over the rails
fn dust_at_height(height: f32) -> f32 {
    var last = dust_point(0u);
    if (height <= last.x) {
        return last.y;
    }
    for (var index = 1u; index < 8u; index++) {
        let next = dust_point(index);
        if (height <= next.x) {
            let span = next.x - last.x;
            let share = select(1.0, (height - last.x) / max(span, 1e-4), span > 1e-4);
            return mix(last.y, next.y, share);
        }
        last = next;
    }
    return last.y;
}

// place: from the camera; up: the normal; height: over the rails; scale: the share of the material
fn dust_amount(place: vec3f, up: vec3f, height: f32, scale: f32) -> f32 {
    let side = line_dust.params.x;
    let facing = select(mix(side, line_dust.params.y, -up.y), mix(side, 1.0, up.y), up.y >= 0.0);
    let amount = line_dust.colour.a * scale * facing * dust_at_height(height);
    if (amount <= 0.0) {
        return 0.0;
    }
    var patches = 0.0;
    if (line_dust.params.z > 0.0) {
        patches = dust_patches(line_dust.origin.xyz + place, length(place));
    }
    return clamp(amount * (1.0 + line_dust.params.z * patches), 0.0, 1.0);
}

// bend: 1 / radius of the surface, 1/m
fn line_snow_amount(place: vec3f, up: vec3f, height: f32, bend: f32, scale: f32) -> f32 {
    if (line_dust.snow_colour.w <= 0.0 || scale <= 0.0) {
        return 0.0;
    }
    let world = line_dust.origin.xyz + place;
    // the side the wind came from; the regions fit into the period whole
    let cells = max(1.0, floor(DUST_PERIOD / line_dust.snow_params2.w + 0.5));
    let turn = dust_noise(vec3f(world.x, 0.0, world.z) * (cells / DUST_PERIOD), cells) * 12.566371;
    let level = length(up.xz);
    var windward = 0.0;
    if (level > 1e-3) {
        windward = clamp(dot(up.xz / level, vec2f(cos(turn), sin(turn))), 0.0, 1.0);
    }
    let lee = line_dust.snow_params.z;
    var amount = line_dust.snow_params.x * smoothstep(0.35, 0.9, up.y)
        + level * mix(lee, line_dust.snow_params.y, windward) + max(-up.y, 0.0) * lee;
    // drifts at the ground; the wind sweeps it off high up; thin round parts hold little
    amount *= 1.0 + 0.5 * (1.0 - smoothstep(0.0, 1.0, height));
    amount *= mix(1.0, 0.45, smoothstep(4.0, 7.5, height));
    amount *= mix(1.0, 0.35, smoothstep(8.0, 30.0, bend));
    amount *= 1.0 + line_dust.snow_params.w * dust_patches(world + vec3f(517.0, 0.0, 911.0), length(place));
    return clamp(smoothstep(0.2, 0.55, amount) * line_dust.snow_colour.w * scale, 0.0, 1.0);
}

// how thick the snow lies, metres: lumps, and grains near the camera
fn line_snow_height(place: vec3f, snow: f32) -> f32 {
    if (snow <= 0.0) {
        return 0.0;
    }
    let world = line_dust.origin.xyz + place + vec3f(211.0, 0.0, 389.0);
    let lumps = dust_noise(world * 7.0, DUST_PERIOD * 7.0);
    var grain = 0.5;
    let range = length(place);
    if (range < 12.0) {
        grain = mix(dust_noise(world * 45.0, DUST_PERIOD * 45.0), 0.5, smoothstep(4.0, 12.0, range));
    }
    return 0.012 * snow * (0.5 + 0.4 * lumps + 0.1 * grain);
}
