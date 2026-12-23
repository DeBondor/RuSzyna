// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/vertex.vert, shaders/ogl46/mat_*.frag,
// shaders/ogl46/mat_*.glsl, shaders/ogl46/light_common.glsl
// The surfaces of models and people: one shader for all kinds of materials, told apart by bits.

// the opacity of cut out surfaces goes to the coverage of the samples
override EDGE_SAMPLES: bool = false;

struct Instance {
    // rows of the transforms to the place from the camera, now and in the last picture
    now: array<vec4f, 3>,
    last: array<vec4f, 3>,
    // linear colour the texture is multiplied by, strength of the highlights
    colour: vec4f,
    // how much of it is there, how strongly it shines
    fade: f32,
    emission: f32,
    flags: u32,
    // the first of its bones, in vectors
    bones: u32,
}

const INSTANCE_INSIDE = 1u;
const INSTANCE_SCREEN = 2u;

struct Material {
    features: u32,
    // pixels under the first are left out among the opaque ones, pixels over the second among the translucent ones
    opaque_from: f32,
    blend_to: f32,
    reflection: f32,
    relief: vec4f,
    special: vec4f,
    glossiness: f32,
    unused_a: f32,
    unused_b: f32,
    unused_c: f32,
}

const MATTE = 1u;
const COLOURED = 2u;
const NORMAL = 4u;
const GLOSS = 8u;
const DETAIL = 16u;
const PARALLAX = 32u;
const SUNLESS = 64u;
const SHADOWLESS = 128u;
const WATER = 256u;
const PBR = 512u;
const LEAVES = 1024u;
const REFLECTION = 2048u;
const WIPED = 4096u;

@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(13) var<storage, read> order: array<u32>;
@group(0) @binding(8) var<storage, read> bones: array<vec4f>;

@group(1) @binding(0) var<uniform> material: Material;
@group(1) @binding(1) var diffuse_map: texture_2d<f32>;
@group(1) @binding(2) var normal_map: texture_2d<f32>;
@group(1) @binding(3) var gloss_map: texture_2d<f32>;
@group(1) @binding(4) var detail_map: texture_2d<f32>;
@group(1) @binding(5) var extra_map: texture_2d<f32>;
@group(1) @binding(6) var mask_map: texture_2d<f32>;
@group(1) @binding(7) var diffuse_sampler: sampler;
@group(1) @binding(8) var other_sampler: sampler;

struct Corner {
    @location(0) position: vec3f,
    @location(1) uv: vec2f,
    @location(2) normal: vec4f,
    @location(3) tangent: vec4f,
}

struct Shown {
    @invariant @builtin(position) clip: vec4f,
    @location(0) place: vec3f,
    @location(1) normal: vec3f,
    @location(2) tangent: vec4f,
    @location(3) uv: vec2f,
    // clip space of the last picture, without its depth
    @location(4) last: vec3f,
    @location(5) @interpolate(flat) colour: vec4f,
    @location(6) @interpolate(flat) fade_emission: vec2f,
    @location(7) @interpolate(flat) flags: u32,
}

fn move_point(rows: array<vec4f, 3>, p: vec3f) -> vec3f {
    let q = vec4f(p, 1.0);
    return vec3f(dot(rows[0], q), dot(rows[1], q), dot(rows[2], q));
}

fn turn(rows: array<vec4f, 3>, v: vec3f) -> vec3f {
    return vec3f(dot(rows[0].xyz, v), dot(rows[1].xyz, v), dot(rows[2].xyz, v));
}

// normals go by the matrix of the cofactors, which keeps them upright on a surface stretched unevenly
fn turn_normal(rows: array<vec4f, 3>, n: vec3f) -> vec3f {
    let a = cross(rows[1].xyz, rows[2].xyz);
    let b = cross(rows[2].xyz, rows[0].xyz);
    let c = cross(rows[0].xyz, rows[1].xyz);
    let mirrored = sign(dot(rows[0].xyz, a));
    return vec3f(dot(a, n), dot(b, n), dot(c, n)) * mirrored;
}

