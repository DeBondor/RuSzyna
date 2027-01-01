// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/rt_reflections.glsl
// What a mirror shows that isn't in the picture: a ray goes through the things around the camera and gives the colour of what it meets.

struct RayThing {
    // what its texture is multiplied by, and the alpha from which on it is there
    colour: vec4f,
    // its first triangle in `ray_known`
    first: u32,
    // its texture in `ray_textures`, 0: a white one
    texture: u32,
    // its own light
    glow: f32,
    // bits RAY_
    flags: u32,
}

struct RayNumbers {
    // 1: on, how far a ray goes, the roughest surface it starts from, how far one towards the sun goes
    main: vec4f,
}

@group(2) @binding(0) var ray_scene: acceleration_structure;
@group(2) @binding(1) var<storage, read> ray_things: array<RayThing>;
@group(2) @binding(2) var<storage, read> ray_known: array<u32>;
@group(2) @binding(3) var<storage, read> ray_numbers: RayNumbers;
@group(2) @binding(4) var ray_sampler: sampler;
@group(2) @binding(5) var ray_textures: binding_array<texture_2d<f32>>;

// the texture ends at its edges
const RAY_ENDS_U = 1u;
const RAY_ENDS_V = 2u;
// its corners have a colour in the place of a texture
const RAY_COLOURED = 4u;

// masks of the things: without holes, and with them
const RAY_SOLID = 1u;
const RAY_HOLES = 2u;
// so many leaves and wires of fences a ray looks at, then it finds nothing
const RAY_STEPS = 256u;

fn unpacked_normal(word: u32) -> vec3f {
    let flat = unpack2x16snorm(word);
    var n = vec3f(flat, 1.0 - abs(flat.x) - abs(flat.y));
    if (n.z < 0.0) {
        n = vec3f((1.0 - abs(n.yx)) * select(vec2f(-1.0), vec2f(1.0), n.xy >= vec2f(0.0)), n.z);
    }
    return n;
}

fn ray_texel(thing: RayThing, triangle: u32, corners: vec2f, level: f32) -> vec4f {
    let first = (thing.first + triangle) * 9u;
    let shares = vec3f(1.0 - corners.x - corners.y, corners);
    if ((thing.flags & RAY_COLOURED) != 0u) {
        var colour = vec3f(0.0);
        for (var corner = 0u; corner < 3u; corner++) {
            let word = first + corner * 2u;
            colour += vec3f(unpack2x16unorm(ray_known[word]), bitcast<f32>(ray_known[word + 1u])) * shares[corner];
        }
        return vec4f(colour, 1.0);
    }
    var uv = vec2f(0.0);
    for (var corner = 0u; corner < 3u; corner++) {
        let word = first + corner * 2u;
        uv += vec2f(bitcast<f32>(ray_known[word]), bitcast<f32>(ray_known[word + 1u])) * shares[corner];
    }
    let ends = vec2<bool>((thing.flags & RAY_ENDS_U) != 0u, (thing.flags & RAY_ENDS_V) != 0u);
    // not up to the very edge, where the other one would shine through
    uv = select(uv, clamp(uv, vec2f(0.002), vec2f(0.998)), ends);
    return textureSampleLevel(ray_textures[thing.texture], ray_sampler, uv, level);
}

// whether nothing stops a ray towards the sun
fn ray_to_sun(place: vec3f, normal: vec3f, travelled: f32) -> f32 {
    let origin = place + normal * (0.02 + travelled * 0.0005);
    var query: ray_query;
    // 5: everything is solid, and the first thing will do
    rayQueryInitialize(&query, ray_scene,
                       RayDesc(5u, RAY_SOLID, 0.0, ray_numbers.main.w, origin, normalize(frame.key_direction.xyz)));
    rayQueryProceed(&query);
    return select(1.0, 0.0, rayQueryGetCommittedIntersection(&query).kind != RAY_QUERY_INTERSECTION_NONE);
}

