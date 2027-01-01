// SPDX-License-Identifier: MPL-2.0
// In the place of nature/surface.wgsl, ground/lake.wgsl, windscreen/surface.wgsl and dust/surface.wgsl for cards which take too few textures for the effects
// (`Gpu::takes_effects`): the same functions, which give what is seen without them. A test compares the heads of the functions.

fn sway(at: Moved, corner: Corner, instance: Instance) -> Moved {
    return at;
}

fn track_blend(given: Surface, spot: Spot) -> Surface {
    return given;
}

fn lake(given: Surface, spot: Spot, alpha: f32) -> Covered {
    return Covered(given, plain_water_alpha(given, alpha));
}

fn lake_light(colour: vec4f, s: Surface, spot: Spot) -> vec4f {
    return colour;
}

fn snowy_leaves(given: Surface, spot: Spot) -> Surface {
    return given;
}

fn glass(given: Surface, spot: Spot, alpha: f32) -> Covered {
    return plain_glass(given, spot, alpha);
}

fn dusty(given: Surface, spot: Spot, flags: u32) -> Surface {
    return given;
}
