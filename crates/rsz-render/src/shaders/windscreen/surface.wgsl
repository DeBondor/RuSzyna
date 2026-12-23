// SPDX-License-Identifier: MPL-2.0
// The glass of a cab with water that runs, wipers, snow and dirt. Nothing of it is there yet: the plain drops are drawn.

// the glass with what is on it and its opacity, in the place of `plain_glass`
fn glass(given: Surface, spot: Spot, alpha: f32) -> Covered {
    return plain_glass(given, spot, alpha);
}
