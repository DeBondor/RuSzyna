// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/light_common.glsl, shaders/ogl46/common.glsl
// How surfaces are lit. The units are those of the ambient light: a white matt surface lit by 1 shows 1.

struct Lamp {
    // place from the camera, distance the light ends at
    place_range: vec4f,
    // colour times strength, radius of the shining ball; below zero: the light falls off as 1 / (distance^2 + radius^2)
    colour_radius: vec4f,
    // the way it shines, and its kind: 0 all around, 1 a cone, 2 a beam, from 4 on the headlights of a train with the numbers of their
    // picture (headlights_kind in lights.rs)
    direction_kind: vec4f,
    // cosines of the outer and the inner cone, number of its shadow map or -1, or -2 when nothing casts shadows in it, how well
    // the beam is seen
    cone: vec4f,
}

@group(0) @binding(2) var<storage, read> lamps: array<Lamp>;
// for each cluster the first of its lamps * 256 + their count, then the numbers of the lamps
@group(0) @binding(3) var<storage, read> clusters: array<u32>;

const CLUSTERS = vec3u(16u, 9u, 24u);

struct Surface {
    // from the camera, metres
    place: vec3f,
    // of the triangle, on the side which is seen
    flat_normal: vec3f,
    normal: vec3f,
    albedo: vec3f,
    // share of the surroundings reflected
    reflectivity: f32,
    // 0.5 is a reflectance of 4 %
    specularity: f32,
    metal: f32,
    roughness: f32,
    // scale of the highlights of the sun and the lamps
    highlight: f32,
    occlusion: f32,
    emission: vec3f,
    // share of the sun let through from behind
    leaves: f32,
    matte_surface: bool,
    // the reflection is that of a varnish over a rough surface
    varnish: bool,
    // physically based: no tricks
    physical: bool,
    sunless: bool,
    shadowless: bool,
    inside: bool,
    varnish_weight: f32,
    varnish_roughness: f32,
}

// kinds of materials, as bits. What is no model has none of them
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
const CORNER_COLOURS = 131072u;

// what the effects get to know besides about the pixel a surface is drawn into
struct Spot {
    // in the picture
    pixel: vec2f,
    // the way to the surface and its part along the view, metres
    far: f32,
    depth: f32,
    uv: vec2f,
    // steps to the next pixels
    uv_dx: vec2f,
    uv_dy: vec2f,
    place_dx: vec3f,
    place_dy: vec3f,
    // the axes of the texture on the surface
    tangent: vec3f,
    across: vec3f,
    // bits of the material
    features: u32,
}

// a surface with something on it, and its opacity
struct Covered {
    s: Surface,
    alpha: f32,
}

fn sky_light(n: vec3f) -> vec3f {
    let more = frame.ambient[1].rgb * (0.488603 * n.y) + frame.ambient[2].rgb * (0.488603 * n.z)
        + frame.ambient[3].rgb * (0.488603 * n.x) + frame.ambient[4].rgb * (1.092548 * n.x * n.y)
        + frame.ambient[5].rgb * (1.092548 * n.y * n.z) + frame.ambient[6].rgb * (0.315392 * (3.0 * n.z * n.z - 1.0))
        + frame.ambient[7].rgb * (1.092548 * n.x * n.z) + frame.ambient[8].rgb * (0.546274 * (n.x * n.x - n.y * n.y));
    return max(frame.ambient[0].rgb + more, vec3f(0.0));
}

fn reflectance(f0: vec3f, roughness: f32, facing: f32) -> vec3f {
    // Karis' fit of the reflection of an even surrounding
    let r = roughness * vec4f(-1.0, -0.0275, -0.572, 0.022) + vec4f(1.0, 0.0425, 1.040, -0.040);
    let a = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    let scale = vec2f(-1.04, 1.04) * a + r.zw;
    return f0 * scale.x + scale.y;
}

