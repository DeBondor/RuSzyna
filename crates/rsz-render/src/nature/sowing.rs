// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/grassfield.cpp
//! Which patches of ground near the camera have plants on them, how many to look at in each, and the lists they are drawn from.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec2, Vec3, Vec4};

use super::cache::{Cache, KeptTile};
use super::kinds::{GrassKind, Plant, Reach};
use super::tiles::MOST_KINDS;
use crate::camera::Frustum;

/// The most kinds of plants in a scenery.
pub(super) const KINDS: usize = 64;
/// Lists of plants by how finely they are drawn: blades of 3, 2 and 1 segments, ears and stalks fine and coarse, heads of cards
/// fine and coarse. The programs have the same order.
pub(super) const LISTS: usize = 7;
/// Segments of the plants of a list, and whether they are cards.
pub(super) const MADE: [(u32, Head); LISTS] = [
    (3, Head::None),
    (2, Head::None),
    (1, Head::None),
    (3, Head::Ear),
    (1, Head::Ear),
    (3, Head::Cards),
    (1, Head::Cards),
];
/// Plants are finely made up to so many times the distance they thin out at. The shader has the same.
pub(super) const FINE: f32 = 1.5;
/// Plants looked at by a group of the program.
pub(super) const JOB: u32 = 64;
/// The most plants looked at in a patch and in a frame.
pub(super) const MOST_IN_PATCH: u32 = 65_536;
pub(super) const MOST_LOOKED_AT: u32 = 4_000_000;
/// The most groups the card is given at a time, as every card takes them.
pub(super) const MOST_GROUPS: usize = 65_535;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Head {
    None,
    Ear,
    Cards,
}

/// `Square` in shaders/nature/sow.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(super) struct SquareData {
    pub corner: Vec4,
    pub sides: Vec4,
    pub kinds: [u32; 4],
    pub share: Vec4,
    pub bound: Vec4,
    pub world: Vec4,
}

/// `Patch` in shaders/nature/sow.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(super) struct PatchData {
    pub corner: Vec2,
    pub side: f32,
    pub full: f32,
    pub fill: f32,
    pub number: [i32; 2],
    pub count: u32,
}

/// The kinds of a frame as the squares need them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sorts<'a> {
    pub kinds: &'a [GrassKind],
    pub reaches: &'a [Reach],
    /// So many times more blades of grass are drawn than the kinds say.
    pub more: f32,
    pub crops: f32,
}

/// What is sown on a square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sowing {
    pub id: u64,
    pub data: SquareData,
    pub first_job: usize,
    pub jobs: usize,
    pub nearest: f32,
}

/// Everything sown in a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Plan {
    pub squares: Vec<Sowing>,
    pub patches: Vec<PatchData>,
    /// Patch, group of plants in it.
    pub jobs: Vec<[u32; 2]>,
    pub looked_at: u32,
    /// The most plants there can be of each list.
    pub listed: [f32; LISTS],
}

/// The kinds of a square: what of them is the same in all its patches.
pub(super) struct Mixture {
    share: [f32; MOST_KINDS],
    reach: [Reach; MOST_KINDS],
    crop: [bool; MOST_KINDS],
    /// They are drawn with a head of cards, with an ear or as a bare stalk, or as a blade.
    head: [Head; MOST_KINDS],
    densest: f32,
    tallest: f32,
    bound: Reach,
}

