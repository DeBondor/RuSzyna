// SPDX-License-Identifier: MPL-2.0
// In the place of the files `surface.wgsl` of picture, ground and lamps for cards which take too few textures for the effects
// (`Gpu::takes_effects`): the same functions, which give what is seen without them. A test compares the heads of the functions.

fn scene_occlusion(s: Surface, spot: Spot) -> f32 {
    return 1.0;
}

fn scene_reflection(s: Surface, pixel: vec2f, direction: vec3f, roughness: f32) -> vec4f {
    return vec4f(0.0);
}

fn contact_of_sun(place: vec3f, normal: vec3f, pixel: vec2f) -> f32 {
    return 1.0;
}

fn contact_of_lamp(place: vec3f, normal: vec3f, light: vec3f, far: f32, pixel: vec2f) -> f32 {
    return 1.0;
}

fn ground_cover(given: Surface, spot: Spot) -> Surface {
    return plain_cover(given, spot);
}

fn lamp_shade(lamp: u32, place: vec3f, normal: vec3f) -> f32 {
    return 1.0;
}

fn darkness(place: vec3f, normal: vec3f) -> vec2f {
    return vec2f(1.0);
}

fn cab_share(place: vec3f) -> f32 {
    return 0.0;
}

fn cab_ambient(s: Surface, ambient: vec3f) -> vec3f {
    return ambient;
}

fn cab_reflection(s: Surface, direction: vec3f, roughness: f32) -> vec4f {
    return vec4f(0.0);
}
