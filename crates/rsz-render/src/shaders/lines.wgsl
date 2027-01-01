// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/traction.geom, shaders/ogl46/traction.frag
// Wires, which are never thinner than a pixel.

struct Section {
    // place of the section from the camera
    offset: vec4f,
}

@group(2) @binding(0) var<uniform> section: Section;

struct Wire {
    @location(0) from_thickness: vec4f,
    @location(1) to_nearest: vec4f,
    // and whether it casts a shadow: 0 no, 1 yes, 2 its shadow alone is seen
    @location(2) colour: vec4f,
}

struct WireShown {
    @builtin(position) clip: vec4f,
    @location(0) place: vec3f,
    @location(1) last: vec3f,
    // place across the wire in pixels, both times the distance, so that it is even on the screen
    @location(2) across: vec2f,
    @location(3) @interpolate(flat) colour: vec4f,
    @location(4) half_pixels: f32,
    @location(5) up: f32,
}

// the wires are drawn between the translucent things: `WIRES_BETWEEN` of collect.rs, and nothing at the end
const BANDS = array<f32, 7>(1e30, 300.0, 120.0, 50.0, 15.0, 0.0, 0.0);

// `number`: the corner, 0 to 3, and four times which wires are wanted
@vertex
fn vs_wire(wire: Wire, @builtin(vertex_index) number: u32) -> WireShown {
    var out: WireShown;
    out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
    var a = wire.from_thickness.xyz + section.offset.xyz;
    var b = wire.to_nearest.xyz + section.offset.xyz;
    let index = number & 3u;
    let band = min(number >> 2u, 5u);
    let away = length(mix(a, b, 0.5));
    var bands = BANDS;
    if (away >= bands[band] || away < bands[band + 1u] || wire.colour.w > 1.5) {
        return out;
    }
    let last_row = vec3f(frame.steady_clip[0].w, frame.steady_clip[1].w, frame.steady_clip[2].w);
    let near = frame.misc.x * 1.01;
    let da = dot(last_row, a);
    let db = dot(last_row, b);
    if (da < near && db < near) {
        return out;
    }
    // what lies behind the camera is cut off, or it would be turned round
    if (da < near) {
        a = mix(a, b, (near - da) / (db - da));
    } else if (db < near) {
        b = mix(b, a, (near - db) / (da - db));
    }
    let along = f32(index >> 1u);
    let side = f32(index & 1u) * 2.0 - 1.0;
    let place = mix(a, b, along);
    let nearest = wire.to_nearest.w;
    let ca = frame.clip * vec4f(on_globe(a), 1.0);
    let cb = frame.clip * vec4f(on_globe(b), 1.0);
    let pa = ca.xy / ca.w * frame.size.xy * 0.5;
    let pb = cb.xy / cb.w * frame.size.xy * 0.5;
    let run = pb - pa;
    let run_length = length(run);
    if (run_length < 1e-3) {
        return out;
    }
    let normal = vec2f(-run.y, run.x) / run_length;
    let clip = select(cb, ca, along < 0.5);
    let half_pixels = wire.from_thickness.w * 0.5 / (frame.lens.y * clip.w);
    // half a pixel more on each side for the soft edge
    let reach = max(half_pixels, 0.5) + 0.75;
    out.clip = vec4f(clip.xy + normal * side * reach / (frame.size.xy * 0.5) * clip.w, clip.zw);
    out.place = on_globe(place);
    out.last = (frame.last_clip * vec4f(on_globe(place + frame.camera_move.xyz), 1.0)).xyw;
    out.across = vec2f(side * reach, 1.0) * clip.w;
    out.half_pixels = half_pixels;
    out.colour = vec4f(wire.colour.rgb, nearest);
    let way = normalize(b - a);
    out.up = sqrt(max(1.0 - way.y * way.y, 0.0));
    return out;
}

// the map of a shadow, in the place of the section
struct Map {
    clip: mat4x4f,
}

@group(2) @binding(0) var<uniform> map: Map;

// into a map of the sun as a line, a texel wide. Only the wires of the frame, which are counted from the camera
@vertex
fn vs_wire_cast(wire: Wire, @builtin(vertex_index) end: u32) -> @builtin(position) vec4f {
    if (wire.colour.w < 0.5) {
        return vec4f(2.0, 2.0, 2.0, 1.0);
    }
    let place = select(wire.from_thickness.xyz, wire.to_nearest.xyz, end == 1u);
    let clip = map.clip * vec4f(on_globe(place), 1.0);
    // as for everything else: what is before the map casts its shadow from its front
    return vec4f(clip.xy, max(clip.z, 0.0), clip.w);
}

struct LineDrawn {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
}

@fragment
fn fs_wire(in: WireShown) -> LineDrawn {
    let far = length(in.place);
    let nearest = in.colour.a;
    var alpha = clamp(max(in.half_pixels, 0.5) + 0.5 - abs(in.across.x / in.across.y), 0.0, 1.0);
    // thinner than a pixel: paler, but not as much as it should be, or lines far away would vanish
    alpha *= pow(clamp(in.half_pixels * 2.0, 0.0, 1.0), 0.7);
    if (nearest > 0.0) {
        alpha *= smoothstep(nearest, nearest * 1.15 + 1.0, far);
    }
    if (alpha < 0.004) {
        discard;
    }
    let sun = frame.key_colour.rgb * (frame.key_direction.w * frame.shade.x * 0.6 * in.up);
    let light = frame.ambient[0].rgb * (0.65 * frame.shade.y) + sun;
    var out: LineDrawn;
    out.colour = vec4f(through_air(in.colour.rgb * light, in.place), alpha);
    out.motion = movement(frame.steady_clip * vec4f(in.place, 1.0), in.last);
    // what lies behind a wire is seen through it, and its movement is not known there
    out.reactive = alpha;
    return out;
}
