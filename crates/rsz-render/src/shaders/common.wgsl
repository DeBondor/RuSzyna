// SPDX-License-Identifier: MPL-2.0
// What every shader of the scene knows about the picture. All places are metres from the camera, in the axes of the world:
// x to the west, y up, z to the north.

struct Frame {
    // to the clip space, with the jitter
    clip: mat4x4f,
    // the same without it
    steady_clip: mat4x4f,
    // that of the last picture, for places from the camera of that time
    last_clip: mat4x4f,
    // from the clip space, with the jitter
    unclip: mat4x4f,
    // to the frame of the camera
    view: mat4x4f,
    // how far the camera went since the last picture
    camera_move: vec4f,
    // width, height, and 1 over them
    size: vec4f,
    // seconds (wrapped), seconds the world went on since the last picture, number of the picture, offset of the mipmap levels
    time: vec4f,
    // place of the camera in a repeating box of 1024 m, and its height over the ground of the fog
    anchor: vec4f,
    // towards the sun or the moon; w: 1 when it is over the horizon
    key_direction: vec4f,
    // its light; w: how bright the scene is
    key_colour: vec4f,
    // the light from all sides, then how it changes with the direction (spherical harmonics, bands 1 and 2)
    ambient: array<vec4f, 9>,
    // the haze: extinction at the ground, 1 / its scale height; the fog on the ground: the same
    fog: vec4f,
    // height the fog on the ground starts to fall off at, extinction of the haze the sky has anyway, whitening, share of the air
    fog_more: vec4f,
    // colour of the far haze by the angle from the sun, 0 to half a turn
    horizon: array<vec4f, 16>,
    // asymmetry of the haze, share of the moon which is lit, share of the stars seen, brightness of the sky
    sky_more: vec4f,
    // rgb: the night sky; w: brightness of the sky the moon lights
    night: vec4f,
    // towards the sun; w: radius of its disc
    sun: vec4f,
    // its colour; w: how much of the sky is covered
    sun_disc: vec4f,
    // towards the moon; w: radius of its disc
    moon: vec4f,
    // its colour through the air; w: light of the earth on its dark part
    moon_light: vec4f,
    // height over width of the discs of the moon and of the sun, whether the moon hides what is behind it
    discs: vec4f,
    // place of the clouds: offset in metres; brightness of an evenly covered sky; how many beams there are
    clouds: vec4f,
    // rain, snow, wetness, snow lying
    weather: vec4f,
    // wind along x and z; height of the snow line; radius the precipitation is drawn in
    wind: vec4f,
    // share of the sun, share of the sky, last exposure is known, share of the bloom
    shade: vec4f,
    // to the maps of the shadows, x and y 0 to 1
    cascades: array<mat4x4f, 4>,
    // squared distance each map ends at
    cascade_far: vec4f,
    // metres of a texel of each map
    cascade_texel: vec4f,
    // to the maps of the shadows of the lamps
    lamp_maps: array<mat4x4f, 8>,
    // tiles in a pixel along x and y, slices per unit of the logarithm of the distance, offset of the slices
    clusters: vec4f,
    // bits of what is switched on, cascades, boxes without rain, layer of the first map of a lamp
    flags: vec4u,
    // the near plane, side of a map of shadows, 1 / side, mipmap levels of the sky map
    misc: vec4f,
    // from the frame of the stars to the world, three columns
    equator: array<vec4f, 3>,
    // from the place to boxes without rain, which reach from -1 to 1
    shelters: array<mat4x4f, 4>,
    // scale of the projection up the picture; the slope of a pixel, so that at a distance d along the view it is d times that wide;
    // the finest level of scene_copy, for whoever reads it with levels; 1 / the radius of the globe up to the camera
    lens: vec4f,
    // small shadows where things touch: length of a ray, how far away there are any, steps towards the sun, steps towards a lamp;
    // lamps a pixel looks to, the part of a step the rays begin with
    contact: vec4f,
    contact_more: vec4f,
    // rows of what takes the white balance of the picture back
    screen_white: array<vec4f, 3>,
}

const FLAG_REFLECTIONS = 1u;
const FLAG_PARALLAX = 2u;
const FLAG_CLOUDS = 4u;
const FLAG_AUTO_EXPOSURE = 8u;
const FLAG_SOFT_SHADOWS = 16u;

