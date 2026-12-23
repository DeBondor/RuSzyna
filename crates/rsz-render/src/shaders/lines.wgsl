// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/traction.geom, shaders/ogl46/traction.frag,
// shaders/ogl46/freespot.vert, shaders/ogl46/freespot.frag
// Wires, which are never thinner than a pixel, and points of light.

struct Section {
    // place of the section from the camera
    offset: vec4f,
}

@group(1) @binding(0) var<uniform> section: Section;

struct Wire {
    @location(0) from_thickness: vec4f,
    @location(1) to_nearest: vec4f,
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

@vertex
fn vs_wire(wire: Wire, @builtin(vertex_index) index: u32) -> WireShown {
    var out: WireShown;
    out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
    var a = wire.from_thickness.xyz + section.offset.xyz;
    var b = wire.to_nearest.xyz + section.offset.xyz;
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
    let ca = frame.clip * vec4f(a, 1.0);
    let cb = frame.clip * vec4f(b, 1.0);
    let pa = ca.xy / ca.w * frame.size.xy * 0.5;
    let pb = cb.xy / cb.w * frame.size.xy * 0.5;
    let run = pb - pa;
    let run_length = length(run);
    if (run_length < 1e-3) {
        return out;
    }
    let normal = vec2f(-run.y, run.x) / run_length;
    let clip = select(cb, ca, along < 0.5);
    let height = length(vec3f(frame.steady_clip[0].y, frame.steady_clip[1].y, frame.steady_clip[2].y));
    let half_pixels = wire.from_thickness.w * 0.5 * height * frame.size.y * 0.5 / clip.w;
    // half a pixel more on each side for the soft edge
    let reach = max(half_pixels, 0.5) + 0.75;
    out.clip = vec4f(clip.xy + normal * side * reach / (frame.size.xy * 0.5) * clip.w, clip.zw);
    out.place = place;
    out.last = (frame.last_clip * vec4f(place + frame.camera_move.xyz, 1.0)).xyw;
    out.across = vec2f(side * reach, 1.0) * clip.w;
    out.half_pixels = half_pixels;
    out.colour = vec4f(wire.colour.rgb, nearest);
    let way = normalize(b - a);
    out.up = sqrt(max(1.0 - way.y * way.y, 0.0));
    return out;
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
    out.reactive = 0.0;
    return out;
}

// ---- points of light

struct Glow {
    // place from the camera, radius of the glow in pixels
    @location(0) place_size: vec4f,
    @location(1) colour: vec4f,
}

struct GlowShown {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) colour: vec4f,
}

@vertex
fn vs_glow(glow: Glow, @builtin(vertex_index) index: u32) -> GlowShown {
    var out: GlowShown;
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    // a little towards the camera, so that the lens it stands on doesn't cut it
    let place = glow.place_size.xyz * (1.0 - min(0.02, 0.15 / max(length(glow.place_size.xyz), 0.2)));
    let centre = frame.clip * vec4f(place, 1.0);
    if (centre.w <= frame.misc.x) {
        out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    out.clip = vec4f(centre.xy + corner * glow.place_size.w * 2.0 * frame.size.zw * centre.w, centre.zw);
    out.at = corner;
    out.colour = vec4f(glow.colour.rgb * mix(1.0, air_share(glow.place_size.xyz), 0.85), glow.colour.a);
    return out;
}

@fragment
fn fs_glow(in: GlowShown) -> @location(0) vec4f {
    let r = length(in.at);
    if (r >= 1.0) {
        discard;
    }
    // a bright core with a weak halo
    let core = smoothstep(in.colour.a, in.colour.a * 0.5, r);
    let halo = (1.0 - r) * (1.0 - r);
    return vec4f(in.colour.rgb * (core + 0.18 * halo), 0.0);
}
