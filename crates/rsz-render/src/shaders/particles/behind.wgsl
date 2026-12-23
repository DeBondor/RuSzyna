// SPDX-License-Identifier: MPL-2.0
// How far away the opaque things behind a pixel are, metres along the view.

fn behind(pixel: vec2f) -> f32 {
    let depth = textureLoad(scene_depth, vec2i(pixel), 0);
    return select(1e9, frame.misc.x / max(depth, 1e-12), depth > 0.0);
}