impl Mixture {
    fn of(tile: &KeptTile, sorts: &Sorts<'_>) -> Option<Self> {
        let mut mixture = Self {
            share: [0.0; MOST_KINDS],
            reach: [Reach::default(); MOST_KINDS],
            crop: [false; MOST_KINDS],
            head: [Head::None; MOST_KINDS],
            densest: 0.0,
            tallest: 0.0,
            bound: Reach::default(),
        };
        for (slot, &number) in tile.kinds.iter().enumerate().take(MOST_KINDS) {
            let number = usize::from(number);
            let (Some(kind), Some(reach)) = (sorts.kinds.get(number), sorts.reaches.get(number)) else {
                continue;
            };
            if number >= KINDS || !kind.is_drawn(sorts.crops) {
                continue;
            }
            let density = kind.drawn_density(sorts.more);
            mixture.share[slot] = density;
            mixture.reach[slot] = *reach;
            mixture.crop[slot] = kind.is_crop();
            mixture.head[slot] = match kind.plant {
                Plant::Blade => Head::None,
                Plant::Panicle | Plant::Rape => Head::Cards,
                _ => Head::Ear,
            };
            mixture.densest = mixture.densest.max(density);
            mixture.tallest = mixture.tallest.max(kind.tallest());
            let bound = &mut mixture.bound;
            bound.thins = bound.thins.max(reach.thins);
            bound.fades = bound.fades.max(reach.fades);
            bound.ends = bound.ends.max(reach.ends);
        }
        if mixture.densest <= 0.0 {
            return None;
        }
        for share in &mut mixture.share {
            *share /= mixture.densest;
        }
        Some(mixture)
    }

    /// The plants of each kind in a patch drawn at a distance.
    fn plants(&self, most: [f32; MOST_KINDS], side: f32, distance: f32) -> [f32; MOST_KINDS] {
        std::array::from_fn(|slot| {
            let share = if self.share[slot] > 0.0 && distance < self.reach[slot].ends {
                self.reach[slot].share(distance)
            } else {
                0.0
            };
            most[slot] * self.share[slot] * self.densest * side * side * share
        })
    }

    /// The first and the last of the lists the plants of a kind may go to between two distances. The shader has the same.
    fn lists(&self, slot: usize, near: f32, far: f32) -> (usize, usize) {
        let reach = &self.reach[slot];
        let coarse = |distance: f32| distance > reach.thins * FINE;
        match self.head[slot] {
            Head::None => {
                let list = |distance: f32| {
                    if distance > reach.fades * 0.5 {
                        2
                    } else {
                        usize::from(coarse(distance))
                    }
                };
                (list(near), list(far))
            }
            Head::Ear => (3 + usize::from(coarse(near)), 3 + usize::from(coarse(far))),
            Head::Cards => (5 + usize::from(coarse(near)), 5 + usize::from(coarse(far))),
        }
    }

    /// The share of the plants of the kinds in a patch drawn at a distance.
    fn drawn(&self, most: [f32; MOST_KINDS], distance: f32) -> f32 {
        (0..MOST_KINDS)
            .filter(|&slot| most[slot] > 0.0 && self.share[slot] > 0.0 && distance <= self.reach[slot].ends)
            .map(|slot| self.reach[slot].share(distance))
            .fold(0.0, f32::max)
    }
}

/// Directions around the camera plants are counted in, and how many of them a view takes in at most.
pub(super) const SECTORS: usize = 8;
pub(super) const IN_VIEW: usize = 3;

