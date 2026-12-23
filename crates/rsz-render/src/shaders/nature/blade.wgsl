// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/grass_plant.glsl, shaders/vk14/grass_surface.glsl,
// shaders/vk14/grass_canopy.glsl
// Draws the plants sown by sow.wgsl. A blade goes up in pairs of corners to its tip. The crops go up a stalk, then: an ear bowed by its
// droop, with awns or without; spikelets or flowers as cards; a stalk cut flat, or lying on the ground.

struct BladeView {
    clip: mat4x4f,
}

@group(2) @binding(0) var<uniform> blade_view: BladeView;
@group(3) @binding(0) var<uniform> growing: Growing;

struct Sown {
    @location(0) root: vec4f,
    @location(1) bend: vec4u,
    @location(2) look: vec4u,
}

struct Shoot {
    @invariant @builtin(position) clip: vec4f,
    @location(0) place: vec3f,
    @location(1) normal: vec3f,
    @location(2) last: vec3f,
    @location(3) albedo: vec3f,
    // how much of the sun comes through the leaf; the sheen; the share of the sky seen; how much of the sun gets so deep
    @location(4) canopy: vec4f,
}

// what a plant is made of
struct Stalk {
    plant: u32,
    segments: u32,
    root: vec3f,
    ground: vec3f,
    height: f32,
    width: f32,
    facing: vec2f,
    across: vec2f,
    // length, width, droop and awns of the head
    head: vec4f,
    state: u32,
}

struct Bit {
    place: vec3f,
    last: vec3f,
    normal: vec3f,
    // how far up the plant
    t: f32,
    // how much of the colour of the head it has
    head: f32,
}

fn pair_side(index: u32) -> f32 {
    return select(0.5, -0.5, (index & 1u) == 0u);
}

// a point of the stalk, `t` up it and `side` across it
fn stalk_point(stalk: Stalk, bend: vec2f, t: f32, side: f32, half_width: f32) -> vec3f {
    if (stalk.plant == STRAW) {
        // it lies along its face, its ends a little off the ground
        let flat_place = stalk.root.xz + stalk.facing * (stalk.height * (t - 0.5)) + stalk.across * (side * half_width * 2.0);
        return vec3f(flat_place.x, stalk.root.y + 0.012 + 0.02 * abs(t - 0.5), flat_place.y);
    }
    // a long lean takes some of the height
    let bent = min(length(bend), 0.9);
    let flat_place = stalk.root.xz + stalk.across * (side * half_width * 2.0) + bend * (stalk.height * t * t);
    return vec3f(flat_place.x, stalk.root.y - 0.02 + stalk.height * t * (1.0 - 0.35 * bent * t), flat_place.y);
}

fn stalk_corner(stalk: Stalk, bend: vec2f, last: vec2f, index: u32) -> Bit {
    let level = min(index / 2u, stalk.segments);
    let side = pair_side(index);
    let t = f32(level) / f32(stalk.segments);
    let taper = select(1.0 - 0.3 * t, 1.0, stalk.plant >= STUBBLE);
    let half_width = stalk.width * 0.5 * taper;
    let outward = vec3f(stalk.across.x, 0.0, stalk.across.y) * (side * 1.2);
    var out: Bit;
    out.place = stalk_point(stalk, bend, t, side, half_width);
    out.last = stalk_point(stalk, last, t, side, half_width);
    out.normal = vec3f(stalk.facing.x, 0.0, stalk.facing.y) * 0.6 + outward + stalk.ground * 0.5;
    out.t = t;
    if (stalk.plant == STRAW) {
        out.normal = stalk.ground + outward * 0.3;
        out.t = 0.6 + 0.4 * abs(t - 0.5);
    }
    // the cut end of the stubble is lighter
    out.head = select(0.0, 1.0, stalk.plant == STUBBLE && level == stalk.segments);
    return out;
}

// a point of the ear, `u` along it, more than 1 for the awns, bowed by the droop
fn ear_point(top: vec3f, up: vec3f, away: vec3f, head: vec4f, u: f32) -> vec3f {
    let bow = head.z * 2.2;
    if (bow < 1e-3) {
        return top + up * (head.x * u);
    }
    let angle = bow * u;
    return top + (up * sin(angle) + away * (1.0 - cos(angle))) * (head.x / bow);
}

