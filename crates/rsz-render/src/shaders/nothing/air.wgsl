// SPDX-License-Identifier: MPL-2.0
// In the place of effects.wgsl and sky_volume/volume.wgsl for cards which take too few textures for the effects
// (`Gpu::takes_effects`): the same functions, which give what is seen without them. A test compares the heads of the functions.

fn volume_fog(direction: vec3f, far: f32, haze: f32) -> vec4f {
    return plain_fog(direction, far, haze);
}

fn volume_cloud_shade(place: vec3f) -> f32 {
    return plain_cloud_shade(place);
}

fn volume_clouds(direction: vec3f, pixel: vec2f, behind: vec3f) -> vec4f {
    return plain_clouds(direction, behind);
}
