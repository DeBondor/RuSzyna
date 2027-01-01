// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/freespot.vert, shaders/ogl46/freespot.frag; the form of the
// glare is our own
// Points of light.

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

// dense air takes less from the points of light than from anything else: as much as if one saw twice as far, and 750 m at the least
fn glow_air(place: vec3f) -> f32 {
    return pow(air_share(place), min(0.5, 0.004 / max(frame.fog.x, 1e-6)));
}

fn glow_shown(glow: Glow, index: u32, share: f32, over: bool) -> GlowShown {
    var out: GlowShown;
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    // a little towards the camera, so that the lens it stands on doesn't cut it
    let there = on_globe(glow.place_size.xyz);
    let place = there * (1.0 - min(0.02, 0.15 / max(length(there), 0.2)));
    let centre = frame.clip * vec4f(place, 1.0);
    if (centre.w <= frame.misc.x || share <= 0.0) {
        out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    // what is hidden of it is known already, so the depth has no say
    let depth = select(centre.z, centre.w, over);
    out.clip = vec4f(centre.xy + corner * glow.place_size.w * 2.0 * frame.size.zw * centre.w, depth, centre.w);
    out.at = corner;
    out.colour = vec4f(glow.colour.rgb * (share * glow_air(there)), glow.colour.a);
    return out;
}

@vertex
fn vs_glow(glow: Glow, @builtin(vertex_index) index: u32) -> GlowShown {
    return glow_shown(glow, index, 1.0, false);
}

// how much of each lamp is seen (glare.wgsl)
@group(3) @binding(0) var<storage, read> glow_shares: array<f32>;

@vertex
fn vs_glow_seen(glow: Glow, @location(2) slot: u32, @builtin(vertex_index) index: u32) -> GlowShown {
    return glow_shown(glow, index, glow_shares[slot], true);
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