const PI = 3.14159265359;
const AMBIENT_SCALE = 0.65;
const SUN_SCALE = 1.5;
const GROUND_ALBEDO = 0.1;

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(4) var shadow_maps: texture_depth_2d_array;
@group(0) @binding(5) var shadow_sampler: sampler_comparison;
@group(0) @binding(6) var sky_map: texture_2d<f32>;
@group(0) @binding(7) var sky_sampler: sampler;
@group(0) @binding(9) var last_exposure: texture_2d<f32>;
@group(0) @binding(10) var noise_map: texture_2d<f32>;
@group(0) @binding(11) var noise_sampler: sampler;
@group(0) @binding(12) var sky_table: texture_2d_array<f32>;
// the face of the moon, and the light of the lamps at the head of a train
@group(0) @binding(16) var light_pictures: texture_2d_array<f32>;

// where a place from the camera lies on the globe: as far along the ground as on the plane of the scenery, and lower by the square of the
// way. Whatever is drawn farther away than some hundred metres goes through it, so things which lie on each other stay so (globe.rs)
fn on_globe(place: vec3f) -> vec3f {
    if (!WITH_GLOBE) {
        return place;
    }
    let curve = frame.lens.w;
    let along = dot(place.xz, place.xz);
    let angle = min(along * curve * curve, 1.0);
    let fall = 0.5 * (1.0 - angle / 12.0);
    let wide = (1.0 - angle / 6.0 * (1.0 - angle / 20.0)) * (1.0 + place.y * curve);
    return vec3f(place.x * wide, place.y * (1.0 - angle * fall) - along * curve * fall, place.z * wide);
}

// a place on the globe with its height over the ground again, for the air, which lies on the globe too
fn off_globe(place: vec3f) -> vec3f {
    if (!WITH_GLOBE) {
        return place;
    }
    return vec3f(place.x, place.y + 0.5 * frame.lens.w * dot(place.xz, place.xz), place.z);
}

fn luminance(colour: vec3f) -> f32 {
    return dot(colour, vec3f(0.2126, 0.7152, 0.0722));
}

// noise of the pixel without a pattern the eye finds (Jimenez 2014)
fn sieve(pixel: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2f(0.06711056, 0.00583715))));
}

fn hash2(p: vec2f) -> vec2f {
    let q = vec3f(p.xyx) * vec3f(0.1031, 0.1030, 0.0973);
    let r = fract(q);
    let s = r + dot(r, r.yzx + 33.33);
    return fract((s.xx + s.yz) * s.zy);
}

// where a place was in the last picture, from where it is now, in shares of the picture
fn movement(now: vec4f, last: vec3f) -> vec2f {
    if (last.z <= 0.0 || now.w <= 0.0) {
        return vec2f(0.0);
    }
    return (last.xy / last.z - now.xy / now.w) * vec2f(0.5, -0.5);
}

// ---- fog, after weather_common.glsl

fn fog_column(height: f32, extinction: f32, rate: f32, shift: f32) -> f32 {
    let above = height - shift;
    if (above <= 0.0) {
        return extinction * height;
    }
    return extinction * (shift + (1.0 - exp(-rate * above)) / rate);
}

// optical depth of the haze and of the fog on the ground along a way
fn fog_depth(up: f32, far: f32, haze: f32, ground: f32) -> vec2f {
    let h0 = frame.anchor.w;
    let h1 = h0 + up * far;
    if (abs(up) * far < 0.5) {
        let h = 0.5 * (h0 + h1);
        return vec2f(haze * exp(-frame.fog.y * max(h, 0.0)),
                     ground * exp(-frame.fog.w * max(h - frame.fog_more.x, 0.0))) * far;
    }
    let a = fog_column(h1, haze, frame.fog.y, 0.0) - fog_column(h0, haze, frame.fog.y, 0.0);
    let b = fog_column(h1, ground, frame.fog.w, frame.fog_more.x) - fog_column(h0, ground, frame.fog.w, frame.fog_more.x);
    return max(vec2f(a, b) / up, vec2f(0.0));
}

fn horizon_colour(direction: vec3f) -> vec3f {
    let sun = frame.sun.xyz;
    let flat_length = length(sun.xz);
    var cosine = 1.0;
    if (flat_length > 1e-4) {
        cosine = clamp(dot(direction, sun) / flat_length, -1.0, 1.0);
    }
    let position = acos(cosine) / PI * 15.0;
    let index = min(u32(position), 14u);
    return mix(frame.horizon[index].rgb, frame.horizon[index + 1u].rgb, position - f32(index));
}

