// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/cabprobe_sh.comp
// From the pictures of a cab to the light its walls give, as spherical harmonics, and to the picture smooth things in it mirror.

@group(0) @binding(0) var lit_seen: texture_2d_array<f32>;
@group(0) @binding(1) var dim_seen: texture_2d_array<f32>;
@group(0) @binding(2) var<storage, read_write> blocks: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> harmonics: array<vec4f, 9>;
@group(0) @binding(4) var cube_out: texture_storage_2d_array<rgba16float, write>;

const SIDE = 16u;
const BLOCKS = 6u * SIDE * SIDE;

// the way through a place of a side of a cube, -1 to 1 along it, y down
fn side_way(side: u32, s: f32, t: f32) -> vec3f {
    switch side {
        case 0u: { return vec3f(1.0, -t, -s); }
        case 1u: { return vec3f(-1.0, -t, s); }
        case 2u: { return vec3f(s, 1.0, t); }
        case 3u: { return vec3f(s, -1.0, -t); }
        case 4u: { return vec3f(s, -t, 1.0); }
        default: { return vec3f(-s, -t, -1.0); }
    }
}

// the light of a square of texels
@compute @workgroup_size(64)
fn gather(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= BLOCKS) {
        return;
    }
    let side = id.x / (SIDE * SIDE);
    let at = vec2u(id.x % SIDE, (id.x / SIDE) % SIDE);
    let wide = max(textureDimensions(lit_seen).x / SIDE, 1u);
    var sum = vec3f(0.0);
    for (var y = 0u; y < wide; y++) {
        for (var x = 0u; x < wide; x++) {
            sum += textureLoad(lit_seen, at * wide + vec2u(x, y), side, 0).rgb;
        }
    }
    blocks[id.x] = vec4f(sum / f32(wide * wide), 0.0);
}

fn basis(index: u32, n: vec3f) -> f32 {
    switch index {
        case 0u: { return 0.282095; }
        case 1u: { return 0.488603 * n.y; }
        case 2u: { return 0.488603 * n.z; }
        case 3u: { return 0.488603 * n.x; }
        case 4u: { return 1.092548 * n.x * n.y; }
        case 5u: { return 1.092548 * n.y * n.z; }
        case 6u: { return 0.315392 * (3.0 * n.z * n.z - 1.0); }
        case 7u: { return 1.092548 * n.x * n.z; }
        default: { return 0.546274 * (n.x * n.x - n.y * n.y); }
    }
}

// a kernel for each of the nine: spread by the cosine and divided by pi, so that they give the light on a white matt surface
@compute @workgroup_size(9)
fn turn(@builtin(global_invocation_id) id: vec3u) {
    var sum = vec3f(0.0);
    var weights = 0.0;
    for (var index = 0u; index < BLOCKS; index++) {
        let s = (f32(index % SIDE) + 0.5) / f32(SIDE) * 2.0 - 1.0;
        let t = (f32((index / SIDE) % SIDE) + 0.5) / f32(SIDE) * 2.0 - 1.0;
        let way = side_way(index / (SIDE * SIDE), s, t);
        let length2 = dot(way, way);
        // the solid angle
        let weight = 1.0 / (length2 * sqrt(length2));
        sum += blocks[index].rgb * (weight * basis(id.x, way * inverseSqrt(length2)));
        weights += weight;
    }
    var band = 0.25;
    if (id.x == 0u) {
        band = 1.0;
    } else if (id.x < 4u) {
        band = 2.0 / 3.0;
    }
    harmonics[id.x] = vec4f(sum * (12.566371 / weights * band), 0.0);
}

@compute @workgroup_size(8, 8, 1)
fn join(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= textureDimensions(lit_seen).xy)) {
        return;
    }
    let lit = textureLoad(lit_seen, id.xy, id.z, 0);
    let dim = textureLoad(dim_seen, id.xy, id.z, 0);
    textureStore(cube_out, id.xy, id.z, vec4f(lit.rgb + dim.rgb, max(lit.a, dim.a)));
}
