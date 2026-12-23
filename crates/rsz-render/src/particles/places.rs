// SPDX-License-Identifier: MPL-2.0
//! The fixed store of particles on the card: which places are free, and how the store and the work of filling pixels are shared out
//! among the sources, whatever the scenery asks for.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The places of the store. The card forgets a particle at the end of its life, and the processor knows when that is, so nothing has
/// to be read back.
#[derive(Debug)]
pub(crate) struct Places {
    free: BinaryHeap<Reverse<u32>>,
    /// When which place gets free: microseconds, place, whether a spark is in it.
    living: BinaryHeap<Reverse<(u64, u32, bool)>>,
    taken: Vec<bool>,
    /// All places from here on are free.
    top: usize,
    sparks: usize,
}

fn micros(time: f64) -> u64 {
    (time.max(0.0) * 1e6) as u64
}

impl Places {
    pub fn new(count: u32) -> Self {
        Self {
            free: (0..count).map(Reverse).collect(),
            living: BinaryHeap::new(),
            taken: vec![false; count as usize],
            top: 0,
            sparks: 0,
        }
    }

    /// Frees the places of the particles which are gone at that time.
    pub fn free(&mut self, now: f64) {
        let now = micros(now);
        while let Some(&Reverse((end, place, spark))) = self.living.peek() {
            if end > now {
                break;
            }
            self.living.pop();
            self.sparks -= usize::from(spark);
            self.taken[place as usize] = false;
            self.free.push(Reverse(place));
        }
        while self.top > 0 && !self.taken[self.top - 1] {
            self.top -= 1;
        }
    }

    /// A place for a particle which lives until `end`, seconds. The lowest free one, so that the card has few to look through.
    pub fn take(&mut self, end: f64, spark: bool) -> Option<u32> {
        let Reverse(place) = self.free.pop()?;
        self.living.push(Reverse((micros(end), place, spark)));
        self.taken[place as usize] = true;
        self.top = self.top.max(place as usize + 1);
        self.sparks += usize::from(spark);
        Some(place)
    }

    pub fn clear(&mut self) {
        *self = Self::new(self.taken.len() as u32);
    }

    /// How many are taken, of sparks and of all.
    pub fn sparks(&self) -> usize {
        self.sparks
    }

    pub fn living(&self) -> usize {
        self.living.len()
    }

    /// So many places from the first on hold all particles.
    pub fn top(&self) -> usize {
        self.top
    }
}

/// The largest share nobody gets more than, so that all together stay within the budget: small wishes are met whole, only the
/// large ones are cut.
pub(crate) fn level(wishes: &mut [f32], budget: f32) -> f32 {
    wishes.sort_by(f32::total_cmp);
    let mut left = budget.max(0.0);
    let mut count = wishes.len();
    for &wish in wishes.iter() {
        let share = left / count as f32;
        if wish > share {
            return share;
        }
        left -= wish;
        count -= 1;
    }
    f32::INFINITY
}

/// What a source asks for.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Demand {
    /// Particles in the air at a time, as its description has it.
    pub living: f32,
    /// How wide one is on the average, pixels.
    pub pixels: f32,
    /// Share of the picture one covers.
    pub cover: f32,
}

/// Particles of a source at a time below which it makes no picture any more.
const LEAST: f32 = 6.0;
/// The most of a source at a time, times the density of the settings.
const MOST: f32 = 500.0;

/// How many particles each source gets of those it asks for: 1 all of them, more where the settings want a denser smoke, 0 for the
/// smallest ones on the screen when there are too many sources. `places` is the most of all together, `layers` how many times they may
/// cover the picture.
pub(crate) fn share_out(demands: &[Demand], density: f32, places: f32, layers: f32) -> Vec<f32> {
    let mut shares = vec![0.0; demands.len()];
    let mut order: Vec<usize> = (0..demands.len())
        .filter(|&index| demands[index].living > 0.0 && demands[index].pixels > 0.7)
        .collect();
    order.sort_by(|&a, &b| demands[b].pixels.total_cmp(&demands[a].pixels));
    order.truncate((places / LEAST) as usize);
    // a plume far away is made of fewer puffs
    let wanted = |demand: &Demand| {
        let detail = density * (demand.pixels / 24.0).clamp(0.3, 1.0);
        (demand.living * detail)
            .max(LEAST.min(demand.living))
            .min(MOST * density.max(1.0))
    };
    let mut counts: Vec<f32> = order.iter().map(|&index| wanted(&demands[index])).collect();
    let most = level(&mut counts, places);
    let mut covers: Vec<f32> = order
        .iter()
        .map(|&index| wanted(&demands[index]).min(most) * demands[index].cover)
        .collect();
    let largest = level(&mut covers, layers);
    for index in order {
        let demand = &demands[index];
        let count = wanted(demand).min(most);
        let cover = count * demand.cover;
        let cut = if cover > largest { largest / cover } else { 1.0 };
        shares[index] = count * cut / demand.living;
    }
    shares
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_come_back_when_their_particles_are_gone() {
        let mut places = Places::new(3);
        assert_eq!(places.take(2.0, false), Some(0));
        assert_eq!(places.take(1.0, true), Some(1));
        assert_eq!(places.take(3.0, false), Some(2));
        assert_eq!(places.take(9.0, false), None, "the store is full");
        assert_eq!((places.living(), places.sparks(), places.top()), (3, 1, 3));
        places.free(1.5);
        assert_eq!((places.living(), places.sparks(), places.top()), (2, 0, 3));
        assert_eq!(places.take(9.0, false), Some(1));
        places.free(4.0);
        assert_eq!((places.living(), places.top()), (1, 2));
        places.clear();
        assert_eq!((places.living(), places.top()), (0, 0));
        assert_eq!(places.take(1.0, false), Some(0));
    }

    #[test]
    fn only_large_wishes_are_cut() {
        assert_eq!(level(&mut [1.0, 2.0, 3.0], 6.0), f32::INFINITY);
        assert_eq!(level(&mut [10.0, 1.0, 10.0], 9.0), 4.0);
        assert_eq!(level(&mut [], 9.0), f32::INFINITY);
        assert_eq!(level(&mut [5.0, 5.0], 0.0), 0.0);
    }

    #[test]
    fn the_budget_holds_whatever_is_asked_for() {
        let near = Demand {
            living: 200.0,
            pixels: 80.0,
            cover: 0.01,
        };
        let one = share_out(&[near], 1.0, 4000.0, 10.0);
        assert_eq!(one, [1.0]);
        for count in [1, 10, 100, 3000] {
            let demands: Vec<_> = (0..count)
                .map(|index| Demand {
                    pixels: 1.0 + index as f32,
                    ..near
                })
                .collect();
            let shares = share_out(&demands, 2.0, 4000.0, 10.0);
            let living: f32 = shares.iter().map(|share| share * 200.0).sum();
            let cover: f32 = shares.iter().map(|share| share * 200.0 * 0.01).sum();
            assert!(living <= 4001.0 && cover <= 10.01, "{count}: {living} {cover}");
            assert!(shares[count - 1] > 0.0, "the largest one is there");
        }
    }

    #[test]
    fn what_fills_the_picture_gives_way_to_the_small() {
        let tower = Demand {
            living: 200.0,
            pixels: 900.0,
            cover: 0.8,
        };
        let engine = Demand {
            living: 150.0,
            pixels: 40.0,
            cover: 0.002,
        };
        let shares = share_out(&[tower, engine], 1.0, 4000.0, 12.0);
        assert_eq!(shares[1], 1.0);
        assert!(shares[0] < 0.1 && shares[0] > 0.05, "{shares:?}");
    }
}