@vertex
fn vs_model(corner: Corner, @builtin(instance_index) index: u32) -> Shown {
    let instance = instances[order[index]];
    var out: Shown;
    let at = moved(corner, instance);
    let place = move_point(instance.now, at.position);
    out.clip = frame.clip * vec4f(place, 1.0);
    out.place = place;
    out.normal = turn_normal(instance.now, at.normal);
    out.tangent = vec4f(turn(instance.now, corner.tangent.xyz), sign(corner.normal.w));
    out.uv = corner.uv;
    out.last = (frame.last_clip * vec4f(move_point(instance.last, at.last), 1.0)).xyw;
    out.colour = instance.colour;
    out.fade_emission = vec2f(instance.fade, instance.emission);
    out.flags = instance.flags;
    return out;
}

// ---- people

const REGIONS = 9u;
const BONES = 17u;

struct SkinCorner {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) bones: vec4u,
}

fn bone(first: u32, corner: SkinCorner) -> array<vec4f, 3> {
    let share = f32(corner.bones.z) / 255.0;
    let a = first + corner.bones.x * 3u;
    let b = first + corner.bones.y * 3u;
    return array<vec4f, 3>(mix(bones[a], bones[b], share), mix(bones[a + 1u], bones[b + 1u], share),
                           mix(bones[a + 2u], bones[b + 2u], share));
}

fn person(corner: SkinCorner, instance: Instance) -> vec4f {
    let palette = bones[instance.bones + corner.bones.w];
    let place = move_point(instance.now, move_point(bone(instance.bones + REGIONS, corner), corner.position));
    // what is not worn goes to one point, so nothing is drawn of it
    return vec4f(select(vec3f(0.0), place, palette.a > 0.5), palette.a);
}

@vertex
fn vs_person(corner: SkinCorner, @builtin(instance_index) index: u32) -> Shown {
    let instance = instances[order[index]];
    let now = bone(instance.bones + REGIONS, corner);
    let last = bone(instance.bones + REGIONS + 3u * BONES, corner);
    let place = person(corner, instance);
    var out: Shown;
    out.clip = select(vec4f(2.0, 2.0, 2.0, 1.0), frame.clip * vec4f(place.xyz, 1.0), place.w > 0.5);
    out.place = place.xyz;
    out.normal = turn_normal(instance.now, turn(now, corner.normal));
    out.tangent = vec4f(1.0, 0.0, 0.0, 1.0);
    out.uv = vec2f(0.0);
    out.last = (frame.last_clip * vec4f(move_point(instance.last, move_point(last, corner.position)), 1.0)).xyw;
    out.colour = vec4f(bones[instance.bones + corner.bones.w].rgb, 0.5);
    out.fade_emission = vec2f(instance.fade, 0.0);
    out.flags = instance.flags;
    return out;
}

// ---- shadows

struct Pass {
    clip: mat4x4f,
}

@group(2) @binding(0) var<uniform> pass_view: Pass;

struct Cast {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) fade: f32,
}

// things on the side of the sun before the map are pressed onto its front, so they still cast shadows
fn pressed(clip: vec4f) -> vec4f {
    return vec4f(clip.xy, max(clip.z, 0.0), clip.w);
}

@vertex
fn vs_cast(corner: Corner, @builtin(instance_index) index: u32) -> Cast {
    let instance = instances[order[index]];
    var out: Cast;
    out.clip = pressed(pass_view.clip * vec4f(move_point(instance.now, moved(corner, instance).position), 1.0));
    out.uv = corner.uv;
    out.fade = instance.fade;
    return out;
}

@vertex
fn vs_cast_person(corner: SkinCorner, @builtin(instance_index) index: u32) -> Cast {
    let instance = instances[order[index]];
    let place = person(corner, instance);
    var out: Cast;
    out.clip = select(vec4f(2.0, 2.0, 2.0, 1.0), pressed(pass_view.clip * vec4f(place.xyz, 1.0)), place.w > 0.5);
    out.uv = vec2f(0.0);
    out.fade = instance.fade;
    return out;
}

