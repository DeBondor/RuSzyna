// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/mat_terrain.glsl, scene/heightmapterrain.cpp
// The ground made of heights, with up to eight materials painted over it, holes, and the grass on it as it is seen from afar.
// The triangles are made here out of the picture of the heights: a level of detail is nothing but another list of indices. In between
// two levels the points slide from the finer to the coarser one, so that no change is seen, and neighbours meet at their edges.

// taken by the holes in the early depth, as those of models
override EDGE_SAMPLES: bool = false;

struct LandTile {
    // the corner from the camera, the height 0 of the world among them; the side
    corner: vec4f,
    // cells of the land_heights, points of them for each of the mesh, cells of the mesh along a side, depth of the skirts
    grid: vec4f,
    // samples along a side less one: of the paint, the holes, the grass
    sides: vec4f,
    // the corner in the pictures along x and z; the distance the finest level is left at; the coarsest level
    start: vec4f,
    // for each material: its number, 1 / metres it repeats at, 1 with normals, 1 with gloss or 2 with occlusion, roughness and metal;
    // then: how much it reflects, cosine and sine of its turn, roughness
    layers: array<vec4f, 16>,
    // colour of a field of each kind of grass; the distance its blades thin out from, 0 when it is not drawn
    fields: array<vec4f, 4>,
    // the distances between which the blades end; square metres of leaves on one of ground; the power of the distance their share falls by
    reaches: array<vec4f, 4>,
}

struct LandView {
    clip: mat4x4f,
}

@group(2) @binding(0) var<uniform> land_view: LandView;

@group(3) @binding(0) var<uniform> land_tile: LandTile;
@group(3) @binding(1) var land_heights: texture_2d<f32>;
@group(3) @binding(2) var land_normals: texture_2d<f32>;
@group(3) @binding(3) var land_weights: texture_2d_array<f32>;
@group(3) @binding(4) var land_holes: texture_2d<f32>;
@group(3) @binding(5) var land_density: texture_2d<f32>;
@group(3) @binding(6) var land_colours: texture_2d_array<f32>;
@group(3) @binding(7) var land_bumps: texture_2d_array<f32>;
@group(3) @binding(8) var land_gloss: texture_2d_array<f32>;
@group(3) @binding(9) var land_sampler: sampler;
@group(3) @binding(10) var land_layer_sampler: sampler;

struct Land {
    @invariant @builtin(position) clip: vec4f,
    @location(0) place: vec3f,
    // metres from the corner along x and z
    @location(1) local: vec2f,
    // clip space of the last picture, without its depth
    @location(2) last: vec3f,
}

fn land_height(point: vec2i) -> f32 {
    // the picture has the points around the square too
    return textureLoad(land_heights, point + 1, 0).r;
}

// the height of a point on a coarser grid, of every `step`-th point, the way its triangles are cut
fn land_level(point: vec2i, step: i32) -> f32 {
    if (step <= 1) {
        return land_height(point);
    }
    let cells = i32(land_tile.grid.x);
    let low = min(point, vec2i(cells - 1)) / step * step;
    let high = min(low + step, vec2i(cells));
    let t = vec2f(point - low) / vec2f(high - low);
    let h10 = land_height(vec2i(high.x, low.y));
    let h01 = land_height(vec2i(low.x, high.y));
    if (t.x + t.y <= 1.0) {
        let h00 = land_height(low);
        return h00 + t.x * (h10 - h00) + t.y * (h01 - h00);
    }
    let h11 = land_height(high);
    return h11 + (1.0 - t.x) * (h01 - h11) + (1.0 - t.y) * (h10 - h11);
}

struct LandPoint {
    place: vec3f,
    local: vec2f,
}

