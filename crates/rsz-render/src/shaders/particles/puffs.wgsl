// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/particles_smoke.vert, shaders/vk14/particles_smoke.frag
// Puffs of smoke, steam, dust and snow, and leaves among them; sparks and arcs. The shape of a puff, its light and shade and the way it
// breaks up are our own.

struct Shown {
    // from the camera, width
    @location(0) place: vec4f,
    // a puff or a leaf: rotation, how old it is, its random number, kind. A spark: the way of its streak, 0. An arc: 1
    @location(1) shape: vec4f,
    @location(2) colour: vec4f,
}

struct Look {
    // over how much of its size a puff fades before what is behind it
    soft: vec4f,
}

@group(3) @binding(0) var<uniform> look: Look;
// normal, opacity, noise of four puffs
@group(3) @binding(1) var puff_map: texture_2d<f32>;
@group(3) @binding(2) var puff_sampler: sampler;
@group(3) @binding(3) var lamp_light_map: texture_2d<f32>;
@group(3) @binding(4) var lamp_way_map: texture_2d<f32>;

struct PuffShown {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) place: vec3f,
    // from -1 to 1
    @location(2) at: vec2f,
    @location(3) @interpolate(flat) colour: vec4f,
    // cosine and sine of its rotation, how old it is, kind
    @location(4) @interpolate(flat) shape: vec4f,
    @location(5) @interpolate(flat) lamps: vec4f,
    // where they shine from, how far it fades before what is behind
    @location(6) @interpolate(flat) towards: vec4f,
    @location(7) @interpolate(flat) through: vec3f,
    @location(8) @interpolate(flat) light: vec3f,
    // of a leaf
    @location(9) @interpolate(flat) normal: vec3f,
}

fn axis_of_view(row: u32) -> vec3f {
    return vec3f(frame.view[0][row], frame.view[1][row], frame.view[2][row]);
}

@vertex
fn vs_puff(it: Shown, @builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32) -> PuffShown {
    var out: PuffShown;
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    let turn = vec2f(cos(it.shape.x), sin(it.shape.x));
    var place = it.place.xyz;
    var alpha = it.colour.a;
    let texel = vec2i(i32(instance & 255u), i32(instance >> 8u));
    out.lamps = textureLoad(lamp_light_map, texel, 0);
    let away = (frame.clip * vec4f(place, 1.0)).w;
    if (it.shape.w > 0.5) {
        // a leaf turns about two axes; one which lies is flat
        let around = it.shape.z * 6.2831853;
        let along = vec3f(cos(around), 0.0, sin(around));
        var across = vec3f(-along.z, 0.0, along.x);
        if (it.shape.w < 1.2) {
            across = across * turn.x + vec3f(0.0, turn.y, 0.0);
        }
        let wide = max(it.place.w, 1.2 * pixel_size(max(away, 0.0)));
        alpha *= clamp(it.place.w / wide, 0.2, 1.0);
        place += (along * corner.x + across * corner.y) * (0.5 * wide);
        let normal = cross(along, across);
        out.normal = normal * sign(dot(normal, -place) + 1e-6);
    } else {
        // turned about the way it is looked at
        let turned = vec2f(turn.x * corner.x - turn.y * corner.y, turn.y * corner.x + turn.x * corner.y) * (0.5 * it.place.w);
        place += axis_of_view(0u) * turned.x + axis_of_view(1u) * turned.y;
        // one the camera goes through doesn't cover everything at once
        alpha *= smoothstep(0.1, 0.35 + 0.45 * it.place.w, away);
    }
    if (alpha < 0.003 || away <= frame.misc.x) {
        out.clip = NOWHERE;
        return out;
    }
    let tile = u32(it.shape.z * 3.999);
    out.clip = frame.clip * vec4f(place, 1.0);
    out.uv = (vec2f(f32(tile & 1u), f32(tile >> 1u)) + corner * 0.496 + 0.5) * 0.5;
    out.place = place;
    out.at = corner;
    out.colour = vec4f(it.colour.rgb, alpha);
    out.shape = vec4f(turn, it.shape.y, it.shape.w);
    let ways = textureLoad(lamp_way_map, texel, 0).xyz;
    out.towards = vec4f(ways / max(luminance(out.lamps.rgb), 1e-5), look.soft.x * min(0.5 * it.place.w, 4.0));
    let between = air_between(it.place.xyz);
    out.through = between.through;
    out.light = between.light;
    return out;
}

