// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/grasskind.h, rendering/common/fargrass.cpp,
// rendering/common/grassfield.cpp, scene/heightmapterrain.cpp
//! Kinds of grass and crops, how they go through the year, and how far they are drawn.

use bytemuck::{Pod, Zeroable};
use glam::{Vec3, Vec4};

use crate::ids::MaterialId;

/// The shape of a plant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Plant {
    /// A blade which narrows to its tip.
    #[default]
    Blade = 0,
    /// A stalk with an ear on top, as wheat.
    Cereal = 1,
    /// An ear with awns, as barley and rye.
    Awned = 2,
    /// A stalk with loose spikelets around its top, as oats.
    Panicle = 3,
    /// A stalk with flowers or pods on top.
    Rape = 4,
    /// A stalk cut flat.
    Stubble = 5,
    /// A stalk lying on the ground.
    Straw = 6,
}

/// A kind of grass or of a crop. Colours are as seen (sRGB), 0 to 1; sizes in metres. The fields are those of
/// `rsz_scenery::heightmap::GrassKind`, but for the last one.
#[derive(Clone, Debug, PartialEq)]
pub struct GrassKind {
    /// The colour at the root.
    pub base: Vec3,
    /// The colour at the tip.
    pub tip: Vec3,
    /// The colour of the tips in autumn and winter.
    pub dry: Vec3,
    /// The height of a usual plant.
    pub height: f32,
    /// How much the heights differ, either way, as a part of the height.
    pub variation: f32,
    /// The width at the root.
    pub width: f32,
    /// Plants on a square metre where it is as dense as it gets. Of grasses more are drawn, by the settings.
    pub density: f32,
    /// How far the tips lean over, as a part of the height.
    pub bend: f32,
    /// How much it follows the seasons: 0 not at all, 1 fully.
    pub seasonal: f32,
    /// The shape of the plant.
    pub plant: Plant,
    /// The colour of the ear, of the flowers or of the cut end.
    pub head: Vec3,
    /// The length of the ear.
    pub head_length: f32,
    /// The width of the ear.
    pub head_width: f32,
    /// How the ear bows: 0 upright, 1 hanging down.
    pub head_droop: f32,
    /// The length of the awns.
    pub awns: f32,
    /// How much of the sun comes through the leaves, 0 to 1.
    pub translucency: f32,
    /// How the leaves shine when the light falls along them, 0 to 1.
    pub sheen: f32,
    /// How far it is drawn, metres. `None`: as far as grass is.
    pub reach: Option<f32>,
    /// The ground it grows on. Its texture gives the colour then, in place of `base` and `tip`, so that no edge is seen where the
    /// blades end: for the ground of old sceneries, whose textures show the grass already.
    pub ground: Option<MaterialId>,
}

impl Default for GrassKind {
    /// A meadow.
    fn default() -> Self {
        Self {
            base: Vec3::new(0.22, 0.33, 0.09),
            tip: Vec3::new(0.58, 0.68, 0.27),
            dry: Vec3::new(0.74, 0.66, 0.40),
            height: 0.25,
            variation: 0.45,
            width: 0.02,
            density: 90.0,
            bend: 0.3,
            seasonal: 1.0,
            plant: Plant::Blade,
            head: Vec3::ZERO,
            head_length: 0.0,
            head_width: 0.0,
            head_droop: 0.0,
            awns: 0.0,
            translucency: 0.0,
            sheen: 0.0,
            reach: None,
            ground: None,
        }
    }
}

/// The share of the tops of the blades in the colour of a field seen from afar.
const FAR_TOPS: f32 = 0.7;
/// The share of the heads in that of a field of a crop.
const FAR_HEADS: f32 = 0.35;

impl GrassKind {
    /// A plant, or a kind with a reach of its own.
    pub fn is_crop(&self) -> bool {
        self.plant != Plant::Blade || self.reach.is_some_and(|reach| reach > 0.0)
    }

    /// Whether it is drawn. `crops` is the share of their reach the settings give to crops.
    pub(crate) fn is_drawn(&self, crops: f32) -> bool {
        crops > 0.0 || !self.is_crop()
    }

    /// Plants on a square metre as they are drawn: `more` times as many blades of grass, and as many plants of a crop as it has.
    pub(crate) fn drawn_density(&self, more: f32) -> f32 {
        sane(self.density, 60.0).clamp(0.0, 4000.0) * if self.is_crop() { more.min(1.0) } else { more }
    }

