// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/mat_terrain.glsl, rendering/common/scenewalk.cpp
// The ground from where it is no longer drawn from near up to the horizon: meshes with up to eight materials painted over a tile. Its light,
// its air and what lies on it are those of everything else. It casts no shadow: it begins where the maps of the shadows have ended.

struct FarGround {
    // the corner of the tile from the place its points are counted from, along x and z; 1 / its side; samples of the paint along it less one
    stretch: vec4f,
    // where the corner lies in the pictures along x and z; 1 for materials painted on a ground of heights
    start: vec4f,
    // for each material: its number, 1 / metres it repeats at, its features, the exponent of its highlight
    layers: array<vec4f, 8>,
    // how much it reflects, cosine and sine of its turn, how rough it is at most
    more: array<vec4f, 8>,
    // the colour its picture is multiplied by, the strength of its highlight
    colours: array<vec4f, 8>,
}

@group(3) @binding(0) var<uniform> far_ground: FarGround;
// from the camera to the place the points of each tile are counted from; what the depth is multiplied by, less than 1 under near ground
@group(3) @binding(1) var<storage, read> far_places: array<vec4f>;
@group(3) @binding(2) var far_weights: texture_2d_array<f32>;
@group(3) @binding(3) var far_colours: texture_2d_array<f32>;
@group(3) @binding(4) var far_bumps: texture_2d_array<f32>;
@group(3) @binding(5) var far_gloss: texture_2d_array<f32>;
@group(3) @binding(6) var far_sampler: sampler;
@group(3) @binding(7) var far_layer_sampler: sampler;

struct Far {
    @invariant @builtin(position) clip: vec4f,
    @location(0) place: vec3f,
    @location(1) normal: vec3f,
    // metres from the corner of the tile along x and z
    @location(2) local: vec2f,
    // clip space of the last picture, without its depth
    @location(3) last: vec3f,
}

@vertex
fn vs_far(@location(0) position: vec3f, @location(1) normal: vec4f, @builtin(instance_index) number: u32) -> Far {
    let plane = far_places[number].xyz + position;
    let place = on_globe(plane);
    var out: Far;
    out.clip = frame.clip * vec4f(place, 1.0);
    out.clip.z *= far_places[number].w;
    out.place = place;
    out.normal = normal.xyz;
    out.local = position.xz - far_ground.stretch.xy;
    out.last = (frame.last_clip * vec4f(on_globe(plane + frame.camera_move.xyz), 1.0)).xyw;
    return out;
}

