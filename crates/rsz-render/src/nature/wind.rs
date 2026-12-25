// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/windgust.h, world/trees/treeexport.cpp,
// shaders/vk14/tree_sway.glsl
//! The wind in the grass and the trees, and how trees sway.

use glam::{DVec2, Vec2, Vec3, Vec4};

use crate::material::{Features, MaterialDesc};

/// The gusts repeat after so many metres.
const PERIOD: f64 = 256.0;
/// The most a crown is bent against a wind of 10 m/s.
const MOST_BEND: f32 = 1.6;
/// The most leaves flutter against a wind of 8 m/s.
const MOST_FLUTTER: f32 = 1.5;
/// The time of the grass begins anew after so many seconds.
const HOUR: f64 = 3600.0;

/// How a tree sways in the wind.
///
/// The original made its own trees and kept in each corner how far it goes. The trees of old sceneries have nothing of the kind, so
/// here it goes by the height of the corner over the root of the model, which works for all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sway {
    /// Height of the tree, metres.
    pub height: f32,
    /// How stiff its kind is: 1 for a birch, 2 for an oak.
    pub stiffness: f32,
    /// How far its leaves and twigs flutter, metres: 0.05 for leaves, 0 for a trunk, which has to go with them all the same.
    pub flutter: f32,
}

impl Default for Sway {
    fn default() -> Self {
        Self {
            height: 12.0,
            stiffness: 1.0,
            flutter: 0.05,
        }
    }
}

impl MaterialDesc {
    /// The same material on a tree which sways. Everything on the tree needs it, the trunk without flutter; the root of the
    /// tree has to be in the origin of its model, and what doesn't move in it joined
    /// ([`PrepareOptions::join`](crate::mesh::PrepareOptions::join)).
    #[must_use]
    pub fn swaying(mut self, sway: &Sway) -> Self {
        let sane = |value: f32, low: f32, high: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                low
            }
        };
        let height = sane(sway.height, 1.0, 60.0);
        let stiff = sane(sway.stiffness, 0.2, 10.0);
        self.features = self.features | Features::SWAYS;
        // 1.2 % of its height at the top in a wind of 10 m/s, growing with the square of the height
        self.effects = Vec3::new(
            0.012 / (height * stiff),
            sane(sway.flutter, 0.0, 0.5) / stiff,
            height,
        );
        self
    }
}

/// Whether a model of a scenery is a tree, by its name: `tree`, `drzewa/dab01`, `forest/...`. Nothing in the files of old sceneries
/// says it otherwise.
pub fn is_tree(name: &str) -> bool {
    const WORDS: [&str; 20] = [
        "tree", "trees", "drzew", "forest", "treegenx", "brzoz", "sosn", "swierk", "dab", "deby", "topol",
        "wierzb", "lipa", "klon", "bush", "krzak", "krzew", "jodl", "buk", "olch",
    ];
    let name = name.to_lowercase();
    name.split(|c: char| !c.is_alphabetic()).any(|word| {
        WORDS.iter().any(|stem| {
            if stem.len() < 5 {
                word == *stem
            } else {
                word.starts_with(stem)
            }
        })
    })
}

/// The wind as it is now and was in the last frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Wind {
    now: Moment,
    last: Moment,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Moment {
    /// Metres per second along x and z.
    wind: Vec2,
    /// How far it has carried the gusts.
    carried: DVec2,
    seconds: f64,
}

impl Moment {
    /// Its direction and speed; a direction there is always.
    fn split(&self) -> (Vec2, f32) {
        let speed = self.wind.length();
        if speed < 0.05 {
            (Vec2::X, 0.0)
        } else {
            (self.wind / speed, speed)
        }
    }

    /// For trees: the direction, the strength of the lean and that of the flutter.
    fn of_trees(&self) -> Vec4 {
        let (direction, speed) = self.split();
        let lean = (speed * speed / 100.0).min(MOST_BEND);
        Vec4::new(direction.x, direction.y, lean, (speed / 8.0).min(MOST_FLUTTER))
    }

    /// Of the swing of the crowns, of its hurrying, of the flutter of the leaves and the swing of the branches.
    fn turns(&self) -> Vec4 {
        let turn = |pace: f64| (self.seconds * pace).rem_euclid(std::f64::consts::TAU) as f32;
        Vec4::new(turn(1.4), turn(0.23), turn(7.0), turn(3.1))
    }
}

impl Wind {
    /// Goes on by a step. `carried`: how far the gusts got, if the application knows. `cut`: nothing moved since the last frame, for there
    /// is none.
    pub fn step(&mut self, wind: Vec2, carried: Option<Vec2>, elapsed: f32, cut: bool) {
        let wind = if wind.is_finite() {
            wind.clamp_length_max(40.0)
        } else {
            Vec2::ZERO
        };
        self.last = self.now;
        let carried = match carried.filter(|carried| carried.is_finite()) {
            Some(carried) => carried.as_dvec2(),
            None => self.now.carried + wind.as_dvec2() * f64::from(elapsed),
        };
        self.now = Moment {
            wind,
            carried: carried.rem_euclid(DVec2::splat(PERIOD)),
            seconds: self.now.seconds + f64::from(elapsed),
        };
        if cut {
            self.last = self.now;
        }
    }

