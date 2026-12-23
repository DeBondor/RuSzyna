// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/skydome.frag, shaders/ogl46/atmosphere_common.glsl,
// shaders/ogl46/celestialbody.frag, shaders/ogl46/star.vert, shaders/ogl46/star.frag
// The sky behind everything: the air, clouds, the sun, the moon and the stars.

struct Whole {
    @builtin(position) clip: vec4f,
    // x and y of the clip space
    @location(0) at: vec2f,
}

@vertex
fn vs_sky(@builtin(vertex_index) index: u32) -> Whole {
    var out: Whole;
    out.at = vec2f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0);
    // as far as can be
    out.clip = vec4f(out.at, 0.0, 1.0);
    return out;
}

const TABLE = vec2f(80.0, 48.0);
const MOON_COLOUR = vec3f(0.728, 1.077, 1.456);

fn clear_sky(direction: vec3f) -> vec3f {
    let up = clamp(direction.y, 0.0, 1.0);
    let sun = frame.sun.xyz;
    let lengths = length(direction.xz) * length(sun.xz);
    var cosine = 1.0;
    if (lengths > 1e-6) {
        cosine = clamp(dot(direction.xz, sun.xz) / lengths, -1.0, 1.0);
    }
    let place = vec2f(sqrt(max(0.5 - 0.5 * cosine, 0.0)), sqrt(asin(up) / (0.5 * PI)));
    let uv = (place * (TABLE - 1.0) + 0.5) / TABLE;
    let g = frame.sky_more.x;
    let towards = dot(direction, sun);
    let phase = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g) * (1.0 + towards * towards)
        / pow(max(1.0 + g * g - 2.0 * g * towards, 1e-4), 1.5);
    let light = textureSampleLevel(sky_table, sky_sampler, uv, 0, 0.0).rgb
        + textureSampleLevel(sky_table, sky_sampler, uv, 1, 0.0).rgb * phase;
    return clamp(light, vec3f(0.0), vec3f(64.0));
}

fn night_sky(direction: vec3f) -> vec3f {
    let up = clamp(direction.y, 0.0, 1.0);
    let glow = frame.night.rgb / sqrt(max(1.0 - 0.9 * (1.0 - up * up), 0.1));
    let cosine = dot(direction, frame.moon.xyz);
    let shape = 0.75 * (1.0 + cosine * cosine) * (0.55 + 0.9 * (1.0 - up) * (1.0 - up));
    let aureole = 0.06 / pow(max(1.0001 - cosine, 1e-4), 0.75);
    return glow + MOON_COLOUR * (frame.night.w * (shape + aureole));
}

