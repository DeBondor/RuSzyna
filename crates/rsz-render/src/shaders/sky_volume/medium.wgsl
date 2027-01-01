// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/clouds_common.glsl
// How dense the clouds are at a place, out of three noises which repeat (noise.wgsl): the shape gives the lumps of a cloud, the detail
// eats into their edges, the cover spreads the clouds over the sky. Places are from the camera, the earth bends down away from it.

struct Task {
    air: AirData,
    // from the clip space without the jitter to the world around the camera
    rays: mat4x4f,
    // from a place around the camera to the clip space of the last frame
    last: mat4x4f,
    // from a direction to the clip space of the pyramid of the depth
    hidden: mat4x4f,
    // size of what is made, number of the frame
    size: vec4u,
    // side of the blocks one pixel of which is made in a frame, which one it is; or the first row. Level of the pyramid + 1, 0: none
    part: vec4u,
    // samples through a layer and towards the sun, the farthest distance, 1 with the detail
    quality: vec4f,
    // where in its cell a cell of the fog is looked at, share of this frame in the picture
    share: vec4f,
    // the numbers of the pictures of the dark places: `dark_origin` and `dark_height` of the lamps, zeros without them
    dark: array<vec4f, 2>,
    // bits of the lamps which light no fog: they shine in cabs and coaches
    indoors: array<vec4u, 32>,
    // the map of the snow in the air: x and z of its middle and the height its heights are from, all from the camera; 1 / its side, 0: none
    snow_place: vec4f,
    // share of the map it fades out over at the edge, how much it billows, 1 where a box is clear of it
    snow_more: vec4f,
    // from the world around the camera to that box, -1 to 1
    snow_clear: mat4x4f,
}

@group(3) @binding(0) var<uniform> task: Task;
@group(3) @binding(1) var shape_noise: texture_3d<f32>;
@group(3) @binding(2) var detail_noise: texture_3d<f32>;
@group(3) @binding(3) var cover_noise: texture_2d<f32>;
@group(3) @binding(4) var tile_sampler: sampler;
@group(3) @binding(5) var clamp_sampler: sampler;
// red: the farthest depth of a square of pixels, that is the smallest number
@group(3) @binding(6) var depth_pyramid: texture_2d<f32>;

const EARTH_RADIUS = 6360000.0;
// how much of the shape is left at the edge and in the core of a cloud
const FILL_EDGE = 0.45;
const FILL_CORE = 0.85;
// how fast the density rises inside of the edge
const EDGE_SHARPNESS = 3.0;
// how high the base curves up at the edge of a cloud and how far into the cloud, and how much higher it is between the billows
const BASE_ROUND = 0.35;
const BASE_ROUND_DEPTH = 0.3;
const BASE_LUMPS = 0.08;
// tiles of the detail in a tile of the shape, and of the finest detail in those: whole numbers together, so that nothing jumps
// where the place of the camera in the noise wraps
const DETAIL_SCALE = 6.0;
const FINE_SCALE = 3.5;
const FINE_PUSH = 0.6;
const FINE_BELOW = 0.6;
const EROSION = 2.0;
// texels along the noises
const SHAPE_SIZE = 128.0;
const DETAIL_SIZE = 32.0;

fn stretched(value: f32, low: f32, high: f32) -> f32 {
    return clamp((value - low) / max(high - low, 1e-5), 0.0, 1.0);
}

// the sum of the octaves of cells keeps to a narrow band: over 0 to 1
fn cells_of(octaves: vec3f) -> f32 {
    return clamp((dot(octaves, vec3f(0.625, 0.25, 0.125)) - 0.30) / 0.35, 0.0, 1.0);
}

fn cloud_height(place: vec3f) -> f32 {
    return task.air.camera.x + place.y + dot(place.xz, place.xz) * (0.5 / EARTH_RADIUS);
}

struct Crossings {
    count: i32,
    first: f32,
    second: f32,
}

// how far along a ray it is at a height: the height goes as camera + up t + (1 - up^2) / (2 R) t^2
fn ray_at_height(up: f32, height: f32) -> Crossings {
    let a = (1.0 - up * up) * (0.5 / EARTH_RADIUS);
    let c = task.air.camera.x - height;
    if (a < 1e-12) {
        if (abs(up) < 1e-8) {
            return Crossings(0, -1.0, -1.0);
        }
        let only = -c / up;
        return Crossings(select(0, 1, only > 0.0), only, -1.0);
    }
    let inner = up * up - 4.0 * a * c;
    if (inner < 0.0) {
        return Crossings(0, -1.0, -1.0);
    }
    let q = -0.5 * (up + select(-1.0, 1.0, up >= 0.0) * sqrt(inner));
    let r0 = q / a;
    var r1 = r0;
    if (abs(q) > 1e-12) {
        r1 = c / q;
    }
    let near = min(r0, r1);
    let far = max(r0, r1);
    if (far <= 0.0) {
        return Crossings(0, -1.0, -1.0);
    }
    if (near <= 0.0) {
        return Crossings(1, far, -1.0);
    }
    return Crossings(2, near, far);
}

