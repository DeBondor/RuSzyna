// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/clouds_shadow.comp, shaders/vk14/clouds_common.glsl
// The shade of the clouds on the ground: for the places around the camera, what they let through of the sun or the moon.

@group(3) @binding(8) var shade_out: texture_storage_2d<rgba16float, write>;

fn sun_through(place: vec3f, steps: u32, wide: f32) -> f32 {
    let sun = task.quality.xyz;
    let height = cloud_height(place);
    var depth = 0.0;
    for (var index = 0u; index < u32(task.air.camera.y); index++) {
        let layer = task.air.layers[index];
        if (layer.more.x > 0.5) {
            let up = 0.5 * (layer.heights.x + layer.heights.y) - height;
            if (up > 0.0) {
                depth += sheet_depth(index, place + sun * (up / sun.y)) / sun.y;
            }
            continue;
        }
        let bounds = bounds_of(layer);
        let enter = max(bounds.x - height, 0.0) / sun.y;
        let leave = (bounds.y - height) / sun.y;
        if (leave <= 0.0) {
            continue;
        }
        let step = (leave - enter) / f32(steps);
        for (var number = 0u; number < steps; number++) {
            let spot = place + sun * (enter + step * (f32(number) + 0.5));
            depth += layer_density(index, spot, cloud_height(spot), false, wide) * step;
        }
    }
    return exp(-depth);
}

@compute @workgroup_size(8, 8)
fn make_shade(@builtin(global_invocation_id) id: vec3u) {
    let texel = id.xy + vec2u(0u, task.part.y);
    if (any(texel >= task.size.xy)) {
        return;
    }
    let side = 1.0 / task.air.shade_place.z;
    let offset = task.air.shade_place.xy + ((vec2f(texel) + 0.5) / f32(task.size.x) - 0.5) * side;
    // the ground of the weather, which bends down
    let ground = vec3f(offset.x, -task.air.camera.x - dot(offset, offset) * (0.5 / EARTH_RADIUS), offset.y);
    textureStore(shade_out, texel, vec4f(sun_through(ground, u32(task.quality.w), side / f32(task.size.x)), 0.0, 0.0, 1.0));
}
