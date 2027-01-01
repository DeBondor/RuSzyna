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

// what is seen of the sky without the discs; the horizon goes on under it. `pixel` is below 0 for the map of the sky
fn sky_colour(ahead: vec3f, pixel: vec2f) -> vec4f {
    let direction = normalize(vec3f(ahead.x, max(ahead.y, 0.002), ahead.z));
    var colour = clear_sky(direction) + night_sky(direction);
    let covered = frame.sun_disc.w;
    let grey = vec3f(luminance(colour));
    colour = mix(colour, grey, 0.5 * covered);
    let even = vec3f(frame.clouds.z * (0.75 + 0.5 * direction.y));
    colour = mix(colour, even, 0.75 * covered);
    var open = 1.0 - 0.97 * smoothstep(0.7, 1.0, covered);
    if ((frame.flags.x & FLAG_CLOUDS) != 0u) {
        var cloud = vec4f(0.0);
        if (WITH_CLOUDS) {
            cloud = volume_clouds(direction, pixel, colour);
        } else {
            cloud = plain_clouds(direction, colour);
        }
        colour = colour * cloud.a + cloud.rgb;
        open *= cloud.a;
    }
    return vec4f(colour, open);
}

// where a way meets a disc, in its radii: x along the horizon, y up, with the flattening undone
fn on_disc(direction: vec3f, body: vec3f, radius: f32, flat_by: f32) -> vec2f {
    let right = normalize(cross(body, vec3f(0.0, 1.0, 0.0)) + vec3f(1e-6, 0.0, 0.0));
    let offset = (direction - body * dot(direction, body)) / sin(radius);
    return vec2f(dot(offset, right), dot(offset, cross(right, body)) / flat_by);
}

// how much of a pixel is on the disc
fn disc_share(r: f32, radius: f32) -> f32 {
    return clamp((1.0 - r) * radius / max(frame.lens.y, 1e-6) + 0.5, 0.0, 1.0);
}

// how much of what is behind it the moon hides
fn moon_hides(direction: vec3f) -> f32 {
    if (frame.discs.z <= 0.0 || frame.moon.w <= 0.0 || dot(direction, frame.moon.xyz) < 0.99) {
        return 0.0;
    }
    return frame.discs.z * disc_share(length(on_disc(direction, frame.moon.xyz, frame.moon.w, frame.discs.x)), frame.moon.w);
}

const MOON_LIGHT = 1.4;
// radius of the moon in its picture
const MOON_PICTURE = 0.46;

fn moon_disc(direction: vec3f, behind: vec3f) -> vec3f {
    let moon = frame.moon.xyz;
    let radius = frame.moon.w;
    if (radius <= 0.0 || dot(direction, moon) < 0.99) {
        return behind;
    }
    let p = on_disc(direction, moon, radius, frame.discs.x);
    let r = length(p);
    let share = disc_share(r, radius);
    if (share <= 0.0) {
        return behind;
    }
    let right = normalize(cross(moon, vec3f(0.0, 1.0, 0.0)) + vec3f(1e-6, 0.0, 0.0));
    let q = p / max(r, 1.0);
    let seen = sqrt(max(1.0 - dot(q, q), 0.0));
    let normal = q.x * right + q.y * cross(right, moon) - seen * moon;
    // moon dust scatters by the law of Lommel and Seeliger: the full moon is as bright at its edge as in the middle
    let lit = max(dot(normal, frame.sun.xyz), 0.0);
    let light = 2.0 * lit / (lit + max(seen, 1e-3)) + frame.moon_light.w;
    let texels = f32(textureDimensions(light_pictures).x) * MOON_PICTURE * frame.lens.y / radius;
    let face = textureSampleLevel(light_pictures, sky_sampler, 0.5 + vec2f(p.x, -p.y) * MOON_PICTURE, 0, log2(max(texels, 1.0))).rgb;
    // the light of the air is before the moon, so it stays: only the stars are hidden. The original leaves the dark part black
    return behind + pow(face, vec3f(2.2)) * frame.moon_light.rgb * (light * share * MOON_LIGHT);
}

// light of the sun over its disc: weaker and redder towards the edge, for one sees less deep into it there. 1 on the average
const SUN_EDGE = vec3f(0.50, 0.60, 0.75);

fn sun_disc(direction: vec3f) -> vec3f {
    if (dot(direction, frame.sun.xyz) < 0.99) {
        return vec3f(0.0);
    }
    let r = length(on_disc(direction, frame.sun.xyz, frame.sun.w, frame.discs.y));
    let seen = sqrt(max(1.0 - r * r, 0.0));
    return (1.0 - SUN_EDGE * (1.0 - seen)) / (1.0 - SUN_EDGE / 3.0) * disc_share(r, frame.sun.w);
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
    let sky = sky_colour(direction, in.clip.xy);
    var colour = sky.rgb;
    let horizon = smoothstep(-0.005, 0.005, direction.y);
    if (frame.sun_disc.r > 0.0) {
        colour += frame.sun_disc.rgb * sun_disc(direction) * (90.0 * sky.a * horizon);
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
    var colour = sky_colour(direction, vec2f(-1.0)).rgb;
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
    let behind = sky_colour(direction, in.clip.xy).a * (1.0 - moon_hides(direction));
    let fog = fog_along(direction, 40000.0, frame.fog_more.y).a;
    return vec4f(in.light * (exp(-7.0 * r2) * behind * fog), 0.0);
}
