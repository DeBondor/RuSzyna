// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treeexport.cpp, world/windgust.h,
// model/TreeGenXModels.cpp, shaders/vk14/tree_sway.glsl
//! Per-vertex wind sway encoding, CPU sway evaluation matching `tree_sway.glsl`, gust field, and culling reach.

use rsz_core::glam::{DVec2, Vec2, Vec3, Vec4};
use rsz_core::math;
use rsz_model::Model;

/// Maximum crown bend multiplier relative to 10 m/s wind.
pub const SWAY_BEND_MOST: f32 = 1.6;

/// Maximum leaf flutter multiplier relative to 8 m/s wind.
pub const SWAY_FLUTTER_MOST: f32 = 1.5;

/// Wind sway time wrap period in seconds (`200 * pi`), where every harmonic begins its cycle anew.
pub const SWAY_PERIOD: f32 = 628.318_54;

/// Spatial repeat period of the shared wind gust field, metres.
pub const GUST_PERIOD: f64 = 256.0;

#[inline]
fn det_sin(x: f32) -> f32 {
    math::sin(f64::from(x)) as f32
}

/// Computes the per-vertex sway `userdata` written into tree models:
/// - `x`: metres along a 10 m/s wind (quadratic in relative height),
/// - `y`: leaf/twig flutter amplitude in metres,
/// - `z`: flutter cycle phase (`0..=1`, plus `2.0` on detailed leaves),
/// - `w`: `2.0` (plus [`branch_sway`] on independently swinging branches).
#[must_use]
pub fn sway_of(up: f32, flex: f32, phase: f32, height: f32, stiffness: f32) -> Vec4 {
    let stiff = stiffness.max(0.2);
    let rel_up = (up / height.max(1.0)).clamp(0.0, 1.0);
    let bend = 0.012 * height * rel_up * rel_up / stiff;
    let flutter = 0.05 * flex.clamp(0.0, 1.0) / stiff;
    Vec4::new(bend, flutter, phase, 2.0)
}

/// Encodes independent branch swing on top of `userdata.w = 2.0`: whole centimetres (capped at 50) plus branch phase
/// in `0..0.97` after the decimal point.
#[must_use]
pub fn branch_sway(swing: f32, bone: i32) -> f32 {
    if swing <= 0.0 {
        return 0.0;
    }
    let phase = (bone as f32 * 0.618_034) % 1.0;
    let phase = if phase < 0.0 { phase + 1.0 } else { phase };
    (swing.min(0.5) * 100.0).round() + phase.min(0.97)
}

/// Decodes branch swing `(metres, phase)` from `userdata.w`.
#[must_use]
pub fn branch_of(w: f32) -> Vec2 {
    let coded = (w - 2.0).max(0.0);
    let centimetres = coded.floor();
    Vec2::new(centimetres * 0.01, coded - centimetres)
}

/// Maximum distance in metres the wind can displace a vertex with this `userdata`, used to widen culling bounds.
#[must_use]
pub fn sway_reach(userdata: Vec4) -> f32 {
    if userdata.x + userdata.y <= 0.0 {
        return 0.0;
    }
    userdata.x.max(0.0) * SWAY_BEND_MOST
        + userdata.y.max(0.0) * SWAY_FLUTTER_MOST
        + branch_of(userdata.w).x * SWAY_BEND_MOST
}

/// Maximum sway reach across every vertex of a loaded [`rsz_model::Model`], metres.
#[must_use]
pub fn model_sway_reach(model: &Model) -> f32 {
    let mut reach = 0.0_f32;
    for (_, submodel) in model.iter() {
        if let Some(geometry) = submodel.geometry() {
            for &userdata in geometry.user_data() {
                reach = reach.max(sway_reach(userdata));
            }
        }
    }
    reach
}

