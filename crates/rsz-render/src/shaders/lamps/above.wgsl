// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): the gathering of rendering/common/skyocclusion.cpp in what it does
// The scenery seen from above, for the dark places: the surfaces on top, and the lowest of those which face down.

struct Above {
    @builtin(position) clip: vec4f,
    @location(0) normal: vec3f,
    @location(1) @interpolate(flat) fade: f32,
}

@vertex
fn vs_top(corner: Corner, @builtin(instance_index) index: u32) -> @builtin(position) vec4f {
    let instance = instances[order[index]];
    return pass_view.clip * vec4f(move_point(instance.now, corner_of(corner, instance).position), 1.0);
}

@vertex
fn vs_ceiling(corner: Corner, @builtin(instance_index) index: u32) -> Above {
    let instance = instances[order[index]];
    let at = corner_of(corner, instance);
    let clip = pass_view.clip * vec4f(move_point(instance.now, at.position), 1.0);
    // the lowest is the nearest, so the depth is turned round
    return Above(vec4f(clip.xy, 1.0 - clip.z, clip.w), turn_normal(instance.now, at.normal), instance.fade);
}

@fragment
fn fs_ceiling(in: Above, @builtin(front_facing) front: bool) {
    // the side it is seen from is that of its normals; where those lie flat, the order of its corners tells
    let n = in.normal;
    let down = select(!front, (n.y < 0.0), (abs(n.y) > 0.034 * length(n)));
    if (!down || in.fade < 0.5) {
        discard;
    }
}
