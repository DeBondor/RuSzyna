// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/sky_weather.frag
// What all programs know about clouds, and flat clouds with light and shade: a layer of drops in the noise, seen from below.

// ---- clouds and fog in depth: what the shaders of the scene and those which make their pictures both know (sky_volume/data.rs)

struct CloudLayer {
    // height of the base and of the top over the ground of the weather, how far single clouds stand off the two
    heights: vec4f,
    // cover, extinction in a metre (optical depth of a flat layer), 1 / size of the tile of the shape, how much the edges are eaten
    shape: vec4f,
    // share of the depth the density rises over, share it falls from, variation of the tops, anvil
    profile: vec4f,
    // place of the camera in the tile of the shape, 1 / size of the tile of the cover, stretch along the wind
    place: vec4f,
    // 1 for a flat layer, turn of the layer in the noises, place of the camera in the tile of the cover
    more: vec4f,
}

struct AirData {
    // height of the camera over the ground of the weather, layers, 1 when clouds are drawn, 1 when some reach into the fog
    camera: vec4f,
    // the way the wind blows at the clouds, how strongly the edges are eaten, 1 when the fog of a pixel is smoothed over the cells
    wind: vec4f,
    // middle of the map of the shade from the camera, 1 / its size, 1 when it is there
    shade_place: vec4f,
    // share of the sun all clouds let through on average, the whole sun against the one of the frame, which is dimmed by the cover;
    // light the dust in dry boxes sends aside in a metre
    shade: vec4f,
    // 1 when there is fog in depth; near end, slices per unit of the logarithm, slices
    fog: vec4f,
    // far end, how patchy the fog is, 1 / size of the patches, brightness of the lamps
    fog_more: vec4f,
    // place of the camera in the tile of the patches, 1 when the sun casts shadows into the fog
    fog_place: vec4f,
    layers: array<CloudLayer, 4>,
    // to the clip space the fog was made for, and how far the camera went since; w: 1 when that was in an earlier frame. The same for the
    // clouds of the view
    fog_view: mat4x4f,
    fog_since: vec4f,
    clouds_view: mat4x4f,
    clouds_since: vec4f,
}

// added to the depth before its logarithm, metres: so the first slices are not much thinner than the others
const AIR_BIAS = 10.0;

// how the map of the clouds around the camera is laid out: that of the map of the sky
fn cloud_map_direction(uv: vec2f) -> vec3f {
    let around = (uv.x - 0.5) * 2.0 * PI;
    let up = uv.y * uv.y * 0.5 * PI;
    return vec3f(sin(around) * cos(up), sin(up), cos(around) * cos(up));
}

fn cloud_map_place(direction: vec3f) -> vec2f {
    return vec2f(atan2(direction.x, direction.z) / (2.0 * PI) + 0.5, sqrt(clamp(asin(clamp(direction.y, 0.0, 1.0)) / (0.5 * PI), 0.0, 1.0)));
}

// ---- flat clouds

fn cloud_cover(place: vec2f) -> f32 {
    let p = place + frame.clouds.xy;
    let shape = textureSampleLevel(noise_map, noise_sampler, p / 9000.0, 0.0).r;
    let detail = textureSampleLevel(noise_map, noise_sampler, p / 2300.0 + 0.37, 0.0).g;
    let covered = frame.sun_disc.w;
    // the noise lies between 0 and 1 with a middle of a half; more of it is cloud the more of the sky is covered
    let level = mix(0.86, 0.10, covered);
    return smoothstep(level, level + mix(0.28, 0.42, covered), shape * 0.72 + detail * 0.28);
}

const CLOUD_HEIGHT = 1500.0;

// share of the sun the clouds let through to a place
fn cloud_shadow(place: vec3f) -> f32 {
    if (WITH_CLOUD_SHADE) {
        return volume_cloud_shade(place);
    }
    return plain_cloud_shade(place);
}

fn plain_cloud_shade(place: vec3f) -> f32 {
    let covered = frame.sun_disc.w;
    if ((frame.flags.x & FLAG_CLOUDS) == 0u || covered < 0.02 || frame.key_direction.y < 0.03) {
        return 1.0;
    }
    let way = frame.key_direction.xz / frame.key_direction.y * CLOUD_HEIGHT;
    // the light of the sun is already less by the cover on average: here only the difference
    let cover = cloud_cover(place.xz + way);
    let gap = 1.0 - smoothstep(0.75, 1.0, covered);
    return mix(1.0, 1.35 * (1.0 - 0.85 * cover), gap * smoothstep(0.02, 0.2, covered));
}

// rgb: light of the clouds times how much of the sky they take, a: what they leave of the sky behind
fn plain_clouds(direction: vec3f, behind: vec3f) -> vec4f {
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
