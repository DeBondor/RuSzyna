// SPDX-License-Identifier: MPL-2.0
//! The sparrow and the raven: the same bird in two builds.

use rsz_core::glam::{Quat, Vec3};

use super::Mesh;
use super::build::{Color, Ring, color, ring};
use crate::stance::Clip;

/// What the wings do at a moment.
#[derive(Clone, Copy, Debug)]
struct Wings {
    /// The arm and the hand raised over the sides, degrees.
    arm: f32,
    hand: f32,
    /// 0 spread .. 1 folded on the body.
    fold: f32,
    /// The body raised, in its own length.
    rise: f32,
}

struct Build {
    length: f32,
    /// Half the span.
    span: f32,
    /// The depth of the wing.
    chord: f32,
    beak: f32,
    /// Fingers at the ends of the wings.
    fingers: bool,
    back: Color,
    breast: Color,
    crown: Color,
    throat: Color,
    beak_color: Color,
    wing: Color,
    wing_tip: Color,
}

/// `beats` in `length` seconds, the wings up at the start; the hand follows the arm.
fn beating(phase: f32, middle: f32, swing: f32) -> Wings {
    let turn = std::f32::consts::TAU;
    let arm = middle + swing * (phase * turn).cos();
    let hand = middle * 0.5 + swing * 1.1 * ((phase - 0.09) * turn).cos();
    Wings {
        arm,
        hand,
        // drawn in a little on the way up
        fold: 0.28 * (0.5 - 0.5 * ((phase - 0.25) * turn).sin()) * (0.5 - 0.5 * (phase * turn).sin()),
        rise: -0.05 * ((phase - 0.1) * turn).cos(),
    }
}

pub(super) fn sparrow(clip: Clip, seconds: f32, mesh: &mut Mesh) {
    const BUILD: Build = Build {
        length: 0.15,
        span: 0.12,
        chord: 0.058,
        beak: 0.012,
        fingers: false,
        back: color(0x7a_5f48),
        breast: color(0xc9_bda9),
        crown: color(0x6e_6a62),
        throat: color(0x2a_2420),
        beak_color: color(0x3a_322c),
        wing: color(0x66_4c38),
        wing_tip: color(0x3c_2c20),
    };
    let length = clip.length() as f32;
    let wings = if clip == Clip::SparrowBeating {
        beating((seconds / length * 8.0).fract(), 12.0, 62.0)
    } else {
        // five beats and the wings folded, the bird rising and falling in it
        const BEATS: f32 = 0.35;
        let folded = ((seconds - BEATS) / (length - BEATS)).clamp(0.0, 1.0);
        let shut = (folded * std::f32::consts::PI).sin().powf(0.5);
        let beat = beating(
            (seconds / BEATS * 5.0).fract() * f32::from(u8::from(seconds < BEATS)),
            12.0,
            62.0,
        );
        let wave = (seconds / length * std::f32::consts::TAU).sin();
        Wings {
            arm: beat.arm * (1.0 - shut),
            hand: beat.hand * (1.0 - shut),
            fold: beat.fold.max(shut),
            rise: beat.rise * (1.0 - shut) - 0.2 * wave,
        }
    };
    bird(&BUILD, &wings, mesh);
}

pub(super) fn raven(clip: Clip, seconds: f32, mesh: &mut Mesh) {
    const BLACK: Color = color(0x17_1820);
    const BUILD: Build = Build {
        length: 0.62,
        span: 0.62,
        chord: 0.24,
        beak: 0.075,
        fingers: true,
        back: BLACK,
        breast: color(0x20_2128),
        crown: BLACK,
        throat: color(0x1c_1c22),
        beak_color: color(0x0e_0e10),
        wing: color(0x14_151b),
        wing_tip: color(0x0c_0c10),
    };
    let row = |phase: f32| {
        let beat = beating(phase, 5.0, 38.0);
        Wings {
            fold: beat.fold * 0.6,
            ..beat
        }
    };
    let wings = if clip == Clip::RavenGliding {
        // as the wings of a beat are after 4.16 of its 20 frames
        row(4.16 / 20.0)
    } else {
        row((seconds * 3.0).fract())
    };
    bird(&BUILD, &wings, mesh);
}

