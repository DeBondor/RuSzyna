// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/fog_volume.glsl, shaders/vk14/weather_common.glsl,
// shaders/vk14/sky_weather.frag
// Fog, haze and clouds in depth, as the scene sees them: the pictures are made in inject.wgsl, integrate.wgsl, march.wgsl and
// shade.wgsl. Where they are not there each function gives what is seen without them.

@group(1) @binding(1) var<uniform> air_data: AirData;

// the volume at a point of the view and a place along the slices, smoothed over the picture with a cubic spline (four looks of the
// linear filter): a cell is several pixels wide, and the linear filter alone draws shafts of light as steps
fn air_at(uv: vec2f, slice: f32) -> vec4f {
    if (air_data.wind.w < 0.5) {
        return textureSampleLevel(air_map, edge_sampler, vec3f(uv, slice), 0.0);
    }
    let size = vec2f(textureDimensions(air_map).xy);
    let texel = uv * size - 0.5;
    let base = floor(texel);
    let f = texel - base;
    let f2 = f * f;
    let f3 = f2 * f;
    let w0 = (1.0 - 3.0 * f + 3.0 * f2 - f3) / 6.0;
    let w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    let w3 = f3 / 6.0;
    let g0 = w0 + w1;
    let g1 = 1.0 - g0;
    let h0 = (base - 0.5 + w1 / g0) / size;
    let h1 = (base + 1.5 + w3 / g1) / size;
    return g0.y * (g0.x * textureSampleLevel(air_map, edge_sampler, vec3f(h0.x, h0.y, slice), 0.0)
            + g1.x * textureSampleLevel(air_map, edge_sampler, vec3f(h1.x, h0.y, slice), 0.0))
        + g1.y * (g0.x * textureSampleLevel(air_map, edge_sampler, vec3f(h0.x, h1.y, slice), 0.0)
            + g1.x * textureSampleLevel(air_map, edge_sampler, vec3f(h1.x, h1.y, slice), 0.0));
}

// the fog from `near` on, by the formula. Its colour is that of plain_fog
fn air_beyond(direction: vec3f, near: f32, far: f32, haze: f32) -> vec4f {
    if (far <= near) {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    let depth = fog_depth(direction.y, far, haze, frame.fog.z) - fog_depth(direction.y, near, haze, frame.fog.z);
    let through = exp(-max(depth.x + depth.y, 0.0));
    let whole = plain_fog(direction, far, frame.fog.x);
    return vec4f(whole.rgb / max(1.0 - whole.a, 1e-6) * (1.0 - through), through);
}

// rgb: light the air adds on the way from the camera, a: what it lets through. In the place of `plain_fog`. The sky asks with a thinner
// haze than that of the frame, for the rest of it is in its colours
fn volume_fog(direction: vec3f, far: f32, haze: f32) -> vec4f {
    var clip = frame.steady_clip * vec4f(direction, 0.0);
    if (air_data.fog_since.w > 0.5) {
        // where the end of the way was in the view of that time
        clip = air_data.fog_view * vec4f(direction + air_data.fog_since.xyz / max(far, 1.0), 0.0);
    }
    let uv = clip.xy / max(clip.w, 1e-4) * vec2f(0.5, -0.5) + 0.5;
    // while the map of the sky is drawn there is no volume yet
    if (air_data.fog.x < 0.5 || textureDimensions(air_map).x < 2u || clip.w < 0.01 || any(abs(uv - 0.5) > vec2f(0.55))) {
        return plain_fog(direction, far, haze);
    }
    let slices = air_data.fog.w;
    let end = air_data.fog_more.x / clip.w;
    if (haze < frame.fog.x) {
        // the slice past the last one: all of the fog without the clouds in it, which are in the picture of the clouds already
        let volume = air_at(uv, (slices + 0.5) / (slices + 1.0));
        let rest = air_beyond(direction, end, far, haze);
        return vec4f(volume.rgb + volume.a * rest.rgb, volume.a * rest.a);
    }
    let depth = far * clip.w;
    // slice k holds the fog up to its far side
    let slice = log(max((depth + AIR_BIAS) / (air_data.fog.y + AIR_BIAS), 1e-6)) * air_data.fog.z;
    if (slice < 1.0) {
        return mix(vec4f(0.0, 0.0, 0.0, 1.0), air_at(uv, 0.5 / (slices + 1.0)), max(slice, 0.0));
    }
    if (slice < slices) {
        return air_at(uv, (slice - 0.5) / (slices + 1.0));
    }
    let volume = air_at(uv, (slices - 0.5) / (slices + 1.0));
    let rest = air_beyond(direction, end, far, haze);
    return vec4f(volume.rgb + volume.a * rest.rgb, volume.a * rest.a);
}

// share of the sun the clouds let through to a place, in the place of `plain_cloud_shade`. The sun of the frame is dimmed by the cover
// everywhere, so between the clouds this is more than 1
fn volume_cloud_shade(place: vec3f) -> f32 {
    if (air_data.camera.z < 0.5) {
        return plain_cloud_shade(place);
    }
    let average = air_data.shade.x * air_data.shade.y;
    let sun = frame.key_direction.xyz;
    if (air_data.shade_place.w < 0.5 || sun.y < 0.02) {
        return average;
    }
    // the map holds the shade on the ground of the weather: along the ray of the sun to it
    let ground = place.xz - sun.xz * ((air_data.camera.x + place.y) / sun.y);
    let uv = (ground - air_data.shade_place.xy) * air_data.shade_place.z + 0.5;
    let edge = abs(uv - 0.5) * 2.0;
    let fade = smoothstep(0.8, 1.0, max(edge.x, edge.y));
    return mix(textureSampleLevel(cloud_shade_map, edge_sampler, uv, 0.0).r * air_data.shade.y, average, fade);
}

// rgb: light of the clouds times how much of the sky they take, a: what they leave of the sky behind, in the place of
// `plain_clouds`. `pixel` is below 0 when no pixel of the picture is drawn but the map of the sky for reflections
fn volume_clouds(direction: vec3f, pixel: vec2f, behind: vec3f) -> vec4f {
    if (air_data.camera.z < 0.5) {
        return plain_clouds(direction, behind);
    }
    var uv = pixel * frame.size.zw;
    if (pixel.x < 0.0) {
        uv = cloud_map_place(direction);
        let half_texel = 0.5 / f32(textureDimensions(cloud_map).y);
        uv.y = clamp(uv.y, half_texel, 1.0 - half_texel);
    } else if (air_data.clouds_since.w > 0.5) {
        // clouds are too far away for the way the camera went to matter
        let clip = air_data.clouds_view * vec4f(direction, 0.0);
        uv = clip.xy / max(clip.w, 1e-4) * vec2f(0.5, -0.5) + 0.5;
    }
    var cloud = vec4f(0.0);
    if (pixel.x < 0.0) {
        cloud = textureSampleLevel(cloud_map, round_sampler, uv, 0.0);
    } else {
        cloud = textureSampleLevel(cloud_map, edge_sampler, uv, 0.0);
    }
    // the sky behind is evened out as if a flat sheet covered it; these clouds do that themselves, so it is taken back
    let covered = 0.75 * frame.sun_disc.w;
    let even = vec3f(frame.clouds.z * (0.75 + 0.5 * direction.y));
    let clear = max((behind - even * covered) / (1.0 - covered), vec3f(0.0));
    return vec4f(cloud.rgb + cloud.a * (clear - behind), cloud.a);
}
