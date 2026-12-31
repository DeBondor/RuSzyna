// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treemesh.cpp
//! What each level of detail keeps, and the outlines of the leaves.

use super::LEVELS;
use crate::species::Foliage;

#[derive(Clone, Copy)]
pub(super) struct Detail {
    pub(super) thinnest: f32,
    pub(super) thinnest_share: f32,
    pub(super) sides_most: i32,
    pub(super) stride: i32,
    pub(super) leaf_share: f32,
    pub(super) clumps: bool,
    pub(super) fuller: f32,
}

pub(super) fn detail_of(level: i32, share: f32, bare: bool) -> Detail {
    const TABLE: [Detail; LEVELS] = [
        Detail {
            thinnest: 0.012,
            thinnest_share: 0.0,
            sides_most: 8,
            stride: 2,
            leaf_share: 0.7,
            clumps: false,
            fuller: 2.0,
        },
        Detail {
            thinnest: 0.02,
            thinnest_share: 0.08,
            sides_most: 5,
            stride: 3,
            leaf_share: 0.14,
            clumps: true,
            fuller: 2.2,
        },
        Detail {
            thinnest: 0.05,
            thinnest_share: 0.25,
            sides_most: 4,
            stride: 4,
            leaf_share: 0.03,
            clumps: true,
            fuller: 2.6,
        },
        Detail {
            thinnest: 0.1,
            thinnest_share: 0.5,
            sides_most: 3,
            stride: 6,
            leaf_share: 0.008,
            clumps: true,
            fuller: 3.0,
        },
    ];
    let mut made = TABLE[level.clamp(0, (LEVELS - 1) as i32) as usize];
    let share = share.clamp(0.05, 1.0);
    made.leaf_share *= share;
    if share < 1.0 {
        made.thinnest = made.thinnest.max(0.004 + 0.01 * (1.0 - share));
    }
    if bare {
        made.thinnest = if level <= 0 { 0.002 } else { made.thinnest * 0.5 };
    }
    made
}

#[derive(Clone, Copy)]
pub(super) struct OutlinePoint {
    pub(super) along: f32,
    pub(super) half_width: f32,
}

pub(super) fn outline_of(leaves: Foliage) -> &'static [OutlinePoint] {
    const OVAL: [OutlinePoint; 5] = [
        OutlinePoint {
            along: 0.0,
            half_width: 0.02,
        },
        OutlinePoint {
            along: 0.18,
            half_width: 0.3,
        },
        OutlinePoint {
            along: 0.45,
            half_width: 0.42,
        },
        OutlinePoint {
            along: 0.75,
            half_width: 0.3,
        },
        OutlinePoint {
            along: 1.0,
            half_width: 0.0,
        },
    ];
    const LOBED: [OutlinePoint; 8] = [
        OutlinePoint {
            along: 0.0,
            half_width: 0.04,
        },
        OutlinePoint {
            along: 0.15,
            half_width: 0.26,
        },
        OutlinePoint {
            along: 0.28,
            half_width: 0.14,
        },
        OutlinePoint {
            along: 0.44,
            half_width: 0.4,
        },
        OutlinePoint {
            along: 0.58,
            half_width: 0.2,
        },
        OutlinePoint {
            along: 0.74,
            half_width: 0.38,
        },
        OutlinePoint {
            along: 0.88,
            half_width: 0.18,
        },
        OutlinePoint {
            along: 1.0,
            half_width: 0.0,
        },
    ];
    const PALMATE: [OutlinePoint; 7] = [
        OutlinePoint {
            along: 0.0,
            half_width: 0.08,
        },
        OutlinePoint {
            along: 0.12,
            half_width: 0.5,
        },
        OutlinePoint {
            along: 0.3,
            half_width: 0.22,
        },
        OutlinePoint {
            along: 0.48,
            half_width: 0.55,
        },
        OutlinePoint {
            along: 0.66,
            half_width: 0.2,
        },
        OutlinePoint {
            along: 0.82,
            half_width: 0.3,
        },
        OutlinePoint {
            along: 1.0,
            half_width: 0.0,
        },
    ];
    const HEART: [OutlinePoint; 5] = [
        OutlinePoint {
            along: 0.0,
            half_width: 0.18,
        },
        OutlinePoint {
            along: 0.1,
            half_width: 0.47,
        },
        OutlinePoint {
            along: 0.38,
            half_width: 0.5,
        },
        OutlinePoint {
            along: 0.7,
            half_width: 0.32,
        },
        OutlinePoint {
            along: 1.0,
            half_width: 0.0,
        },
    ];
    const NARROW: [OutlinePoint; 4] = [
        OutlinePoint {
            along: 0.0,
            half_width: 0.02,
        },
        OutlinePoint {
            along: 0.2,
            half_width: 0.09,
        },
        OutlinePoint {
            along: 0.6,
            half_width: 0.08,
        },
        OutlinePoint {
            along: 1.0,
            half_width: 0.0,
        },
    ];
    const PINNATE: [OutlinePoint; 10] = [
        OutlinePoint {
            along: 0.0,
            half_width: 0.02,
        },
        OutlinePoint {
            along: 0.12,
            half_width: 0.3,
        },
        OutlinePoint {
            along: 0.2,
            half_width: 0.04,
        },
        OutlinePoint {
            along: 0.32,
            half_width: 0.32,
        },
        OutlinePoint {
            along: 0.4,
            half_width: 0.04,
        },
        OutlinePoint {
            along: 0.52,
            half_width: 0.32,
        },
        OutlinePoint {
            along: 0.6,
            half_width: 0.04,
        },
        OutlinePoint {
            along: 0.74,
            half_width: 0.28,
        },
        OutlinePoint {
            along: 0.82,
            half_width: 0.04,
        },
        OutlinePoint {
            along: 1.0,
            half_width: 0.0,
        },
    ];
    match leaves {
        Foliage::Lobed => &LOBED,
        Foliage::Palmate => &PALMATE,
        Foliage::Heart => &HEART,
        Foliage::Narrow => &NARROW,
        Foliage::Pinnate => &PINNATE,
        _ => &OVAL,
    }
}

pub(super) fn widest_of(leaves: Foliage) -> OutlinePoint {
    let shape = outline_of(leaves);
    let mut best = shape[0];
    for &point in &shape[1..] {
        if point.half_width > best.half_width {
            best = point;
        }
    }
    best
}

pub(super) fn blade_sides(leaves: Foliage) -> Vec<OutlinePoint> {
    let outline = outline_of(leaves);
    let mut sides = outline[1..outline.len() - 1].to_vec();
    if sides.len() > 3 {
        // the widest three, back in their order along the leaf
        sides.sort_by(|a, b| {
            if a.half_width > b.half_width {
                std::cmp::Ordering::Less
            } else if b.half_width > a.half_width {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
        sides.truncate(3);
        sides.sort_by(|a, b| a.along.partial_cmp(&b.along).unwrap_or(std::cmp::Ordering::Equal));
    }
    sides
}