@fragment
fn fs_cast(in: Cast) {
    let alpha = textureSampleBias(diffuse_map, diffuse_sampler, in.uv, -0.5).a;
    if (alpha < max(material.opaque_from, 0.05) || sieve(in.clip.xy) >= in.fade) {
        discard;
    }
}

// ---- the surface

struct Drawn {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
}

struct DrawnSurface {
    @location(0) colour: vec4f,
    @location(1) motion: vec2f,
    @location(2) reactive: f32,
    // normal, roughness
    @location(3) normal: vec4f,
    @location(4) albedo: vec4f,
}

struct Shaded {
    colour: vec4f,
    normal: vec3f,
    roughness: f32,
    albedo: vec3f,
}

fn parallax(uv: vec2f, view: vec3f, far: f32, dx: vec2f, dy: vec2f) -> vec2f {
    if (far > 100.0 || view.z <= 0.0) {
        return uv;
    }
    let near = 1.0 - smoothstep(80.0, 100.0, far);
    let count = mix(32.0, 8.0, clamp(min(view.z, far / 20.0), 0.0, 1.0));
    let step = 1.0 / count;
    let shift = view.xy * (material.relief.z * near * step);
    var spot = uv;
    var depth = 0.0;
    var height = textureSampleGrad(normal_map, other_sampler, spot, dx, dy).b;
    for (var index = 0; index < 32 && depth < height; index++) {
        spot -= shift;
        height = textureSampleGrad(normal_map, other_sampler, spot, dx, dy).b;
        depth += step;
    }
    let after = height - depth;
    let before = textureSampleGrad(normal_map, other_sampler, spot + shift, dx, dy).b - depth + step;
    let share = clamp(after / min(after - before, -1e-5), 0.0, 1.0);
    return spot + shift * share;
}

fn map_normal(rg: vec2f) -> vec3f {
    let xy = rg * 2.0 - 1.0;
    return vec3f(xy, sqrt(max(1.0 - dot(xy, xy), 0.0)));
}

// drops on the glass of a cab: each lives in a cell for a while, grows and falls. rg: tilt, b: how much of a drop is here
fn drops(uv: vec2f, grid: f32) -> vec3f {
    var result = vec3f(0.0);
    let rain = clamp(frame.weather.x, 0.0, 1.0);
    if (rain <= 0.0) {
        return result;
    }
    for (var layer = 0u; layer < 2u; layer++) {
        let p = uv * grid * (1.0 + f32(layer) * 1.3) + f32(layer) * 17.3;
        let cell = floor(p);
        let random = hash2(cell);
        let life = frame.time.x * (0.10 + 0.15 * random.x) + random.y * 7.0;
        let more = hash2(cell + floor(life) * 3.7);
        if (more.x > rain * 0.85) {
            continue;
        }
        let age = fract(life);
        let radius = (0.18 + 0.24 * more.y) * smoothstep(0.0, 0.08, age) * (1.0 - smoothstep(0.85, 1.0, age));
        let centre = 0.3 + 0.4 * hash2(cell + 9.1 + floor(life)) - vec2f(0.0, 0.15 * smoothstep(0.7, 1.0, age));
        let offset = (fract(p) - centre) / max(radius, 1e-3);
        let r2 = dot(offset, offset);
        if (r2 < 1.0) {
            result = vec3f(offset, smoothstep(1.0, 0.8, r2));
        }
    }
    return result;
}

// ways of drawing: all of it, with holes, translucent
const SOLID = 0u;
const HOLES = 1u;
const BLENDED = 2u;