    /// Square metres of leaves on a square metre of a field drawn from a distance.
    pub(crate) fn leaves(&self, more: f32, reach: &Reach, distance: f32) -> f32 {
        let size = |value: f32, most: f32| sane(value, 0.0).clamp(0.0, most);
        let thinned = reach.thinned(distance);
        let wider = thinned.powf(-reach.widens);
        // a blade narrows to its tip
        let taper = if self.plant == Plant::Blade { 0.6 } else { 0.85 };
        let stalk = size(self.width, 0.5) * size(self.height, 5.0) * taper;
        let head = size(self.head_length, 1.0) * size(self.head_width, 0.5);
        self.drawn_density(more) * thinned * wider * (stalk + head)
    }

    /// The highest a plant can get.
    pub(crate) fn tallest(&self) -> f32 {
        (sane(self.height, 0.3).max(0.0) + sane(self.awns, 0.0).max(0.0)) * 1.5
    }

    /// The colour of a field of it seen from afar: the tops of the blades over their roots, dried out and greened up as they are on the
    /// average, with the heads of a crop. Linear.
    pub fn far_colour(&self, season: Season) -> Vec3 {
        let seasonal = share(self.seasonal);
        let dry = (season.dry * seasonal).clamp(0.0, 1.0);
        let dried = linear(self.dry);
        let bottom = linear(self.base).lerp(dried * 0.45, dry);
        let fresh = Vec3::ONE.lerp(FRESH, season.fresh * seasonal * (1.0 - dry));
        let top = linear(self.tip).lerp(dried, dry) * fresh;
        let field = bottom.lerp(top, FAR_TOPS);
        if self.plant == Plant::Blade {
            field
        } else {
            field.lerp(linear(self.head), FAR_HEADS)
        }
    }
}

/// What the green of spring is multiplied by. The shader has the same.
const FRESH: Vec3 = Vec3::new(1.08, 1.22, 0.85);

fn sane(value: f32, otherwise: f32) -> f32 {
    if value.is_finite() { value } else { otherwise }
}

fn share(value: f32) -> f32 {
    sane(value, 0.0).clamp(0.0, 1.0)
}

/// From a colour as seen to linear light.
fn linear(colour: Vec3) -> Vec3 {
    let colour = if colour.is_finite() { colour } else { Vec3::ZERO };
    colour.clamp(Vec3::ZERO, Vec3::ONE).powf(2.2)
}

/// How the grass is at a time of the year.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Season {
    /// How dry it is, 0 to 1.
    pub dry: f32,
    /// How much of the green of spring it has, 0 to 1.
    pub fresh: f32,
    /// How grown it is, as a part of its height.
    pub grown: f32,
}

impl Season {
    /// On a day of the year, from 1: dormant and dry in winter, greening up and growing through spring, fresh in May, drying out from
    /// August on, lying lower towards winter.
    pub fn of(day: f32) -> Self {
        const YEAR: [(f32, [f32; 3]); 11] = [
            (1.0, [0.80, 0.0, 0.55]),
            (65.0, [0.80, 0.0, 0.55]),
            (100.0, [0.45, 0.3, 0.70]),
            (135.0, [0.05, 1.0, 0.90]),
            (170.0, [0.0, 0.4, 1.0]),
            (200.0, [0.10, 0.0, 1.0]),
            (240.0, [0.35, 0.0, 1.0]),
            (280.0, [0.50, 0.0, 0.95]),
            (320.0, [0.65, 0.0, 0.80]),
            (341.0, [0.80, 0.0, 0.60]),
            (367.0, [0.80, 0.0, 0.55]),
        ];
        let day = sane(day, 170.0).clamp(1.0, 366.0);
        let mut found = YEAR[YEAR.len() - 1].1;
        for pair in YEAR.windows(2) {
            if day <= pair[1].0 {
                let t = (day - pair[0].0) / (pair[1].0 - pair[0].0);
                let t = t * t * (3.0 - 2.0 * t);
                found = [0, 1, 2].map(|part| pair[0].1[part] + (pair[1].1[part] - pair[0].1[part]) * t);
                break;
            }
        }
        let [dry, fresh, grown] = found;
        Self { dry, fresh, grown }
    }
}

