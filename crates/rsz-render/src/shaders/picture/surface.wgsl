// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/light_common.glsl (ambient_occlusion, ao_multi_bounce,
// reflection_scene), shaders/vk14/ssr.glsl. The way of the ray through the pyramid of the depth is our own.
// What the picture itself gives to the surfaces in it: the light corners keep out, and the scene mirrored in them.

struct Carried {
    // from the place to a box which reaches from -1 to 1
    to_box: mat4x4f,
    // as `back` below for what is in the box
    back: mat4x4f,
}

struct PictureData {
    // from the place to the clip space of the picture in scene_copy
    back: mat4x4f,
    // 1: on, a power, the share a cab takes
    occlusion: vec4f,
    // steps, the longest ray, the roughest surface, slope of a pixel
    reflection: vec4f,
    // the smallest level of scene_copy, boxes
    more: vec4f,
    carried: array<Carried, 8>,
}

@group(1) @binding(0) var<uniform> picture_data: PictureData;

// a texel of the occlusion this much farther or nearer, as a share of the distance, is of another surface
const OCCLUSION_MATCH = 0.05;
// so much nearer than the depth at its pixel a surface may be and still be the one which is in the depth
const OCCLUSION_HELD = 0.002;

fn along_view(way: vec3f) -> f32 {
    return dot(vec3f(frame.clip[0].w, frame.clip[1].w, frame.clip[2].w), way);
}

// share of the light from all sides which gets to a surface
fn scene_occlusion(s: Surface, spot: Spot) -> f32 {
    if (picture_data.occlusion.x <= 0.0) {
        return 1.0;
    }
    let distance = max(spot.depth, 1e-3);
    // what isn't in the depth, like glass, gets nothing of what is behind it
    let held = textureLoad(scene_depth, vec2i(spot.pixel), 0);
    let slope = abs(along_view(spot.place_dx)) + abs(along_view(spot.place_dy));
    if (held <= 0.0 || frame.misc.x / held - distance > OCCLUSION_HELD * distance + 2.0 * slope) {
        return 1.0;
    }
    let size = vec2f(textureDimensions(occlusion_map));
    let at = floor(spot.pixel) * 0.5;
    let base = floor(at);
    let part = at - base;
    // the texels in the order of a gather: left below, right below, right above, left above
    let share = textureGather(0, occlusion_map, edge_sampler, (base + 1.0) / size);
    let distances = textureGather(1, occlusion_map, edge_sampler, (base + 1.0) / size);
    let near = vec4f((1.0 - part.x) * part.y, part.x * part.y, part.x * (1.0 - part.y), (1.0 - part.x) * (1.0 - part.y));
    let differs = select(abs(distances - distance) / distance, vec4f(1e9), distances <= vec4f(0.0));
    if (min(min(differs.x, differs.y), min(differs.z, differs.w)) > OCCLUSION_MATCH + slope / distance) {
        return 1.0;
    }
    let weights = (near + 1e-3) / (1e-3 + differs);
    var open = pow(clamp(dot(share, weights) / dot(weights, vec4f(1.0)), 0.0, 1.0), picture_data.occlusion.y);
    if (s.inside || s.sunless) {
        open = mix(1.0, open, picture_data.occlusion.z);
    }
    // light goes from wall to wall, the more the brighter they are
    let white = clamp(luminance(s.albedo), 0.0, 1.0);
    let a = 2.0404 * white - 0.3324;
    let b = -4.7951 * white + 0.6417;
    let c = 2.7552 * white + 0.6903;
    open = clamp(max(open, ((open * a + b) * open + c) * open), 0.0, 1.0);
    // what the material says of its hollows and what the picture shows are the same hollows: the darker one counts
    return min(open / max(s.occlusion, 1e-3), 1.0);
}

// less of the surroundings than the first is not worth a ray, from the second on all of it counts: dull paint takes the sky, which
// nobody can tell, and most of a dry scene needs no rays at all
const REFLECTION_LEAST = 0.012;
const REFLECTION_WHOLE = 0.03;

