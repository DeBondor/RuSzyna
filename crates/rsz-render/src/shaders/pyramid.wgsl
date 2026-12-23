// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/hiz_build.comp in what it does, written anew
// The pyramid of the depth: each texel of a level holds the farthest and the nearest depth of the texels under it. The depth is
// reversed, so the farthest is the smallest number. Sides of an odd length are covered whole: three texels go into one there.

@group(0) @binding(0) var depth_map: texture_depth_2d;
@group(0) @binding(1) var finer: texture_2d<f32>;
@group(0) @binding(2) var coarser: texture_storage_2d<rg32float, write>;

struct Span {
    from_: vec2u,
    to: vec2u,
}

// the texels of a level of the size `below` which a texel of a level of the size `size` stands for
fn span(id: vec2u, size: vec2u, below: vec2u) -> Span {
    return Span(id * below / size, min(((id + 1u) * below + size - 1u) / size, below));
}

@compute @workgroup_size(8, 8)
fn first(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(coarser);
    if (any(id.xy >= size)) {
        return;
    }
    let texels = span(id.xy, size, textureDimensions(depth_map));
    var both = vec2f(1.0, 0.0);
    for (var y = texels.from_.y; y < texels.to.y; y++) {
        for (var x = texels.from_.x; x < texels.to.x; x++) {
            let depth = textureLoad(depth_map, vec2u(x, y), 0);
            both = vec2f(min(both.x, depth), max(both.y, depth));
        }
    }
    textureStore(coarser, id.xy, vec4f(both, 0.0, 0.0));
}

@compute @workgroup_size(8, 8)
fn next(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(coarser);
    if (any(id.xy >= size)) {
        return;
    }
    let texels = span(id.xy, size, textureDimensions(finer));
    var both = vec2f(1.0, 0.0);
    for (var y = texels.from_.y; y < texels.to.y; y++) {
        for (var x = texels.from_.x; x < texels.to.x; x++) {
            let depth = textureLoad(finer, vec2u(x, y), 0).rg;
            both = vec2f(min(both.x, depth.x), max(both.y, depth.y));
        }
    }
    textureStore(coarser, id.xy, vec4f(both, 0.0, 0.0));
}