fn land_point(index: u32) -> LandPoint {
    let row = u32(land_tile.grid.z) + 1u;
    var at = vec2u(index % row, index / row);
    var drop = 0.0;
    if (index >= row * row) {
        // the skirts: along the lowest z, the highest z, the lowest x, the highest x
        let skirt = (index - row * row) / row;
        let along = (index - row * row) % row;
        let end = (skirt & 1u) * (row - 1u);
        at = select(vec2u(end, along), vec2u(along, end), skirt < 2u);
        drop = land_tile.grid.w;
    }
    let cells = i32(land_tile.grid.x);
    let point = min(vec2i(at) * i32(land_tile.grid.y), vec2i(cells));
    let local = vec2f(point) * (land_tile.corner.w / land_tile.grid.x);
    let fine = land_height(point);
    var place = land_tile.corner.xyz + vec3f(local.x, fine, local.y);
    // how coarse the ground is goes by the distance of the point alone, whatever mesh it is a part of
    let level = clamp(log2(max(length(place) / land_tile.start.z, 1.0)), 0.0, land_tile.start.w);
    let whole = floor(level);
    let near = land_level(point, i32(exp2(whole)));
    let far = land_level(point, i32(exp2(min(whole + 1.0, land_tile.start.w))));
    place.y = land_tile.corner.y + mix(near, far, smoothstep(0.5, 1.0, level - whole)) - drop;
    return LandPoint(place, local);
}

@vertex
fn vs_ground(@builtin(vertex_index) index: u32) -> Land {
    let point = land_point(index);
    let place = on_globe(point.place);
    var out: Land;
    out.clip = frame.clip * vec4f(place, 1.0);
    out.place = place;
    out.local = point.local;
    out.last = (frame.last_clip * vec4f(on_globe(point.place + frame.camera_move.xyz), 1.0)).xyw;
    return out;
}

struct LandCast {
    @builtin(position) clip: vec4f,
    @location(0) local: vec2f,
}

@vertex
fn vs_ground_cast(@builtin(vertex_index) index: u32) -> LandCast {
    let point = land_point(index);
    let clip = land_view.clip * vec4f(on_globe(point.place), 1.0);
    return LandCast(vec4f(clip.xy, max(clip.z, 0.0), clip.w), point.local);
}

// a place of the square in a picture whose first and last texels lie on its edges
fn land_samples(share: vec2f, last: f32) -> vec2f {
    return (share * last + 0.5) / (last + 1.0);
}

fn land_cut(local: vec2f) -> bool {
    return textureSampleLevel(land_holes, land_sampler, land_samples(local / land_tile.corner.w, land_tile.sides.y), 0.0).r > 0.5;
}

@fragment
fn fs_ground_cast(in: LandCast) {
    if (land_cut(in.local)) {
        discard;
    }
}

@fragment
fn fs_ground_depth(in: Land) {
    if (land_cut(in.local)) {
        discard;
    }
}

// ---- the grass from afar

// the pictures begin anew after so many metres, the clumps go on across them
const LAND_PERIOD = 4000.0;

fn land_clump_hash(cell: vec2f, period: f32) -> f32 {
    let p = cell - floor(cell / period) * period;
    return f32(grass_hash(u32(p.x) * 0x8da6b343u ^ grass_hash(u32(p.y) + 0x68e31da4u)) >> 8u) / 16777216.0;
}

// smooth noise in cells of `size` metres, which divide the period
fn land_clump_noise(at: vec2f, size: f32) -> f32 {
    let cell = floor(at / size);
    var t = at / size - cell;
    t = t * t * (3.0 - 2.0 * t);
    let period = LAND_PERIOD / size;
    return mix(mix(land_clump_hash(cell, period), land_clump_hash(cell + vec2f(1.0, 0.0), period), t.x),
               mix(land_clump_hash(cell + vec2f(0.0, 1.0), period), land_clump_hash(cell + vec2f(1.0, 1.0), period), t.x), t.y);
}

struct LandField {
    colour: vec3f,
    cover: f32,
    // how much the blades around keep the light from the ground
    under: f32,
    root: vec3f,
}