// rgb: what is mirrored in a surface from that direction, a: how sure it is; the rest is taken from the sky
fn scene_reflection(s: Surface, pixel: vec2f, direction: vec3f, roughness: f32) -> vec4f {
    let by_picture = WITH_REFLECTIONS && picture_data.reflection.x >= 1.0 && roughness <= picture_data.reflection.z;
    let by_rays = WITH_RAYS && roughness <= ray_roughest();
    if (!(by_picture || by_rays) || s.inside || s.sunless) {
        return vec4f(0.0);
    }
    let facing = max(dot(s.normal, normalize(-s.place)), 1e-4);
    let base = select(vec3f(0.08 * s.specularity), vec3f(0.04), s.varnish);
    var weight = luminance(reflectance(mix(base, s.albedo, s.metal), s.roughness, facing)) * s.reflectivity;
    if (s.varnish_weight > 0.0) {
        // one ray is enough: for the varnish or for what is under it, whichever shows more
        let coat = luminance(reflectance(vec3f(0.04), s.varnish_roughness, facing)) * s.varnish_weight;
        let under = weight * (1.0 - s.varnish_weight * 0.04);
        let asked = roughness == s.varnish_roughness;
        if (asked != (coat >= under)) {
            return vec4f(0.0);
        }
        weight = max(coat, under);
    }
    if (weight < REFLECTION_LEAST) {
        return vec4f(0.0);
    }
    var found = vec4f(0.0);
    if (by_picture) {
        found = traced_reflection(s.place, s.flat_normal, direction, roughness);
    }
    if (by_rays && weight * (1.0 - found.a) > REFLECTION_LEAST) {
        // what isn't in the picture, or is hidden in it, is among the things around the camera
        let met = ray_reflection(s.place, s.flat_normal, direction, roughness);
        let both = found.a + met.a * (1.0 - found.a);
        found = vec4f(mix(met.rgb, found.rgb, found.a / max(both, 1e-4)), both);
    }
    found.a *= smoothstep(REFLECTION_LEAST, REFLECTION_WHOLE, weight);
    if (s.physical) {
        // the ray knows the direction of a mirror alone; what is rougher shows the softened sky
        found.a *= 1.0 - smoothstep(0.1, 0.3, roughness);
    }
    // what a ray has found is not kept out by the corner it starts from
    return vec4f(found.rgb / max(s.occlusion, 0.1), found.a);
}

fn surface_thickness(far: f32) -> f32 {
    return max(0.25, far * 0.02);
}

