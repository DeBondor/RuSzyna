// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/particles_precipitation.comp,
// shaders/vk14/particles_precipitation.vert, shaders/vk14/particles_precipitation.frag. What is over a drop and the splashes are our own.
// Rain, snow and sleet: particles in three boxes around the camera, a small dense one and two larger ones, each repeated along the axes
// of the world. A drop is a streak from where it is to where it was a moment ago as the moving camera saw it.

struct Fall {
    // of rain, then of snow, for each box: how far the wind took them less where the camera is, how far they fell
    offsets: array<vec4f, 6>,
    sizes: vec4f,
    // first drops of the second and the third box, drops, splashes
    counts: vec4u,
    // of the wind less that of the camera, seconds
    velocity: vec4f,
    // from a place around the camera to the picture from above
    cover: mat4x4f,
    // a metre of the way of the drops, and how deep it goes in the picture; 0: there is none
    way: vec4f,
    // place of the camera in the square of the splashes, its side
    square: vec4f,
}

@group(3) @binding(0) var<uniform> fall: Fall;
@group(3) @binding(1) var cover_map: texture_depth_2d;

fn next(state: ptr<function, u32>) -> f32 {
    // pcg
    let mixed = *state * 747796405u + 2891336453u;
    let word = ((mixed >> ((mixed >> 28u) + 4u)) ^ mixed) * 277803737u;
    *state = (word >> 22u) ^ word;
    return f32(*state >> 8u) / 16777216.0;
}

// something is over the place on the way the drops come
fn covered(place: vec3f) -> bool {
    if (fall.way.w <= 0.0) {
        return false;
    }
    let spot = (fall.cover * vec4f(place, 1.0)).xyz;
    if (any(spot.xy <= vec2f(0.0)) || any(spot.xy >= vec2f(1.0))) {
        return false;
    }
    let top = textureLoad(cover_map, vec2i(spot.xy * vec2f(textureDimensions(cover_map))), 0);
    return top + 0.1 * fall.way.w < spot.z;
}

// light of a drop or a flake: what it scatters towards the camera of all the light which gets to it
fn drop_light(place: vec3f, clip: vec4f, forward: f32) -> vec3f {
    let to_camera = -normalize(place);
    let key = frame.key_direction;
    var light = frame.ambient[0].rgb * (AMBIENT_SCALE * frame.shade.y);
    light += frame.key_colour.rgb * (0.5 * SUN_SCALE * key.w * frame.shade.x * phase(dot(-key.xyz, to_camera), forward));
    let entry = clusters[cluster_of(pixel_of(clip), clip.w)];
    let count = min(entry & 255u, 12u);
    for (var number = 0u; number < count; number++) {
        let lamp = lamps[clusters[(entry >> 8u) + number]];
        let way = normalize(lamp.place_range.xyz - place);
        light += lamp_in_air(lamp, place) * (0.5 * phase(dot(-way, to_camera), forward));
    }
    return light;
}

struct DropShown {
    @builtin(position) clip: vec4f,
    // across the streak and along it from the head, its radius, its length, metres
    @location(0) streak: vec4f,
    @location(1) place: vec3f,
    @location(2) @interpolate(flat) colour: vec4f,
    // number of a flake, 0 for a drop
    @location(3) @interpolate(flat) flake: f32,
}

