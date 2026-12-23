// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp, environment/weather.h
//! The genera of the clouds and the layers of them in the sky.

use serde::{Deserialize, Serialize};

use crate::num::{clamp, max, min};

/// A cloud genus as aviation reports name them (WMO), each drawn in its own way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Genus {
    /// Cu: the heaps of fair weather.
    #[default]
    Cumulus,
    /// TCu: a cumulus grown into a tower.
    ToweringCumulus,
    /// Cb: the storm cloud.
    Cumulonimbus,
    /// Sc: a low sheet of lumps.
    Stratocumulus,
    /// St: a low even sheet.
    Stratus,
    /// Ns: the thick sheet of a lasting rain or snow.
    Nimbostratus,
    /// Ac: small lumps at a middle height.
    Altocumulus,
    /// As: an even sheet at a middle height.
    Altostratus,
    /// Ci: streaks of ice, high up.
    Cirrus,
    /// Cs: a thin high veil.
    Cirrostratus,
    /// Cc: the finest lumps, high up.
    Cirrocumulus,
}

/// What a genus typically looks like, and how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GenusLook {
    /// The full name, as in the weather section of a scenery.
    pub name: &'static str,
    /// As in reports (Cu, TCu, Cb).
    pub abbreviation: &'static str,
    /// The typical height of the base above the ground \[m\].
    pub base: f32,
    /// The typical depth of the layer \[m\].
    pub thickness: f32,
    /// The light taken out inside the cloud at density 1 \[1/m\]: it makes the visibility there a few tens of metres
    /// (cumulus) to a few hundred (altostratus). For a flat layer the optical depth of the sheet.
    pub extinction: f32,
    /// The horizontal size of the single clouds, or of the lumps of a sheet \[m\].
    pub cell: f32,
    /// The horizontal size of the areas the coverage is spread over \[m\].
    pub spread: f32,
    /// The part of the depth over which the density rises from the base: small for the flat base of a cumulus.
    pub bottom: f32,
    /// The part of the depth from which the density falls towards the top.
    pub top: f32,
    /// How much the top of single clouds varies (towers of different heights), 0..1.
    pub top_variation: f32,
    /// How far the top spreads out (the anvil of a cumulonimbus), 0..1.
    pub anvil: f32,
    /// How much the small noise eats into the edges, 0..1.
    pub erosion: f32,
    /// How much the noise is drawn out along the wind (the streaks of a cirrus); 1 is not at all.
    pub stretch: f32,
    /// The share of the light of the sky a full layer holds back, for the overcast the rest of the simulation goes by.
    pub opacity: f32,
    /// Drawn as a thin sheet (the high clouds), not marched through.
    pub flat: bool,
}

const fn look(name: &'static str, abbreviation: &'static str, n: [f32; 12], flat: bool) -> GenusLook {
    GenusLook {
        name,
        abbreviation,
        base: n[0],
        thickness: n[1],
        extinction: n[2],
        cell: n[3],
        spread: n[4],
        bottom: n[5],
        top: n[6],
        top_variation: n[7],
        anvil: n[8],
        erosion: n[9],
        stretch: n[10],
        opacity: n[11],
        flat,
    }
}

#[rustfmt::skip]
const LOOKS: [GenusLook; 11] = [
    // base, thickness, extinction, cell, spread, bottom, top, top variation, anvil, erosion, stretch, opacity
    look("cumulus", "Cu", [1100.0, 1200.0, 0.040, 1400.0, 5000.0, 0.06, 0.45, 0.65, 0.0, 0.35, 1.0, 0.80], false),
    look("towering_cumulus", "TCu", [900.0, 4000.0, 0.050, 2500.0, 9000.0, 0.05, 0.35, 0.60, 0.0, 0.30, 1.0, 0.90], false),
    look("cumulonimbus", "Cb", [800.0, 9000.0, 0.060, 6000.0, 25000.0, 0.04, 0.15, 0.30, 1.0, 0.20, 1.0, 1.00], false),
    look("stratocumulus", "Sc", [900.0, 600.0, 0.030, 900.0, 3500.0, 0.15, 0.50, 0.30, 0.0, 0.30, 1.0, 0.85], false),
    look("stratus", "St", [300.0, 450.0, 0.020, 3000.0, 9000.0, 0.25, 0.30, 0.10, 0.0, 0.10, 1.5, 1.00], false),
    look("nimbostratus", "Ns", [500.0, 3000.0, 0.030, 4000.0, 15000.0, 0.10, 0.30, 0.15, 0.0, 0.10, 1.0, 1.00], false),
    look("altocumulus", "Ac", [3500.0, 400.0, 0.020, 450.0, 3000.0, 0.20, 0.50, 0.30, 0.0, 0.45, 1.0, 0.50], false),
    look("altostratus", "As", [4000.0, 1500.0, 0.006, 5000.0, 15000.0, 0.20, 0.40, 0.10, 0.0, 0.10, 1.5, 0.60], false),
    look("cirrus", "Ci", [8000.0, 800.0, 0.50, 3000.0, 12000.0, 0.0, 0.0, 0.0, 0.0, 0.50, 5.0, 0.15], true),
    look("cirrostratus", "Cs", [8500.0, 700.0, 0.30, 8000.0, 20000.0, 0.0, 0.0, 0.0, 0.0, 0.20, 2.0, 0.25], true),
    look("cirrocumulus", "Cc", [7500.0, 300.0, 0.25, 300.0, 3000.0, 0.0, 0.0, 0.0, 0.0, 0.60, 1.0, 0.20], true),
];