// rgb: light of the clouds times how much of the sky they take, a: what they leave of the sky behind
fn clouds(direction: vec3f, behind: vec3f) -> vec4f {
    let covered = frame.sun_disc.w;
    if (covered < 0.02 || direction.y <= 0.004) {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    // the layer bends down with the earth
    let far = CLOUD_HEIGHT / (direction.y + 0.03);
    let place = direction.xz * far;
    let cover = cloud_cover(place);
    let fade = smoothstep(0.004, 0.10, direction.y);
    if (cover <= 0.0) {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    // thicker towards the sun: that side of the cloud is in its own shade
    let key = frame.key_direction;
    let step = key.xz / max(key.y, 0.25) * 220.0;
    let towards = cloud_cover(place + step) * 0.6 + cloud_cover(place + 2.5 * step) * 0.4;
    let ambient = max(sky_even(), vec3f(0.0)) * 0.75;
    let around = max(dot(direction, key.xyz), 0.0);
    let glow = 0.35 + 1.4 * pow(around, 6.0) * (1.0 - 0.7 * cover);
    let sun = frame.key_colour.rgb * key.w * (0.9 * exp(-2.2 * towards) + 0.12) * glow * (1.0 - 0.5 * covered);
    let grey = mix(1.0, 0.72, cover * (0.4 + 0.6 * covered));
    let even = vec3f(frame.clouds.z * (0.75 + 0.5 * direction.y));
    let light = mix(ambient * grey + sun, even * mix(1.12, 0.86, cover), smoothstep(0.6, 1.0, covered));
    let share = cover * fade * mix(0.92, 1.0, covered);
    // far clouds take the colour of the air
    let colour = mix(behind, light, mix(0.55, 1.0, smoothstep(0.0, 0.3, direction.y)));
    return vec4f(colour * share, 1.0 - share);
}

fn sky_even() -> vec3f {
    return frame.ambient[0].rgb;
}

// what is seen of the sky without the discs; the horizon goes on under it
fn sky_colour(ahead: vec3f) -> vec4f {
    let direction = normalize(vec3f(ahead.x, max(ahead.y, 0.002), ahead.z));
    var colour = clear_sky(direction) + night_sky(direction);
    let covered = frame.sun_disc.w;
    let grey = vec3f(luminance(colour));
    colour = mix(colour, grey, 0.5 * covered);
    let even = vec3f(frame.clouds.z * (0.75 + 0.5 * direction.y));
    colour = mix(colour, even, 0.75 * covered);
    var open = 1.0 - 0.97 * smoothstep(0.7, 1.0, covered);
    if ((frame.flags.x & FLAG_CLOUDS) != 0u) {
        let cloud = clouds(direction, colour);
        colour = colour * cloud.a + cloud.rgb;
        open *= cloud.a;
    }
    return vec4f(colour, open);
}

fn moon_disc(direction: vec3f, behind: vec3f) -> vec3f {
    let moon = frame.moon.xyz;
    let radius = frame.moon.w;
    let along = dot(direction, moon);
    if (along < 0.99 || radius <= 0.0) {
        return behind;
    }
    let offset = (direction - moon * along) / sin(radius);
    let r2 = dot(offset, offset);
    if (r2 >= 1.0) {
        return behind;
    }
    let normal = offset - moon * sqrt(1.0 - r2);
    // moon dust scatters by the law of Lommel and Seeliger: the full moon is as bright at its edge as in the middle
    let lit = max(dot(normal, frame.sun.xyz), 0.0);
    let seen = max(dot(normal, -direction), 0.01);
    let spots = textureSampleLevel(noise_map, noise_sampler, normal.xy * 0.11 + normal.z * 0.07 + 0.3, 0.0).r;
    let shade = mix(0.55, 1.0, smoothstep(0.35, 0.6, spots));
    let light = 2.0 * lit / (lit + seen) * shade;
    let edge = smoothstep(1.0, 0.94, sqrt(r2));
    return behind + vec3f(1.0, 0.97, 0.9) * (light * edge * 1.4);
}

struct SkyDrawn {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
}

@fragment
fn fs_sky(in: Whole) -> SkyDrawn {
    // a point on the ray of the pixel; depth 1 is the near plane
    let spot = frame.unclip * vec4f(in.at, 1.0, 1.0);
    let direction = normalize(spot.xyz / spot.w);
    let sky = sky_colour(direction);
    var colour = sky.rgb;
    let horizon = smoothstep(-0.005, 0.005, direction.y);
    if (frame.sun_disc.r > 0.0) {
        let edge = frame.sun.w;
        let disc = smoothstep(edge, 1.0 - (1.0 - edge) * 0.75, dot(direction, frame.sun.xyz));
        colour += frame.sun_disc.rgb * (disc * 60.0 * sky.a * horizon);
    }
    colour = mix(colour, moon_disc(direction, colour), sky.a * horizon);
    // the haze is in the table of the sky already: only the rest of the fog is laid over it
    let fog = fog_along(direction, 40000.0, frame.fog_more.y);
    colour = colour * fog.a * frame.shade.y + fog.rgb;
    var out: SkyDrawn;
    out.colour = vec4f(min(colour, vec3f(60000.0)), 1.0);
    let now = frame.steady_clip * vec4f(direction, 0.0);
    out.motion = movement(now, (frame.last_clip * vec4f(direction, 0.0)).xyw);
    out.reactive = 0.0;
    return out;
}

// the map of the sky for reflections: around along x, up along y
@fragment
fn fs_sky_map(in: Whole) -> @location(0) vec4f {
    let uv = vec2f(in.at.x * 0.5 + 0.5, 0.5 - in.at.y * 0.5);
    let around = (uv.x - 0.5) * 2.0 * PI;
    let up = uv.y * uv.y * 0.5 * PI;
    let direction = vec3f(sin(around) * cos(up), sin(up), cos(around) * cos(up));
    var colour = sky_colour(direction).rgb;
    let fog = fog_along(direction, 40000.0, frame.fog_more.y);
    colour = colour * fog.a + fog.rgb;
    return vec4f(min(colour, vec3f(64.0)), 1.0);
}

// ---- stars

struct Star {
    @location(0) direction_magnitude: vec4f,
    @location(1) colour_phase: vec4f,
}

struct StarShown {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) light: vec3f,
}

@vertex
fn vs_star(star: Star, @builtin(vertex_index) index: u32) -> StarShown {
    var out: StarShown;
    out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
    let d = star.direction_magnitude.xyz;
    let direction = frame.equator[0].xyz * d.x + frame.equator[1].xyz * d.y + frame.equator[2].xyz * d.z;
    let share = frame.sky_more.z;
    if (direction.y <= 0.0 || share <= 0.0) {
        return out;
    }
    // the light of a low star goes a long way through the air (Kasten and Young 1989)
    let height = degrees(asin(clamp(direction.y, 0.0, 1.0)));
    let air = 1.0 / (direction.y + 0.50572 * pow(height + 6.07995, -1.6364));
    let magnitude = star.direction_magnitude.w + 0.25 * air;
    var flux = 4.0 * pow(10.0, -0.4 * magnitude) * share;
    let wave = sin(frame.time.x * (7.0 + 6.0 * star.colour_phase.w) + star.colour_phase.w * 61.0);
    flux *= 1.0 + 0.25 * wave * clamp(air / 8.0, 0.05, 1.0);
    if (flux < 0.0005) {
        return out;
    }
    let size = 2.5 * clamp(1.0 + 0.4 * log(1.0 + flux), 1.0, 2.5);
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    let centre = frame.clip * vec4f(direction, 0.0);
    out.clip = vec4f(centre.xy + corner * size * frame.size.zw * centre.w, 0.0, centre.w);
    out.at = corner;
    out.light = star.colour_phase.rgb * flux;
    return out;
}

@fragment
fn fs_star(in: StarShown) -> @location(0) vec4f {
    let r2 = dot(in.at, in.at);
    let spot = frame.unclip * vec4f((in.clip.xy * frame.size.zw * 2.0 - 1.0) * vec2f(1.0, -1.0), 1.0, 1.0);
    let direction = normalize(spot.xyz / spot.w);
    let behind = sky_colour(direction).a;
    let fog = fog_along(direction, 40000.0, frame.fog_more.y).a;
    return vec4f(in.light * (exp(-7.0 * r2) * behind * fog), 0.0);
}
