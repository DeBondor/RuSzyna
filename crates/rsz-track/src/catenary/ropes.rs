// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The ropes which go along the poles: the common earthing, feeders beside the line, and lines of the railway for its signals. And
//! what stands on single poles: disconnectors and surge arresters.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use rsz_core::glam::DVec3;

use super::cable::GRAVITY;
use super::entry::{Condition, Earthing, Switch};
use super::look::{Detail, hanging_rope};
use super::overlap::side_by_side;
use super::scene::{Catenary, Strung};
use super::solid::{Builder, Material, Shape, Substance, Wear};
use super::span::plan;
use super::support::PoleShape;

/// The most poles of one rope.
const MOST: usize = 100_000;
/// So many pairs of supports at each end of a chain may be in an overlap with another one.
const OVERLAP_PAIRS: usize = 3;

/// What a rope along the poles is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Kind {
    radius: f64,
    /// Kilograms for a metre.
    mass: f64,
    /// Newtons.
    tension: f64,
    /// Where it is held against the top of the pole: away from the track, and up, metres. One for each wire.
    places: &'static [[f64; 2]],
    /// On an insulator.
    insulated: bool,
}

impl Kind {
    /// By the name the scenery gives it. Those with `AFL6` are lines of three wires for the railway's own current.
    fn named(name: &str) -> Self {
        let digits: String = name
            .trim_start_matches("AFL6")
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        let area = digits.parse::<f64>().unwrap_or(120.0).clamp(16.0, 400.0);
        let copper = name.starts_with('L');
        let radius = 0.5 * 1.5 * (4.0 * area / std::f64::consts::PI).sqrt() * 1e-3 * 0.82;
        let mass = area * if copper { 0.0089 } else { 0.0042 };
        let base = Self {
            radius,
            mass,
            tension: 2000.0,
            places: &[[0.0, 0.05]],
            insulated: false,
        };
        match name {
            "" | "AFL120" => base,
            _ if name.starts_with("AFL6") => Self {
                tension: 1500.0,
                places: &[[-0.55, 0.25], [0.0, 0.85], [0.55, 0.25]],
                insulated: true,
                ..base
            },
            _ => Self {
                tension: 4000.0,
                places: &[[1.1, 0.35]],
                insulated: true,
                ..base
            },
        }
    }
}

/// A piece of a rope between two poles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RopeSpan {
    /// The number of the rope among [`Catenary::earthings`].
    pub earthing: usize,
    /// Where it is held.
    pub ends: [DVec3; 2],
    /// Half its thickness, metres.
    pub radius: f64,
    /// What it is made of.
    pub material: Material,
    /// Newtons for a metre, and newtons.
    hang: [f64; 2],
}

/// A holder of a rope on a pole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RopeHolder {
    /// The top of the pole.
    pub top: DVec3,
    /// Where it holds the rope.
    pub rope: DVec3,
    /// It has an insulator.
    pub insulated: bool,
}

/// The ropes along the poles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ropes {
    /// Their pieces.
    pub spans: Vec<RopeSpan>,
    /// What holds them.
    pub holders: Vec<RopeHolder>,
}

/// A place on the way, the nearest one first.
#[derive(PartialEq)]
struct Step(f64, usize);

impl Eq for Step {}

impl PartialOrd for Step {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Step {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

/// The poles of a file and which are beside each other along a chain, or in an overlap of two.
struct Graph {
    /// The first suspension on the pole of each.
    owner: HashMap<usize, usize>,
    beside: HashMap<usize, Vec<usize>>,
}

impl Graph {
    fn link(&mut self, a: usize, b: usize) {
        for (from, to) in [(a, b), (b, a)] {
            let list = self.beside.entry(from).or_default();
            if !list.contains(&to) {
                list.push(to);
            }
        }
    }
}

/// Two supports of a chain which follow one another near its end.
struct Pair {
    /// Where they hold the contact wires.
    wire: [DVec3; 2],
    /// The first suspension on the pole of each.
    poles: [Option<usize>; 2],
    chain: usize,
}

impl Catenary {
    /// The ropes along the poles.
    pub fn ropes(&self) -> Ropes {
        let mut ropes = Ropes::default();
        let mut graphs: HashMap<usize, Graph> = HashMap::new();
        for (index, (file, earthing)) in self.earthings.iter().enumerate() {
            let route = if earthing.poles.is_empty() {
                let graph = graphs.entry(*file).or_insert_with(|| self.graph(*file));
                self.route(*file, earthing, graph)
            } else {
                let find = |name: &String| self.suspension_index(*file, name);
                earthing.poles.iter().filter_map(find).collect()
            };
            self.lay(index, earthing, &route, &mut ropes);
        }
        ropes
    }

