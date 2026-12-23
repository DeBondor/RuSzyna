// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/grass_plant.glsl, shaders/vk14/grass.vert
// What the programs of the grass share: the kinds, the numbers of a frame, and noise.

struct GrassKind {
    // linear colours at the root and the tip; base.w: 1 when they come from the ground
    base: vec4f,
    tip: vec4f,
    // height, variation, width, bend
    shape: vec4f,
    // the tips dried out; how much the kind follows the seasons
    dry: vec4f,
    // colour of the head; the plant
    head: vec4f,
    // length, width, droop and awns of the head
    head_shape: vec4f,
    // translucency, sheen, thickness of a field
    light: vec4f,
    // where it thins out, fades, ends; how much wider the plants get as there are fewer
    reach: vec4f,
}

const GRASS_KINDS = 64;

struct Growing {
    // what is seen
    planes: array<vec4f, 5>,
    // direction of the wind along x and z, its strength 0 to 1, how much of the plants the snow buries
    wind: vec4f,
    // how far the gusts were carried: now, in the last picture
    carried: vec4f,
    // seconds now and in the last picture; how wet it is
    time: vec4f,
    // how dry, fresh and grown the grass is
    season: vec4f,
    // the pressed grass: corner of its map from the camera, 1 over its side in metres, 1 when there is one
    pressed: vec4f,
    last_pressed: vec4f,
    // place of the camera in the repeating box, its height in the world
    camera: vec4f,
    // for each list its first record and how many there is room for
    lists: array<vec4u, 8>,
    kinds: array<GrassKind, GRASS_KINDS>,
}

const BLADE = 0u;
const CEREAL = 1u;
const AWNED = 2u;
const PANICLE = 3u;
const RAPE = 4u;
const STUBBLE = 5u;
const STRAW = 6u;

fn grass_hash(value: u32) -> u32 {
    var x = value;
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

fn grass_random(state: ptr<function, u32>) -> f32 {
    *state = grass_hash(*state);
    return f32(*state >> 8u) * (1.0 / 16777216.0);
}
