// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/friction.cpp, physics/brakes.cpp, physics/components/fizsections.cpp
//! The friction of the brake blocks and pads.

use rsz_core::math;
use serde::{Deserialize, Serialize};

/// What the brakes are made of, for the weather: water and ice take more of the friction of some than of others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrakeMaterial {
    #[default]
    CastIron,
    Composite,
    Disc,
}

/// The pair of materials that rub (`bp_*`). `Bg` has one block on a side of a wheel, `Bgu` two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum FrictionPair {
    /// Cast iron P10, the one taken when none is given.
    #[default]
    P10 = 0,
    /// Phosphoric cast iron P10.
    P10Bgu = 1,
    P10Bg = 2,
    /// Composite of a very low friction. This one and those down to `KBg` have no curve of their own in the original
    /// and count as cast iron P10, for the weather too.
    LLBgu = 3,
    LLBg = 4,
    /// Composite of a low friction.
    LBgu = 5,
    LBg = 6,
    /// Composite of a high friction.
    KBgu = 7,
    KBg = 8,
    /// Discs, as those of the 152A.
    Disc1 = 9,
    Disc2 = 10,
    /// Composite Frenoplast FR513.
    Fr513 = 11,
    /// Composite Cosid.
    Cosid = 12,
    /// Cast iron of the PKP; counts as P10 too.
    PkpBg = 13,
    PkpBgu = 14,
    /// Phosphoric cast iron P10y.
    P10yBg = 15,
    P10yBgu = 16,
    /// Composite Frenoplast FR510.
    Fr510 = 17,
}

/// The bit of the numbers of the original which adds the magnetic rail brake to a pair (`bp_MHS`).
pub const MAGNETIC_RAIL_BRAKE: u8 = 128;

impl FrictionPair {
    /// The pair of a number of the original, and whether the magnetic rail brake is with it.
    pub fn from_id(id: u8) -> Option<(Self, bool)> {
        let pair = match id & !MAGNETIC_RAIL_BRAKE {
            0 => Self::P10,
            1 => Self::P10Bgu,
            2 => Self::P10Bg,
            3 => Self::LLBgu,
            4 => Self::LLBg,
            5 => Self::LBgu,
            6 => Self::LBg,
            7 => Self::KBgu,
            8 => Self::KBg,
            9 => Self::Disc1,
            10 => Self::Disc2,
            11 => Self::Fr513,
            12 => Self::Cosid,
            13 => Self::PkpBg,
            14 => Self::PkpBgu,
            15 => Self::P10yBg,
            16 => Self::P10yBgu,
            17 => Self::Fr510,
            _ => return None,
        };
        Some((pair, id & MAGNETIC_RAIL_BRAKE != 0))
    }

    /// The pair `BM=` of a .fiz names, and whether the magnetic rail brake is with it. The original takes any other word
    /// as [`FrictionPair::P10`] without it.
    pub fn from_fiz(name: &str) -> Option<(Self, bool)> {
        Some(match name {
            "P10-Bg" => (Self::P10Bg, false),
            "P10-Bgu" => (Self::P10Bgu, false),
            "FR513" => (Self::Fr513, false),
            "FR510" => (Self::Fr510, false),
            "Cosid" => (Self::Cosid, false),
            "P10yBg" => (Self::P10yBg, false),
            "P10yBgu" => (Self::P10yBgu, false),
            "Disk1" => (Self::Disc1, false),
            "Disk1+Mg" => (Self::Disc1, true),
            "Disk2" => (Self::Disc2, false),
            _ => return None,
        })
    }

    /// The material, for the weather.
    pub fn material(self) -> BrakeMaterial {
        match self {
            Self::Fr513 | Self::Fr510 | Self::Cosid => BrakeMaterial::Composite,
            Self::Disc1 | Self::Disc2 => BrakeMaterial::Disc,
            _ => BrakeMaterial::CastIron,
        }
    }

    /// Whether these are discs, with which the rapid step of a distributor stays on at every speed.
    pub fn is_disc(self) -> bool {
        self.material() == BrakeMaterial::Disc
    }

