// SPDX-License-Identifier: MPL-2.0
// Snow, water and ice by a map of the ground. Nothing of it is there yet: the plain cover is laid on.

// a surface with what lies on it, in the place of `plain_cover`
fn ground_cover(given: Surface, spot: Spot) -> Surface {
    return plain_cover(given, spot);
}