// highlight of a light, in the units of the diffuse light: pi times the microfacet brdf times the cosine
fn highlight(light: vec3f, normal: vec3f, view: vec3f, f0: vec3f, roughness: f32, most: f32) -> vec3f {
    let nl = dot(normal, light);
    if (nl <= 0.0) {
        return vec3f(0.0);
    }
    let h = normalize(light + view);
    let nv = max(dot(normal, view), 1e-4);
    let nh = max(dot(normal, h), 0.0);
    let vh = max(dot(view, h), 0.0);
    let a = roughness * roughness;
    let a2 = a * a;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    let spread = a2 / (PI * d * d);
    let k = (roughness + 1.0) * (roughness + 1.0) / 8.0;
    let hidden = 1.0 / ((nv * (1.0 - k) + k) * (nl * (1.0 - k) + k));
    let brdf = spread * hidden / 4.0;
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
    return fresnel * (min(brdf, most) * nl * PI);
}

// ---- shadows

// share of the light which passes, 9 bilinear lookups in 4 gathers
fn shadow_lookup(place: vec3f, layer: i32) -> f32 {
    let size = frame.misc.y;
    let texel = frame.misc.z;
    if ((frame.flags.x & FLAG_SOFT_SHADOWS) == 0u) {
        return textureSampleCompareLevel(shadow_maps, shadow_sampler, place.xy, layer, place.z);
    }
    let uv = place.xy * size - 0.5;
    let base = floor(uv);
    let f = uv - base;
    let g00 = textureGatherCompare(shadow_maps, shadow_sampler, base * texel, layer, place.z);
    let g10 = textureGatherCompare(shadow_maps, shadow_sampler, (base + vec2f(2.0, 0.0)) * texel, layer, place.z);
    let g01 = textureGatherCompare(shadow_maps, shadow_sampler, (base + vec2f(0.0, 2.0)) * texel, layer, place.z);
    let g11 = textureGatherCompare(shadow_maps, shadow_sampler, (base + vec2f(2.0, 2.0)) * texel, layer, place.z);
    let sum = dot(g00, vec4f(1.0 - f.x, 1.0, 1.0 - f.y, (1.0 - f.x) * (1.0 - f.y)))
        + dot(g10, vec4f(1.0, f.x, f.x * (1.0 - f.y), 1.0 - f.y))
        + dot(g01, vec4f((1.0 - f.x) * f.y, f.y, 1.0, 1.0 - f.x))
        + dot(g11, vec4f(f.y, f.x * f.y, f.x, 1.0));
    return sum / 9.0;
}

fn sun_passes(place: vec3f, normal: vec3f) -> f32 {
    let count = frame.flags.y;
    let distance2 = dot(place, place);
    let facing = clamp(dot(normal, frame.key_direction.xyz), 0.0, 1.0);
    for (var cascade = 0u; cascade < count; cascade++) {
        if (distance2 > frame.cascade_far[cascade]) {
            continue;
        }
        // moved off the surface by about a texel, so that it does not shade itself
        let moved = place + normal * (frame.cascade_texel[cascade] * (0.4 + 1.5 * (1.0 - facing)));
        let spot = (frame.cascades[cascade] * vec4f(moved, 1.0)).xyz;
        let edge = 3.0 * frame.misc.z;
        if (all(spot.xy > vec2f(edge)) && all(spot.xy < vec2f(1.0 - edge)) && spot.z < 1.0) {
            let passes = shadow_lookup(vec3f(spot.xy, max(spot.z, 0.0)), i32(cascade));
            // the last map ends softly
            if (cascade + 1u == count) {
                return mix(passes, 1.0, smoothstep(0.8, 1.0, sqrt(distance2 / frame.cascade_far[cascade])));
            }
            return passes;
        }
    }
    return 1.0;
}

fn lamp_passes(map: i32, place: vec3f, normal: vec3f) -> f32 {
    let clip = frame.lamp_maps[map] * vec4f(place + normal * (0.02 + 0.002 * length(place)), 1.0);
    if (clip.w <= 0.05) {
        return 1.0;
    }
    let spot = clip.xyz / clip.w;
    if (any(spot.xy < vec2f(0.0)) || any(spot.xy > vec2f(1.0)) || spot.z > 1.0) {
        return 1.0;
    }
    return shadow_lookup(vec3f(spot.xy, spot.z - 0.00002), map + i32(frame.flags.w));
}

// ---- lamps

