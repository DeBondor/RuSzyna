// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/skydome.frag
// Flat clouds with light and shade: a layer of drops in the noise, seen from below.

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