@fragment
fn fs_puff(in: PuffShown) -> Mixed {
    let texel = textureSample(puff_map, puff_sampler, in.uv);
    var normal: vec3f;
    var alpha: f32;
    var albedo = in.colour.rgb;
    let edge = max(fwidth(in.at.y), 0.02);
    let leaf = in.shape.w > 0.5;
    if (leaf) {
        // pointed at both ends, with a paler rib
        let half = 0.56 * pow(max(1.0 - in.at.x * in.at.x, 0.0), 0.75) * (1.0 - 0.2 * in.at.x);
        alpha = in.colour.a * smoothstep(half + edge, half - edge, abs(in.at.y));
        albedo *= 0.8 + 0.45 * smoothstep(0.10 + edge, 0.02, abs(in.at.y)) + 0.3 * (texel.a - 0.5);
        normal = in.normal;
    } else {
        // the older the more the noise eats out of it, so that it goes in wisps
        let eaten = 0.9 * in.shape.z * (1.0 - texel.a);
        alpha = in.colour.a * clamp((texel.b - eaten) / (1.0 - 0.6 * eaten), 0.0, 1.0);
        let n = texel.rg * 2.0 - 1.0;
        let turned = vec2f(in.shape.x * n.x - in.shape.y * n.y, in.shape.y * n.x + in.shape.x * n.y);
        normal = axis_of_view(0u) * turned.x + axis_of_view(1u) * turned.y
            + axis_of_view(2u) * sqrt(max(1.0 - dot(n, n), 0.0));
        if (in.towards.w > 0.0) {
            let gap = clamp((behind(in.clip.xy) - away_of(in.clip)) / in.towards.w, 0.0, 1.0);
            alpha *= gap * gap * (3.0 - 2.0 * gap);
        }
    }
    if (alpha < 0.002 || (frame.flags.z > 0u && sheltered(in.place))) {
        discard;
    }
    var open = frame.shade.yx;
    if (WITH_DARKNESS) {
        open *= darkness(in.place, vec3f(0.0, 1.0, 0.0));
    }
    // the light from all sides goes round in it, so it is more even than on a wall
    var light = mix(frame.ambient[0].rgb, sky_light(normal), 0.7) * (AMBIENT_SCALE * open.x);
    let key = frame.key_direction;
    if (key.w > 0.0) {
        let sun = frame.key_colour.rgb * (0.5 * SUN_SCALE * key.w * open.y * in.lamps.a * cloud_shadow(in.place));
        var facing = dot(normal, key.xyz);
        if (leaf) {
            // it shines through too
            facing = abs(facing) * 2.0 - 0.6;
        }
        light += sun * phase(dot(key.xyz, normalize(in.place)), 0.3) * (0.42 + 1.05 * smoothstep(-0.75, 1.0, facing));
    }
    light += in.lamps.rgb * (0.6 + 0.8 * clamp(0.5 + 0.5 * dot(normal, in.towards.xyz), 0.0, 1.0));
    var colour = albedo * light;
    if (WITH_AIR) {
        colour = through_air(colour, in.place);
    } else {
        colour = colour * in.through + in.light;
    }
    return Mixed(vec4f(min(colour, vec3f(60000.0)), alpha), alpha);
}

// along the view, metres: the depth is the near plane over it
fn away_of(clip: vec4f) -> f32 {
    return frame.misc.x / max(clip.z, 1e-12);
}

struct SparkShown {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) colour: vec4f,
}

@vertex
fn vs_spark(it: Shown, @builtin(vertex_index) index: u32) -> SparkShown {
    var out: SparkShown;
    out.clip = NOWHERE;
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    // a little towards the camera, so that the wire or the wheel it comes from doesn't cut it
    let place = it.place.xyz * (1.0 - min(0.02, 0.06 / max(length(it.place.xyz), 0.2)));
    let away = (frame.clip * vec4f(place, 1.0)).w;
    if (away <= frame.misc.x || sheltered(place)) {
        return out;
    }
    let pixel = pixel_size(away);
    var at: vec3f;
    var bright = 1.0;
    if (it.shape.w > 0.5) {
        // the glow of an arc
        let wide = max(it.place.w, 1.5 * pixel);
        at = place + (axis_of_view(0u) * corner.x + axis_of_view(1u) * corner.y) * wide;
        out.colour.a = 1.0;
    } else {
        // from where it is to where it was a moment ago, never thinner than a pixel. What glows is seen from afar, so it gets
        // paler more slowly than it gets smaller
        let wide = max(it.place.w * 0.5, 0.6 * pixel);
        bright = sqrt(clamp(it.place.w * 0.5 / wide, 0.12, 1.0));
        var tail = it.shape.xyz;
        let least = 2.0 * wide;
        if (length(tail) < least) {
            tail = normalize(tail + vec3f(0.0, 1e-4, 0.0)) * least;
        }
        let side = cross(normalize(tail), normalize(-place));
        at = place + tail * (0.5 - 0.5 * corner.y) + side * (corner.x * wide / max(length(side), 0.05));
        out.colour.a = 0.0;
    }
    out.clip = frame.clip * vec4f(at, 1.0);
    out.at = corner;
    out.colour = vec4f(it.colour.rgb * (it.colour.a * bright * air_share(place)), out.colour.a);
    return out;
}

@fragment
fn fs_spark(in: SparkShown) -> Mixed {
    var share: f32;
    if (in.colour.a > 0.5) {
        let r = length(in.at);
        let halo = max(1.0 - r, 0.0);
        // as the lens and the damp air spread it, gone before the edge
        share = smoothstep(0.1, 0.02, r) + 0.02 * halo * halo / (0.02 + r * r);
    } else {
        // the head is bright, the tail dies away
        share = (1.0 - in.at.x * in.at.x) * smoothstep(-1.0, 0.4, in.at.y);
    }
    if (share < 0.001) {
        discard;
    }
    return Mixed(vec4f(in.colour.rgb * share, 0.0), clamp(share * 2.0, 0.0, 1.0));
}