// light on a surface from a ball of even brightness, in the units a point gives n.l / d^2 in
fn ball_light(nl: f32, distance2: f32, radius: f32) -> f32 {
    let radius2 = radius * radius;
    if (distance2 <= radius2) {
        return 1.0 / radius2;
    }
    let sin2 = radius2 / distance2;
    if (nl * nl > sin2) {
        return max(nl, 0.0) / distance2;
    }
    // a part of the ball is under the horizon of the surface
    let sine = sqrt(max(1.0 - nl * nl, 1e-8));
    let x = sqrt(max(1.0 / sin2 - 1.0, 1e-8));
    let y = clamp(-x * nl / sine, -1.0, 1.0);
    let root = sine * sqrt(max(1.0 - y * y, 0.0));
    let form = (nl * acos(y) - x * root) * sin2 + atan(root / x);
    return max(form, 0.0) / (PI * radius2);
}

// tangent of half of the angle the picture of the headlights is thrown in, which is 5 degrees
const THROWN = 0.0436609;

// light of the headlights of a train by their picture, at a place from the lamp
fn headlights(kind: f32, axis: vec3f, place: vec3f) -> f32 {
    let packed = u32(kind) - 4u;
    let along = dot(place, axis);
    if (along <= 0.0) {
        return 0.0;
    }
    let right = normalize(cross(axis, vec3f(0.0, 1.0, 0.0)));
    let up = dot(place, cross(right, axis)) - (f32(packed >> 11u) * 0.1 - 3.2);
    let half = THROWN * (f32((packed >> 3u) & 255u) * 0.5 + along);
    let uv = vec2f(dot(place, right), -up) / (2.0 * half) + 0.5;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
        return 0.0;
    }
    let beams = textureSampleLevel(light_pictures, sky_sampler, uv, 1, 0.0).rgb
        * vec3f(vec3u(packed, packed >> 1u, packed >> 2u) & vec3u(1u));
    return max(beams.r, max(beams.g, beams.b));
}

fn cluster_of(pixel: vec2f, distance: f32) -> u32 {
    let tile = min(vec2u(pixel * frame.clusters.xy), CLUSTERS.xy - 1u);
    let slice = clamp(i32(floor(log(max(distance, 1e-4)) * frame.clusters.z + frame.clusters.w)), 0, i32(CLUSTERS.z) - 1);
    return tile.x + CLUSTERS.x * (tile.y + CLUSTERS.y * u32(slice));
}

// the highlight of a ball lies at its point nearest to the reflected ray, and is spread by its size
fn ball_highlight(way: vec3f, far: f32, radius: f32, normal: vec3f, view: vec3f, f0: vec3f, roughness: f32) -> vec3f {
    let mirrored = reflect(-view, normal);
    let to_ray = dot(way, mirrored) * mirrored - way;
    let nearest = way + to_ray * clamp(radius * inverseSqrt(max(dot(to_ray, to_ray), 1e-8)), 0.0, 1.0);
    let alpha = roughness * roughness;
    let wide = clamp(alpha + 0.5 * radius / far, 1e-4, 1.0);
    let energy = (alpha / wide) * (alpha / wide);
    return energy * highlight(normalize(nearest), normal, view, f0, roughness, 16.0);
}

struct Lit {
    diffuse: vec3f,
    specular: vec3f,
    varnish: vec3f,
}

