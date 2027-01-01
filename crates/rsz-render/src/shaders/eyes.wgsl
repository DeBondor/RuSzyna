// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/hiddenarea.vert, shaders/ogl46/hiddenarea.frag
// What the eyes of a headset need besides the scene: the part of a picture its lens never shows, panels which stand in the room, and the
// picture of an eye for the window.

override ENCODE: bool = false;

@vertex
fn vs_hidden(@location(0) at: vec2f) -> @builtin(position) vec4f {
    // the depth is reversed: nothing is nearer than this
    return vec4f(at, 1.0, 1.0);
}

struct Nothing {
    @location(0) colour: vec4f,
    @location(1) motion: vec4f,
    @location(2) reactive: vec4f,
}

@fragment
fn fs_hidden() -> Nothing {
    return Nothing(vec4f(0.0), vec4f(0.0), vec4f(0.0));
}

@fragment
fn fs_black() -> @location(0) vec4f {
    return vec4f(0.0, 0.0, 0.0, 1.0);
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;

struct Corner {
    @location(0) clip: vec4f,
    @location(1) uv: vec2f,
    @location(2) colour: vec4f,
}

struct Seen {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) colour: vec4f,
}

@vertex
fn vs_panel(in: Corner) -> Seen {
    return Seen(in.clip, in.uv, in.colour);
}

fn encoded(c: vec3f) -> vec3f {
    return select(1.055 * pow(max(c, vec3f(0.0031308)), vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308));
}

// the colours are multiplied by how opaque they are already
@fragment
fn fs_panel(in: Seen) -> @location(0) vec4f {
    let c = textureSampleLevel(source, smooth_sampler, in.uv, 0.0) * in.colour;
    if (ENCODE) {
        return vec4f(encoded(c.rgb), c.a);
    }
    return c;
}