/// The distances of the kinds, so that no more plants than `most` are drawn, blades and crops counted apart: where there are too many
/// they thin out nearer to the camera. It goes by what grows all around, so that nothing changes as the camera turns.
pub(super) fn within(cache: &Cache, sorts: &Sorts<'_>, camera: DVec3, most: u32) -> Vec<Reach> {
    let mut around = [[0.0_f32; SECTORS]; 2];
    for tile in cache.tiles.values().filter(|tile| !tile.patches.is_empty()) {
        let Some(mixture) = Mixture::of(tile, sorts) else {
            continue;
        };
        if tile.distance(camera, f64::from(mixture.tallest)) > mixture.bound.ends {
            continue;
        }
        let corner = tile.place(camera);
        let side = (tile.size / tile.patch_count as f64) as f32;
        for (index, patch) in tile.patches.iter().enumerate() {
            let (x, z) = (index % tile.patch_count, index / tile.patch_count);
            let middle = Vec3::new(
                corner.x + (x as f32 + 0.5) * side,
                corner.y + (patch.low + patch.high) * 0.5,
                corner.z + (z as f32 + 0.5) * side,
            );
            let distance = middle.length();
            let turn = middle.x.atan2(middle.z) / std::f32::consts::TAU + 0.5;
            let sector = ((turn * SECTORS as f32) as usize).min(SECTORS - 1);
            for (slot, plants) in mixture.plants(patch.most, side, distance).into_iter().enumerate() {
                around[usize::from(mixture.crop[slot])][sector] += plants;
            }
        }
    }
    let shares = around.map(|sectors| {
        let seen = (0..SECTORS)
            .map(|first| {
                (0..IN_VIEW)
                    .map(|next| sectors[(first + next) % SECTORS])
                    .sum::<f32>()
            })
            .fold(0.0, f32::max);
        (most as f32 / seen.max(1.0)).min(1.0)
    });
    let kinds = sorts.kinds.iter().zip(sorts.reaches);
    kinds
        .map(|(kind, reach)| reach.fewer(shares[usize::from(kind.is_crop())]))
        .collect()
}

/// A square with grass near the camera: how far it is, its number, and its patches with their distances.
type Found = (f32, u64, SquareData, Vec<(f32, PatchData)>);