fn surface(in: Shown, front: bool, way: u32) -> Shaded {
    let features = material.features;
    let far = length(in.place);
    let bias = frame.time.w;
    let screen = (in.flags & INSTANCE_SCREEN) != 0u;
    let inside = (in.flags & INSTANCE_INSIDE) != 0u;

    // steps to the next pixels, taken before the ways of the pixels part
    let uv_dx = dpdx(in.uv);
    let uv_dy = dpdy(in.uv);
    let place_dx = dpdx(in.place);
    let place_dy = dpdy(in.place);
    let sharp = exp2(bias);

    var normal = normalize(in.normal);
    let bad = !(dot(in.normal, in.normal) > 1e-12);
    // a side made from the place alone, for normals of no length
    let face = normalize(cross(place_dy, place_dx) + vec3f(0.0, 1e-20, 0.0));
    if (bad) {
        normal = face;
    }
    if (!front) {
        normal = -normal;
    }
    let tangent = normalize(in.tangent.xyz - normal * dot(in.tangent.xyz, normal) + vec3f(1e-9, 0.0, 0.0));
    let across = cross(normal, tangent) * in.tangent.w;
    let flat_normal = normal;

    var uv = in.uv;
    if ((features & PARALLAX) != 0u && material.relief.z != 0.0) {
        let view = normalize(-in.place);
        let local = vec3f(dot(view, tangent), dot(view, across), dot(view, normal));
        if ((frame.flags.x & FLAG_PARALLAX) != 0u) {
            uv = parallax(uv, local, far, uv_dx, uv_dy);
        } else if (far < 100.0) {
            let height = textureSampleGrad(normal_map, other_sampler, uv, uv_dx, uv_dy).b;
            let near = 1.0 - smoothstep(80.0, 100.0, far);
            uv -= local.xy / max(local.z, 0.2) * (height * (material.relief.z - material.relief.w) * 0.2 * near);
        }
    }
    var ripple = vec2f(0.0);
    if ((features & WATER) != 0u) {
        let move_on = fract(frame.time.x * 0.02 * material.special.y);
        let first = textureSample(extra_map, other_sampler, uv + vec2f(move_on, 0.0)).rg * 0.1;
        ripple = (textureSample(extra_map, other_sampler, uv + first + vec2f(0.0, move_on)).rg * 2.0 - 1.0)
            * 0.02 * material.special.x;
        uv += ripple;
    }

    var texel = vec4f(1.0);
    if ((features & COLOURED) == 0u || screen) {
        texel = textureSampleGrad(diffuse_map, diffuse_sampler, uv, uv_dx * sharp, uv_dy * sharp);
    }
    var bumps = vec4f(0.5, 0.5, 0.0, 1.0);
    if ((features & NORMAL) != 0u) {
        bumps = textureSampleGrad(normal_map, other_sampler, uv, uv_dx * sharp, uv_dy * sharp);
    }
    var gloss = vec4f(0.0);
    if ((features & GLOSS) != 0u || (features & PBR) != 0u) {
        gloss = textureSampleGrad(gloss_map, other_sampler, uv, uv_dx * sharp, uv_dy * sharp);
    }
    var pattern = vec4f(0.5, 0.5, 1.0, 0.0);
    if ((features & DETAIL) != 0u) {
        let scale = material.relief.x;
        pattern = textureSampleGrad(detail_map, other_sampler, uv * scale, uv_dx * scale * sharp, uv_dy * scale * sharp);
    }

    var result: Shaded;
    var alpha = texel.a;
    let alpha_step = max(fwidth(texel.a), 1e-3);
    if (way == BLENDED) {
        if (alpha >= material.blend_to) {
            discard;
        }
        alpha *= in.fade_emission.x;
    } else if (way == HOLES) {
        // with more samples a pixel, the edge of a leaf covers a part of them
        let cover = clamp((alpha - material.opaque_from) / alpha_step + 0.5, 0.0, 1.0);
        let least = select(0.5, 0.02, EDGE_SAMPLES);
        if (cover < least || sieve(in.clip.xy) >= in.fade_emission.x) {
            discard;
        }
        alpha = select(1.0, cover, EDGE_SAMPLES);
    } else {
        alpha = 1.0;
    }

    let albedo = texel.rgb * in.colour.rgb;

    if ((features & (NORMAL | DETAIL)) != 0u) {
        var local = map_normal(bumps.rg);
        if ((features & DETAIL) != 0u) {
            let small = map_normal(pattern.rg) * material.relief.y;
            local = vec3f(local.xy + small.xy, local.z);
        }
        normal = normalize(tangent * local.x + across * local.y + normal * max(local.z, 1e-3));
    }

    var s: Surface;
    s.place = in.place;
    s.flat_normal = flat_normal;
    s.albedo = albedo;
    s.highlight = in.colour.a;
    s.occlusion = 1.0;
    s.emission = in.fade_emission.y * albedo;
    s.matte_surface = (features & MATTE) != 0u;
    s.physical = (features & PBR) != 0u;
    s.sunless = (features & SUNLESS) != 0u;
    s.shadowless = (features & SHADOWLESS) != 0u;
    s.inside = inside;
    s.leaves = select(0.0, 1.0, (features & LEAVES) != 0u);
    s.reflectivity = material.reflection;
    let exponent = abs(material.glossiness);
    var roughness = 1.0;
    if ((features & GLOSS) != 0u && !s.physical) {
        s.specularity = gloss.r;
        s.metal = gloss.b;
        roughness = clamp(1.0 - gloss.g * exponent / max(exponent, 1.0), 0.0, 1.0);
    } else {
        // the exponent of the old highlight, as a roughness
        s.specularity = clamp((texel.r + texel.g + texel.b) * 0.5, 0.0, 1.0);
        roughness = sqrt(sqrt(2.0 / (exponent + 2.0)));
        s.varnish = !s.matte_surface;
    }
    if ((features & NORMAL) != 0u) {
        s.reflectivity *= min(bumps.a + select(0.0, pattern.a, (features & DETAIL) != 0u), 1.0);
    } else if ((features & REFLECTION) != 0u) {
        s.reflectivity *= textureSampleGrad(extra_map, other_sampler, uv, uv_dx, uv_dy).a;
        s.specularity = select(0.0, s.specularity, (features & GLOSS) != 0u);
    }
    if ((features & COLOURED) != 0u) {
        s.specularity = min(dot(in.colour.rgb, vec3f(0.5)), 1.0);
    }
    if (s.physical) {
        s.occlusion = gloss.r;
        roughness = clamp(gloss.g * material.special.x, 0.0, 1.0);
        s.metal = gloss.b;
        s.specularity = 0.5;
        s.highlight = 1.0;
        s.varnish = false;
        let shine = textureSampleGrad(extra_map, other_sampler, uv, uv_dx, uv_dy).rgb;
        s.emission += shine * material.special.y;
        s.varnish_weight = clamp(material.special.z * textureSampleGrad(mask_map, other_sampler, uv, uv_dx, uv_dy).r, 0.0, 1.0);
        s.varnish_roughness = max(material.special.w, 0.045);
    }
    if ((features & WATER) != 0u) {
        s.specularity = 0.25;
        s.varnish = false;
        roughness = 0.08;
    }

    var glass_alpha = alpha;
    if ((features & WIPED) != 0u) {
        s.varnish = true;
        s.reflectivity = max(s.reflectivity, 0.5);
        let drop = drops(uv, max(material.special.x, 4.0));
        if (drop.z > 0.0) {
            let tilt = length(drop.xy);
            normal = normalize(normal + (tangent * drop.x + across * drop.y) * 0.8);
            // a bright rim round a clear middle, which shows the sky upside down
            let rim = smoothstep(0.45, 0.95, tilt);
            glass_alpha = max(glass_alpha, drop.z * mix(0.22, 0.75, rim));
            s.albedo = mix(s.albedo, vec3f(0.35), drop.z);
        }
        glass_alpha = max(glass_alpha, 0.12 * clamp(frame.weather.x, 0.0, 1.0));
    }

    // water and snow on what is in the open
    let open = !inside && !s.sunless && (features & (WATER | WIPED)) == 0u;
    let wetness = frame.weather.z;
    let snow = frame.weather.w;
    if (open && (wetness > 0.01 || snow > 0.01)) {
        let ground = in.place + frame.anchor.xyz;
        let up = normal.y;
        let spread = textureSampleGrad(noise_map, noise_sampler, ground.xz / 16.0, place_dx.xz / 16.0, place_dy.xz / 16.0);
        var covered = 0.0;
        if (snow > 0.01) {
            let level = 1.0 - snow * 1.25;
            covered = smoothstep(0.25, 0.6, up) * smoothstep(level - 0.15, level + 0.15, spread.r * 0.6 + spread.g * 0.4);
            s.albedo = mix(s.albedo, vec3f(0.80, 0.84, 0.90), covered);
            normal = normalize(mix(normal, flat_normal, covered * 0.7));
            roughness = mix(roughness, 0.75, covered);
            s.specularity = mix(s.specularity, 0.35, covered);
            s.reflectivity *= 1.0 - covered;
            s.metal *= 1.0 - covered;
            s.highlight = mix(s.highlight, 0.5, covered);
        }
        let wet = wetness * (1.0 - covered) * mix(0.35, 1.0, smoothstep(-0.2, 0.6, up));
        if (wet > 0.001) {
            // the water soaks into what isn't metal and darkens it, and lies in the hollows of level ground
            s.albedo *= mix(1.0, 0.62, wet * (1.0 - s.metal) * 0.8);
            let puddle = smoothstep(0.97, 0.995, flat_normal.y) * smoothstep(0.62 - 0.2 * wetness, 0.72, spread.r) * wet;
            normal = normalize(mix(normal, flat_normal, puddle));
            roughness = mix(roughness, min(roughness, mix(0.25, 0.06, puddle)), wet * 0.85);
            s.specularity = mix(s.specularity, max(s.specularity, 0.5), wet);
            s.reflectivity = mix(s.reflectivity, max(s.reflectivity, mix(0.25, 0.9, puddle)), wet * 0.8);
            s.highlight = max(s.highlight, wet * 0.5);
            s.matte_surface = s.matte_surface && wet < 0.05;
        }
    }

    s.normal = normal;
    s.roughness = steady_roughness(dpdx(normal), dpdy(normal), roughness);
    let w = dot(vec3f(frame.steady_clip[0].w, frame.steady_clip[1].w, frame.steady_clip[2].w), in.place);
    var colour = shade(s, in.clip.xy, w);
    if ((features & WATER) != 0u) {
        let facing = pow(max(dot(flat_normal, normalize(-in.place)), 0.0), 0.2);
        glass_alpha = clamp(1.0 - facing + alpha, 0.0, 1.0);
    }
    result.colour = vec4f(through_air(colour, in.place), glass_alpha);
    result.normal = normal;
    result.roughness = s.roughness;
    result.albedo = s.albedo;
    if (screen) {
        result.colour = vec4f(screen_light(albedo) * in.fade_emission.y, alpha);
        result.roughness = 1.0;
    }
    return result;
}

