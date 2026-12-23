// SPDX-License-Identifier: MPL-2.0
// The drops drawn into the picture of the glass: how their surface is tilted, and where they are. Where two overlap the larger is seen.

struct Shape {
    @builtin(position) clip: vec4f,
    // in radii of the drop, y against the way it slides
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) way: vec2f,
    // how long the tail is; texels of the radius; chance
    @location(2) @interpolate(flat) more: vec3f,
}

@group(0) @binding(0) var<uniform> rules: GlassRules;
@group(0) @binding(1) var<storage, read> drops: array<Drop>;

const LONGEST = 2.6;

@vertex
fn vs_drop(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Shape {
    let drop = drops[index];
    if (drop.place.z <= 0.0) {
        return Shape(vec4f(2.0, 2.0, 2.0, 1.0), vec2f(0.0), vec2f(0.0), vec3f(0.0));
    }
    let radius = drop_radius(drop.place.z);
    let speed = length(drop.motion.xy);
    var way = vec2f(0.0, -1.0);
    if (speed > 0.002) {
        way = drop.motion.xy / speed;
    }
    // a sliding drop is round in front and drawn out behind
    let tail = min(speed / 0.12, 1.0) * (LONGEST - 1.0);
    let side = vec2f(-way.y, way.x);
    let unit = vec2f(f32(corner & 1u) * 2.0 - 1.0, f32(corner >> 1u));
    let at = vec2f(unit.x * 1.15, mix(-1.15, 1.15 + tail, unit.y));
    let place = drop.place.xy + (side * at.x - way * at.y) * radius;
    let share = place * rules.size.z / rules.size.xy;
    // of the reversed kind: the larger is the nearer
    let depth = clamp(radius / 0.012, 0.001, 0.999);
    return Shape(vec4f(share.x * 2.0 - 1.0, 1.0 - share.y * 2.0, depth, 1.0), at, way,
                 vec3f(tail, radius * rules.size.z, drop.motion.z));
}

// red, green: the tilt of the surface to the right and up; blue: how much of a drop there is; alpha: how thick it is
@fragment
fn fs_drop(in: Shape) -> @location(0) vec4f {
    var p = in.at;
    // behind its middle the drop gets narrower to the end of its tail
    let tail = in.more.x;
    var stretch = 1.0;
    if (p.y > 0.0) {
        stretch = 1.0 + tail;
        p.y /= stretch;
        p.x /= max(1.0 - 0.45 * p.y * min(tail, 1.0), 0.3);
    }
    // no two of them are the same circle
    let angle = atan2(p.y, p.x);
    let c = in.more.z * 6.2831853;
    let form = 1.0 + 0.07 * sin(2.0 * angle + c) + 0.05 * sin(3.0 * angle + 2.3 * c);
    let r = length(p) / form;
    // the edge is a texel wide
    let edge = clamp((1.0 - r) * in.more.y + 0.5, 0.0, 1.0);
    if (edge <= 0.0) {
        discard;
    }
    // a cap of a ball: steep at the edge, flat in the middle
    let steep = 0.84 * r / sqrt(max(1.0 - 0.41 * r * r, 0.2));
    let out = p / max(length(p), 1e-4);
    let side = vec2f(-in.way.y, in.way.x);
    let tilt = (side * out.x - in.way * out.y / stretch) * steep;
    return vec4f(clamp(tilt, vec2f(-1.0), vec2f(1.0)) * 0.5 + 0.5, edge, sqrt(max(1.0 - r * r, 0.0)));
}
