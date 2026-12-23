// SPDX-License-Identifier: MPL-2.0
// Shadows of all lamps, dark places, and light which goes from wall to wall in a cab. Nothing of it is there yet.

// share of the light of a lamp (its number in `lamps`) which gets to a place
fn lamp_shade(lamp: u32, place: vec3f, normal: vec3f) -> f32 {
    return 1.0;
}

// share of the light of the sky and of the sun which gets into a tunnel or a hall
fn darkness(place: vec3f, normal: vec3f) -> vec2f {
    return vec2f(1.0);
}

// the light from all sides on a surface in a cab; `ambient` is that without the effect
fn cab_ambient(s: Surface, ambient: vec3f) -> vec3f {
    return ambient;
}

// rgb: what a surface in a cab mirrors, a: how sure it is
fn cab_reflection(s: Surface, direction: vec3f, roughness: f32) -> vec4f {
    return vec4f(0.0);
}