fn ear_corner(stalk: Stalk, bend: vec2f, last: vec2f, index: u32) -> Bit {
    let top = stalk_point(stalk, bend, 1.0, 0.0, 0.0);
    let up = normalize(vec3f(2.0 * bend.x, 1.0 - 0.7 * min(length(bend), 0.9), 2.0 * bend.y));
    var lean = vec3f(bend.x, 0.0, bend.y);
    if (dot(lean, lean) < 1e-6) {
        lean = vec3f(stalk.facing.x, 0.0, stalk.facing.y);
    }
    var away = lean - up * dot(lean, up);
    away = select(vec3f(1.0, 0.0, 0.0), normalize(away), dot(away, away) > 1e-8);
    let pairs = stalk.segments;
    let pair = index / 2u;
    var side = pair_side(index);
    var u = 0.03 + 0.85 * f32(pair) / f32(max(pairs, 1u));
    var half_width = stalk.head.y * 0.5 * (1.0 - 0.25 * u);
    if (pair >= pairs) {
        if (stalk.plant == AWNED && index < 2u * pairs + 2u) {
            // the top of the ear, where the awns begin
            u = 1.0;
            half_width = stalk.head.y * 0.3;
        } else {
            side = 0.0;
            half_width = 0.0;
            u = select(1.0, 1.0 + stalk.head.w / max(stalk.head.x, 1e-3), stalk.plant == AWNED);
        }
    }
    let to_view = normalize(-top);
    let middle = ear_point(top, up, away, stalk.head, u);
    let along = ear_point(top, up, away, stalk.head, min(u + 0.05, 1.0)) - ear_point(top, up, away, stalk.head, max(u - 0.05, 0.0));
    // the ear faces the camera, so it never shows its edge
    var across = cross(along + up * 1e-4, to_view);
    across = select(vec3f(stalk.across.x, 0.0, stalk.across.y), normalize(across), dot(across, across) > 1e-12);
    var out: Bit;
    out.place = middle + across * (side * half_width * 2.0);
    out.last = out.place + stalk_point(stalk, last, 1.0, 0.0, 0.0) - top;
    out.normal = to_view * 0.6 + across * (side * 1.2) + vec3f(0.0, 0.4, 0.0);
    out.t = 1.0;
    // the awns are paler
    out.head = select(1.0, 1.15, u > 1.0);
    return out;
}

fn card_corner(stalk: Stalk, bend: vec2f, last: vec2f, card: u32, corner: u32) -> Bit {
    var state = grass_hash(stalk.state ^ card * 0x9e3779b9u);
    let around = grass_random(&state) * 6.2831853;
    let down = grass_random(&state);
    let reach = grass_random(&state);
    let radial = vec3f(cos(around), 0.0, sin(around));
    let top = stalk_point(stalk, bend, 1.0, 0.0, 0.0);
    var anchor = top + radial * (stalk.head.x * 0.35 * reach) + vec3f(0.0, stalk.head.x * (down - 0.35), 0.0);
    var hang = normalize(vec3f(0.0, 1.0, 0.0) + radial * 0.4);
    var size = stalk.head.y;
    if (stalk.plant == PANICLE) {
        // the spikelets hang from branches along the top of the stalk, the lower ones longer
        let along = (f32(card) + 0.5) / f32(stalk.segments + 2u);
        anchor = top - vec3f(0.0, stalk.head.x * along * 0.9, 0.0)
            + radial * (stalk.head.x * (0.12 + 0.3 * along) * (0.6 + 0.4 * reach));
        hang = normalize(radial * 0.35 + vec3f(0.0, mix(1.0, -1.0, stalk.head.z), 0.0));
        size = stalk.head.y * 2.6;
    }
    let to_view = normalize(-top);
    var across = cross(hang, to_view);
    across = select(radial, normalize(across), dot(across, across) > 1e-8);
    var out: Bit;
    out.place = anchor + hang * select(size, 0.0, corner < 2u) + across * (pair_side(corner) * stalk.head.y);
    out.last = out.place + stalk_point(stalk, last, 1.0, 0.0, 0.0) - top;
    out.normal = to_view * 0.5 + radial * 0.5 + vec3f(0.0, 0.5, 0.0);
    out.t = 1.0;
    out.head = 1.0;
    return out;
}