// the first part of a ray between two heights; the end is before the start when it never gets there
fn ray_between(up: f32, base: f32, top: f32) -> vec2f {
    let at_base = ray_at_height(up, base);
    let at_top = ray_at_height(up, top);
    var crossings = array<f32, 4>(1e9, 1e9, 1e9, 1e9);
    if (at_base.count > 0) { crossings[0] = at_base.first; }
    if (at_base.count > 1) { crossings[1] = at_base.second; }
    if (at_top.count > 0) { crossings[2] = at_top.first; }
    if (at_top.count > 1) { crossings[3] = at_top.second; }
    let first = min(min(crossings[0], crossings[1]), min(crossings[2], crossings[3]));
    let height = task.air.camera.x;
    if (height >= base && height <= top) {
        return vec2f(0.0, first);
    }
    if (first >= 1e9) {
        return vec2f(0.0, -1.0);
    }
    var second = 1e9;
    for (var index = 0; index < 4; index++) {
        if (crossings[index] > first) {
            second = min(second, crossings[index]);
        }
    }
    return vec2f(first, second);
}

// a place in the plane of the noise of a layer, which is drawn out along the wind
fn along_wind(layer: CloudLayer, offset: vec2f) -> vec2f {
    let wind = task.air.wind.xy;
    let along = dot(offset, wind);
    return offset - wind * along + wind * (along / max(layer.place.w, 1.0));
}

struct Cover {
    // how much of a cloud there is, and how deep in it the place is
    mask: f32,
    depth: f32,
    // how far the base and the top of the cloud here stand off those of the layer
    shift: vec2f,
}

fn cover_of(layer: CloudLayer, offset: vec2f) -> Cover {
    let uv = (layer.more.zw + along_wind(layer, offset)) * layer.place.z + layer.more.y;
    let noise = textureSampleLevel(cover_noise, tile_sampler, uv, 0.0).rgb;
    let limit = 1.0 - layer.shape.x;
    var cover: Cover;
    cover.shift = (noise.yz * 2.0 - 1.0) * layer.heights.zw;
    // at the ends of the noise the soft edge must not leave clouds in a clear sky or holes in a closed one
    let soft = 0.06 * smoothstep(0.0, 0.06, layer.shape.x) * smoothstep(0.0, 0.03, limit) + 1e-4;
    cover.mask = smoothstep(limit - soft, limit + soft, noise.x + 1e-4);
    cover.depth = clamp((noise.x - limit) / max(layer.shape.x, 0.05), 0.0, 1.0);
    return cover;
}

// the lowest base and the highest top single clouds of a layer reach
fn bounds_of(layer: CloudLayer) -> vec2f {
    return vec2f(layer.heights.x - layer.heights.z, layer.heights.y + layer.heights.w);
}

// extinction in a metre inside of a layer. `wide`: metres of what looks at it, for the levels of the noise
fn layer_density(index: u32, place: vec3f, height: f32, detail: bool, wide: f32) -> f32 {
    let layer = task.air.layers[index];
    let bounds = bounds_of(layer);
    if (height <= bounds.x || height >= bounds.y) {
        return 0.0;
    }
    var cover = cover_of(layer, place.xz);
    let bottom = layer.heights.x + cover.shift.x;
    let h = (height - bottom) / max(layer.heights.y + cover.shift.y - bottom, 1.0);
    if (h <= 0.0 || h >= 1.0) {
        return 0.0;
    }
    // the anvil spreads the top of a storm out of its cloud
    if (layer.profile.w > 0.0) {
        let anvil = layer.profile.w * smoothstep(0.7, 0.92, h) * (1.0 - smoothstep(0.97, 1.0, h));
        cover.mask = max(cover.mask, anvil * smoothstep(0.0, 0.5, cover.depth + 0.35));
        cover.depth = max(cover.depth, anvil * 0.6);
    }
    if (cover.mask <= 0.0) {
        return 0.0;
    }
    // the larger clouds are the taller ones
    let top = mix(1.0 - layer.profile.z, 1.0, cover.depth);
    let fall = 1.0 - smoothstep(top * layer.profile.y, top, h);
    if (fall <= 0.0) {
        return 0.0;
    }
    let plane = layer.place.xy + along_wind(layer, place.xz);
    var spot = vec3f(plane.x, height, plane.y) * layer.shape.z;
    spot.y += layer.more.y;
    let level = log2(max(wide * layer.shape.z * SHAPE_SIZE, 1.0));
    let shape = textureSampleLevel(shape_noise, tile_sampler, spot, level);
    let cells = cells_of(shape.gba);
    // heaps are eaten into, sheets are not: they keep a flat base and few holes
    let heap = clamp(layer.shape.w * 2.5, 0.0, 1.0);
    let lift = (BASE_ROUND * (1.0 - smoothstep(0.0, BASE_ROUND_DEPTH, cover.depth)) + BASE_LUMPS * (1.0 - cells)) * top * heap;
    let gradient = smoothstep(lift, lift + layer.profile.x + 1e-4, h) * fall;
    if (gradient <= 0.0) {
        return 0.0;
    }
    // a layer which closes up becomes a sheet: heaps with gaps between them would leave half of a covered sky open
    let closing = smoothstep(0.66, 1.0, layer.shape.x);
    let base = mix(1.0, stretched(shape.r, (1.0 - cells) * 0.35, 1.0), mix(max(heap, 0.25), 0.25, closing));
    // the lumps are cut out of the cloud, the more the nearer its edge
    let fill = cover.mask * mix(mix(FILL_EDGE, FILL_CORE, cover.depth), 1.0, closing);
    var density = stretched(base * gradient, 1.0 - fill, 1.0) * cover.mask;
    if (detail && density > 0.0 && layer.shape.w > 0.0) {
        let finer = spot * DETAIL_SCALE;
        let detail_level = log2(max(wide * layer.shape.z * DETAIL_SCALE * DETAIL_SIZE, 1.0));
        let small = textureSampleLevel(detail_noise, tile_sampler, finer, detail_level);
        var eaten = cells_of(small.rgb);
        // the thin outer part gets a finer octave, pushed about by the coarser one: torn bits instead of round ones
        let fine_share = (1.0 - smoothstep(FINE_BELOW * 0.5, FINE_BELOW, density)) * (1.0 - smoothstep(1.0, 3.0, detail_level));
        if (fine_share > 0.0) {
            let fine_level = log2(max(wide * layer.shape.z * DETAIL_SCALE * DETAIL_SIZE * FINE_SCALE, 1.0));
            let pushed = finer * FINE_SCALE + (small.gbr - 0.5) * FINE_PUSH;
            let fine = cells_of(textureSampleLevel(detail_noise, tile_sampler, pushed, fine_level).rgb);
            eaten = mix(eaten, eaten * 0.65 + fine * 0.35, fine_share);
        }
        // wisps at the base, billows at the top
        let erosion = mix(eaten, 1.0 - eaten, clamp(h * 4.0, 0.0, 1.0));
        density = stretched(density, erosion * layer.shape.w * EROSION * task.air.wind.z * mix(1.0, 0.4, closing), 1.0);
    }
    return min(density * EDGE_SHARPNESS, 1.0) * layer.shape.y;
}

