// SPDX-License-Identifier: MPL-2.0
// The next smaller level of the sides of a cube.

@group(0) @binding(0) var larger: texture_2d_array<f32>;
@group(0) @binding(1) var smaller_out: texture_storage_2d_array<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn smaller(@builtin(global_invocation_id) id: vec3u) {
    if (any(id.xy >= textureDimensions(smaller_out).xy)) {
        return;
    }
    let most = vec2i(textureDimensions(larger).xy) - 1;
    // a little wider than the four texels under it, which hides the squares when it is stretched
    var sum = vec4f(0.0);
    for (var y = -1; y <= 2; y++) {
        for (var x = -1; x <= 2; x++) {
            let weight = select(1.0, 3.0, x == 0 || x == 1) * select(1.0, 3.0, y == 0 || y == 1);
            sum += textureLoad(larger, clamp(vec2i(id.xy) * 2 + vec2i(x, y), vec2i(0), most), id.z, 0) * weight;
        }
    }
    textureStore(smaller_out, id.xy, id.z, sum / 64.0);
}