/// The distances a kind is drawn by, metres.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Reach {
    /// From here on there are fewer plants.
    pub thins: f32,
    /// From here on they end.
    pub fades: f32,
    /// Here there are none.
    pub ends: f32,
    /// How much wider the plants get as there are fewer of them: the power of their share.
    pub widens: f32,
}

impl Reach {
    /// That of grass, which is whole up to `distance` and ends at `reach`.
    pub fn of_grass(distance: f32, reach: f32) -> Self {
        let fades = distance.max(5.0);
        Self {
            thins: (fades * 0.2).max(3.0),
            fades,
            ends: reach.max(fades + 1.0),
            widens: 0.5,
        }
    }

    /// That of a kind: a crop with a reach of its own thins out later and keeps its field covered.
    pub fn of(kind: &GrassKind, grass: Self, crops: f32) -> Self {
        let reach = sane(kind.reach.unwrap_or(0.0), 0.0) * crops.max(0.0);
        if reach <= 0.0 {
            return grass;
        }
        let ends = reach.clamp(10.0, 2000.0);
        Self {
            thins: (ends * 0.27).max(3.0),
            fades: ends - (ends * 0.1).max(15.0).min(ends * 0.5),
            ends,
            widens: 0.9,
        }
    }

    /// The share of the plants drawn at a distance for speed: each stands for more of them.
    fn thinned(&self, distance: f32) -> f32 {
        if distance <= self.thins {
            1.0
        } else {
            (self.thins / distance).powf(1.5)
        }
    }

    /// With so many times as many plants, about: they begin to thin out nearer.
    pub fn fewer(self, share: f32) -> Self {
        Self {
            thins: (self.thins * share.clamp(0.0, 1.0).powf(2.0 / 3.0)).max(1.0),
            ..self
        }
    }

    /// The share of the plants drawn at a distance. The shader has the same.
    pub fn share(&self, distance: f32) -> f32 {
        let thinned = self.thinned(distance);
        let t = ((distance - self.fades) / (self.ends - self.fades).max(1e-3)).clamp(0.0, 1.0);
        thinned * (1.0 - t * t * (3.0 - 2.0 * t))
    }
}

/// A kind as the shaders take it: `Kind` in shaders/nature/plants.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct KindData {
    /// Linear; the last: the colour comes from the ground.
    base: Vec4,
    tip: Vec4,
    /// Height, variation, width, bend.
    shape: Vec4,
    /// The last: how much it follows the seasons.
    dry: Vec4,
    /// The last: the plant.
    head: Vec4,
    /// Length, width, droop, awns.
    head_shape: Vec4,
    /// Translucency, sheen.
    light: Vec4,
    reach: Vec4,
}

