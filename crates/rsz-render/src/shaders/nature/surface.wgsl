// SPDX-License-Identifier: MPL-2.0
// Trees which sway, and tracks which pass into the ground. Nothing of it is there yet.

// a corner of a model moved by the wind, now and in the last picture, before it goes from the model to the world. The shadows and
// the early depth ask for it too
fn sway(at: Moved, corner: Corner, instance: Instance) -> Moved {
    return at;
}

// the ballast of a track with the ground which comes through at its sides
fn track_blend(given: Surface, spot: Spot) -> Surface {
    return given;
}