impl Genus {
    /// All of them, from the heaps to the veils.
    pub const ALL: [Genus; 11] = [
        Genus::Cumulus,
        Genus::ToweringCumulus,
        Genus::Cumulonimbus,
        Genus::Stratocumulus,
        Genus::Stratus,
        Genus::Nimbostratus,
        Genus::Altocumulus,
        Genus::Altostratus,
        Genus::Cirrus,
        Genus::Cirrostratus,
        Genus::Cirrocumulus,
    ];

    /// What it looks like.
    pub fn look(self) -> &'static GenusLook {
        &LOOKS[self as usize]
    }

    /// The genus of a full name or an abbreviation, in any case.
    pub fn from_name(name: &str) -> Option<Genus> {
        if name.eq_ignore_ascii_case("toweringcumulus") {
            return Some(Genus::ToweringCumulus);
        }
        Genus::ALL.into_iter().find(|genus| {
            let look = genus.look();
            name.eq_ignore_ascii_case(look.name) || name.eq_ignore_ascii_case(look.abbreviation)
        })
    }
}

/// One layer of clouds. Heights are above the ground reference of the weather.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CloudLayer {
    /// What it is made of.
    pub genus: Genus,
    /// The share of the sky it covers, 0..1 (eighths over 8).
    pub coverage: f32,
    /// The height of its base \[m\].
    pub base: f32,
    /// The height of its top \[m\].
    pub top: f32,
    /// A multiplier of the typical density of the genus.
    pub density: f32,
}

impl CloudLayer {
    /// A layer of the typical depth and density of its genus.
    pub fn typical(genus: Genus, coverage: f32, base: f32) -> Self {
        Self {
            genus,
            coverage,
            base,
            top: base + genus.look().thickness,
            density: 1.0,
        }
    }
}

/// The clouds of the old single number of the weather (`atmo`, the overcast slider, scripts): up to 1 the sky clouds over,
/// past it rain or snow falls.
pub fn clouds_from_overcast(overcast: f32) -> Vec<CloudLayer> {
    let overcast = clamp(overcast, 0.0, 2.0);
    let sky = min(overcast, 1.0);
    let mut clouds = Vec::new();
    let mut add = |genus, coverage, base, top, density| {
        clouds.push(CloudLayer {
            genus,
            coverage,
            base,
            top,
            density,
        });
    };
    // the high veil is there on most days, hidden once the low clouds close up
    if sky < 0.95 {
        add(Genus::Cirrus, 0.15 + 0.3 * sky, 8200.0, 9000.0, 1.0);
    }
    if sky <= 0.5 {
        // fair weather cumulus, growing taller with the cover
        add(
            Genus::Cumulus,
            max(0.05, sky * 0.9),
            1200.0,
            2000.0 + 1600.0 * sky,
            1.0,
        );
    } else if sky < 0.9 {
        add(
            Genus::Stratocumulus,
            0.45 + (sky - 0.5) * 1.2,
            1000.0,
            1700.0,
            1.0,
        );
        add(Genus::Altocumulus, 0.3, 3600.0, 4000.0, 1.0);
    } else if overcast <= 1.0 {
        add(Genus::Stratocumulus, 0.95 + (sky - 0.9) * 0.5, 700.0, 1500.0, 1.0);
        add(Genus::Altostratus, 0.6, 3500.0, 5000.0, 1.0);
    } else {
        // rain or snow: a thick, low sheet, lower and denser the heavier it falls, with storms in the heaviest
        let precipitation = overcast - 1.0;
        add(
            Genus::Nimbostratus,
            1.0,
            600.0 - 300.0 * precipitation,
            3500.0,
            1.0 + 0.5 * precipitation,
        );
        if precipitation > 0.6 {
            add(
                Genus::Cumulonimbus,
                0.3 * (precipitation - 0.6) / 0.4,
                600.0,
                9000.0,
                1.0,
            );
        }
    }
    clouds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::testing::approx;

    #[test]
    fn a_genus_goes_by_its_name_and_its_abbreviation() {
        for genus in Genus::ALL {
            assert_eq!(Genus::from_name(genus.look().name), Some(genus));
            assert_eq!(
                Genus::from_name(&genus.look().abbreviation.to_uppercase()),
                Some(genus)
            );
        }
        assert_eq!(Genus::from_name("ToweringCumulus"), Some(Genus::ToweringCumulus));
        assert_eq!(Genus::from_name("fluff"), None);
    }

    #[test]
    fn the_sky_closes_up_with_the_overcast() {
        let genera = |overcast| {
            clouds_from_overcast(overcast)
                .iter()
                .map(|l| l.genus)
                .collect::<Vec<_>>()
        };
        assert_eq!(genera(0.0), [Genus::Cirrus, Genus::Cumulus]);
        assert_eq!(
            genera(0.7),
            [Genus::Cirrus, Genus::Stratocumulus, Genus::Altocumulus]
        );
        assert_eq!(genera(1.0), [Genus::Stratocumulus, Genus::Altostratus]);
        assert_eq!(genera(1.4), [Genus::Nimbostratus]);
        let storm = clouds_from_overcast(7.0);
        assert_eq!(storm.len(), 2);
        approx(storm[0].base, 300.0);
        approx(storm[1].coverage, 0.3);
    }
}