@vertex
fn vs_drop(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> DropShown {
    var out: DropShown;
    out.clip = NOWHERE;
    var state = index * 3u + 0x9E3779B9u;
    let box = select(select(2u, 1u, index < fall.counts.y), 0u, index < fall.counts.x);
    let size = fall.sizes[box];
    let home = vec3f(next(&state), next(&state), next(&state)) * size;
    // rain and snow together are sleet: some of the drops are flakes
    let snow = next(&state) * (frame.weather.x + frame.weather.y) < frame.weather.y;
    // sixteenths of the common speed, so that the way they fell can be kept within sixteen boxes
    let pace = (16.0 + floor(next(&state) * 7.0) - 3.0) / 16.0;
    let own = next(&state);
    var width = select(mix(0.0012, 0.0025, own), mix(0.004, 0.012, own), snow);
    let speed = select(7.0, 1.1, snow);
    let offset = fall.offsets[box + select(0u, 3u, snow)];
    var move_ = fall.velocity.xyz - vec3f(0.0, speed * pace, 0.0);
    var at = home + offset.xyz - vec3f(0.0, offset.w * pace, 0.0);
    if (snow) {
        // the flakes flutter about their way
        let amplitude = mix(0.1, 0.35, next(&state));
        let frequency = mix(vec2f(1.5), vec2f(5.0), vec2f(next(&state), next(&state)));
        let angle = frequency * fall.velocity.w + vec2f(next(&state), next(&state)) * 6.2831853;
        at += vec3f(sin(angle.x), 0.0, sin(angle.y)) * amplitude;
        move_ += vec3f(cos(angle.x) * frequency.x, 0.0, cos(angle.y) * frequency.y) * amplitude;
    }
    let place = (at - floor(at / size) * size) - 0.5 * size;
    var opacity = select(0.5, 0.85, snow);
    // fading at the walls of the box, where they come round, and right at the camera
    let walls = abs(place) / (0.5 * size);
    let far = length(place);
    opacity *= (1.0 - smoothstep(0.7, 1.0, max(max(walls.x, walls.y), walls.z))) * smoothstep(0.15, 0.6, far);
    let clip = frame.clip * vec4f(place, 1.0);
    // far off the sides none of its streak is seen
    if (opacity <= 0.002 || clip.w < 0.1 || any(abs(clip.xy) > vec2f(clip.w * 1.1 + 3.0))) {
        return out;
    }
    if (sheltered(place) || covered(place)) {
        return out;
    }
    var tail = -move_ * select(0.025, 0.01, snow);
    var longest = 3.0;
    if (snow) {
        // drawn as long as its way in the time of a streak, every flake of a storm would be a stripe;
        // near the camera, where its shape is seen, it is hardly longer than wide
        longest = min(min(0.08, 0.03 * far), mix(0.4, 3.0, smoothstep(1.0, 8.0, far)) * width);
    }
    var span = length(tail);
    if (span > longest) {
        tail *= longest / span;
        span = longest;
    }
    // one thinner than a pixel and a half is drawn that wide and as much paler, so that the far ones don't flicker
    let least = 1.5 * pixel_size(clip.w);
    if (width < least) {
        opacity *= max(width / least, 0.06);
        width = least;
    }
    let radius = 0.5 * width;
    let direction = select(vec3f(0.0, -1.0, 0.0), tail / max(span, 1e-6), span > 1e-5);
    var side = cross(direction, normalize(-place));
    side = select(vec3f(1.0, 0.0, 0.0), normalize(side), length(side) > 1e-4);
    let corner = vec2f(f32(vertex & 1u), f32(vertex >> 1u));
    let across = (corner.x * 2.0 - 1.0) * radius;
    let along = mix(-radius, span + radius, corner.y);
    out.place = place + direction * along + side * across;
    out.clip = frame.clip * vec4f(out.place, 1.0);
    out.streak = vec4f(across, along, radius, span);
    out.colour = vec4f(drop_light(place, clip, select(0.6, 0.25, snow)) * select(0.6, 0.9, snow), opacity);
    out.flake = select(0.0, 1.0 + f32(index & 1023u), snow);
    return out;
}

// how much of a flake covers a place of it, in its radii from its middle: a loose clump of a few crystals with six arms each
fn flake_cover(at: vec2f, number: f32, soft: f32) -> f32 {
    let turn = flake_random(number, 0.0);
    let angle = turn.x * 6.2831853;
    let p = vec2f(cos(angle) * at.x - sin(angle) * at.y, sin(angle) * at.x + cos(angle) * at.y);
    var clear = 1.0;
    for (var index = 0; index < 4; index++) {
        let r = flake_random(number, f32(index + 1));
        let d = p - (r.xy * 2.0 - 1.0) * 0.38;
        let size = mix(0.28, 0.5, r.z);
        let far = length(d);
        let theta = select(0.0, atan2(d.y, d.x + 1e-9), far > 1e-6) + r.w * 6.2831853;
        // the outline reaches further along the arms, and they hold more of the ice than the lace between them
        let arms = pow(abs(cos(3.0 * theta)), 6.0);
        let rim = size * (0.72 + 0.28 * arms);
        let body = 1.0 - smoothstep(rim - soft, rim + soft, far);
        let lace = mix(0.35, 1.0, max(arms, 1.0 - smoothstep(0.0, 0.45 * size, far)));
        clear *= 1.0 - body * lace * mix(0.7, 1.0, turn.y);
    }
    return 1.0 - clear;
}

fn flake_random(number: f32, layer: f32) -> vec4f {
    return fract(sin(vec4f(number * 12.9898 + layer * 78.233, number * 39.346 + layer * 11.135, number * 73.156 + layer * 52.235,
                           number * 94.673 + layer * 31.913)) * 43758.5453);
}

@fragment
fn fs_drop(in: DropShown) -> Mixed {
    let along = clamp(in.streak.y, 0.0, in.streak.w);
    let local = vec2f(in.streak.x, in.streak.y - along) / max(in.streak.z, 1e-6);
    var cover = 1.0 - smoothstep(0.35, 1.0, length(local));
    // a flake large enough on the screen is drawn as one
    let pixels = in.streak.z / max(fwidth(in.streak.x), 1e-6);
    if (in.flake > 0.5 && pixels > 3.0) {
        cover = mix(cover, flake_cover(local, in.flake, max(1.5 / pixels, 0.02)), smoothstep(3.0, 8.0, pixels));
    }
    // paler towards its tail
    let alpha = in.colour.a * cover * mix(1.0, 0.4, along / max(in.streak.w, 1e-6));
    if (!(alpha > 0.002)) {
        discard;
    }
    return Mixed(vec4f(through_air(in.colour.rgb, in.place), alpha), alpha);
}

struct SplashShown {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) colour: vec4f,
    // how far it has got, its number
    @location(2) @interpolate(flat) state: vec2f,
}