fn far_surface(in: Far) -> Shaded {
    let far = length(in.place);
    // as models have it: along x, and v against z
    let at = vec2f(far_ground.start.x + in.local.x, -(far_ground.start.y + in.local.y));
    let sharp = exp2(frame.time.w);
    let at_dx = dpdx(at) * sharp;
    let at_dy = dpdy(at) * sharp;
    let place_dx = dpdx(in.place);
    let place_dy = dpdy(in.place);
    // the first and the last samples lie on the edges
    let last = far_ground.stretch.w;
    let share = clamp(in.local * far_ground.stretch.z, vec2f(0.0), vec2f(1.0));
    let painted = (share * last + 0.5) / (last + 1.0);
    let first = textureSample(far_weights, far_sampler, painted, 0);
    var second = textureSample(far_weights, far_sampler, painted, 1);
    if (textureNumLayers(far_weights) < 2u) {
        second = vec4f(0.0);
    }

    let up = normalize(in.normal);
    let tangent = normalize(vec3f(1.0, 0.0, 0.0) - up * up.x);
    let across = cross(up, tangent);
    let of_heights = far_ground.start.z > 0.5;
    let sum = dot(first, vec4f(1.0)) + dot(second, vec4f(1.0));
    var albedo = vec3f(0.0);
    var highlight = 0.0;
    var reflectivity = 0.0;
    var specularity = 0.0;
    var roughness = 0.0;
    var metal = 0.0;
    var occlusion = 0.0;
    var varnish = 0.0;
    var matte = 0.0;
    var physical = 0.0;
    var total = 0.0;
    for (var index = 0; index < 8; index++) {
        var weight = 0.0;
        if (sum < 0.004) {
            // what nobody painted shows the first material
            weight = select(0.0, 1.0, index == 0);
        } else if (index < 4) {
            weight = first[index];
        } else {
            weight = second[index - 4];
        }
        let info = far_ground.layers[index];
        let more = far_ground.more[index];
        if (weight < 0.004 || info.y <= 0.0) {
            continue;
        }
        let features = u32(info.z);
        let turning = mat2x2f(more.y, -more.z, more.z, more.y);
        let coord = turning * at * info.y;
        let dx = turning * at_dx * info.y;
        let dy = turning * at_dy * info.y;
        let layer = i32(info.x);
        let tint = far_ground.colours[index];
        let colour = textureSampleGrad(far_colours, far_layer_sampler, coord, layer, dx, dy).rgb * tint.rgb;
        var reflected = more.x;
        // as the ground of heights has it where its normals and its gloss are no larger than a pixel
        var own = vec3f(0.3, more.w, 0.0);
        if (!of_heights) {
            // as models have it. The normals of so many metres are upright, only how much they reflect is left of them
            if ((features & NORMAL) != 0u) {
                reflected *= textureSampleGrad(far_bumps, far_layer_sampler, coord, layer, dx, dy).a;
            }
            own = vec3f(clamp((colour.r + colour.g + colour.b) * 0.5, 0.0, 1.0), sqrt(sqrt(2.0 / (info.w + 2.0))), 0.0);
            if ((features & (GLOSS | PBR)) != 0u) {
                let gloss = textureSampleGrad(far_gloss, far_layer_sampler, coord, layer, dx, dy);
                if ((features & PBR) != 0u) {
                    own = vec3f(0.5 * tint.a, clamp(gloss.g * more.w, 0.0, 1.0), gloss.b);
                    occlusion += (gloss.r - 1.0) * weight;
                    physical += weight;
                } else {
                    own = vec3f(gloss.r, clamp(1.0 - gloss.g * info.w / max(info.w, 1.0), 0.0, 1.0), gloss.b);
                }
            } else if ((features & MATTE) == 0u) {
                varnish += weight;
            }
            if ((features & MATTE) != 0u) {
                matte += weight;
            }
        }
        albedo += colour * weight;
        highlight += tint.a * weight;
        reflectivity += reflected * weight;
        specularity += own.x * weight;
        roughness += own.y * weight;
        metal += own.z * weight;
        total += weight;
    }
    total = max(total, 0.004);

    var s: Surface;
    s.place = in.place;
    s.flat_normal = up;
    s.normal = up;
    s.albedo = albedo / total;
    s.highlight = highlight / total;
    s.occlusion = 1.0 + occlusion / total;
    s.reflectivity = reflectivity / total;
    s.specularity = specularity / total;
    s.roughness = clamp(roughness / total, 0.0, 1.0);
    s.metal = metal / total;
    // of two materials side by side the larger one says how it shines
    s.varnish = varnish > 0.5 * total;
    s.matte_surface = matte > 0.5 * total;
    s.physical = physical > 0.5 * total;
    s.varnish_roughness = 1.0;

    let w = dot(vec3f(frame.steady_clip[0].w, frame.steady_clip[1].w, frame.steady_clip[2].w), in.place);
    let spot = Spot(in.clip.xy, far, w, at, at_dx, at_dy, place_dx, place_dy, tangent, across, 0u);
    // what lies on it, as on every other surface
    if (WITH_GROUND) {
        s = ground_cover(s, spot);
    } else {
        s = plain_cover(s, spot);
    }
    if (WITH_OCCLUSION) {
        s.occlusion *= scene_occlusion(s, spot);
    }
    s.roughness = steady_roughness(dpdx(s.normal), dpdy(s.normal), s.roughness);
    let colour = shade(s, in.clip.xy, w);
    return Shaded(vec4f(through_air(colour, in.place), 1.0), s.normal, s.roughness, s.albedo);
}

@fragment
fn fs_far(in: Far) -> Drawn {
    return drawn(far_surface(in), in.place, in.last, 0.0);
}

@fragment
fn fs_far_normals(in: Far) -> DrawnNormals {
    let shaded = far_surface(in);
    return with_normals(drawn(shaded, in.place, in.last, 0.0), shaded);
}

@fragment
fn fs_far_surface(in: Far) -> DrawnSurface {
    let shaded = far_surface(in);
    return with_surface(drawn(shaded, in.place, in.last, 0.0), shaded);
}
