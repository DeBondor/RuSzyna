// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/fog_inject.comp
// The patches of the fog on the ground: how much of it there is at a place, 1 on average.
fn fog_patch(place: vec3f) -> f32 {
    let cells = textureSampleLevel(shape_noise, tile_sampler, (place + task.air.fog_place.xyz) * task.air.fog_more.z, 0.0).g;
    return mix(1.0, clamp((cells - 0.3) * 5.5, 0.0, 2.2), task.air.fog_more.y);
}