struct Made {
    bit: Bit,
    kind: u32,
    plant: u32,
    height: f32,
}

fn made(sown: Sown, index: u32) -> Made {
    let bend = unpack2x16float(sown.bend.x);
    let last = unpack2x16float(sown.bend.y);
    let facing = unpack2x16snorm(sown.bend.z);
    let width = unpack2x16float(sown.bend.w).x;
    let packed = sown.look.w;
    let plant = packed & 15u;
    let segments = max((packed >> 4u) & 15u, 1u);
    let kind = min((packed >> 8u) & 255u, u32(GRASS_KINDS) - 1u);
    let ground = unpack4x8snorm(sown.look.z).xyz;
    let across = vec2f(-facing.y, facing.x);
    let height = sown.root.w;
    if (plant == BLADE) {
        let level = min(index / 2u, segments);
        let side = select(pair_side(index), 0.0, index >= segments * 2u);
        let t = f32(level) / f32(segments);
        let half_width = width * (1.0 - pow(t, 1.5));
        let up = height * t;
        let edge = sown.root.xz + across * (side * half_width);
        let now = edge + bend * (up * t);
        let before = edge + last * (up * t);
        // how it takes the light: mostly as the ground under it, which keeps a field from shimmering; near the camera it is
        // round across, and lit on the face one sees
        let far = length(sown.root.xyz);
        let near = 1.0 - smoothstep(4.0, 15.0, far);
        let face = select(facing, -facing, dot(facing, -sown.root.xz) < 0.0);
        var bit: Bit;
        bit.place = vec3f(now.x, sown.root.y - 0.02 + up * (1.0 - 0.35 * min(length(bend), 0.9) * t), now.y);
        bit.last = vec3f(before.x, sown.root.y - 0.02 + up * (1.0 - 0.35 * min(length(last), 0.9) * t), before.y);
        bit.normal = ground * 0.8 + vec3f(0.0, 0.3, 0.0) + vec3f(across.x, 0.0, across.y) * (side * 1.2 * near)
            + vec3f(face.x, 0.0, face.y) * (0.45 * (1.0 - smoothstep(10.0, 25.0, far)));
        bit.t = t;
        bit.head = 0.0;
        return Made(bit, kind, plant, height);
    }
    var stalk: Stalk;
    stalk.plant = plant;
    stalk.segments = segments;
    stalk.root = sown.root.xyz;
    stalk.ground = ground;
    stalk.head = growing.kinds[kind].head_shape;
    // a head stands for as many others as its stalk does
    stalk.head.y *= clamp(width / max(growing.kinds[kind].shape.z, 1e-4), 1.0, 5.0);
    // the ear stands on the stalk; spikelets and flowers hang around its top
    let eared = plant == CEREAL || plant == AWNED;
    stalk.height = max(height - select(0.0, stalk.head.x, eared), height * 0.3);
    stalk.width = width;
    stalk.facing = facing;
    stalk.across = across;
    stalk.state = grass_hash(packed ^ sown.bend.w);
    // the heads of ripe crops are heavy
    let heavy = select(1.0, 1.2, eared);
    let corners = 2u * (segments + 1u);
    if (index < corners || plant >= STUBBLE) {
        return Made(stalk_corner(stalk, bend * heavy, last * heavy, min(index, corners - 1u)), kind, plant, height);
    }
    if (eared) {
        let most = 2u * segments + select(0u, 2u, plant == AWNED);
        return Made(ear_corner(stalk, bend * heavy, last * heavy, min(index - corners, most)), kind, plant, height);
    }
    let of_card = index - corners;
    return Made(card_corner(stalk, bend, last, of_card / 4u, of_card % 4u), kind, plant, height);
}

