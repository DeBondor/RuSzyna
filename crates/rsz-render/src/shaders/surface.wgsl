// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/vertex.vert, shaders/ogl46/mat_*.frag,
// shaders/ogl46/mat_*.glsl, shaders/ogl46/light_common.glsl
// The surfaces of models and people: one shader for all kinds of materials, told apart by bits. What lies on them and changes the
// light around them is in the files of the effects.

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
    // the first of its bones, in vectors; for models that and 1, and 0 when they don't bend
    bones: u32,
}

const INSTANCE_INSIDE = 1u;
const INSTANCE_SCREEN = 2u;

// the bits of KNOWN which are no features of the material: `Known` in batches.rs
const KNOWN_INSIDE = 0x1000000u;
const KNOWN_SCREEN = 0x2000000u;
const KNOWN_BENDS = 0x4000000u;

struct Material {
    features: u32,
    // pixels under the first are left out among the opaque ones, pixels over the second among the translucent ones
    opaque_from: f32,
    blend_to: f32,
    reflection: f32,
    relief: vec4f,
    special: vec4f,
    glossiness: f32,
    // for the effects: `MaterialDesc::effects`
    effect_a: f32,
    effect_b: f32,
    effect_c: f32,
}

@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(13) var<storage, read> order: array<u32>;
@group(0) @binding(8) var<storage, read> bones: array<vec4f>;
// of the corners of the models which bend, three numbers each: four bones, four shares
@group(0) @binding(14) var<storage, read> bone_weights: array<u32>;

@group(3) @binding(0) var<uniform> material: Material;
@group(3) @binding(1) var diffuse_map: texture_2d<f32>;
@group(3) @binding(2) var normal_map: texture_2d<f32>;
@group(3) @binding(3) var gloss_map: texture_2d<f32>;
@group(3) @binding(4) var detail_map: texture_2d<f32>;
@group(3) @binding(5) var extra_map: texture_2d<f32>;
@group(3) @binding(6) var mask_map: texture_2d<f32>;
@group(3) @binding(7) var diffuse_sampler: sampler;
@group(3) @binding(8) var other_sampler: sampler;

