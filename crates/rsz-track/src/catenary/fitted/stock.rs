// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The catalogue, and what of a scenery is asked for with every bracket: who shares a pole, who is in which chain, what hangs on a portal.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rsz_core::glam::DVec3;

use super::super::cantilever::Catalogue;
use super::super::scene::Catenary;
use super::portal::beam_line;

/// Brackets so near in plan are on one pole, metres.
const SAME_POLE: f64 = 0.05;
/// The legs of a portal are looked for so near, metres.
const SAME_LEG: f64 = 0.1;
/// The side of the squares portals are looked for in, metres.
const CELL: f64 = 32.0;

/// The points of the models of some parts by their names, in the frames of the models. What has no model isn't there.
pub type Marks = HashMap<String, HashMap<String, DVec3>>;

/// What the brackets of a scenery are put together from.
#[derive(Clone, Debug, Default)]
pub struct Stock {
    /// The parts and the cards.
    pub(in super::super) catalogue: Arc<Catalogue>,
    pub(super) marks: Marks,
    /// For each suspension the chains it is in, and its place in their lists.
    chains: Vec<Vec<(u32, u32)>>,
    /// For each suspension the first one on its pole.
    first: Vec<u32>,
    /// Those on a pole with several, by the first one, in order.
    members: HashMap<u32, Vec<u32>>,
    /// The portal a suspension hangs under, or whose leg it is on.
    portals: Vec<Option<u32>>,
    /// The pull-offs others go on from, by the file and the name.
    passed: HashSet<(usize, String)>,
}

fn cell(at: DVec3, side: f64) -> (i64, i64) {
    ((at.x / side).floor() as i64, (at.z / side).floor() as i64)
}

fn apart(a: DVec3, b: DVec3) -> f64 {
    (a - b).with_y(0.0).length_squared()
}

impl Stock {
    /// The parts whose models have points the cords are tied to: [`Marks`] is to have these.
    pub const MARKED: [&str; 11] = [
        "5440-02", "5440-03", "5440-06", "5440-07", "5440-08", "5440-09", "5640-01", "5560-01", "5500-06",
        "5570-02", "5550-05",
    ];

    /// For the lines of a scenery. None when there is nothing to put brackets together from.
    pub(in super::super) fn new(line: &Catenary) -> Option<Self> {
        let catalogue = Arc::clone(
            &line
                .supports
                .parts()
                .filter(|parts| !parts.catalogue.is_empty())?
                .catalogue,
        );
        let count = line.suspensions.len();
        let mut stock = Self {
            catalogue,
            chains: vec![Vec::new(); count],
            ..Self::default()
        };
        for (number, chain) in line.chains.iter().enumerate() {
            for (place, name) in chain.entry.suspensions.iter().enumerate() {
                if let Some(index) = line.suspension_index(chain.file, name) {
                    stock.chains[index].push((number as u32, place as u32));
                }
            }
        }
        stock.group(line);
        stock.find_portals(line);
        let passed = line
            .suspensions
            .iter()
            .filter(|held| !held.entry.pull_from.is_empty());
        stock.passed = passed
            .map(|held| (held.file, held.entry.pull_from.clone()))
            .collect();
        Some(stock)
    }