fn lamp_light(s: Surface, view: vec3f, f0: vec3f, pixel: vec2f, distance: f32) -> Lit {
    var lit = Lit(vec3f(0.0), vec3f(0.0), vec3f(0.0));
    let entry = clusters[cluster_of(pixel, distance)];
    let first = entry >> 8u;
    let count = entry & 255u;
    var contacts = 0;
    if (WITH_CONTACT) {
        contacts = i32(frame.contact_more.x);
    }
    for (var index = 0u; index < count; index++) {
        let lamp = lamps[clusters[first + index]];
        let way = lamp.place_range.xyz - s.place;
        let distance2 = dot(way, way);
        let far = sqrt(max(distance2, 1e-8));
        let light = way / far;
        // smoothly to nothing where the light ends
        let edge = clamp(1.0 - pow(far / lamp.place_range.w, 4.0), 0.0, 1.0);
        var strength = edge * edge;
        let kind = lamp.direction_kind.w;
        let along = dot(-light, lamp.direction_kind.xyz);
        if (kind > 2.5) {
            strength *= headlights(kind, lamp.direction_kind.xyz, -way);
        } else if (kind > 0.5) {
            strength *= smoothstep(lamp.cone.x, lamp.cone.y, along);
        }
        if (strength <= 0.0) {
            continue;
        }
        let radius = abs(lamp.colour_radius.w);
        let nl = dot(s.normal, light);
        var falloff = 1.0 / max(distance2, max(radius * radius, 0.01));
        var diffuse = 0.0;
        if (kind > 2.5) {
            falloff = 1.0 / (1.0 + 0.015 * far + 0.0015 * distance2);
            diffuse = clamp(nl + 0.10, 0.0, 1.0) * falloff;
        } else if (kind > 1.5) {
            // a headlight: the beam is gathered, so it falls off slowly; the hot spot lies in its middle
            falloff = 1.0 / (1.0 + 0.02 * far + 0.0007 * distance2);
            strength *= 0.35 + 0.65 * smoothstep(lamp.cone.x, 1.0, along);
            diffuse = clamp(nl + 0.10, 0.0, 1.0) * falloff;
        } else if (lamp.colour_radius.w < 0.0) {
            falloff = 1.0 / max(distance2 + radius * radius, 1e-6);
            diffuse = max(nl, 0.0) * falloff;
        } else {
            diffuse = ball_light(nl, distance2, max(radius, 0.01));
        }
        if (strength * max(diffuse, falloff * 0.05) < 1e-5) {
            continue;
        }
        if (lamp.cone.z >= 0.0) {
            strength *= lamp_passes(i32(lamp.cone.z), s.place, s.flat_normal);
        }
        if (WITH_LAMP_SHADOWS && lamp.cone.z > -1.5) {
            strength *= lamp_shade(clusters[first + index], s.place, s.flat_normal);
        }
        if (WITH_CONTACT && contacts > 0 && lamp.cone.z > -1.5 && nl > 0.0) {
            // only what is seen of the light is worth a ray
            let light_here = max(lamp.colour_radius.r, max(lamp.colour_radius.g, lamp.colour_radius.b)) * strength * diffuse;
            if (light_here >= 0.005) {
                contacts -= 1;
                strength *= contact_of_lamp(s.place, s.flat_normal, light, far, pixel);
            }
        }
        let colour = lamp.colour_radius.rgb * strength;
        lit.diffuse += colour * diffuse;
        if (!s.matte_surface) {
            lit.specular += colour * (falloff * s.highlight)
                * ball_highlight(way, far, radius, s.normal, view, f0, s.roughness);
            if (s.varnish_weight > 0.0) {
                lit.varnish += colour * falloff
                    * ball_highlight(way, far, radius, s.normal, view, vec3f(0.04), s.varnish_roughness);
            }
        }
    }
    return lit;
}

// ---- the surroundings

fn sky_map_uv(direction: vec3f) -> vec2f {
    // the upper half of the sky: around along x, up along y
    return vec2f(atan2(direction.x, direction.z) / (2.0 * PI) + 0.5, sqrt(clamp(asin(clamp(direction.y, 0.0, 1.0)) / (0.5 * PI), 0.0, 1.0)));
}

fn surroundings(direction: vec3f, roughness: f32) -> vec3f {
    let raised = normalize(vec3f(direction.x, max(direction.y, 0.0), direction.z) + vec3f(0.0, 1e-4, 0.0));
    var sky = horizon_colour(raised);
    if ((frame.flags.x & FLAG_REFLECTIONS) != 0u) {
        sky = textureSampleLevel(sky_map, sky_sampler, sky_map_uv(raised), roughness * (frame.misc.w - 2.0)).rgb;
    } else {
        sky = mix(sky, sky_light(vec3f(0.0, 1.0, 0.0)), clamp(raised.y * 2.0, 0.0, 1.0));
    }
    let spread = roughness * roughness;
    let below = smoothstep(-spread * 0.5, 0.25, -direction.y);
    if (below <= 0.0) {
        return sky;
    }
    let ground = (sky_light(vec3f(0.0, 1.0, 0.0)) * AMBIENT_SCALE
        + frame.key_colour.rgb * (SUN_SCALE * max(frame.key_direction.y, 0.0))) * GROUND_ALBEDO;
    return mix(sky, ground, below);
}