// a ray through the depth. The depth goes evenly along a line in the picture, so a cell of the pyramid whose nearest thing is behind
// the ray, or whose farthest is well before it, is passed at once
fn traced_reflection(place: vec3f, normal: vec3f, direction: vec3f, roughness: f32) -> vec4f {
    // a normal map can turn the ray into the surface
    if (dot(normal, direction) <= 0.0) {
        return vec4f(0.0);
    }
    let near = frame.misc.x;
    let range = picture_data.reflection.y;
    let pixel_slope = picture_data.reflection.w;
    // two pixels off the surface, which must not stop its own ray
    let origin = place + normal * (max(along_view(place), near) * pixel_slope * 2.0);
    let first = frame.clip * vec4f(origin, 1.0);
    let rate = along_view(direction);
    var reach = range;
    if (rate < 0.0) {
        reach = min(reach, (first.w - 2.0 * near) / -rate);
    }
    if (reach <= 0.0 || first.w <= near) {
        return vec4f(0.0);
    }
    let end = origin + direction * reach;
    let last = frame.clip * vec4f(end, 1.0);
    let from_ = vec3f(first.xy / first.w * vec2f(0.5, -0.5) + 0.5, near / first.w);
    let to = vec3f(last.xy / last.w * vec2f(0.5, -0.5) + 0.5, near / last.w);
    var way = to - from_;
    // no division by nothing
    way = select(way, vec3f(1e-9), abs(way) < vec3f(1e-9));
    let ahead = step(vec2f(0.0), way.xy);
    let sides = (ahead - from_.xy) / way.xy;
    let stop = min(1.0, min(sides.x, sides.y));

    let full = vec2f(textureDimensions(scene_depth));
    let levels = i32(textureNumLevels(scene_pyramid));
    let nudge = (ahead * 2.0 - 1.0) * 0.02 / full;
    let steps = i32(picture_data.reflection.x);
    // 0 is the depth itself, 1 the first level of the pyramid
    var level = 1;
    var t = 0.0;
    var hit = -1.0;
    for (var index = 0; index < steps && t < stop; index++) {
        // when the steps run out, a coarse answer is better than none: without one the sky would shine through in speckles
        let least = max(index * 8 / steps - 4, 0);
        let here = from_ + way * t;
        var size = full;
        if (level > 0) {
            size = vec2f(textureDimensions(scene_pyramid, level - 1));
        }
        let cell = clamp(floor((here.xy + nudge) * size), vec2f(0.0), size - 1.0);
        let edges = ((cell + ahead) / size + nudge * 0.1 - from_.xy) / way.xy;
        let out = min(max(min(edges.x, edges.y), t + 1e-7), stop);
        // the depth is reversed: the larger is the nearer
        let depths = vec2f(here.z, from_.z + way.z * out);
        let nearest = max(depths.x, depths.y);
        let farthest = min(depths.x, depths.y);
        if (level > 0) {
            let there = textureLoad(scene_pyramid, vec2i(cell), level - 1).rg;
            let behind = there.r > 0.0 && near / nearest > near / there.r + surface_thickness(near / there.r);
            if (farthest <= there.g && !behind) {
                if (level <= least) {
                    hit = clamp((there.g - from_.z) / way.z, t, out);
                    break;
                }
                // up to where the ray gets as far as the nearest thing nothing can stop it
                if (here.z > there.g) {
                    t = clamp((there.g - from_.z) / way.z, t, out);
                }
                level -= 1;
                continue;
            }
        } else {
            let depth = textureLoad(scene_depth, vec2i(cell), 0);
            if (depth > 0.0) {
                let far = near / depth;
                let bias = far * pixel_slope * 0.5;
                if (near / farthest > far + bias && near / nearest < far + surface_thickness(far)) {
                    hit = clamp((depth - from_.z) / way.z, t, out);
                    break;
                }
            }
        }
        t = out;
        level = min(level + 1, levels);
    }
    if (hit < 0.0) {
        return vec4f(0.0);
    }

    let spot = from_ + way * hit;
    // evenly along the picture is not evenly along the ray
    let part = (1.0 / mix(1.0 / first.w, 1.0 / last.w, hit)) * hit / last.w;
    let found = mix(origin, end, part);
    // where it was in the picture which is mirrored
    var back = picture_data.back;
    for (var index = 0u; index < u32(picture_data.more.y); index++) {
        let inner = (picture_data.carried[index].to_box * vec4f(found, 1.0)).xyz;
        if (all(abs(inner) <= vec3f(1.0))) {
            back = picture_data.carried[index].back;
            break;
        }
    }
    let before = back * vec4f(found, 1.0);
    if (before.w <= 0.0) {
        return vec4f(0.0);
    }
    let uv = before.xy / before.w * vec2f(0.5, -0.5) + 0.5;
    // softly to nothing at the edges of both pictures, at the end of the ray, on rough surfaces, and towards the camera, from where the
    // back of things would be seen
    let edges = min(min(spot.xy, 1.0 - spot.xy), min(uv, 1.0 - uv));
    let travelled = length(found - origin);
    let limit = picture_data.reflection.z;
    let share = smoothstep(0.0, 0.04, min(edges.x, edges.y))
        * (1.0 - smoothstep(0.75, 1.0, travelled / range))
        * (1.0 - smoothstep(limit * 0.7, limit, roughness))
        * (1.0 - smoothstep(0.4, 0.9, -rate));
    if (share <= 0.0) {
        return vec4f(0.0);
    }
    // a rough surface mirrors a wider spot the farther it is
    let texel = max(near / spot.z, near) * pixel_slope;
    let level_of_spot = clamp(log2(max(2.0 * travelled * roughness * roughness / texel, 1.0)), frame.lens.z, picture_data.more.x);
    let colour = textureSampleLevel(scene_copy, edge_sampler, uv, level_of_spot).rgb;
    // false for what is no number
    if (!(luminance(colour) < 65000.0)) {
        return vec4f(0.0);
    }
    return vec4f(max(colour, vec3f(0.0)), share);
}