    fn group(&mut self, line: &Catenary) {
        self.first = (0..line.suspensions.len() as u32).collect();
        let mut places: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        for (index, held) in line.suspensions.iter().enumerate() {
            let Some(pole) = held.entry.pole.as_ref().filter(|_| held.entry.at.is_some()) else {
                continue;
            };
            let (x, z) = cell(pole.at, 1.0);
            let near = (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (x + dx, z + dz)));
            let same = |first: &u32| {
                let other = &line.suspensions[*first as usize];
                let theirs = other.entry.pole.as_ref();
                other.file == held.file
                    && theirs.is_some_and(|other| {
                        other.kind == pole.kind && apart(other.at, pole.at) <= SAME_POLE * SAME_POLE
                    })
            };
            let found = near
                .filter_map(|cell| places.get(&cell))
                .flatten()
                .copied()
                .filter(same)
                .min();
            if let Some(first) = found {
                self.first[index] = first;
                self.members
                    .entry(first)
                    .or_insert_with(|| vec![first])
                    .push(index as u32);
            } else {
                places.entry((x, z)).or_default().push(index as u32);
            }
        }
    }

    fn find_portals(&mut self, line: &Catenary) {
        self.portals = vec![None; line.suspensions.len()];
        let beams: Vec<_> = line
            .gantries
            .iter()
            .map(|(_, gantry)| beam_line(&self.catalogue, gantry))
            .collect();
        let mut places: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        for (index, (_, gantry)) in line.gantries.iter().enumerate() {
            let ends = beams[index].map_or(gantry.points, |(_, ends)| ends);
            let all = gantry.points.into_iter().chain(ends);
            let (low, high) = all.fold((DVec3::MAX, DVec3::MIN), |(low, high), at| {
                (low.min(at), high.max(at))
            });
            let (low, high) = (cell(low - 0.5, CELL), cell(high + 0.5, CELL));
            // a portal is some tens of metres wide; one which isn't has a fault, and is looked at nowhere
            if !(0..64).contains(&(high.0 - low.0)) || !(0..64).contains(&(high.1 - low.1)) {
                continue;
            }
            for x in low.0..=high.0 {
                for z in low.1..=high.1 {
                    places.entry((x, z)).or_default().push(index as u32);
                }
            }
        }
        for (index, held) in line.suspensions.iter().enumerate() {
            let Some(own) = &held.entry.pole else { continue };
            let Some(kind) = self.catalogue.poles.get(&own.kind) else {
                continue;
            };
            if kind.drop.is_empty() && !kind.gantry {
                continue;
            }
            let near = places.get(&cell(own.at, CELL)).into_iter().flatten().copied();
            self.portals[index] = near.into_iter().find(|number| {
                let gantry = &line.gantries[*number as usize].1;
                if kind.drop.is_empty() {
                    return (0..2).any(|leg| {
                        gantry.masts[leg] == own.kind
                            && apart(gantry.points[leg], own.at) < SAME_LEG * SAME_LEG
                    });
                }
                let Some((beam, [from, to])) = beams[*number as usize] else {
                    return false;
                };
                let run = (to - from).with_y(0.0);
                let square = run.length_squared();
                if !beam.takes(&kind.drop) || square < 1e-6 {
                    return false;
                }
                let t = ((own.at - from).dot(run) / square).clamp(0.0, 1.0);
                let on = from + (to - from) * t;
                apart(on, own.at) <= 0.09 && (on.y - own.at.y).abs() <= 1.0
            });
        }
    }

    /// The parts and the cards.
    pub fn catalogue(&self) -> &Catalogue {
        &self.catalogue
    }

    pub(in super::super) fn first_on_pole(&self, index: usize) -> usize {
        self.first.get(index).map_or(index, |first| *first as usize)
    }

    /// The suspensions on the pole of the first one of them, in order.
    pub(in super::super) fn on_pole(&self, first: usize) -> Vec<usize> {
        let members = self.members.get(&(first as u32));
        members.map_or_else(
            || vec![first],
            |members| members.iter().map(|index| *index as usize).collect(),
        )
    }

    /// The chains a suspension is in, and its places in their lists.
    pub(super) fn chains_of(&self, index: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let chains = self.chains.get(index).into_iter().flatten();
        chains.map(|(chain, place)| (*chain as usize, *place as usize))
    }

    pub(super) fn portal_of(&self, index: usize) -> Option<usize> {
        self.portals
            .get(index)
            .copied()
            .flatten()
            .map(|number| number as usize)
    }

    /// Another pull-off goes on from this one.
    pub(super) fn is_passed(&self, file: usize, name: &str) -> bool {
        // almost no scenery has one, and the key of the set is owned
        !self.passed.is_empty() && self.passed.contains(&(file, name.to_owned()))
    }

    /// The points of the model of a part. None without the model.
    pub(super) fn marks(&self, part: &str) -> Option<&HashMap<String, DVec3>> {
        self.marks.get(part)
    }

    /// How high over the messenger the clamp is which lets the rope of a pull-off go on to the next track. None without its model.
    pub(super) fn pass_lift(&self) -> Option<f64> {
        let marks = self.marks(super::ends::PASS_CLAMP)?;
        Some(
            marks
                .get("wire_1")
                .map(|at| at.y)
                .filter(|lift| *lift > 1e-3)
                .unwrap_or(0.035),
        )
    }
}