    /// For grass: the direction and the strength, 0 to 1.
    pub fn of_grass(&self) -> Vec3 {
        let (direction, speed) = self.now.split();
        direction.extend((speed / 15.0).min(1.0))
    }

    /// How far the gusts are carried, now and in the last frame.
    pub fn carried(&self) -> Vec4 {
        let (now, last) = (self.now.carried.as_vec2(), self.last.carried.as_vec2());
        Vec4::new(now.x, now.y, last.x, last.y)
    }

    pub fn seconds(&self) -> f32 {
        self.now.seconds.rem_euclid(HOUR) as f32
    }

    pub fn last_seconds(&self) -> f32 {
        // at the end of the hour both begin anew at a time, so that nothing jumps in between
        let step = (self.now.seconds - self.last.seconds) as f32;
        self.seconds() - step
    }

    /// The wind for the trees and the turns of their swing: now, then of the last frame.
    pub fn of_trees(&self) -> [(Vec4, Vec4); 2] {
        [self.now, self.last].map(|moment| (moment.of_trees(), moment.turns()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gusts_go_with_the_wind() {
        let mut wind = Wind::default();
        for _ in 0..100 {
            wind.step(Vec2::new(5.0, -3.0), None, 0.1, false);
        }
        let carried = wind.carried();
        assert!(
            (carried.x - 50.0).abs() < 1e-3 && (carried.y - (256.0 - 30.0)).abs() < 1e-3,
            "{carried}"
        );
        assert!((carried.z - 49.5).abs() < 1e-3);
        assert!((wind.seconds() - 10.0).abs() < 1e-3 && (wind.last_seconds() - 9.9).abs() < 1e-3);
        wind.step(Vec2::new(5.0, -3.0), None, 0.1, true);
        let carried = wind.carried();
        assert_eq!((carried.x, carried.y), (carried.z, carried.w));
        // the field of the simulation counts more, and the last frame had that of its own time
        wind.step(Vec2::new(5.0, -3.0), Some(Vec2::new(255.0, 4.0)), 0.1, false);
        wind.step(Vec2::new(5.0, -3.0), Some(Vec2::new(0.5, 3.0)), 0.1, false);
        assert_eq!(wind.carried(), Vec4::new(0.5, 3.0, 255.0, 4.0));
    }

    #[test]
    fn a_storm_has_limits_and_calm_air_does_nothing() {
        let mut wind = Wind::default();
        wind.step(Vec2::NAN, None, 0.1, false);
        assert_eq!(
            (wind.of_trees()[0].0.z, wind.of_trees()[0].0.w, wind.of_grass().z),
            (0.0, 0.0, 0.0)
        );
        wind.step(Vec2::new(0.0, 10.0), None, 0.1, false);
        let trees = wind.of_trees();
        assert_eq!(trees[0].0, Vec4::new(0.0, 1.0, 1.0, 1.25));
        assert_eq!(trees[1].0.z, 0.0, "it was calm before");
        wind.step(Vec2::new(0.0, 100.0), None, 0.1, false);
        assert_eq!(
            (wind.of_trees()[0].0.z, wind.of_trees()[0].0.w),
            (MOST_BEND, MOST_FLUTTER)
        );
    }

    #[test]
    fn a_tree_bends_by_its_height() {
        let desc = MaterialDesc::default().swaying(&Sway {
            height: 20.0,
            stiffness: 1.0,
            flutter: 0.05,
        });
        assert!(desc.features.has(Features::SWAYS));
        // 1.2 % of 20 m at the top
        assert!((desc.effects.x * 20.0 * 20.0 - 0.24).abs() < 1e-6);
        assert_eq!((desc.effects.y, desc.effects.z), (0.05, 20.0));
        let broken = MaterialDesc::default().swaying(&Sway {
            height: f32::NAN,
            stiffness: 0.0,
            flutter: f32::INFINITY,
        });
        assert!(broken.effects.is_finite());
    }

    #[test]
    fn trees_are_told_by_their_names() {
        for name in [
            "tree",
            "models/drzewa/dab01",
            "forest/las_01",
            "models\\TreeGenX\\summer_40\\brzoza_h12_o_v1",
            "Trees/sosna_zwyczajna_h22",
        ] {
            assert!(is_tree(name), "{name}");
        }
        for name in [
            "models/tory/rozjazd_l60",
            "dynamic/pkp/et42_v2/112e-a",
            "street_lamp",
            "budka",
            "",
            "dabrowa_stacja",
        ] {
            assert!(!is_tree(name), "{name}");
        }
    }
}