// whether a map of the shadows of the sun shows this place
fn in_sun_maps(place: vec3f) -> bool {
    let distance2 = dot(place, place);
    let edge = 3.0 * frame.misc.z;
    for (var cascade = 0u; cascade < frame.flags.y; cascade++) {
        let spot = (frame.cascades[cascade] * vec4f(place, 1.0)).xyz;
        if (distance2 <= frame.cascade_far[cascade] && all(spot.xy > vec2f(edge)) && all(spot.xy < vec2f(1.0 - edge))
            && spot.z < 1.0) {
            return true;
        }
    }
    return false;
}

// the roughest surface which is worth a ray, below 0: there are none
fn ray_roughest() -> f32 {
    return select(-1.0, ray_numbers.main.z, ray_numbers.main.x > 0.0);
}

// rgb: what a ray from a surface meets, a: 1, or 0 when it meets nothing
fn ray_reflection(place: vec3f, flat_normal: vec3f, direction: vec3f, roughness: f32) -> vec4f {
    // a normal map can turn the ray into the surface
    if (!(dot(flat_normal, direction) > 0.0)) {
        return vec4f(0.0);
    }
    let origin = place + flat_normal * (0.02 + length(place) * 0.0005);
    var query: ray_query;
    rayQueryInitialize(&query, ray_scene,
                       RayDesc(0u, RAY_SOLID | RAY_HOLES, 0.0, ray_numbers.main.y, origin, direction));
    for (var step = 0u; step < RAY_STEPS; step++) {
        if (!rayQueryProceed(&query)) {
            break;
        }
        let met = rayQueryGetCandidateIntersection(&query);
        let thing = ray_things[met.instance_custom_data];
        if (ray_texel(thing, met.primitive_index, met.barycentrics, 0.0).a >= thing.colour.a) {
            rayQueryConfirmIntersection(&query);
        }
    }
    let hit = rayQueryGetCommittedIntersection(&query);
    if (hit.kind == RAY_QUERY_INTERSECTION_NONE) {
        return vec4f(0.0);
    }
    let thing = ray_things[hit.instance_custom_data];
    let first = (thing.first + hit.primitive_index) * 9u + 6u;
    let own = unpacked_normal(ray_known[first]) * (1.0 - hit.barycentrics.x - hit.barycentrics.y)
        + unpacked_normal(ray_known[first + 1u]) * hit.barycentrics.x
        + unpacked_normal(ray_known[first + 2u]) * hit.barycentrics.y;
    let turned = mat3x3f(hit.world_to_object[0], hit.world_to_object[1], hit.world_to_object[2]);
    var normal = normalize(own * turned);
    normal = select(normal, -normal, dot(normal, direction) > 0.0);

    let level = clamp(log2(1.0 + hit.t * 0.05) * 2.0 + roughness * 6.0, 0.0, 12.0);
    let albedo = ray_texel(thing, hit.primitive_index, hit.barycentrics, level).rgb * thing.colour.rgb;
    let spot = origin + direction * hit.t;
    var open = frame.shade.yx;
    if (WITH_DARKNESS) {
        open *= darkness(spot, normal);
    }
    var light = sky_light(normal) * (AMBIENT_SCALE * open.x);
    let facing = dot(normal, frame.key_direction.xyz);
    if (facing > 0.0 && frame.key_direction.w > 0.0) {
        var passes = 0.0;
        if (in_sun_maps(spot)) {
            passes = sun_passes(spot, normal);
        } else {
            passes = ray_to_sun(spot, normal, hit.t);
        }
        light += frame.key_colour.rgb
            * (SUN_SCALE * open.y * frame.key_direction.w * cloud_shadow(spot) * passes * pow(facing, 1.25));
    }
    let colour = albedo * (light + thing.glow);
    // false for what is no number
    if (!(luminance(colour) < 65000.0)) {
        return vec4f(0.0);
    }
    return vec4f(colour, 1.0);
}