    fn pole_of(&self, suspension: usize) -> Option<DVec3> {
        self.suspensions[suspension]
            .entry
            .pole
            .as_ref()
            .map(|pole| pole.at)
    }

    fn graph(&self, file: usize) -> Graph {
        let mut owners: HashMap<(i64, i64), usize> = HashMap::new();
        let mut owner = HashMap::new();
        for (index, held) in self
            .suspensions
            .iter()
            .enumerate()
            .filter(|(_, held)| held.file == file)
        {
            let Some(at) = held.entry.pole.as_ref().map(|pole| pole.at) else {
                continue;
            };
            let key = ((at.x * 10.0).round() as i64, (at.z * 10.0).round() as i64);
            owner.insert(index, *owners.entry(key).or_insert(index));
        }
        let mut graph = Graph {
            owner,
            beside: HashMap::new(),
        };
        let mut pairs = Vec::new();
        let chains = self.chains.iter().enumerate();
        for (number, chain) in chains.filter(|(_, chain)| chain.file == file) {
            // one which stands on no pole breaks the run
            let mut before = None;
            for name in &chain.entry.suspensions {
                let index = self.suspension_index(file, name);
                let pole = index.and_then(|index| graph.owner.get(&index).copied());
                if let Some((a, b)) = before.zip(pole).filter(|(a, b)| a != b) {
                    graph.link(a, b);
                }
                before = pole;
            }
            if chain.entry.condition == Condition::Whole {
                self.end_pairs(number, chain, &graph, &mut pairs);
            }
        }
        for (index, mine) in pairs.iter().enumerate() {
            for theirs in &pairs[index + 1..] {
                if mine.chain != theirs.chain && side_by_side(&mine.wire, &theirs.wire) {
                    self.link_overlap(mine, theirs, &mut graph);
                }
            }
        }
        graph
    }

    /// The pairs of supports at both ends of a chain.
    fn end_pairs(&self, number: usize, chain: &Strung, graph: &Graph, pairs: &mut Vec<Pair>) {
        let names = &chain.entry.suspensions;
        let count = names.len().saturating_sub(1);
        for (place, two) in names.windows(2).enumerate() {
            if place >= OVERLAP_PAIRS && place + OVERLAP_PAIRS < count {
                continue;
            }
            let found = [&two[0], &two[1]].map(|name| self.suspension_index(chain.file, name));
            let at = found.map(|index| self.suspensions[index?].entry.at);
            if let [Some(from), Some(to)] = at {
                pairs.push(Pair {
                    wire: [from, to],
                    poles: found.map(|index| graph.owner.get(&index?).copied()),
                    chain: number,
                });
            }
        }
    }

    /// An overlap may have no pole which both chains are on, so the poles of both are joined there, as far as the longer pair is
    /// from one to the other. By the points of the wires, as in NEW since #1050, for the last spans go to the anchors.
    fn link_overlap(&self, mine: &Pair, theirs: &Pair, graph: &mut Graph) {
        let length = |pair: &Pair| pair.wire[0].distance(pair.wire[1]);
        let reach = length(mine).max(length(theirs)) + 1.0;
        for a in mine.poles.into_iter().flatten() {
            for b in theirs.poles.into_iter().flatten() {
                let places = self.pole_of(a).zip(self.pole_of(b));
                if a != b && places.is_some_and(|(a, b)| plan(a, b) <= reach) {
                    graph.link(a, b);
                }
            }
        }
    }