fn bird(build: &Build, wings: &Wings, mesh: &mut Mesh) {
    let size = build.length;
    let up = Vec3::Y * (wings.rise * size);
    let at = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) * size + up;
    let part = |y: f32, z: f32, wide: f32, high: f32, top: Color, bottom: Color| Ring {
        at: at(0.0, y, z),
        wide: wide * size,
        high: high * size,
        top,
        bottom,
    };
    let Build {
        back,
        breast,
        crown,
        throat,
        ..
    } = *build;
    mesh.tube(
        &[
            part(0.01, -0.24, 0.035, 0.03, back, breast),
            part(0.0, -0.12, 0.095, 0.085, back, breast),
            part(-0.01, 0.05, 0.135, 0.125, back, breast),
            part(0.0, 0.19, 0.115, 0.115, back, breast),
            part(0.03, 0.27, 0.085, 0.09, crown, throat),
            part(0.05, 0.35, 0.082, 0.085, crown, throat),
            part(0.045, 0.42, 0.04, 0.045, crown, throat),
        ],
        Vec3::X,
    );
    let beak = build.beak / size;
    mesh.tube(
        &[
            ring(at(0.0, 0.035, 0.425), 0.028 * size, 0.03 * size, build.beak_color),
            ring(
                at(0.0, 0.02, 0.425 + beak),
                0.006 * size,
                0.007 * size,
                build.beak_color,
            ),
        ],
        Vec3::X,
    );
    let tip = build.wing_tip;
    mesh.plate(&[
        (at(0.0, 0.03, -0.18), build.wing),
        (at(0.045, 0.02, -0.22), build.wing),
        (at(0.10, 0.02, -0.50), tip),
        (at(0.0, 0.025, -0.54), tip),
        (at(-0.10, 0.02, -0.50), tip),
        (at(-0.045, 0.02, -0.22), build.wing),
    ]);
    for side in [1.0, -1.0] {
        wing(build, wings, side, at(0.09 * side, 0.05, 0.13), mesh);
    }
}

/// A wing of an arm and a hand, from the shoulder out.
fn wing(build: &Build, wings: &Wings, side: f32, shoulder: Vec3, mesh: &mut Mesh) {
    let fold = wings.fold.clamp(0.0, 1.0);
    // folding turns the arm and the hand back along the body
    let turn = |raised: f32, back: f32| {
        Quat::from_rotation_y(side * back.to_radians()) * Quat::from_rotation_z(side * raised.to_radians())
    };
    let arm = turn(wings.arm, 6.0 + 60.0 * fold);
    let hand = turn(wings.hand, 14.0 + 66.0 * fold);
    let out = |rotation: Quat, x: f32, z: f32| rotation * Vec3::new(side * x, 0.0, z);
    let (inner, outer) = (build.span * 0.44, build.span * 0.56 * (1.0 - 0.25 * fold));
    let chord = build.chord * (1.0 - 0.35 * fold);
    let wrist = shoulder + out(arm, inner, chord * 0.12);
    let (dark, tip) = (build.wing, build.wing_tip);
    let root_back = shoulder - Vec3::Z * chord;
    let wrist_back = wrist + out(hand, 0.0, -chord * 0.98);
    mesh.plate(&[
        (shoulder, dark),
        (wrist, dark),
        (wrist_back, tip),
        (root_back, tip),
    ]);
    let end = |x: f32, z: f32| (wrist + out(hand, outer * x, chord * z), tip);
    mesh.plate(&[
        (wrist, dark),
        end(0.55, 0.02),
        end(0.92, -0.18),
        end(0.80, -0.62),
        end(0.40, -0.88),
        (wrist_back, tip),
    ]);
    // the long feathers at the end stand apart on a big bird, and are one tip on a small one
    let spread = if build.fingers { 0.13 } else { 0.03 };
    for finger in 0..4 {
        let back = -0.10 - spread * finger as f32;
        let far = 1.04 - 0.05 * finger as f32;
        mesh.plate(&[
            end(0.70, back + 0.04),
            end(far, back - 0.03),
            end(far - 0.02, back - 0.08),
            end(0.70, back - 0.12),
        ]);
    }
}