@vertex
fn vs_blade(sown: Sown, @builtin(vertex_index) index: u32) -> Shoot {
    let whole = made(sown, index);
    let bit = whole.bit;
    let bottom = unpack4x8unorm(sown.look.x);
    let top = unpack4x8unorm(sown.look.y);
    var albedo = mix(bottom.rgb * bottom.rgb, top.rgb * top.rgb, bit.t);
    var out: Shoot;
    // the blades hide much of the sky from each other, the more the deeper down
    out.canopy = vec4f(bottom.a, top.a, mix(0.35, 1.0, bit.t), 1.0);
    if (whole.plant != BLADE) {
        let shade = f32(sown.look.w >> 24u) / 255.0;
        let head = growing.kinds[whole.kind].head.rgb * ((0.9 + 0.2 * shade) * select(1.0, 1.12, bit.head > 1.0));
        albedo = mix(albedo, head, clamp(bit.head, 0.0, 1.0));
        // a canopy as dense as the crop is painted: the light of the sky reaches down into it less and less, that of the sun by how
        // high it stands
        let leaves = f32((sown.look.w >> 16u) & 255u) / 255.0 * 4.0;
        let depth = clamp(1.0 - (bit.place.y - sown.root.y) / max(whole.height, 0.05), 0.0, 1.0);
        let sun = exp(-0.35 * leaves * depth / max(frame.key_direction.y, 0.15));
        out.canopy = vec4f(bottom.a, top.a, exp(-0.3 * leaves * depth), mix(1.0, sun, 0.7));
    }
    out.clip = frame.clip * vec4f(bit.place, 1.0);
    out.place = bit.place;
    out.normal = bit.normal;
    out.last = (frame.last_clip * vec4f(bit.last + frame.camera_move.xyz, 1.0)).xyw;
    out.albedo = albedo;
    return out;
}

@vertex
fn vs_blade_cast(sown: Sown, @builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let clip = blade_view.clip * vec4f(made(sown, index).bit.place, 1.0);
    return vec4f(clip.xy, max(clip.z, 0.0), clip.w);
}

// a blade is a leaf: the light falls through it, and among the others it sees only a part of the sky
fn blade_surface(in: Shoot) -> Shaded {
    let far = length(in.place);
    let normal = normalize(in.normal);
    let wet = growing.time.z;
    var s: Surface;
    s.place = in.place;
    s.flat_normal = normal;
    s.normal = normal;
    s.albedo = in.albedo * in.canopy.w;
    s.highlight = in.canopy.z * (0.5 + 0.5 * in.canopy.y);
    s.occlusion = in.canopy.z;
    s.specularity = 0.35 * in.canopy.z;
    s.roughness = mix(0.92, 0.5, wet);
    s.leaves = in.canopy.x;
    s.varnish_roughness = 1.0;
    let w = dot(vec3f(frame.steady_clip[0].w, frame.steady_clip[1].w, frame.steady_clip[2].w), in.place);
    if (WITH_OCCLUSION) {
        let spot = Spot(in.clip.xy, far, w, vec2f(0.0), vec2f(0.0), vec2f(0.0), vec3f(0.0), vec3f(0.0), vec3f(1.0, 0.0, 0.0),
                        vec3f(0.0, 0.0, 1.0), 0u);
        s.occlusion *= mix(scene_occlusion(s, spot), 1.0, 0.5);
    }
    let colour = shade(s, in.clip.xy, w);
    return Shaded(vec4f(through_air(colour, in.place), 1.0), normal, s.roughness, s.albedo);
}

@fragment
fn fs_blade(in: Shoot) -> Drawn {
    return drawn(blade_surface(in), in.place, in.last, 0.0);
}

@fragment
fn fs_blade_normals(in: Shoot) -> DrawnNormals {
    let shaded = blade_surface(in);
    return with_normals(drawn(shaded, in.place, in.last, 0.0), shaded);
}

@fragment
fn fs_blade_surface(in: Shoot) -> DrawnSurface {
    let shaded = blade_surface(in);
    return with_surface(drawn(shaded, in.place, in.last, 0.0), shaded);
}