/// Evaluates the wind displacement of a tree vertex in world space (metres, `y` up), matching `tree_sway.glsl`.
///
/// `gust` in `0..=1` uses the shared field gust at the tree; negative `gust` uses the tree's independent gust wave.
#[must_use]
pub fn sway_shift(userdata: Vec4, wind: Vec3, time: f32, place: Vec2, gust: f32) -> Vec3 {
    if userdata.x + userdata.y <= 0.0 {
        return Vec3::ZERO;
    }
    let speed = wind.length();
    if speed < 0.05 {
        return Vec3::ZERO;
    }
    let along = wind / speed;
    const TURN: f32 = 2.0 * std::f32::consts::PI / 64.0;
    let apart =
        place.dot(Vec2::new(17.0, 23.0) * TURN) + 1.7 * det_sin(place.dot(Vec2::new(-29.0, 13.0) * TURN));
    let pace = place.dot(Vec2::new(11.0, -31.0) * TURN);
    let strength = (speed * speed / 100.0).min(SWAY_BEND_MOST);
    let infield = gust >= 0.0;
    let gust_factor = if infield {
        0.3 + 0.7 * gust
    } else {
        0.8 + 0.2 * det_sin(time * 0.31 + apart)
    };
    let swing = det_sin(time * 1.4 + apart + 0.9 * det_sin(time * 0.23 + pace));
    let mut shift = along * (userdata.x * strength * gust_factor * (0.6 + 0.4 * swing));
    let side = Vec3::Y.cross(along);
    let mut flutter = userdata.y
        * (speed / 8.0).min(SWAY_FLUTTER_MOST)
        * det_sin(time * 7.0 + 18.849_556 * userdata.z + apart);
    if infield {
        flutter *= gust_factor;
    }
    shift += (side * 0.6 + Vec3::new(0.0, 0.8, 0.0)) * flutter;
    let branch = branch_of(userdata.w);
    shift += (along * 0.7 + side * 0.4 + Vec3::new(0.0, 0.25, 0.0))
        * (branch.x * strength * gust_factor * det_sin(time * 3.1 + 6.283_185_5 * branch.y + apart));
    shift
}

/// Advances the shared wind gust scroll by `seconds` at wind `velocity` (m/s), wrapped to `[0, GUST_PERIOD)`.
#[must_use]
pub fn wind_gust_carried(scroll: DVec2, velocity: Vec3, seconds: f64) -> DVec2 {
    let moved = scroll + DVec2::new(f64::from(velocity.x), f64::from(velocity.z)) * seconds;
    moved - (moved / GUST_PERIOD).floor() * GUST_PERIOD
}

/// Evaluates the shared wind gust field in `[0, 1]` at horizontal `place` (world `xz` minus carried scroll, metres).
#[must_use]
pub fn wind_gust(place: Vec2) -> f32 {
    const TURN: f32 = 2.0 * std::f32::consts::PI / (GUST_PERIOD as f32);
    let wave = 0.5 * det_sin(place.dot(Vec2::new(3.0, 1.0) * TURN))
        + 0.3 * det_sin(place.dot(Vec2::new(-2.0, 5.0) * TURN) + 1.3)
        + 0.2 * det_sin(place.dot(Vec2::new(7.0, -4.0) * TURN) + 4.1);
    smoothstep(-0.3, 0.7, wave)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Returns `true` when `userdata` marks a leaf of a detailed tree (matching `tree_leaf()` in `tree_sway.glsl`).
#[must_use]
pub fn tree_leaf(swaying: bool, userdata: Vec4) -> bool {
    swaying && userdata.z >= 1.5
}

/// Computes the smooth per-tree foliage colour variation from horizontal world position (matching `tree_tint()` in
/// `tree_sway.glsl`).
#[must_use]
pub fn tree_tint(world_xz: Vec2) -> Vec3 {
    let light = 1.0
        + 0.22
            * det_sin(
                world_xz.dot(Vec2::new(0.91, 0.37)) + 2.0 * det_sin(world_xz.dot(Vec2::new(-0.29, 0.83))),
            );
    let hue =
        det_sin(world_xz.dot(Vec2::new(0.43, -0.97)) + 2.0 * det_sin(world_xz.dot(Vec2::new(0.77, 0.21))));
    light * Vec3::new(1.0 + 0.22 * hue, 1.0 + 0.06 * hue, 1.0 - 0.28 * hue)
}
