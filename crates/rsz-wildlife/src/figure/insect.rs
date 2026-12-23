// SPDX-License-Identifier: MPL-2.0
//! Butterflies, moths and flies, in half spans of their wings.

use rsz_core::glam::Vec3;

use super::Mesh;
use super::build::{Color, color, ring};
use crate::stance::Species;

/// The colours of a wing: at the body, over most of it, along its edge, and of its spots.
struct Dress {
    root: Color,
    wing: Color,
    edge: Color,
    fore_spot: Color,
    hind_spot: Color,
    /// How far out the edge begins, 0 .. 1.
    from: f32,
    /// The hind wing has a tail.
    tail: bool,
}

fn dress(species: Species) -> Dress {
    let plain = |root, wing, edge, fore_spot, hind_spot, from| Dress {
        root: color(root),
        wing: color(wing),
        edge: color(edge),
        fore_spot: color(fore_spot),
        hind_spot: color(hind_spot),
        from,
        tail: false,
    };
    match species {
        Species::Peacock => plain(0x5a_2c1a, 0xb0_3f22, 0x4a_3a30, 0x5d_7fc4, 0x4a_6fc0, 0.80),
        Species::BrimstoneMale => plain(0xd8_d02e, 0xec_e23a, 0xe4_d634, 0xe8_8a28, 0xe8_8a28, 0.92),
        Species::BrimstoneFemale => plain(0xd6_dcc0, 0xe6_ecd2, 0xdc_e2c4, 0xe0_a050, 0xe0_a050, 0.92),
        Species::RedAdmiral => plain(0x2c_1e18, 0x24_1a18, 0xd2_4418, 0xf2_f0ea, 0x1c_1614, 0.74),
        Species::OldWorldSwallowtail => Dress {
            tail: true,
            ..plain(0x2a_2418, 0xf0_dc58, 0x22_2024, 0x26_2220, 0xc8_3a2a, 0.76)
        },
        Species::ScarceSwallowtail => Dress {
            tail: true,
            ..plain(0xe8_e0b0, 0xf2_ecc4, 0x2a_2828, 0x30_2c2a, 0x4c_74b8, 0.86)
        },
        Species::SmallTortoiseshell => plain(0x6a_3a1c, 0xe0_6a1e, 0x34_4a78, 0x24_1c18, 0x2a_201a, 0.80),
        Species::PurpleEmperor => plain(0x3a_2c28, 0x4a_3a86, 0x2a_221e, 0xf0_ece4, 0xe8_e4dc, 0.82),
        Species::LargeBlue => plain(0x5a_80c0, 0x6e_9ad8, 0x3a_4050, 0x24_2838, 0x34_4058, 0.84),
        Species::Camberwell => plain(0x3c_1a1c, 0x48_1e22, 0xe8_dcae, 0x4a_6ab0, 0x4a_6ab0, 0.84),
        Species::Apollo => plain(0xd8_d4c8, 0xf2_f0ea, 0xc2_c0bc, 0x26_2424, 0xc8_2c22, 0.88),
        Species::Comma => plain(0x8a_4a1c, 0xe0_7c24, 0x7a_4420, 0x2e_1e14, 0x4a_2c18, 0.82),
        Species::ScarceCopper => plain(0xc8_4a14, 0xf0_641c, 0x26_1a16, 0xf0_641c, 0xf0_641c, 0.86),
    }
}

/// The outlines of the left wings: across, and along to the front.
const FORE: [[f32; 2]; 7] = [
    [0.03, 0.10],
    [0.30, 0.52],
    [0.72, 0.86],
    [0.98, 0.80],
    [0.94, 0.52],
    [0.80, 0.16],
    [0.46, -0.06],
];
const HIND: [[f32; 2]; 7] = [
    [0.03, 0.04],
    [0.46, 0.02],
    [0.76, -0.06],
    [0.82, -0.36],
    [0.62, -0.68],
    [0.34, -0.80],
    [0.08, -0.56],
];

pub(super) fn butterfly(species: Species, angle: f32, mesh: &mut Mesh) {
    winged(&dress(species), angle, mesh);
    body(color(0x20_1a18), 0.055, mesh);
    // the feelers
    for side in [1.0, -1.0] {
        const DARK: Color = color(0x20_1a18);
        let foot = Vec3::new(0.02 * side, 0.03, 0.36);
        let tip = Vec3::new(0.20 * side, 0.12, 0.72);
        let across = Vec3::new(0.0, 0.0, -0.012);
        mesh.plate(&[
            (foot, DARK),
            (tip, DARK),
            (tip + across * 3.0, DARK),
            (foot + across, DARK),
        ]);
    }
}

