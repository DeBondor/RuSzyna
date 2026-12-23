// SPDX-License-Identifier: MPL-2.0
// Lakes and rivers with a depth. Nothing of it is there yet: the plain water is drawn.

// the surface of the water and its opacity, before it is lit; `alpha` is that of its texture
fn lake(given: Surface, spot: Spot, alpha: f32) -> Covered {
    return Covered(given, plain_water_alpha(given, alpha));
}

// the colour and the opacity after it is lit
fn lake_light(colour: vec4f, s: Surface, spot: Spot) -> vec4f {
    return colour;
}