    /// The coefficient of the dry friction with the force `n` on a block, kN, at the speed `v`, km/h.
    /// The curve of `Disc1` falls below zero over some 27 kN; the original doesn't stop it.
    pub fn coefficient(self, n: f64, v: f64) -> f64 {
        match self {
            Self::P10Bg => {
                let slowdown = math::exp(-v * 1.0 / 25.7);
                math::exp(-0.022 * n) * (0.19 - 0.095 * slowdown) + 0.384 * slowdown - 0.028
            }
            Self::P10Bgu => {
                let slowdown = math::exp(-v * 1.0 / 25.7);
                math::exp(-0.017 * n) * (0.18 - 0.09 * slowdown) + 0.381 * slowdown - 0.022
            }
            Self::P10yBg => {
                let a = 2.135 * math::exp(-0.03726 * n) - 0.5;
                p10y(0.353 - a * 0.029, 25.7 + 20.0 * a, v)
            }
            Self::P10yBgu => {
                let a = 1.68 * math::exp(-0.02735 * n) - 0.5;
                p10y(0.353 - a * 0.044, 25.7 + 21.0 * a, v)
            }
            Self::Fr513 => 0.3 - v * 0.00081,
            Self::Fr510 => 0.15,
            Self::Cosid | Self::Disc2 => 0.27,
            Self::Disc1 => 0.2375 + 0.000885 * n - 0.000345 * n * n,
            _ => {
                0.60 * ((1.6 * n + 100.0) * 1.0 / (8.0 * n + 100.0)) * ((v + 100.0) * 1.0 / (5.0 * v + 100.0))
            }
        }
    }
}

fn p10y(c: f64, v0: f64, v: f64) -> f64 {
    let u0 = 0.41 - c;
    u0 + c * math::exp(-v * 1.0 / v0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Printed by the C++: each pair at 0 kN and 0 km/h, 12.5 kN and 37 km/h, 45 kN and 120 km/h.
    #[test]
    #[allow(clippy::excessive_precision)]
    fn the_curves_of_the_original() {
        use FrictionPair::*;
        let cases = [
            (
                P10,
                [0.59999999999999998, 0.17305263157894735, 0.070509316770186334],
            ),
            (
                P10Bgu,
                [0.44899999999999995, 0.1965917345141889, 0.064940781715409429],
            ),
            (
                P10Bg,
                [0.45099999999999996, 0.19022541167783394, 0.045870100694785726],
            ),
            (
                Fr513,
                [0.29999999999999999, 0.27002999999999999, 0.20279999999999998],
            ),
            (
                Cosid,
                [0.27000000000000002, 0.27000000000000002, 0.27000000000000002],
            ),
            (
                P10yBg,
                [0.40999999999999998, 0.21896788562681593, 0.056321134688744293],
            ),
            (
                P10yBgu,
                [0.40999999999999998, 0.21616929327668452, 0.05978814388999882],
            ),
            (Disc1, [0.23749999999999999, 0.19465625, -0.42129999999999995]),
            (
                Disc2,
                [0.27000000000000002, 0.27000000000000002, 0.27000000000000002],
            ),
            (
                Fr510,
                [0.14999999999999999, 0.14999999999999999, 0.14999999999999999],
            ),
            (
                LLBgu,
                [0.59999999999999998, 0.17305263157894735, 0.070509316770186334],
            ),
            (
                PkpBgu,
                [0.59999999999999998, 0.17305263157894735, 0.070509316770186334],
            ),
        ];
        for (pair, expected) in cases {
            for ((n, v), original) in [(0.0, 0.0), (12.5, 37.0), (45.0, 120.0)]
                .into_iter()
                .zip(expected)
            {
                let ours = pair.coefficient(n, v);
                // the exponential of the library may differ in the last bit
                assert!(
                    (ours - original).abs() <= 1e-15,
                    "{pair:?} {n} {v}: {ours} for {original}"
                );
            }
        }
    }

    #[test]
    fn numbers_and_names() {
        assert_eq!(FrictionPair::from_id(137), Some((FrictionPair::Disc1, true)));
        assert_eq!(FrictionPair::from_id(18), None);
        for id in 0..=17 {
            assert_eq!(
                FrictionPair::from_id(id).map(|(pair, magnetic)| (pair as u8, magnetic)),
                Some((id, false))
            );
        }
        assert_eq!(
            FrictionPair::from_fiz("Disk1+Mg"),
            Some((FrictionPair::Disc1, true))
        );
        assert_eq!(FrictionPair::from_fiz("P10"), None);
    }

    #[test]
    fn materials() {
        assert_eq!(FrictionPair::Fr510.material(), BrakeMaterial::Composite);
        assert_eq!(FrictionPair::KBg.material(), BrakeMaterial::CastIron); // as in the original
        assert!(FrictionPair::Disc2.is_disc() && !FrictionPair::Cosid.is_disc());
    }
}
