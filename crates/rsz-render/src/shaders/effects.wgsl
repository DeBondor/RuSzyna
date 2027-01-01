// SPDX-License-Identifier: MPL-2.0
// What the effects give to the shaders of the scene: group 1, the same in all of them (effects/slots.rs has the same list).
//
// Bindings 0 to 5 and 23 are uniform buffers, one for each effect, declared by the effect in a file of its own, for only it knows what is
// in them: 0 picture, 1 sky_volume, 2 nature, 3 ground, 4 lamps, 5 windscreen, 23 dust. While an effect is off or has nothing to say in a
// frame its buffer is full of zeros and its pictures are one texel of zeros. So zeros in the buffer must mean "nothing".

// depth of the opaque things, one sample a pixel; before the early depth or the opaque things are drawn: infinitely far
@group(1) @binding(6) var scene_depth: texture_depth_2d;
// the picture before the transparent things, with smaller and softer levels when asked for. While the opaque things are drawn it
// is that of the last frame
@group(1) @binding(7) var scene_copy: texture_2d<f32>;
// red: the farthest depth (the smallest number) of a square of pixels, green: the nearest. Level 0 has half of the size of the scene
@group(1) @binding(8) var scene_pyramid: texture_2d<f32>;
// A
@group(1) @binding(9) var occlusion_map: texture_2d<f32>;
@group(1) @binding(10) var reflection_map: texture_2d<f32>;
// C
@group(1) @binding(11) var air_map: texture_3d<f32>;
@group(1) @binding(12) var cloud_shade_map: texture_2d<f32>;
@group(1) @binding(13) var cloud_map: texture_2d<f32>;
// F: cells of any format, read with textureLoad; and pictures which can be filtered
@group(1) @binding(14) var ground_cells: texture_2d_array<f32>;
@group(1) @binding(15) var ground_maps: texture_2d_array<f32>;
// G
@group(1) @binding(16) var dark_maps: texture_2d_array<f32>;
@group(1) @binding(17) var lamp_shadow_maps: texture_depth_2d_array;
@group(1) @binding(18) var cab_map: texture_cube<f32>;
@group(1) @binding(19) var glass_maps: texture_2d_array<f32>;
// E
@group(1) @binding(20) var track_maps: texture_2d_array<f32>;
// both linear, between the levels too: one stops at the edges, the other goes round
@group(1) @binding(21) var edge_sampler: sampler;
@group(1) @binding(22) var round_sampler: sampler;