fn drawn(in: Shown, shaded: Shaded) -> Drawn {
    var out: Drawn;
    out.colour = vec4f(min(shaded.colour.rgb, vec3f(60000.0)), shaded.colour.a);
    out.motion = movement(frame.steady_clip * vec4f(in.place, 1.0), in.last);
    // the picture of a screen changes without anything moving
    out.reactive = select(0.0, 0.8, (in.flags & INSTANCE_SCREEN) != 0u);
    return out;
}

@fragment
fn fs_opaque(in: Shown, @builtin(front_facing) front: bool) -> Drawn {
    return drawn(in, surface(in, front, SOLID));
}

@fragment
fn fs_holes(in: Shown, @builtin(front_facing) front: bool) -> Drawn {
    return drawn(in, surface(in, front, HOLES));
}

@fragment
fn fs_opaque_surface(in: Shown, @builtin(front_facing) front: bool) -> DrawnSurface {
    return drawn_surface(in, surface(in, front, SOLID));
}

@fragment
fn fs_holes_surface(in: Shown, @builtin(front_facing) front: bool) -> DrawnSurface {
    return drawn_surface(in, surface(in, front, HOLES));
}

fn drawn_surface(in: Shown, shaded: Shaded) -> DrawnSurface {
    let plain = drawn(in, shaded);
    return DrawnSurface(plain.colour, plain.motion, plain.reactive, vec4f(shaded.normal * 0.5 + 0.5, shaded.roughness),
                        vec4f(shaded.albedo, 1.0));
}

@fragment
fn fs_blend(in: Shown, @builtin(front_facing) front: bool) -> Drawn {
    let shaded = surface(in, front, BLENDED);
    var out = drawn(in, shaded);
    out.reactive = max(out.reactive, shaded.colour.a * 0.7);
    return out;
}