    /// The poles from the first one to the last one, by the shortest way along the chains.
    fn route(&self, file: usize, earthing: &Earthing, graph: &Graph) -> Vec<usize> {
        let ends = earthing.ends.each_ref().map(|name| {
            let index = self.suspension_index(file, name)?;
            graph.owner.get(&index).copied()
        });
        let [Some(from), Some(to)] = ends else {
            return Vec::new();
        };
        let mut best: HashMap<usize, (f64, usize)> = HashMap::from([(from, (0.0, from))]);
        let mut heap = BinaryHeap::from([Step(0.0, from)]);
        while let Some(Step(way, pole)) = heap.pop() {
            if pole == to {
                break;
            }
            if best.get(&pole).is_some_and(|(known, _)| way > *known) {
                continue;
            }
            for next in graph.beside.get(&pole).into_iter().flatten() {
                let Some((a, b)) = self.pole_of(pole).zip(self.pole_of(*next)) else {
                    continue;
                };
                let way = way + plan(a, b);
                if best.get(next).is_none_or(|(known, _)| way < *known) {
                    best.insert(*next, (way, pole));
                    heap.push(Step(way, *next));
                }
            }
        }
        let mut route = vec![to];
        while let Some((_, before)) = best.get(&route[route.len() - 1]) {
            if *before == route[route.len() - 1] || route.len() > MOST {
                break;
            }
            route.push(*before);
        }
        if route.last() != Some(&from) {
            return Vec::new();
        }
        route.reverse();
        route
    }

    fn lay(&self, index: usize, earthing: &Earthing, route: &[usize], ropes: &mut Ropes) {
        let kind = Kind::named(&earthing.line);
        let wear = match earthing.wires {
            Some(0) => Wear::New,
            Some(2) => Wear::Black,
            Some(3) => Wear::Tarnished,
            _ => Wear::Worn,
        };
        let copper = earthing.line.starts_with('L');
        let material = Material::Wire(
            if copper {
                Substance::Copper
            } else {
                Substance::Aluminium
            },
            wear,
        );
        for place in kind.places {
            let mut last: Option<DVec3> = None;
            for (number, suspension) in route.iter().enumerate() {
                let entry = &self.suspensions[*suspension].entry;
                let holder = earthing.holder(&entry.head.name);
                let end = number == 0 || number + 1 == route.len();
                let Some((pole, at)) = entry.pole.as_ref().zip(entry.at) else {
                    continue;
                };
                if holder.bare && !end {
                    continue;
                }
                let size = self.supports.pole(&pole.kind);
                // the common earthing is towards the track, a feeder away from it, or the other way round if told
                let track = (at - pole.at).with_y(0.0).normalize_or(DVec3::Z);
                let is_earthing = !kind.insulated;
                let is_away = kind.places.len() == 1 && holder.away == is_earthing;
                let out = if is_away { -track } else { track };
                let arm = match holder.arm {
                    Some(true) => 1.3,
                    Some(false) => 0.8,
                    None => 0.0,
                };
                let mut top = pole.at + DVec3::Y * (entry.pole_lift + size.top);
                if size.shape == PoleShape::Drop {
                    // over the beam the drop hangs from
                    top += DVec3::Y * 0.6 + DVec3::Y.cross(track) * holder.shift;
                }
                let rope = top + out * (place[0] + arm) + DVec3::Y * (place[1] + holder.raise);
                ropes.holders.push(RopeHolder {
                    top,
                    rope,
                    insulated: kind.insulated,
                });
                if let Some(last) = last {
                    ropes.spans.push(RopeSpan {
                        earthing: index,
                        ends: [last, rope],
                        radius: kind.radius,
                        material,
                        hang: [kind.mass * GRAVITY, kind.tension],
                    });
                }
                last = Some(rope);
            }
        }
    }

