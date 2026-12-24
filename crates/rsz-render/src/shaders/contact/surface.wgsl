// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/light_common.glsl (contact_shadow, contact_shadow_lamp)
// Small shadows where things touch, found by a short ray through the depth of the picture.

// share of a light kept off a surface by what lies at most `reach` metres before it on the way `light`, 0 to 1. The ray begins a pixel
// and a half off the visible side of the surface: the depth there, taken anywhere within a pixel, stays behind the ray on a level
// surface, so that it does not shade itself. What is nearer than the ray by more than the thickness is something in front of it, which it
// passes behind
fn contact_shadow(place: vec3f, normal: vec3f, light: vec3f, reach: f32, steps: f32, pixel: vec2f) -> f32 {
    let range = frame.contact.y;
    let fade = 1.0 - smoothstep(range * 0.75, range, length(place));
    // "not greater" is also true for a normal which is no number
    if (fade <= 0.0 || reach <= 0.0 || steps < 1.0 || !(dot(normal, light) > 0.0)) {
        return 0.0;
    }
    let size = vec2f(textureDimensions(scene_depth));
    let near = frame.misc.x;
    let distance = dot(vec3f(frame.clip[0].w, frame.clip[1].w, frame.clip[2].w), place);
    let wide = distance * frame.lens.y;
    let start = frame.clip * vec4f(place + normal * (wide * 1.5), 1.0);
    let way = frame.clip * vec4f(light * reach, 0.0);
    let thickness = 0.3 + wide * 4.0;
    let bias = wide * 0.5;
    // neighbours begin at different places of a step, which turns bands into noise
    let part = fract(sieve(pixel) + frame.contact_more.y);
    for (var index = 0.0; index < steps; index += 1.0) {
        // the steps get longer: what matters here lies near, and the original goes over a knob of two centimetres with its even ones
        let even = (index + part) / steps;
        let t = even * even;
        let clip = start + way * t;
        if (clip.w <= near) {
            break;
        }
        let at = clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5;
        if (any(at < vec2f(0.0)) || any(at > vec2f(1.0))) {
            break;
        }
        let depth = textureLoad(scene_depth, vec2i(min(at * size, size - 1.0)), 0);
        if (depth <= 0.0) {
            continue;
        }
        let nearer = clip.w - near / depth;
        if (nearer > bias && nearer < thickness) {
            return fade * (1.0 - smoothstep(0.6, 1.0, t));
        }
    }
    return 0.0;
}

// what is left of the light of the sun or the moon
fn contact_of_sun(place: vec3f, normal: vec3f, pixel: vec2f) -> f32 {
    return 1.0 - contact_shadow(place, normal, frame.key_direction.xyz, frame.contact.x, frame.contact.z, pixel);
}

// what is left of the light of a lamp `far` metres away. The ray goes at most half of the way, so that a lamp is not shaded by its own
// housing
fn contact_of_lamp(place: vec3f, normal: vec3f, light: vec3f, far: f32, pixel: vec2f) -> f32 {
    return 1.0 - contact_shadow(place, normal, light, min(frame.contact.x, far * 0.5), frame.contact.w, pixel);
}