pub(super) fn moth(kind: u8, angle: f32, mesh: &mut Mesh) {
    let [root, wing, edge, spot] = match kind {
        0 => [0xcf_c4aa, 0xd8_cdb2, 0xb8_a988, 0x9a_8a6c],
        1 => [0x9c_8b72, 0xa8_987e, 0x7c_6c56, 0x5c_4e3e],
        _ => [0x6c_5f54, 0x7a_6c60, 0x54_4a42, 0xb8_a890],
    };
    let dress = Dress {
        root: color(root),
        wing: color(wing),
        edge: color(edge),
        fore_spot: color(spot),
        hind_spot: color(edge),
        from: 0.84,
        tail: false,
    };
    winged(&dress, angle, mesh);
    body(color(root), 0.10, mesh);
}

/// Four wings hinged at the body.
fn winged(dress: &Dress, angle: f32, mesh: &mut Mesh) {
    let (sin, cos) = angle.sin_cos();
    for side in [1.0, -1.0] {
        // the hind wings lie a little under the fore ones
        for (outline, spot, spot_at, lift) in [
            (&FORE, dress.fore_spot, [0.70, 0.60], 0.012),
            (&HIND, dress.hind_spot, [0.56, -0.40], 0.0),
        ] {
            let at = |x: f32, z: f32, over: f32| {
                let (x, y) = (x * cos - over * sin, x * sin + over * cos);
                Vec3::new(x * side, y, z)
            };
            let [root_x, root_z] = outline[0];
            let part =
                |[x, z]: [f32; 2], share: f32| [root_x + (x - root_x) * share, root_z + (z - root_z) * share];
            let mut inner = [(Vec3::ZERO, dress.wing); 7];
            for (corner, point) in inner.iter_mut().zip(outline) {
                let [x, z] = part(*point, dress.from);
                corner.0 = at(x, z, lift);
            }
            inner[0].1 = dress.root;
            mesh.plate(&inner);
            // the edge around it
            for pair in outline[1..].windows(2) {
                let corner = |point, share| {
                    let [x, z] = part(point, share);
                    (at(x, z, lift), dress.edge)
                };
                mesh.plate(&[
                    corner(pair[0], dress.from),
                    corner(pair[0], 1.0),
                    corner(pair[1], 1.0),
                    corner(pair[1], dress.from),
                ]);
            }
            // a spot on both sides of the wing
            for over in [lift + 0.006, lift - 0.006] {
                const ROUND: [[f32; 2]; 6] = [
                    [0.09, 0.0],
                    [0.045, 0.078],
                    [-0.045, 0.078],
                    [-0.09, 0.0],
                    [-0.045, -0.078],
                    [0.045, -0.078],
                ];
                mesh.plate(&ROUND.map(|[x, z]| (at(spot_at[0] + x, spot_at[1] + z, over), spot)));
            }
        }
        // the tail of the hind wing, nothing where there is none
        let long = if dress.tail { 0.34 } else { 0.0 };
        let at = |x: f32, z: f32| (Vec3::new(x * cos * side, x * sin, z), dress.edge);
        mesh.plate(&[
            at(0.46, -0.72),
            at(0.56, -0.70),
            at(0.56, -0.70 - long),
            at(0.50, -0.72 - long),
        ]);
    }
}

fn body(dark: Color, thick: f32, mesh: &mut Mesh) {
    let part = |z: f32, share: f32| ring(Vec3::new(0.0, 0.01, z), thick * share, thick * share, dark);
    mesh.tube(
        &[
            part(-0.52, 0.35),
            part(-0.25, 0.8),
            part(0.08, 1.1),
            part(0.25, 0.7),
            part(0.36, 0.75),
        ],
        Vec3::X,
    );
}

pub(super) fn fly(angle: f32, mesh: &mut Mesh) {
    const DARK: Color = color(0x1c_1e20);
    const GLASS: Color = color(0x8a_9094);
    let part = |z: f32, thick: f32| ring(Vec3::new(0.0, 0.0, z), thick, thick, DARK);
    mesh.tube(
        &[
            part(-0.40, 0.08),
            part(-0.18, 0.17),
            part(0.06, 0.18),
            part(0.24, 0.13),
            part(0.34, 0.12),
        ],
        Vec3::X,
    );
    let (sin, cos) = angle.sin_cos();
    for side in [1.0, -1.0] {
        let at = |x: f32, z: f32| (Vec3::new(x * cos * side, 0.12 + x * sin, z), GLASS);
        mesh.plate(&[at(0.04, 0.10), at(0.62, -0.06), at(0.80, -0.30), at(0.52, -0.44)]);
    }
}
