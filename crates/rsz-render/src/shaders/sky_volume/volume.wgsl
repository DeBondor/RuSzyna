// SPDX-License-Identifier: MPL-2.0
// Fog, haze and clouds in depth. Nothing of it is there yet: each function gives what is seen without it.

// rgb: light the air adds on the way from the camera, a: what it lets through. In the place of `plain_fog`
fn volume_fog(direction: vec3f, far: f32, haze: f32) -> vec4f {
    return plain_fog(direction, far, haze);
}

// share of the sun the clouds let through to a place, in the place of `plain_cloud_shade`
fn volume_cloud_shade(place: vec3f) -> f32 {
    return plain_cloud_shade(place);
}

// rgb: light of the clouds times how much of the sky they take, a: what they leave of the sky behind, in the place of
// `plain_clouds`. `pixel` is below 0 when no pixel of the picture is drawn but the map of the sky for reflections
fn volume_clouds(direction: vec3f, pixel: vec2f, behind: vec3f) -> vec4f {
    return plain_clouds(direction, behind);
}
