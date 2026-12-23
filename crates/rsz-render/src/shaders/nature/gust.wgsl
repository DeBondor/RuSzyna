// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/wind_gust.glsl, world/windgust.h
// The gusts of the wind over the land: one field of them which the trees and the grass both sway in, so that a gust runs through a field
// and the crowns beside it at once. It stands still in the air and the wind carries it, and it repeats every 256 m.

// how much of a gust blows at a place of the world, 0 a lull, 1 a gust, with the gusts carried so far
fn gust_at(place: vec2f, carried: vec2f) -> f32 {
    let turn = 6.2831853 / 256.0;
    let at = place - carried;
    let wave = 0.5 * sin(dot(at, vec2f(3.0, 1.0) * turn))
        + 0.3 * sin(dot(at, vec2f(-2.0, 5.0) * turn) + 1.3)
        + 0.2 * sin(dot(at, vec2f(7.0, -4.0) * turn) + 4.1);
    return smoothstep(-0.3, 0.7, wave);
}