// of all layers without the detail, for the fog
fn clouds_density(place: vec3f, wide: f32) -> f32 {
    let height = cloud_height(place);
    var density = 0.0;
    for (var index = 0u; index < u32(task.air.camera.y); index++) {
        if (task.air.layers[index].more.x < 0.5) {
            density += layer_density(index, place, height, false, wide);
        }
    }
    return density;
}

// optical depth of a flat layer where it is crossed upright
fn sheet_depth(index: u32, place: vec3f) -> f32 {
    let layer = task.air.layers[index];
    let cover = cover_of(layer, place.xz);
    if (cover.mask <= 0.0) {
        return 0.0;
    }
    let plane = (layer.place.xy + along_wind(layer, place.xz)) * layer.shape.z;
    let shape = textureSampleLevel(shape_noise, tile_sampler, vec3f(plane, 0.37 + layer.more.y), 0.0).r;
    let small = textureSampleLevel(detail_noise, tile_sampler, vec3f(plane * 4.0, 0.61), 0.0).r;
    let strands = stretched(shape * 0.7 + small * 0.3, 0.35 * layer.shape.w + (1.0 - cover.mask) * 0.5, 1.0);
    return strands * cover.mask * layer.shape.y;
}

// a way of one metre along the view through a point of the picture
fn ray_of(uv: vec2f) -> vec3f {
    let spot = task.rays * vec4f((uv * 2.0 - 1.0) * vec2f(1.0, -1.0), 1.0, 1.0);
    return spot.xyz / spot.w / frame.misc.x;
}

// how far the scene reaches at most around a direction by the pyramid of the depth, metres along the view; 0: not known, or the sky is
// seen. `around`: texels to each side
fn scene_reach(direction: vec3f, around: i32) -> f32 {
    if (task.part.w == 0u) {
        return 0.0;
    }
    let clip = task.hidden * vec4f(direction, 0.0);
    if (clip.w <= 1e-3) {
        return 0.0;
    }
    let uv = clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) {
        return 0.0;
    }
    let level = i32(task.part.w) - 1;
    let size = vec2i(textureDimensions(depth_pyramid, level));
    let middle = vec2i(uv * vec2f(size));
    var farthest = 1.0;
    for (var y = -around; y <= around; y++) {
        for (var x = -around; x <= around; x++) {
            let texel = clamp(middle + vec2i(x, y), vec2i(0), size - 1);
            farthest = min(farthest, textureLoad(depth_pyramid, texel, level).r);
        }
    }
    if (farthest <= 0.0) {
        return 0.0;
    }
    // a little farther, for the camera which has moved since
    return frame.misc.x / farthest * 1.1 + 2.0;
}

// scattering by Henyey and Greenstein, 1 on average
fn lobe(cosine: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / pow(max(1.0 + g2 - 2.0 * g * cosine, 1e-4), 1.5);
}
