// SPDX-License-Identifier: MPL-2.0
// What a ray has to know of the triangle it meets: where in the texture its corners are, and their normals. The triangles of the models
// lie in several buffers, of which a program can't take one or another, so all which is needed of them is put side by side into one.
// What follows bones is bent here too, and its triangles are built out of `places`.

struct Job {
    // from the surroundings of the camera to the thing, for what follows bones
    back: array<vec4f, 3>,
    // in the buffers of the page
    first_index: u32,
    first_corner: u32,
    triangles: u32,
    // where the triangles go in `known`, and in `places`
    first_known: u32,
    first_place: u32,
    // the first bone, 0: it follows none
    bones: u32,
    first_weight: u32,
    // its corners have a colour in the place of a texture
    coloured: u32,
}

@group(0) @binding(0) var<uniform> job: Job;
// corners of 8 words (`GpuVertex`)
@group(0) @binding(1) var<storage, read> corners: array<u32>;
@group(0) @binding(2) var<storage, read> indices: array<u32>;
@group(0) @binding(3) var<storage, read> weights: array<u32>;
@group(0) @binding(4) var<storage, read> bones: array<vec4f>;
// 9 words for a triangle: three places in the texture, three normals
@group(0) @binding(5) var<storage, read_write> known: array<u32>;
@group(0) @binding(6) var<storage, read_write> places: array<f32>;

// a direction in one word: the eight sides of a ball unfolded into a square
fn packed_normal(given: vec3f) -> u32 {
    let n = given / max(abs(given.x) + abs(given.y) + abs(given.z), 1e-9);
    var flat = n.xy;
    if (n.z < 0.0) {
        flat = (1.0 - abs(n.yx)) * select(vec2f(-1.0), vec2f(1.0), n.xy >= vec2f(0.0));
    }
    return pack2x16snorm(flat);
}

@compute @workgroup_size(64)
fn cs_corners(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= job.triangles) {
        return;
    }
    let out = (job.first_known + id.x) * 9u;
    for (var number = 0u; number < 3u; number++) {
        let index = indices[job.first_index + id.x * 3u + number];
        let at = (job.first_corner + index) * 8u;
        var normal = vec3f(unpack2x16snorm(corners[at + 5u]), unpack2x16snorm(corners[at + 6u]).x);
        if (job.bones > 0u) {
            let first = (job.first_weight + index) * 3u;
            let pair = vec2u(weights[first], weights[first + 1u]);
            let joints = vec4u(pair.x & 0xffffu, pair.x >> 16u, pair.y & 0xffffu, pair.y >> 16u);
            let shares = unpack4x8unorm(weights[first + 2u]);
            var rows = array<vec4f, 3>(vec4f(0.0), vec4f(0.0), vec4f(0.0));
            for (var bone = 0u; bone < 4u; bone++) {
                for (var row = 0u; row < 3u; row++) {
                    rows[row] += bones[job.bones + joints[bone] * 3u + row] * shares[bone];
                }
            }
            let here = vec4f(bitcast<f32>(corners[at]), bitcast<f32>(corners[at + 1u]), bitcast<f32>(corners[at + 2u]), 1.0);
            let bent = vec4f(dot(rows[0], here), dot(rows[1], here), dot(rows[2], here), 1.0);
            let turned = vec3f(dot(rows[0].xyz, normal), dot(rows[1].xyz, normal), dot(rows[2].xyz, normal));
            let place = (job.first_place + id.x) * 9u + number * 3u;
            for (var axis = 0u; axis < 3u; axis++) {
                places[place + axis] = dot(job.back[axis], bent);
            }
            normal = vec3f(dot(job.back[0].xyz, turned), dot(job.back[1].xyz, turned), dot(job.back[2].xyz, turned));
        }
        if (job.coloured > 0u) {
            // the root of blue is where the texture would run to (`vs_model`)
            let blue = unpack4x8snorm(corners[at + 7u]).x;
            known[out + number * 2u] = pack2x16unorm(vec2f(bitcast<f32>(corners[at + 3u]), bitcast<f32>(corners[at + 4u])));
            known[out + number * 2u + 1u] = bitcast<u32>(blue * blue);
        } else {
            known[out + number * 2u] = corners[at + 3u];
            known[out + number * 2u + 1u] = corners[at + 4u];
        }
        known[out + 6u + number] = packed_normal(normal);
    }
}