// roughness where the normal changes much from a pixel to the next, so that highlights smaller than a pixel don't flicker
// (Kaplanyan and Tokuyoshi 2019)
fn steady_roughness(dx: vec3f, dy: vec3f, roughness: f32) -> f32 {
    let variance = 0.25 * (dot(dx, dx) + dot(dy, dy));
    let a2 = pow(roughness, 4.0);
    return max(sqrt(sqrt(clamp(a2 + min(2.0 * variance, 0.18), 0.0, 1.0))), 0.045);
}

// what a surface mirrors besides the scene: the surroundings, and the walls inside
fn mirrored_around(s: Surface, mirrored: vec3f, roughness: f32, open: f32, ambient: vec3f) -> vec3f {
    var around = surroundings(mirrored, roughness) * open;
    if (s.inside || s.sunless) {
        // the walls around are not in the map
        around = mix(around, ambient, 0.7);
        if (WITH_CAB_LIGHT) {
            let walls = cab_reflection(s, mirrored, roughness);
            around = mix(around, walls.rgb, walls.a);
        }
    }
    return around;
}

// all the light a surface sends to the camera. `s.roughness` is already steady
fn shade(s: Surface, pixel: vec2f, distance: f32) -> vec3f {
    let view = normalize(-s.place);
    let facing = max(dot(s.normal, view), 1e-4);
    var ambient = frame.ambient[0].rgb;
    if (s.sunless) {
        ambient *= 0.80;
    } else {
        if (!s.inside) {
            ambient = sky_light(s.normal);
        }
        ambient *= AMBIENT_SCALE;
    }
    // shares of the light of the sky and of the sun which get here
    var open = frame.shade.yx;
    if (WITH_DARKNESS) {
        open *= darkness(s.place, s.flat_normal);
    }
    ambient *= open.x;
    if (WITH_CAB_LIGHT && (s.inside || s.sunless)) {
        ambient = cab_ambient(s, ambient);
    }

    let f0 = mix(vec3f(0.08 * s.specularity), s.albedo, s.metal);
    var reflected = reflectance(f0, s.roughness, facing);
    var from_map = reflected;
    var map_share = max(s.reflectivity, 0.0);
    var even_share = clamp(1.0 - s.reflectivity, 0.0, 1.0);
    if (s.matte_surface) {
        reflected = vec3f(0.0);
        map_share = 0.0;
    }
    var albedo = s.albedo * (1.0 - s.metal) * (1.0 - reflected);
    var bounces = vec3f(1.0);
    var map_roughness = s.roughness;
    if (s.physical) {
        bounces = 1.0 + f0 * (1.0 / (1.0 - 0.55 * s.roughness) - 1.0);
        reflected *= bounces;
        from_map = reflected;
    } else if (s.varnish) {
        map_roughness = 0.045;
        from_map = reflectance(mix(vec3f(0.04), s.albedo, s.metal), map_roughness, facing);
        even_share = 1.0;
        albedo *= 1.0 - from_map * min(map_share, 1.0);
    }

    let sun_way = frame.key_direction.xyz;
    let nl = max(dot(s.normal, sun_way), 0.0);
    var sun_nl = nl;
    if (!s.physical) {
        // a sharper edge between the lit and the dark side
        sun_nl = pow(nl, 1.25);
    }
    let sun = frame.key_colour.rgb * (SUN_SCALE * open.y * frame.key_direction.w * cloud_shadow(s.place));
    var passes = 1.0;
    if (!s.shadowless && frame.key_direction.w > 0.0 && (nl > 0.0 || s.leaves > 0.0)) {
        passes = sun_passes(s.place, s.flat_normal);
        if (WITH_CONTACT && passes > 0.0) {
            passes *= contact_of_sun(s.place, s.flat_normal, pixel);
        }
    }
    if ((s.inside || s.sunless) && frame.flags.y == 0u) {
        // without the maps of the sun nobody knows where it comes in, and a cab is mostly walls and a roof
        passes = 0.0;
    }

    // a varnish over all: what it mirrors, and what comes through it. The scene is looked for once, for the layer which shows more of it
    var coat = vec3f(0.0);
    var coat_through = 1.0;
    var coat_leads = false;
    if (s.varnish_weight > 0.0) {
        coat = reflectance(vec3f(0.04), s.varnish_roughness, facing) * s.varnish_weight;
        coat_through = 1.0 - s.varnish_weight * (0.04 + 0.96 * pow(1.0 - facing, 5.0));
        coat_leads = dot(coat, vec3f(1.0)) >= dot(from_map, vec3f(1.0)) * coat_through;
    }

    var around = vec3f(0.0);
    if (map_share > 0.0) {
        let mirrored = reflect(-view, s.normal);
        around = mirrored_around(s, mirrored, map_roughness, open.x, ambient);
        if ((WITH_REFLECTIONS || WITH_RAYS) && !coat_leads) {
            let found = scene_reflection(s, pixel, mirrored, map_roughness);
            around = mix(around, found.rgb, found.a);
        }
    }
    // less is mirrored where something hides the sun, but not at once behind the edge of the lit side
    let map_light = 1.0 - (1.0 - passes) * 0.5 * smoothstep(0.0, 0.3, nl);
    var result = ambient * reflected * even_share * s.occlusion + around * from_map * (map_share * map_light * s.occlusion);

    var diffuse = ambient * s.occlusion;
    if (s.sunless) {
        // the sun adds no light of its own: it raises that of the cab where it falls, by as much as its shadow takes elsewhere in the
        // original, whose shadows get lighter as clouds cover the sky
        let tone = pow(min(0.25 + 0.75 * max(frame.sun_disc.w, 0.0), 1.0), 2.2);
        let raise = (1.0 - tone) / max(tone, 0.25);
        diffuse *= 1.0 + clamp(sun_nl * passes * luminance(sun) / SUN_SCALE, 0.0, 1.0) * raise;
    } else {
        diffuse += sun * sun_nl * passes;
        if (s.leaves > 0.0) {
            let behind = max(dot(-view, sun_way), 0.0);
            diffuse += sun * (s.leaves * behind * behind * (0.5 + 0.5 * passes));
        }
        if (!s.matte_surface) {
            result += sun * highlight(sun_way, s.normal, view, f0, s.roughness, 1e6) * (passes * s.highlight) * bounces;
        }
    }
    if (s.inside) {
        // the sun coming in through the windows, where the walls don't tell what it does
        var bounced = 0.1 * s.occlusion;
        if (WITH_CAB_LIGHT) {
            bounced *= 1.0 - cab_share(s.place);
        }
        diffuse += sun * bounced;
    }

    var lamp = Lit(vec3f(0.0), vec3f(0.0), vec3f(0.0));
    if (!UNLIT) {
        lamp = lamp_light(s, view, f0, pixel, distance);
    }
    diffuse += lamp.diffuse;
    result += lamp.specular * bounces + diffuse * albedo + s.emission;

    if (s.varnish_weight > 0.0) {
        let way = reflect(-view, s.normal);
        // a hollow keeps the surroundings off it, and so does the surface itself where the ray would go into it
        let level = clamp(1.0 + dot(way, s.flat_normal), 0.0, 1.0);
        let hidden = level * level
            * clamp(pow(facing + s.occlusion, exp2(-16.0 * s.varnish_roughness - 1.0)) - 1.0 + s.occlusion, 0.0, 1.0);
        var mirrored = mirrored_around(s, way, s.varnish_roughness, open.x, ambient) * (map_light * hidden);
        if ((WITH_REFLECTIONS || WITH_RAYS) && coat_leads) {
            let found = scene_reflection(s, pixel, way, s.varnish_roughness);
            mirrored = mix(mirrored, found.rgb, found.a);
        }
        var shine = lamp.varnish;
        if (!s.sunless) {
            shine += sun * highlight(sun_way, s.normal, view, vec3f(0.04), s.varnish_roughness, 1e6) * passes;
        }
        result = result * coat_through + (ambient * (even_share * hidden) + mirrored * map_share) * coat
            + shine * s.varnish_weight;
    }
    return result;
}