struct Corner {
    @location(0) position: vec3f,
    @location(1) uv: vec2f,
    @location(2) normal: vec4f,
    @location(3) tangent: vec4f,
    // its place among the corners of the model
    @builtin(vertex_index) number: u32,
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

// the features of the material
fn features_of() -> u32 {
    return select(material.features, KNOWN, IS_KNOWN);
}

fn is_inside(flags: u32) -> bool {
    return select((flags & INSTANCE_INSIDE) != 0u, (KNOWN & KNOWN_INSIDE) != 0u, IS_KNOWN);
}

fn is_screen(flags: u32) -> bool {
    return select((flags & INSTANCE_SCREEN) != 0u, (KNOWN & KNOWN_SCREEN) != 0u, IS_KNOWN);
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

// where a corner is, now and in the last picture, before it goes from the model to the world
fn corner_of(corner: Corner, instance: Instance) -> Moved {
    if ((!IS_KNOWN || (KNOWN & KNOWN_BENDS) != 0u) && instance.bones > 0u) {
        return bent(corner, instance);
    }
    let at = moved(corner, instance);
    if (WITH_SWAY) {
        return sway(at, corner, instance);
    }
    return at;
}

// Features::BEYOND_BLADES
const BEYOND_BLADES = 2097152u;

// how much is there of a thing: of the planes of a clump of grass nothing where blades stand in their place. All of a triangle has the
// number of its first corner
fn beyond_blades(place: vec3f, there: f32) -> f32 {
    if ((features_of() & BEYOND_BLADES) == 0u) {
        return there;
    }
    return there * smoothstep(material.effect_a, material.effect_b, length(place));
}

@vertex
fn vs_model(corner: Corner, @builtin(instance_index) index: u32) -> Shown {
    let instance = instances[order[index]];
    var out: Shown;
    let at = corner_of(corner, instance);
    let place = on_globe(move_point(instance.now, at.position));
    out.clip = frame.clip * vec4f(place, 1.0);
    out.place = place;
    out.normal = turn_normal(instance.now, at.normal);
    out.tangent = vec4f(turn(instance.now, at.tangent), sign(corner.normal.w));
    out.uv = corner.uv;
    if ((features_of() & CORNER_COLOURS) != 0u) {
        // red and green are in the place in the texture, the root of blue is where the texture would run to
        out.tangent = vec4f(turn(instance.now, vec3f(1.0, 0.0, 0.0)), corner.tangent.x * corner.tangent.x);
    }
    out.last = (frame.last_clip * vec4f(on_globe(move_point(instance.last, at.last)), 1.0)).xyw;
    out.colour = instance.colour;
    out.fade_emission = vec2f(beyond_blades(place, instance.fade), instance.emission);
    out.flags = instance.flags;
    return out;
}

// where the corners of a thing are which neither bends nor sways, from a list of the places alone: the same numbers in the same order as in
// `vs_model`, for the depth has to be the same to the last bit
@vertex
fn vs_laid(@location(0) position: vec3f, @builtin(instance_index) index: u32) -> @invariant @builtin(position) vec4f {
    return frame.clip * vec4f(on_globe(move_point(instances[order[index]].now, position)), 1.0);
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
    let place = on_globe(move_point(instance.now, move_point(bone(instance.bones + REGIONS, corner), corner.position)));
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
    out.last = (frame.last_clip * vec4f(on_globe(move_point(instance.last, move_point(last, corner.position))), 1.0)).xyw;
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

// things on the side of the sun before the map are pressed onto its front, so they still cast shadows. Before the map of a lamp
// is only the lamp itself, which casts none
fn pressed(clip: vec4f) -> vec4f {
    let of_lamp = any(vec3f(pass_view.clip[0].w, pass_view.clip[1].w, pass_view.clip[2].w) != vec3f(0.0));
    return vec4f(clip.xy, select(max(clip.z, 0.0), clip.z, of_lamp), clip.w);
}

@vertex
fn vs_cast(corner: Corner, @builtin(instance_index) index: u32) -> Cast {
    let instance = instances[order[index]];
    var out: Cast;
    let place = on_globe(move_point(instance.now, corner_of(corner, instance).position));
    out.clip = pressed(pass_view.clip * vec4f(place, 1.0));
    out.uv = corner.uv;
    out.fade = beyond_blades(place, instance.fade);
    return out;
}

@vertex
fn vs_cast_laid(@location(0) position: vec3f, @builtin(instance_index) index: u32) -> @builtin(position) vec4f {
    return pressed(pass_view.clip * vec4f(on_globe(move_point(instances[order[index]].now, position)), 1.0));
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

// Features::SWAYS
const ON_TREE = 32768u;

// whether a pixel is not drawn of a thing of which only so much is there. Of a level of detail of a generated tree which begins where another
// ends that is below 0: it has the pixels the other one leaves out
fn is_left_out(pixel: vec2f, there: f32) -> bool {
    let noise = sieve(pixel);
    if ((features_of() & ON_TREE) != 0u && there < 0.0) {
        return noise < -there;
    }
    return noise >= there;
}

@fragment
fn fs_cast(in: Cast) {
    let alpha = textureSampleBias(diffuse_map, diffuse_sampler, in.uv, -0.5).a;
    if (alpha < max(material.opaque_from, 0.05) || is_left_out(in.clip.xy, in.fade)) {
        discard;
    }
}

// ---- the surface

// how deep a place of the surface lies under its highest one, as each kind of material has it
fn hollow(spot: vec2f, dx: vec2f, dy: vec2f) -> f32 {
    if ((features_of() & PBR) != 0u) {
        // a picture of its own, white the highest
        return 1.0 - textureSampleGrad(detail_map, other_sampler, spot, dx, dy).r;
    }
    return textureSampleGrad(normal_map, other_sampler, spot, dx, dy).b;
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
    var height = hollow(spot, dx, dy);
    for (var index = 0; index < 32 && depth < height; index++) {
        spot -= shift;
        height = hollow(spot, dx, dy);
        depth += step;
    }
    let after = height - depth;
    let before = hollow(spot + shift, dx, dy) - depth + step;
    let share = clamp(after / min(after - before, -1e-5), 0.0, 1.0);
    return spot + shift * share;
}

fn map_normal(rg: vec2f) -> vec3f {
    let xy = rg * 2.0 - 1.0;
    return vec3f(xy, sqrt(max(1.0 - dot(xy, xy), 0.0)));
}

// from the numbers of a picture to light
fn from_screen(c: vec3f) -> vec3f {
    return select(pow((max(c, vec3f(0.04045)) + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

// the picture of a screen: four places over the pixel on a turned grid, each from the level one finer than the pixel needs. Small letters
// keep their edges where one place of the coarser level blurs them (shaders/vk14/screen_display.glsl)
fn screen_texel(uv: vec2f, dx: vec2f, dy: vec2f) -> vec4f {
    let sum = textureSampleGrad(diffuse_map, diffuse_sampler, uv + 0.125 * dx + 0.375 * dy, 0.5 * dx, 0.5 * dy)
        + textureSampleGrad(diffuse_map, diffuse_sampler, uv + 0.375 * dx - 0.125 * dy, 0.5 * dx, 0.5 * dy)
        + textureSampleGrad(diffuse_map, diffuse_sampler, uv - 0.125 * dx - 0.375 * dy, 0.5 * dx, 0.5 * dy)
        + textureSampleGrad(diffuse_map, diffuse_sampler, uv - 0.375 * dx + 0.125 * dy, 0.5 * dx, 0.5 * dy);
    return 0.25 * sum;
}

// the colour of a plant at a place of the world, lighter or darker and of another green in patches of some metres
// (shaders/vk14/plant_shade.glsl). The place repeats every 1024 m, and the waves with it: their lengths are the nearest which do
fn plant_shade(albedo: vec3f, at: vec2f) -> vec3f {
    let turn = 6.2831853 / 1024.0;
    let light = 1.0 + 0.12 * sin(dot(at, vec2f(86.0, 34.0) * turn) + 2.0 * sin(dot(at, vec2f(-28.0, 77.0) * turn)));
    let hue = sin(dot(at, vec2f(37.0, -83.0) * turn) + 2.0 * sin(dot(at, vec2f(67.0, 21.0) * turn)));
    let most = max(albedo.r, max(albedo.g, albedo.b));
    let least = min(albedo.r, min(albedo.g, albedo.b));
    let green = clamp((most - least) / max(most, 1e-4) * 2.0, 0.0, 1.0);
    return albedo * mix(vec3f(1.0), light * vec3f(1.0 + 0.14 * hue, 1.0 + 0.04 * hue, 1.0 - 0.2 * hue), green);
}

// ways of drawing: all of it, with holes, translucent
const SOLID = 0u;
const HOLES = 1u;
const BLENDED = 2u;

fn surface(in: Shown, front: bool, way: u32) -> Shaded {
    let features = features_of();
    let far = length(in.place);
    let bias = frame.time.w;
    let screen = is_screen(in.flags);
    let inside = is_inside(in.flags);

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
            let height = hollow(uv, uv_dx, uv_dy);
            let near = 1.0 - smoothstep(80.0, 100.0, far);
            if ((features & PBR) != 0u) {
                uv -= local.xy * (height * material.relief.z * near);
            } else {
                uv -= local.xy / max(local.z, 0.2) * (height * (material.relief.z - material.relief.w) * 0.2 * near);
            }
        }
    }
    if ((features & WATER) != 0u) {
        uv += plain_waves(uv);
    }

    var texel = vec4f(1.0);
    if (screen) {
        texel = screen_texel(uv, uv_dx * sharp, uv_dy * sharp);
    } else if ((features & CORNER_COLOURS) != 0u) {
        texel = vec4f(in.uv, in.tangent.w, 1.0);
    } else if ((features & COLOURED) == 0u) {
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
        if (cover < least || is_left_out(in.clip.xy, in.fade_emission.x)) {
            discard;
        }
        alpha = select(1.0, cover, EDGE_SAMPLES);
    } else {
        alpha = 1.0;
    }

    let own_alpha = alpha;
    var albedo = texel.rgb * in.colour.rgb;
    if (WITH_PLANTS && (features & NORMAL) != 0u && (features & (SUNLESS | SHADOWLESS)) != 0u && !inside) {
        albedo = plant_shade(albedo, in.place.xz + frame.anchor.xz);
    }

    if ((features & (NORMAL | DETAIL)) != 0u) {
        var local = map_normal(bumps.rg);
        if ((features & DETAIL) != 0u) {
            let small = map_normal(pattern.rg);
            let deep = select(local.z, local.z * small.z, (features & PBR) != 0u);
            local = vec3f(local.xy + small.xy * material.relief.y, deep);
        }
        normal = normalize(tangent * local.x + across * local.y + normal * max(local.z, 1e-3));
    }

    var s: Surface;
    s.place = in.place;
    s.flat_normal = flat_normal;
    s.normal = normal;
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
    if ((features & GLOSS) != 0u && !s.physical) {
        s.specularity = gloss.r;
        s.metal = gloss.b;
        s.roughness = clamp(1.0 - gloss.g * exponent / max(exponent, 1.0), 0.0, 1.0);
    } else {
        // the exponent of the old highlight, as a roughness
        s.specularity = clamp((texel.r + texel.g + texel.b) * 0.5, 0.0, 1.0);
        s.roughness = sqrt(sqrt(2.0 / (exponent + 2.0)));
        s.varnish = !s.matte_surface;
    }
    if (s.physical) {
        // how much it reflects is a number of the material, not of its textures
        s.specularity = 0.5 * in.colour.a;
    } else if ((features & NORMAL) != 0u) {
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
        s.roughness = clamp(gloss.g * material.special.x, 0.0, 1.0);
        s.metal = gloss.b;
        s.highlight = 1.0;
        s.varnish = false;
        let shine = textureSampleGrad(extra_map, other_sampler, uv, uv_dx, uv_dy).rgb;
        // the picture of the light is a picture to be seen, the others are numbers
        s.emission += from_screen(shine) * material.special.y;
        if (material.special.z > 0.0) {
            let coat = textureSampleGrad(mask_map, other_sampler, uv, uv_dx, uv_dy).rg;
            s.varnish_weight = clamp(material.special.z * coat.r, 0.0, 1.0);
            s.varnish_roughness = clamp(coat.g + material.special.w, 0.045, 1.0);
        }
    }

    let w = dot(vec3f(frame.steady_clip[0].w, frame.steady_clip[1].w, frame.steady_clip[2].w), in.place);
    let spot = Spot(in.clip.xy, far, w, uv, uv_dx * sharp, uv_dy * sharp, place_dx, place_dy, tangent, across, features);
    // the effects, each in a file of its own
    if ((features & WATER) != 0u) {
        if ((features & GLOSS) == 0u) {
            s = plain_water(s);
        }
        var water = Covered(s, 0.0);
        if (WITH_LAKE) {
            water = lake(s, spot, alpha);
        } else {
            water.alpha = plain_water_alpha(s, alpha);
        }
        s = water.s;
        alpha = water.alpha;
    }
    if ((features & WIPED) != 0u) {
        var pane = Covered(s, alpha);
        if (WITH_GLASS) {
            pane = glass(s, spot, alpha);
        } else {
            pane = plain_glass(s, spot, alpha);
        }
        s = pane.s;
        alpha = pane.alpha;
    }
    if (WITH_TRACK) {
        s = track_blend(s, spot);
    }
    if (WITH_LINE_DUST) {
        s = dusty(s, spot, in.flags);
    }
    // water and snow on what is in the open
    if (!BARE) {
        if (WITH_GROUND) {
            if (way != SOLID) {
                s = snowy_leaves(s, spot);
            }
            s = ground_cover(s, spot);
        } else {
            s = plain_cover(s, spot);
        }
    }
    if (WITH_OCCLUSION) {
        s.occlusion *= scene_occlusion(s, spot);
    }
    let normal_dx = dpdx(s.normal);
    let normal_dy = dpdy(s.normal);
    s.roughness = steady_roughness(normal_dx, normal_dy, s.roughness);
    if (s.varnish_weight > 0.0) {
        s.varnish_roughness = steady_roughness(normal_dx, normal_dy, s.varnish_roughness);
    }
    var colour = vec4f(shade(s, in.clip.xy, w), alpha);
    if (WITH_LAKE && (features & WATER) != 0u) {
        colour = lake_light(colour, s, spot);
    }
    var result = Shaded(vec4f(through_air(colour.rgb, in.place), colour.a), s.normal, s.roughness, s.albedo);
    if (screen) {
        result.colour = vec4f(screen_light(albedo * in.fade_emission.y), own_alpha);
        result.roughness = 1.0;
    }
    return result;
}

fn drawn_model(in: Shown, shaded: Shaded) -> Drawn {
    // the picture of a screen changes without anything moving
    return drawn(shaded, in.place, in.last, select(0.0, 0.8, is_screen(in.flags)));
}

@fragment
fn fs_opaque(in: Shown, @builtin(front_facing) front: bool) -> Drawn {
    return drawn_model(in, surface(in, front, SOLID));
}

@fragment
fn fs_holes(in: Shown, @builtin(front_facing) front: bool) -> Drawn {
    return drawn_model(in, surface(in, front, HOLES));
}

@fragment
fn fs_opaque_normals(in: Shown, @builtin(front_facing) front: bool) -> DrawnNormals {
    let shaded = surface(in, front, SOLID);
    return with_normals(drawn_model(in, shaded), shaded);
}

@fragment
fn fs_holes_normals(in: Shown, @builtin(front_facing) front: bool) -> DrawnNormals {
    let shaded = surface(in, front, HOLES);
    return with_normals(drawn_model(in, shaded), shaded);
}

@fragment
fn fs_opaque_surface(in: Shown, @builtin(front_facing) front: bool) -> DrawnSurface {
    let shaded = surface(in, front, SOLID);
    return with_surface(drawn_model(in, shaded), shaded);
}

@fragment
fn fs_holes_surface(in: Shown, @builtin(front_facing) front: bool) -> DrawnSurface {
    let shaded = surface(in, front, HOLES);
    return with_surface(drawn_model(in, shaded), shaded);
}

@fragment
fn fs_blend(in: Shown, @builtin(front_facing) front: bool) -> Drawn {
    let shaded = surface(in, front, BLENDED);
    var out = drawn_model(in, shaded);
    out.reactive = max(out.reactive, shaded.colour.a * 0.7);
    return out;
}

// ---- the early depth: the holes the picture will have. Pixels the picture may leave out in part are left to it whole

@fragment
fn fs_depth_holes(in: Shown) {
    let sharp = exp2(frame.time.w);
    let alpha = textureSampleGrad(diffuse_map, diffuse_sampler, in.uv, dpdx(in.uv) * sharp, dpdy(in.uv) * sharp).a;
    let step = max(fwidth(alpha), 1e-3);
    let cover = clamp((alpha - material.opaque_from) / step + 0.5, 0.0, 1.0);
    let least = select(0.5, 0.999, EDGE_SAMPLES);
    if (cover < least || is_left_out(in.clip.xy, in.fade_emission.x) || (features_of() & PARALLAX) != 0u) {
        discard;
    }
}
