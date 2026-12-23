// SPDX-License-Identifier: MPL-2.0
// What the picture itself gives to the surfaces in it. Nothing of it is there yet.

// share of the light from all sides which gets to a surface
fn scene_occlusion(s: Surface, spot: Spot) -> f32 {
    return 1.0;
}

// rgb: what is mirrored in a surface from that direction, a: how sure it is; the rest is taken from the sky
fn scene_reflection(s: Surface, pixel: vec2f, direction: vec3f, roughness: f32) -> vec4f {
    return vec4f(0.0);
}