// what is seen of the grass on the ground where its blades end and beyond: `grown` of each kind, `far` from the camera, `footprint`
// metres of a pixel, `elevation` the sine of the angle the ground is seen at
fn land_field(grown: vec4f, at: vec2f, far: f32, footprint: f32, elevation: f32) -> LandField {
    var colour = vec3f(0.0);
    var cover = 0.0;
    var under = 0.0;
    var root = vec3f(0.0);
    for (var kind = 0; kind < 4; kind++) {
        let thins = land_tile.fields[kind].a;
        if (thins <= 0.0) {
            continue;
        }
        let reach = land_tile.reaches[kind];
        // the share of the leaves which is there as blades; the rest is laid on the ground, so that nothing is lost as they thin out
        let blades = pow(min(thins / max(far, 1e-3), 1.0), reach.w) * (1.0 - smoothstep(reach.x, reach.y, far));
        let share = grown[kind] * reach.z * (1.0 - blades);
        colour += land_tile.fields[kind].rgb * share;
        cover += share;
        let near = grown[kind] * reach.z * blades;
        under += near;
        root += land_tile.fields[kind].rgb * near;
    }
    root /= max(under, 1e-4);
    // what the snow buries shades nothing
    under = (1.0 - exp(-3.0 * under)) * (1.0 - min(frame.weather.w * 1.5, 1.0));
    if (cover < 0.0005) {
        return LandField(vec3f(0.0), 0.0, under, root);
    }
    colour /= cover;
    // patches of a few metres go where a pixel covers them, so that they don't shimmer; the larger ones stay
    let fine = (land_clump_noise(at, 4.0) - 0.5) * (1.0 - smoothstep(0.5, 1.5, footprint));
    let coarse = land_clump_noise(at, 16.0) - 0.5;
    colour *= 1.0 + 0.3 * fine + 0.2 * coarse;
    if (footprint < 0.12) {
        // near the camera the tops of the blades, where there are none to be seen
        let tops = land_clump_noise(at, 0.125) * 0.6 + land_clump_noise(at.yx, 0.5) * 0.4 - 0.5;
        colour *= 1.0 + 0.9 * tops * (1.0 - smoothstep(0.02, 0.12, footprint));
    }
    // the lower one looks, the more of the ground the blades hide
    let up = max(elevation, 0.02);
    let hidden = 1.0 - exp(-cover * (0.9 * sqrt(1.0 - min(up * up, 1.0)) / up + 0.35) * (1.0 + 0.6 * coarse));
    return LandField(colour, hidden, under, root);
}

// ---- the surface

