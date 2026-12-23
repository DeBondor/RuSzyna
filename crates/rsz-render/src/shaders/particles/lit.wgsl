// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/particle_light.glsl
// The light a puff as a whole gets, worked out once for each of them: a texel is a puff. It is drawn, not computed, for only programs
// which draw may look into the maps of the shadows.

struct Shown {
    place: vec4f,
    shape: vec4f,
    colour: vec4f,
}

@group(3) @binding(0) var<storage, read> shown: array<Shown>;
@group(3) @binding(1) var<storage, read> draws: array<u32, 8>;

struct Lights {
    // light of the lamps, share of the sun which gets here
    @location(0) lamps: vec4f,
    // where most of the light of the lamps comes from
    @location(1) towards: vec4f,
}

@vertex
fn vs_lit(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(index & 1u) * 4.0 - 1.0, f32(index >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_lit(@builtin(position) pixel: vec4f) -> Lights {
    var out = Lights(vec4f(0.0, 0.0, 0.0, 1.0), vec4f(0.0));
    let index = u32(pixel.x) + 256u * u32(pixel.y);
    if (index >= draws[1]) {
        return out;
    }
    let place = shown[index].place.xyz;
    if (frame.key_direction.w > 0.0) {
        // a puff goes into the shade bit by bit
        let wide = shown[index].place.w * 0.24;
        let none = vec3f(0.0);
        out.lamps.a = 0.25 * (sun_passes(place + vec3f(wide, wide, wide), none) + sun_passes(place + vec3f(-wide, -wide, wide), none)
            + sun_passes(place + vec3f(-wide, wide, -wide), none) + sun_passes(place + vec3f(wide, -wide, -wide), none));
    }
    let clip = frame.clip * vec4f(place, 1.0);
    if (clip.w <= 0.0) {
        return out;
    }
    let to_camera = -normalize(place);
    let entry = clusters[cluster_of(pixel_of(clip), clip.w)];
    for (var number = 0u; number < (entry & 255u); number++) {
        let lamp = lamps[clusters[(entry >> 8u) + number]];
        var light = lamp_in_air(lamp, place);
        if (dot(light, light) < 1e-8) {
            continue;
        }
        if (lamp.cone.z >= 0.0) {
            light *= lamp_passes(i32(lamp.cone.z), place, vec3f(0.0));
        }
        let way = normalize(lamp.place_range.xyz - place);
        light *= 0.5 * phase(dot(-way, to_camera), 0.3);
        out.lamps += vec4f(light, 0.0);
        out.towards += vec4f(way * luminance(light), 0.0);
    }
    return out;
}