    /// What stands on the pole of a suspension beside its bracket: a surge arrester, and the disconnectors. `state` tells how a
    /// disconnector stands, by its place in [`Catenary::disconnectors`].
    pub fn fixtures(
        &self,
        index: usize,
        state: &dyn Fn(usize) -> Switch,
        origin: DVec3,
        detail: Detail,
    ) -> Vec<Shape> {
        let mut builder = Builder::new(origin);
        let held = &self.suspensions[index];
        let entry = &held.entry;
        let Some((pole, at)) = entry.pole.as_ref().zip(entry.at) else {
            return Vec::new();
        };
        let size = self.supports.pole(&pole.kind);
        let track = (at - pole.at).with_y(0.0).normalize_or(DVec3::Z);
        let along = DVec3::Y.cross(track);
        let foot = pole.at + DVec3::Y * entry.pole_lift;
        let sides = detail.sides(8, 5, 3);
        if let Some(drop) = entry.arrester {
            let height = size.top - 0.4 - drop;
            let base = foot + DVec3::Y * height + track * (0.5 * size.depth_at(height));
            for (which, out) in [0.25, 0.65].into_iter().enumerate() {
                let low = base + track * out;
                builder.insulator(
                    Material::Porcelain,
                    low,
                    low + DVec3::Y * 0.3,
                    0.05,
                    detail.sides(5, 3, 2),
                    sides,
                );
                // the horns lean away from each other
                let lean = track * if which == 0 { -0.18 } else { 0.18 };
                let horn = [
                    low + DVec3::Y * 0.3,
                    low + DVec3::Y * 0.42 - lean * 0.6,
                    low + DVec3::Y * 0.8 + lean,
                ];
                builder.rope(Material::Galvanised, &horn, 0.006, sides);
            }
            builder.bar(Material::Galvanised, base, base + track * 0.7, 0.05);
            if let Some(rope) = entry.rope {
                let lead = hanging_rope([base + track * 0.65 + DVec3::Y * 0.3, rope + along], 9.0, 60.0);
                builder.rope(Material::Wire(Substance::Copper, Wear::Worn), &lead, 0.005, sides);
            }
        }
        for (number, (file, item)) in self.disconnectors.iter().enumerate() {
            let on = if item.on.is_empty() {
                &item.from[1]
            } else {
                &item.on
            };
            if *file != held.file || item.card.is_empty() || *on != entry.head.name {
                continue;
            }
            let height = if item.height >= 0.0 {
                item.height
            } else {
                size.top + 0.45
            };
            let base = foot + DVec3::Y * (height - 0.35);
            let side = if item.other_side { -along } else { along };
            let posts = [-0.3, 0.3].map(|place| base + side * place);
            builder.bar(Material::Galvanised, base - side * 0.45, base + side * 0.45, 0.08);
            for post in posts {
                builder.insulator(
                    Material::Porcelain,
                    post,
                    post + DVec3::Y * 0.35,
                    0.07,
                    detail.sides(5, 3, 2),
                    sides,
                );
            }
            // the blade lies on both clamps, or stands up from the first one
            let from = posts[0] + DVec3::Y * 0.38;
            let to = match state(number) {
                Switch::Closed => posts[1] + DVec3::Y * 0.38,
                Switch::Open => from + DVec3::Y * 0.55 - side * 0.2,
                Switch::Earthed => from - track * 0.45 - DVec3::Y * 0.2,
            };
            builder.bar(Material::Wire(Substance::Copper, Wear::Worn), from, to, 0.03);
            // the rod down to its drive
            let drive = foot + track * -(0.5 * size.depth_at(1.2) + 0.08) + DVec3::Y * 1.2;
            builder.tube(Material::Galvanised, base - track * 0.15, drive, 0.015, sides);
            builder.level_block(Material::PaintedSteel, drive, along, [0.3, 0.22, 0.45]);
            if let Some(rope) = entry.rope {
                for (post, lead) in posts.into_iter().zip(item.leads) {
                    let ends = [post + DVec3::Y * 0.38, rope + along * lead.clamp(-20.0, 20.0)];
                    let lead = hanging_rope(ends, 9.0, 80.0);
                    builder.rope(Material::Wire(Substance::Copper, Wear::Worn), &lead, 0.006, sides);
                }
            }
        }
        builder.finish()
    }
}

impl RopeSpan {
    /// The points it hangs along.
    pub fn points(&self) -> Vec<DVec3> {
        hanging_rope(self.ends, self.hang[0], self.hang[1])
    }

    /// Its shape against an origin.
    pub fn shape(&self, origin: DVec3, detail: Detail) -> Vec<Shape> {
        let mut builder = Builder::new(origin);
        builder.rope(self.material, &self.points(), self.radius, detail.sides(6, 3, 3));
        builder.finish()
    }
}

impl RopeHolder {
    /// Its shape against an origin.
    pub fn shape(&self, origin: DVec3, detail: Detail) -> Vec<Shape> {
        let mut builder = Builder::new(origin);
        let hang = if self.insulated { 0.3 } else { 0.0 };
        let arm = self.rope - DVec3::Y * hang;
        let root = self.top.with_y(self.top.y.min(arm.y) - 0.15);
        builder.bar(Material::Galvanised, root, arm, 0.05);
        if self.insulated {
            builder.insulator(
                Material::Porcelain,
                arm,
                self.rope,
                0.06,
                detail.sides(5, 3, 2),
                detail.sides(8, 5, 3),
            );
        } else {
            builder.level_block(Material::Galvanised, self.rope, DVec3::X, [0.08, 0.08, 0.06]);
        }
        builder.finish()
    }
}