// light of the fog in a direction: `ground` is the share of the fog on the ground, `extinction` how thick it is
fn fog_light(direction: vec3f, ground: f32, extinction: f32) -> vec3f {
    let share = clamp(ground, 0.0, 1.0);
    let around = 0.25 * (frame.horizon[0].rgb + 2.0 * frame.horizon[7].rgb + frame.horizon[15].rgb);
    var colour = mix(horizon_colour(direction), around, 0.9 * share);
    // a thick fog scatters the light many times: it is as bright as a white thing in it
    let thick = smoothstep(0.001, 0.01, extinction) * (1.0 - share);
    let up = frame.key_direction.w;
    let even = frame.ambient[0].rgb * 0.65 + frame.key_colour.rgb * (0.375 * up * max(frame.key_direction.y, 0.0));
    colour = mix(colour, even, thick);
    let towards = max(dot(direction, frame.key_direction.xyz), 0.0);
    colour += frame.key_colour.rgb * (up * 0.5 * max(share, thick) * pow(towards, 200.0));
    colour *= frame.shade.y;
    return mix(colour, vec3f(luminance(colour)), share * frame.fog_more.z);
}

// rgb: light the air adds on a way from the camera, a: what it lets through. All that is seen through air asks for it, the
// transparent things and the sky too
fn fog_along(direction: vec3f, far: f32, haze: f32) -> vec4f {
    if (WITH_AIR) {
        return volume_fog(direction, far, haze);
    }
    return plain_fog(direction, far, haze);
}

// the same from a formula, for air which changes with the height alone
fn plain_fog(direction: vec3f, far: f32, haze: f32) -> vec4f {
    let depth = fog_depth(direction.y, far, haze, frame.fog.z);
    let total = depth.x + depth.y;
    let through = exp(-total);
    // The colour is that of the near part of the way, where most of the light which gets here comes from. So the sky at the
    // horizon and the land before it end in the same colour, though the sky is much farther away.
    let here = fog_depth(0.0, 1.0, frame.fog.x, frame.fog.z);
    let reach = min(far, 3.0 / max(here.x + here.y, 1e-6));
    let near = fog_depth(direction.y, reach, frame.fog.x, frame.fog.z);
    let sum = near.x + near.y;
    let light = fog_light(direction, near.y / max(sum, 1e-6), sum / max(reach, 1e-3));
    return vec4f(light * (1.0 - through), through);
}

// a surface as it is seen through the air between it and the camera
fn through_air(colour: vec3f, on_it: vec3f) -> vec3f {
    let place = off_globe(on_it);
    let far = length(place);
    if (far < 1.0) {
        return colour;
    }
    let direction = place / far;
    // the molecules of the air scatter the blue light the most: far land turns blue
    let rise = direction.y * far / 8000.0;
    var path = far;
    if (abs(rise) > 1e-3) {
        path = far * (1.0 - exp(-rise)) / rise;
    }
    let clear = exp(-vec3f(5.802e-6, 13.558e-6, 33.1e-6) * path * frame.fog_more.w);
    let fog = fog_along(direction, far, frame.fog.x);
    return (colour * clear + horizon_colour(direction) * frame.shade.y * (1.0 - clear)) * fog.a + fog.rgb;
}

// what the air leaves of a light far away
fn air_share(on_it: vec3f) -> f32 {
    let place = off_globe(on_it);
    let far = max(length(place), 1e-3);
    let depth = fog_depth(place.y / far, far, frame.fog.x, frame.fog.z);
    return exp(-(depth.x + depth.y));
}

// the light of a screen whose picture has to be seen as it was drawn, whatever the exposure and the white balance
// (after shaders/vk14/screen_display.glsl)
fn screen_light(picture: vec3f) -> vec3f {
    let exposure = max(textureLoad(last_exposure, vec2i(0), 0).r, 1e-4);
    let light = agx_inverse(clamp(picture, vec3f(0.0), vec3f(1.0)));
    let white = vec3f(dot(frame.screen_white[0].xyz, light), dot(frame.screen_white[1].xyz, light), dot(frame.screen_white[2].xyz, light));
    // a colour may be under 0 here: the white balance brings it back
    return white / (exposure * max(1.0 - frame.shade.w, 0.1));
}