/// Finds the patches with grass which are seen from the camera, and how many plants to look at in each: the nearest first, so that
/// the blades in front hide those behind them before those are shaded, and that the farthest go when there are too many.
pub(super) fn plan<'t>(
    tiles: impl Iterator<Item = (u64, &'t KeptTile)>,
    sorts: &Sorts<'_>,
    camera: DVec3,
    frustum: &Frustum,
) -> Plan {
    let mut plan = Plan::default();
    let mut found: Vec<Found> = Vec::new();
    for (id, tile) in tiles {
        if tile.patches.is_empty() {
            continue;
        }
        let Some(mixture) = Mixture::of(tile, sorts) else {
            continue;
        };
        let above = mixture.tallest + 0.5;
        if tile.distance(camera, f64::from(above)) > mixture.bound.ends {
            continue;
        }
        let corner = tile.place(camera);
        let side = tile.size / tile.patch_count as f64;
        // the number of a patch in the world is the seed of its plants
        let first = (tile.corner / side + 0.5).floor();
        let mut patches: Vec<(f32, PatchData)> = Vec::new();
        for (index, patch) in tile.patches.iter().enumerate() {
            let fill: f32 = (0..MOST_KINDS)
                .map(|slot| patch.most[slot] * mixture.share[slot])
                .sum();
            let fill = fill.min(1.0);
            if fill <= 0.0 {
                continue;
            }
            let (x, z) = (index % tile.patch_count, index / tile.patch_count);
            let side = side as f32;
            let at = Vec2::new(x as f32, z as f32) * side;
            let low = Vec3::new(corner.x + at.x, corner.y + patch.low, corner.z + at.y);
            let high = Vec3::new(low.x + side, corner.y + patch.high + above, low.z + side);
            let distance = Vec3::ZERO.clamp(low, high).length();
            let share = mixture.drawn(patch.most, distance);
            if share <= 0.0 || !frustum.sees((low + high) * 0.5, (high - low).length() * 0.5) {
                continue;
            }
            let full = side * side * mixture.densest * fill;
            let count = ((full * share).ceil() as u32).min(MOST_IN_PATCH);
            if count == 0 {
                continue;
            }
            let far = distance + (high - low).length();
            for (slot, plants) in mixture.plants(patch.most, side, distance).into_iter().enumerate() {
                if plants > 0.0 {
                    let (first, last) = mixture.lists(slot, distance, far);
                    for list in &mut plan.listed[first..=last] {
                        *list += plants;
                    }
                }
            }
            patches.push((
                distance,
                PatchData {
                    corner: at,
                    side,
                    full: full.max(1.0),
                    fill,
                    number: [first.x as i32 + x as i32, first.y as i32 + z as i32],
                    count,
                },
            ));
        }
        if patches.is_empty() {
            continue;
        }
        patches.sort_by(|a, b| a.0.total_cmp(&b.0));
        let kinds: [u32; MOST_KINDS] = std::array::from_fn(|slot| {
            tile.kinds
                .get(slot)
                .map_or(0, |&kind| u32::from(kind).min(KINDS as u32 - 1))
        });
        let bound = mixture.bound;
        let data = SquareData {
            corner,
            sides: Vec4::new(tile.cells as f32, tile.sides[2] as f32, tile.sides[1] as f32, 0.0),
            kinds,
            share: Vec4::from_array(mixture.share),
            bound: Vec4::new(bound.thins, bound.fades, bound.ends, 0.0),
            world: Vec4::new(
                tile.corner.x.rem_euclid(4096.0) as f32,
                tile.corner.y.rem_euclid(4096.0) as f32,
                0.0,
                0.0,
            ),
        };
        found.push((patches[0].0, id, data, patches));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (nearest, id, mut data, patches) in found {
        let first_job = plan.jobs.len();
        for (_, patch) in patches {
            let groups = patch.count.div_ceil(JOB);
            let jobs = plan.jobs.len() - first_job;
            if plan.looked_at + patch.count > MOST_LOOKED_AT || jobs + groups as usize > MOST_GROUPS {
                break;
            }
            plan.looked_at += patch.count;
            let number = plan.patches.len() as u32;
            plan.patches.push(patch);
            plan.jobs.extend((0..groups).map(|group| [number, group]));
        }
        let jobs = plan.jobs.len() - first_job;
        if jobs > 0 {
            data.sides.w = first_job as f32;
            plan.squares.push(Sowing {
                id,
                data,
                first_job,
                jobs,
                nearest,
            });
        }
    }
    plan
}

/// The indices of all lists one after another, with the first and the number of each.
pub(super) fn indices() -> (Vec<u32>, [(u32, u32); LISTS]) {
    let mut indices: Vec<u32> = Vec::new();
    let ranges = MADE.map(|(segments, head)| {
        let first = indices.len() as u32;
        let mut strip = |from: u32, corners: u32| {
            for corner in from..from + corners - 2 {
                indices.extend([corner, corner + 1, corner + 2]);
            }
        };
        let stalk = 2 * (segments + 1);
        match head {
            Head::None => strip(0, 2 * segments + 1),
            Head::Ear => {
                strip(0, stalk);
                strip(stalk, 2 * segments + 3);
            }
            Head::Cards => {
                strip(0, stalk);
                for card in 0..segments + 2 {
                    strip(stalk + 4 * card, 4);
                }
            }
        }
        (first, indices.len() as u32 - first)
    });
    (indices, ranges)
}

/// The first record of each list and how many there is room for, in a buffer for so many plants.
pub(super) fn rooms(plants: u32, listed: &[f32; LISTS]) -> [[u32; 2]; LISTS] {
    const SPARE: u32 = 64;
    // the numbers are by the densest places, so there is always some left
    let wanted: f32 = listed.iter().sum::<f32>().max(1.0);
    let share = ((plants - SPARE * LISTS as u32) as f32 / wanted).min(1.0);
    let mut first = 0;
    listed.map(|plants| {
        let room = [
            first,
            (plants * share) as u32 + if plants > 0.0 { SPARE } else { 0 },
        ];
        first += room[1];
        room
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::Gpu;
    use glam::{DVec2, Mat4};

    #[test]
    fn plants_are_drawn_with_all_their_corners() {
        let (indices, ranges) = indices();
        let corners = |list: usize| {
            let (first, count) = ranges[list];
            let own = &indices[first as usize..(first + count) as usize];
            own.iter().max().map(|last| last + 1)
        };
        assert_eq!([0, 1, 2].map(corners), [Some(7), Some(5), Some(3)]);
        // the stalk, the ear in pairs, a pair for the awns, and the tip; or five cards of four corners
        assert_eq!([3, 5].map(corners), [Some(8 + 9), Some(8 + 20)]);
        assert_eq!(
            ranges.iter().map(|range| range.1).sum::<u32>() as usize,
            indices.len()
        );
    }

    #[test]
    fn the_lists_have_room_beside_each_other() {
        let wanted = [1000.0, 5000.0, 20_000.0, 0.0, 400.0, 0.0, 0.0];
        for (plants, whole) in [(100_000, true), (10_000, false)] {
            let rooms = rooms(plants, &wanted);
            for pair in rooms.windows(2) {
                assert_eq!(pair[0][0] + pair[0][1], pair[1][0]);
            }
            let last = rooms[LISTS - 1];
            assert!(last[0] + last[1] <= plants);
            assert_eq!(rooms[2][1] >= 20_000, whole);
            assert_eq!(rooms[3][1], 0);
        }
    }

    /// Everything.
    fn all() -> Frustum {
        Frustum::of(&Mat4::from_cols(Vec4::ZERO, Vec4::ZERO, Vec4::ZERO, Vec4::W))
    }

    #[test]
    fn plants_are_sown_near_the_camera() {
        let Ok(gpu) = Gpu::headless(&crate::GpuOptions::default()) else {
            return;
        };
        let ground = super::super::Ground::new(256.0, 4, &[5.0; 25], &|_, _| None)
            .and_then(|ground| ground.grown(vec![0], 3, &[255; 9]))
            .expect("sound grass");
        let tile = super::super::GroundTile {
            id: 1,
            version: 1,
            corner: DVec2::new(-128.0, -128.0),
            size: 256.0,
            ground: std::sync::Arc::new(ground),
        };
        let mut cache = Cache::default();
        cache.update(&gpu, &[tile], DVec3::ZERO, 1, true);
        let kinds = [GrassKind::default()];
        let reaches = [Reach::of_grass(30.0, 40.0)];
        let sorts = |more| Sorts {
            kinds: &kinds,
            reaches: &reaches,
            more,
            crops: 1.0,
        };
        let from = |height: f64, more: f32, frustum: &Frustum| {
            let camera = DVec3::new(0.0, height, 0.0);
            plan(
                cache.tiles.iter().map(|(id, tile)| (*id, tile)),
                &sorts(more),
                camera,
                frustum,
            )
        };
        let near = from(6.0, 1.0, &all());
        // 90 plants on a square metre, thinned out from 6 m on: some 65 000 up to 40 m, and what the patches have too much
        assert!((65_000..130_000).contains(&near.looked_at), "{}", near.looked_at);
        assert_eq!(near.squares.len(), 1);
        let sown: u32 = near.patches.iter().map(|patch| patch.count).sum();
        assert_eq!(sown, near.looked_at);
        assert_eq!(
            near.jobs.len() as u32,
            near.patches
                .iter()
                .map(|patch| patch.count.div_ceil(64))
                .sum::<u32>()
        );
        let twice = from(6.0, 2.0, &all()).looked_at as f32 / near.looked_at as f32;
        assert!((1.95..2.05).contains(&twice), "{twice}");
        assert_eq!(
            from(100.0, 1.0, &all()),
            Plan::default(),
            "from high above there is none"
        );
        // half of it is behind the camera
        let ahead = crate::camera::View::new(&crate::Camera::default(), 1.0, Vec2::ZERO).frustum();
        assert!(from(6.0, 1.0, &ahead).looked_at < near.looked_at / 2);
        // never more than the card is given at a time
        let most = from(6.0, 44.0, &all());
        assert!(
            most.looked_at <= MOST_LOOKED_AT && most.squares.iter().all(|square| square.jobs <= MOST_GROUPS)
        );
    }
}
