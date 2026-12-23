// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): the heights of rendering/common/skyocclusion.cpp, drawn by the card
// What stands still, seen from above: how high its tops are, and the lowest of what faces down.

@vertex
fn vs_ground_top(corner: Corner, @builtin(instance_index) index: u32) -> @builtin(position) vec4f {
    let instance = instances[order[index]];
    return pass_view.clip * vec4f(move_point(instance.now, corner_of(corner, instance).position), 1.0);
}

struct Below {
    @builtin(position) clip: vec4f,
    @location(0) normal: vec3f,
}

@vertex
fn vs_ground_ceiling(corner: Corner, @builtin(instance_index) index: u32) -> Below {
    let instance = instances[order[index]];
    let at = corner_of(corner, instance);
    let clip = pass_view.clip * vec4f(move_point(instance.now, at.position), 1.0);
    // the lowest has to win, so the depth goes the other way
    return Below(vec4f(clip.xy, 1.0 - clip.z, clip.w), turn_normal(instance.now, at.normal));
}

@fragment
fn fs_ground_ceiling(in: Below) {
    if (in.normal.y > -0.1 * length(in.normal)) {
        discard;
    }
}