fn land(in: Land, cuts: bool) -> Shaded {
    let far = length(in.place);
    let share = clamp(in.local / land_tile.corner.w, vec2f(0.0), vec2f(1.0));
    // as models have it: along x, and v against z
    let at = vec2f(land_tile.start.x + in.local.x, -(land_tile.start.y + in.local.y));
    let sharp = exp2(frame.time.w);
    let at_dx = dpdx(at) * sharp;
    let at_dy = dpdy(at) * sharp;
    let place_dx = dpdx(in.place);
    let place_dy = dpdy(in.place);
    let slope = textureSample(land_normals, land_sampler, land_samples(share, land_tile.grid.x)).rg;
    let grown = textureSample(land_density, land_sampler, land_samples(share, land_tile.sides.z));
    let painted = land_samples(share, land_tile.sides.x);
    let first = textureSample(land_weights, land_sampler, painted, 0);
    var second = textureSample(land_weights, land_sampler, painted, 1);
    if (textureNumLayers(land_weights) < 2u) {
        second = vec4f(0.0);
    }
    if (cuts && land_cut(in.local)) {
        discard;
    }

    let up = normalize(vec3f(slope.x, sqrt(max(1.0 - dot(slope, slope), 0.01)), slope.y));
    let tangent = normalize(vec3f(1.0, 0.0, 0.0) - up * up.x);
    let across = cross(up, tangent);

    let sum = dot(first, vec4f(1.0)) + dot(second, vec4f(1.0));
    let close = 1.0 - smoothstep(180.0, 260.0, far);
    var albedo = vec3f(0.0);
    var bumps = vec3f(0.0);
    var reflectivity = 0.0;
    var specularity = 0.0;
    var roughness = 0.0;
    var metal = 0.0;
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
        let info = land_tile.layers[index];
        let more = land_tile.layers[index + 8];
        if (weight < 0.004 || info.y <= 0.0) {
            continue;
        }
        let turning = mat2x2f(more.y, -more.z, more.z, more.y);
        let coord = turning * at * info.y;
        let dx = turning * at_dx * info.y;
        let dy = turning * at_dy * info.y;
        let layer = i32(info.x);
        var colour = textureSampleGrad(land_colours, land_layer_sampler, coord, layer, dx, dy).rgb;
        var normal = vec3f(0.0, 0.0, 1.0);
        var reflected = more.x;
        // of ground far away the normals and the gloss are no larger than a pixel
        if (close > 0.0 && info.z > 0.5) {
            let texel = textureSampleGrad(land_bumps, land_layer_sampler, coord, layer, dx, dy);
            let xy = (texel.rg * 2.0 - 1.0) * close;
            // the picture leans along the turned axes: back to those of the ground
            normal = vec3f(xy * turning, sqrt(max(1.0 - dot(xy, xy), 0.0)));
            reflected *= texel.a;
        }
        var own = vec3f(0.3, more.w, 0.0);
        if (close > 0.0 && info.w > 0.5) {
            let gloss = textureSampleGrad(land_gloss, land_layer_sampler, coord, layer, dx, dy);
            if (info.w > 1.5) {
                // the hollows of the ground hold the light back
                colour *= mix(1.0, gloss.r, close);
                own = mix(own, vec3f(0.5, gloss.g, gloss.b), close);
            } else {
                own = mix(own, vec3f(gloss.r, 1.0 - gloss.g, gloss.b), close);
            }
        }
        albedo += colour * weight;
        bumps += normal * weight;
        reflectivity += reflected * weight;
        specularity += own.x * weight;
        roughness += own.y * weight;
        metal += own.z * weight;
        total += weight;
    }
    total = max(total, 0.004);
    albedo /= total;
    let footprint = max(length(at_dx), length(at_dy));
    let field = land_field(grown, vec2f(at.x, -at.y), far, footprint, abs(dot(in.place / max(far, 1e-3), up)));
    // among the blades one sees the feet of others, in their shade
    albedo = mix(albedo, field.root * 0.45, field.under * 0.5);
    albedo = mix(albedo, field.colour, field.cover);

    var s: Surface;
    s.place = in.place;
    s.flat_normal = up;
    s.normal = normalize(tangent * bumps.x + across * bumps.y + up * max(bumps.z, 1e-3));
    s.normal = normalize(mix(s.normal, up, field.cover));
    s.albedo = albedo;
    s.highlight = 1.0 - field.cover;
    // the blades of a field shade each other, seen from afar too
    s.occlusion = (1.0 - 0.45 * field.under) * (1.0 - 0.2 * field.cover);
    s.reflectivity = reflectivity / total * (1.0 - field.cover);
    s.specularity = mix(specularity / total, 0.2, field.cover);
    s.roughness = clamp(mix(roughness / total, 0.8, field.cover), 0.0, 1.0);
    s.metal = metal / total * (1.0 - field.cover);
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
fn fs_ground(in: Land) -> Drawn {
    return drawn(land(in, false), in.place, in.last, 0.0);
}

@fragment
fn fs_ground_normals(in: Land) -> DrawnNormals {
    let shaded = land(in, false);
    return with_normals(drawn(shaded, in.place, in.last, 0.0), shaded);
}

@fragment
fn fs_ground_surface(in: Land) -> DrawnSurface {
    let shaded = land(in, false);
    return with_surface(drawn(shaded, in.place, in.last, 0.0), shaded);
}

@fragment
fn fs_cut(in: Land) -> Drawn {
    return drawn(land(in, true), in.place, in.last, 0.0);
}

@fragment
fn fs_cut_normals(in: Land) -> DrawnNormals {
    let shaded = land(in, true);
    return with_normals(drawn(shaded, in.place, in.last, 0.0), shaded);
}

@fragment
fn fs_cut_surface(in: Land) -> DrawnSurface {
    let shaded = land(in, true);
    return with_surface(drawn(shaded, in.place, in.last, 0.0), shaded);
}