impl KindData {
    pub fn new(kind: &GrassKind, reach: Reach) -> Self {
        let size = |value: f32, most: f32| sane(value, 0.0).clamp(0.0, most);
        let from_ground = if kind.ground.is_some() { 1.0 } else { 0.0 };
        // blades with nothing said about their light are leaves all the same
        let (through, sheen) = if kind.plant == Plant::Blade && kind.translucency == 0.0 {
            (1.0, 0.3)
        } else {
            (share(kind.translucency), share(kind.sheen))
        };
        Self {
            base: linear(kind.base).extend(from_ground),
            tip: linear(kind.tip).extend(0.0),
            shape: Vec4::new(
                size(kind.height, 5.0),
                share(kind.variation),
                size(kind.width, 0.5),
                size(kind.bend, 1.0),
            ),
            dry: linear(kind.dry).extend(share(kind.seasonal)),
            head: linear(kind.head).extend(kind.plant as u32 as f32),
            head_shape: Vec4::new(
                size(kind.head_length, 1.0),
                size(kind.head_width, 0.5),
                share(kind.head_droop),
                size(kind.awns, 1.0),
            ),
            light: Vec4::new(through, sheen, 0.0, 0.0),
            reach: Vec4::new(reach.thins, reach.fades, reach.ends, reach.widens),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meadow() -> GrassKind {
        GrassKind {
            base: Vec3::new(0.05, 0.12, 0.03).powf(1.0 / 2.2),
            tip: Vec3::new(0.20, 0.40, 0.08).powf(1.0 / 2.2),
            dry: Vec3::new(0.45, 0.38, 0.20).powf(1.0 / 2.2),
            density: 60.0,
            ..GrassKind::default()
        }
    }

    // the cases of tests/unit/test_far_grass.cpp
    #[test]
    fn a_meadow_is_green_in_summer_and_dry_in_winter() {
        let kind = meadow();
        let (summer, winter) = (
            kind.far_colour(Season::of(180.0)),
            kind.far_colour(Season::of(20.0)),
        );
        assert!(summer.y > summer.x);
        assert!(winter.x > winter.y * 0.9);
        assert!(
            summer.y > (0.12 + 0.40) / 2.0,
            "nearer the tips than the roots: {summer}"
        );
        assert!(summer.y < 0.40 * 1.3);
        let evergreen = GrassKind {
            seasonal: 0.0,
            ..kind
        };
        let days = [20.0, 200.0].map(|day| evergreen.far_colour(Season::of(day)).y);
        assert!((days[0] - days[1]).abs() < 1e-6);
    }

    #[test]
    fn crops_have_a_reach_of_their_own() {
        let grass = Reach::of_grass(60.0, 70.0);
        assert_eq!((grass.thins, grass.fades, grass.ends), (12.0, 60.0, 70.0));
        let crop = GrassKind {
            plant: Plant::Cereal,
            reach: Some(200.0),
            ..meadow()
        };
        let reach = Reach::of(&crop, grass, 1.0);
        assert!((reach.thins - 54.0).abs() < 1e-4);
        assert_eq!((reach.fades, reach.ends), (180.0, 200.0));
        assert_eq!(Reach::of(&meadow(), grass, 1.0), grass);
        assert!(crop.is_drawn(1.0) && !crop.is_drawn(0.0) && meadow().is_drawn(0.0));
        let leaves = |kind: &GrassKind, more| kind.leaves(more, &grass, 0.0);
        assert!((leaves(&meadow(), 1.0) - 60.0 * 0.02 * 0.25 * 0.6).abs() < 1e-6);
        assert!((leaves(&meadow(), 3.0) / leaves(&meadow(), 1.0) - 3.0).abs() < 1e-5);
        assert_eq!(leaves(&crop, 3.0), leaves(&crop, 1.0), "of a crop there are never more");
        assert!((leaves(&crop, 0.5) / leaves(&crop, 1.0) - 0.5).abs() < 1e-6);
        // fewer blades which are wider: at four times the distance a half is left
        let ratio = meadow().leaves(1.0, &grass, 48.0) / leaves(&meadow(), 1.0);
        assert!((ratio - 0.125_f32.sqrt()).abs() < 1e-5, "{ratio}");
        assert!((grass.fewer(0.125).thins - 3.0).abs() < 1e-5);
    }

    #[test]
    fn there_are_fewer_and_fewer_plants_up_to_the_end() {
        let reach = Reach::of_grass(60.0, 75.0);
        let shares: Vec<f32> = (0..80).map(|metres| reach.share(metres as f32)).collect();
        assert_eq!((shares[0], shares[12], shares[75]), (1.0, 1.0, 0.0));
        assert!(shares.windows(2).all(|pair| pair[1] <= pair[0]));
        assert!((shares[48] - 0.125).abs() < 1e-6);
    }

    #[test]
    fn the_year_goes_round_without_jumps() {
        let mut last = Season::of(366.0);
        for day in 1..=366 {
            let now = Season::of(day as f32);
            assert!((now.dry - last.dry).abs() < 0.03 && (now.grown - last.grown).abs() < 0.03, "{day}");
            last = now;
        }
        assert_eq!(Season::of(f32::NAN), Season::of(170.0));
    }

    #[test]
    fn nonsense_in_a_kind_does_no_harm() {
        let broken = GrassKind {
            tip: Vec3::NAN,
            height: f32::INFINITY,
            density: f32::NAN,
            reach: Some(f32::NAN),
            width: -1.0,
            ..GrassKind::default()
        };
        let data = KindData::new(&broken, Reach::of(&broken, Reach::of_grass(60.0, 70.0), 1.0));
        assert!(bytemuck::cast_slice::<_, f32>(&[data]).iter().all(|value| value.is_finite()));
        assert!(broken.tallest().is_finite());
    }
}