@vertex
fn vs_splash(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> SplashShown {
    var out: SplashShown;
    out.clip = NOWHERE;
    // each lands anew after a while, somewhere else
    var state = index * 7u + 0x51633E2Du;
    let clock = fall.velocity.w / mix(0.2, 0.34, next(&state)) + next(&state);
    let turn = floor(clock);
    let part = clock - turn;
    state ^= u32(turn) * 0x9E3779B1u;
    // the denser the nearer
    let side = fall.square.w * select(select(0.25, 0.5, (index & 3u) < 3u), 1.0, (index & 3u) == 0u);
    let spread = vec2f(next(&state), next(&state)) * side;
    let flat_place = fract((spread - fall.square.xz) / side) * side - 0.5 * side;
    let start = vec3f(flat_place.x, 0.0, flat_place.y);
    // along the way of the drops to what they meet first
    let spot = (fall.cover * vec4f(start, 1.0)).xyz;
    let size = vec2f(textureDimensions(cover_map));
    let texel = vec2i(spot.xy * size);
    if (any(texel < vec2i(1)) || any(texel >= vec2i(size) - 1)) {
        return out;
    }
    let depth = textureLoad(cover_map, texel, 0);
    if (depth >= 1.0) {
        return out;
    }
    // only on what is level enough
    let slope = max(abs(textureLoad(cover_map, texel + vec2i(1, 0), 0) - depth),
                    abs(textureLoad(cover_map, texel + vec2i(0, 1), 0) - depth)) / fall.way.w;
    if (slope > 0.12) {
        return out;
    }
    let place = start + fall.way.xyz * ((depth - spot.z) / fall.way.w);
    let clip = frame.clip * vec4f(place, 1.0);
    if (clip.w < 0.4 || sheltered(place)) {
        return out;
    }
    let number = next(&state);
    let natural = mix(0.018, 0.045, number);
    let wide = max(natural, 1.2 * pixel_size(clip.w));
    let corner = vec2f(f32(vertex & 1u) * 2.0 - 1.0, f32(vertex >> 1u));
    let right = normalize(vec3f(frame.view[0].x, 0.0, frame.view[2].x) + vec3f(1e-5, 0.0, 0.0));
    let at = place + right * (corner.x * wide) + vec3f(0.0, corner.y * wide * 1.1 + 0.004, 0.0);
    let edge = 1.0 - smoothstep(0.35, 0.5, max(abs(flat_place.x), abs(flat_place.y)) / side);
    let alpha = 0.4 * edge * (1.0 - part) * clamp(natural / wide, 0.1, 1.0);
    if (alpha < 0.01) {
        return out;
    }
    out.clip = frame.clip * vec4f(at, 1.0);
    out.at = corner;
    out.colour = vec4f(drop_light(place + vec3f(0.0, 0.05, 0.0), clip, 0.4) * 0.8, alpha);
    out.state = vec2f(part, number);
    return out;
}

@fragment
fn fs_splash(in: SplashShown) -> Mixed {
    let part = in.state.x;
    // droplets which fly up and apart, and the ring they leave
    var cover = 0.0;
    for (var index = 0; index < 5; index++) {
        let way = (f32(index) - 2.0) * 0.42 + (fract(in.state.y * (7.1 + f32(index) * 3.7)) - 0.5) * 0.3;
        let high = (0.9 - 0.45 * abs(way)) * 4.0 * part * (1.0 - part);
        let off = (in.at - vec2f(way * (0.2 + 0.8 * part), high));
        cover = max(cover, 1.0 - smoothstep(0.02, 0.13, length(off)));
    }
    let ring = abs(length(in.at * vec2f(1.0, 3.5)) - 0.2 - 0.75 * part);
    cover = max(cover, 0.8 * (1.0 - smoothstep(0.0, 0.2, ring)));
    let alpha = in.colour.a * cover;
    if (alpha < 0.004) {
        discard;
    }
    return Mixed(vec4f(in.colour.rgb, alpha), alpha);
}
