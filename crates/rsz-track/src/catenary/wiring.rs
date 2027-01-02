// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_power.cpp
//! Makes a [`Circuit`] of spans, substations and disconnectors:
//!
//! - the spans of a chain are joined at their ends, and apart at a section insulator; chains are joined only by connectors,
//!   disconnectors and overlaps which aren't insulated;
//! - a substation goes in where a disconnector of a feeder leads to, otherwise with one cable to the nearest end of a span which
//!   names it. A sectioning cabin without such disconnectors, and a power source of the scenery, go into every part which names them;
//! - a power source of the scenery which has no place goes into every chain of those parts. In the original it goes in where the part is
//!   nearest to 0 0 0, which may be 17 km from its other end, and an engine there opens its main switch for want of voltage;
//! - the resistance of a span is that of its wires and of the track under it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rsz_core::glam::DVec3;

use super::circuit::{Breaker, Circuit, Feed, Resistances, root};
use super::entry::Switch;
use crate::num::clamp;

/// A closed disconnector, ohms.
const SWITCH: f64 = 5.0e-4;
/// Ends of the spans of an overlap nearer than that are joined, metres.
const BESIDE: f64 = 3.0;

/// The end of a span: the number of the span, and 0 or 1.
pub type SpanEnd = (usize, usize);

/// A span, as the circuit sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct SpanLoad {
    /// What feeds it.
    pub power: String,
    /// Its ends.
    pub ends: [DVec3; 2],
    /// The ends of other spans its ends are joined to.
    pub next: [Option<SpanEnd>; 2],
    /// The spans beside it, of an overlap which isn't insulated.
    pub parallel: Vec<usize>,
    /// Ohms for a metre, without the track.
    pub resistivity: f64,
    /// Where a section insulator is, as parts of its length from its first end.
    pub gap: Option<[f64; 2]>,
    /// The number of its chain.
    pub chain: Option<usize>,
}

impl Default for SpanLoad {
    fn default() -> Self {
        Self {
            power: String::new(),
            ends: [DVec3::ZERO; 2],
            next: [None; 2],
            parallel: Vec::new(),
            resistivity: 0.075e-3,
            gap: None,
            chain: None,
        }
    }
}

impl SpanLoad {
    fn gap(&self) -> Option<[f64; 2]> {
        self.gap.filter(|gap| gap[0] >= 0.0 && gap[1] > gap[0])
    }
}

/// Where the cable of a substation goes in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entrance {
    /// The end of a span.
    pub to: SpanEnd,
    /// How its disconnector stands.
    pub state: Switch,
    /// The outlet it comes from. None: right from the bus.
    pub outlet: Option<usize>,
}

/// A substation, as the circuit sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Supplier {
    /// What it gives.
    pub feed: Feed,
    /// Where it is.
    pub at: DVec3,
    /// A sectioning cabin: a bus without a source.
    pub cabin: bool,
    /// Without entrances it feeds each separate part of the line which names it, such as the two tracks of a line, not only the
    /// nearest one: a power source of the scenery, which can't say where its cables go.
    pub each_part: bool,
    /// Nobody said where it is: it feeds each chain of those parts right where that is, as such a source feeds each old wire which names it.
    pub placeless: bool,
    /// Where its cables go in. None: the nearest end of a span.
    pub entrances: Vec<Entrance>,
    /// The breakers of its outlets.
    pub outlets: Vec<Breaker>,
    /// The name of the breaker which opens with each of them, or nothing.
    pub partners: Vec<String>,
}

/// A disconnector or a connector between the ends of two spans.
#[derive(Clone, Debug, PartialEq)]
pub struct Bridge {
    /// Its name.
    pub name: String,
    /// The ends.
    pub ends: [SpanEnd; 2],
    /// How it stands.
    pub state: Switch,
    /// Of the cable between the ends, over that of the contacts, ohms.
    pub resistance: f64,
}

/// A circuit, and where the spans are in it.
#[derive(Clone, Debug, Default)]
pub struct Wiring {
    /// The circuit.
    pub circuit: Circuit,
    /// The branch of each span; of one with a section insulator that before it and that past it. None for what no source feeds.
    pub branches: Vec<[Option<usize>; 2]>,
    /// The gaps of the spans.
    gaps: Vec<Option<[f64; 2]>>,
}

impl Wiring {
    /// The branch and the place on it of a place along a span, 0 to 1. None where nothing feeds it.
    pub fn locate(&self, span: usize, along: f64) -> Option<(usize, f64)> {
        let along = clamp(along, 0.0, 1.0);
        let branches = self.branches.get(span)?;
        let Some([start, end]) = self.gaps[span].map(|gap| gap.map(|at| clamp(at, 0.0, 1.0))) else {
            return Some((branches[0]?, along));
        };
        if along < 0.5 * (start + end) {
            let place = if start > 1.0e-6 {
                (along / start).min(1.0)
            } else {
                1.0
            };
            Some((branches[0]?, place))
        } else {
            let place = if end < 1.0 - 1.0e-6 {
                ((along - end) / (1.0 - end)).max(0.0)
            } else {
                0.0
            };
            Some((branches[1]?, place))
        }
    }
}

struct Builder<'a> {
    spans: &'a [SpanLoad],
    suppliers: &'a [Supplier],
    bridges: &'a [Bridge],
    before: &'a Circuit,
    names: HashMap<&'a str, usize>,
    /// The ends of the spans which are one node, two for each span.
    parent: Vec<usize>,
    nodes: HashMap<usize, usize>,
    buses: HashMap<usize, usize>,
    outlets: HashMap<(usize, usize), usize>,
    /// The nearest end for a cable: by the substation, and for one which feeds every part by the part of the line as well.
    nearest: BTreeMap<(usize, usize), (f64, usize)>,
    /// More cables of the substations without a place: the end for each, by the substation and the chain.
    more: BTreeMap<(usize, usize), usize>,
    wiring: Wiring,
}

/// Makes the circuit. The breakers stand as those with the same names in the circuit `before` did.
pub fn wire(
    spans: &[SpanLoad],
    suppliers: &[Supplier],
    bridges: &[Bridge],
    resistances: Resistances,
    before: &Circuit,
) -> Wiring {
    let mut names = HashMap::new();
    for (index, supplier) in suppliers.iter().enumerate() {
        names.entry(&*supplier.feed.name).or_insert(index);
    }
    let mut builder = Builder {
        spans,
        suppliers,
        bridges,
        before,
        names,
        parent: (0..2 * spans.len()).collect(),
        nodes: HashMap::new(),
        buses: HashMap::new(),
        outlets: HashMap::new(),
        nearest: BTreeMap::new(),
        more: BTreeMap::new(),
        wiring: Wiring {
            circuit: Circuit::new(resistances),
            branches: vec![[None; 2]; spans.len()],
            gaps: spans.iter().map(SpanLoad::gap).collect(),
        },
    };
    if spans.is_empty() {
        return builder.wiring;
    }
    builder.join_ends();
    let branches = builder.lay_spans();
    builder.find_nearest();
    builder.find_more();
    builder.lay_outlets();
    builder.lay_cables();
    builder.lay_bridges();
    builder.keep_powered(&branches);
    builder.wiring
}

impl Builder<'_> {
    fn is_cabin(&self, power: &str) -> bool {
        self.names
            .get(power)
            .is_some_and(|index| self.suppliers[*index].cabin)
    }

    /// Whether spans which meet at an end are joined there.
    fn are_joined(&self, a: &SpanLoad, b: &SpanLoad) -> bool {
        if a.chain.is_some() || b.chain.is_some() {
            return a.chain == b.chain;
        }
        let one_supply = a.power == b.power || self.is_cabin(&a.power) || self.is_cabin(&b.power);
        one_supply || a.gap().is_some() || b.gap().is_some()
    }

    fn join(&mut self, a: usize, b: usize) {
        let (from, to) = (root(&mut self.parent, a), root(&mut self.parent, b));
        self.parent[from] = to;
    }

    fn join_ends(&mut self) {
        let spans = self.spans;
        for (index, span) in spans.iter().enumerate() {
            for (end, next) in span.next.iter().enumerate() {
                let Some((other, other_end)) = next.filter(|(other, _)| *other < spans.len()) else {
                    continue;
                };
                if self.are_joined(span, &spans[other]) {
                    self.join(2 * index + end, 2 * other + other_end);
                }
            }
            for other in span.parallel.iter().copied().filter(|other| *other < spans.len()) {
                let beside = &spans[other];
                let shorted = (span.chain.is_some() && beside.chain.is_some()) || span.power == beside.power;
                if other != index && shorted {
                    self.join_beside(index, other);
                }
            }
        }
    }

    /// The ends which are near each other, or the nearest ones where the poles of the two chains stand apart.
    fn join_beside(&mut self, a: usize, b: usize) {
        let mut nearest = (f64::MAX, 0, 0);
        let mut joined = false;
        for end in 0..2 {
            for other in 0..2 {
                let gap = self.spans[a].ends[end].distance(self.spans[b].ends[other]);
                if gap < BESIDE {
                    self.join(2 * a + end, 2 * b + other);
                    joined = true;
                }
                if gap < nearest.0 {
                    nearest = (gap, end, other);
                }
            }
        }
        if !joined {
            self.join(2 * a + nearest.1, 2 * b + nearest.2);
        }
    }

    fn node(&mut self, end: usize) -> usize {
        let top = root(&mut self.parent, end);
        *self
            .nodes
            .entry(top)
            .or_insert_with(|| self.wiring.circuit.add_node())
    }

    fn lay_spans(&mut self) -> Vec<[Option<usize>; 2]> {
        let rail = self.wiring.circuit.resistances.rail * 1.0e-3;
        let spans = self.spans;
        let lay = |(index, span): (usize, &SpanLoad)| {
            let length = span.ends[0].distance(span.ends[1]);
            let each = span.resistivity + rail;
            let Some(gap) = span.gap() else {
                // the nodes are numbered in the order of the original
                let end = self.node(2 * index + 1);
                let start = self.node(2 * index);
                let circuit = &mut self.wiring.circuit;
                return [Some(circuit.add_branch([start, end], length * each, None)), None];
            };
            let [before, after] = gap.map(|at| clamp(at, 0.0, 1.0));
            let edge = self.wiring.circuit.add_node();
            let start = self.node(2 * index);
            let first = self
                .wiring
                .circuit
                .add_branch([start, edge], length * before * each, None);
            let end = self.node(2 * index + 1);
            let edge = self.wiring.circuit.add_node();
            let rest = length * (1.0 - after) * each;
            [
                Some(first),
                Some(self.wiring.circuit.add_branch([edge, end], rest, None)),
            ]
        };
        spans.iter().enumerate().map(lay).collect()
    }

    fn is_bridge(&self, bridge: &Bridge) -> bool {
        bridge.ends.iter().all(|(span, _)| *span < self.spans.len())
    }

    fn find_nearest(&mut self) {
        // the parts of the line, whatever way the disconnectors stand
        let mut parts = self.parent.clone();
        let mut join = |a: usize, b: usize| {
            let (from, to) = (root(&mut parts, a), root(&mut parts, b));
            parts[from] = to;
        };
        for (index, span) in self.spans.iter().enumerate() {
            if span.gap().is_none() {
                join(2 * index, 2 * index + 1);
            }
        }
        for bridge in self.bridges.iter().filter(|bridge| self.is_bridge(bridge)) {
            let [a, b] = bridge.ends.map(|(span, end)| 2 * span + end);
            join(a, b);
        }
        for (index, span) in self.spans.iter().enumerate() {
            let Some(which) = self.names.get(&*span.power).copied() else {
                continue;
            };
            let supplier = &self.suppliers[which];
            if !supplier.entrances.is_empty() {
                continue;
            }
            // past a section insulator it is of another section
            let ends = if span.gap().is_some() { 1 } else { 2 };
            for (end, at) in span.ends.iter().take(ends).enumerate() {
                let item = 2 * index + end;
                let part = match supplier.cabin || supplier.each_part {
                    true => root(&mut parts, item),
                    false => 0,
                };
                let gap = at.distance(supplier.at);
                let nearest = self.nearest.entry((which, part)).or_insert((gap, item));
                if gap < nearest.0 {
                    *nearest = (gap, item);
                }
            }
        }
    }

    /// The chains a substation without a place feeds besides those its first cables go to: what they reach over closed disconnectors.
    fn find_more(&mut self) {
        let is_placeless = |which: usize| self.suppliers[which].placeless;
        let first = self.nearest.iter().filter(|((which, _), _)| is_placeless(*which));
        let first: Vec<(usize, usize)> = first.map(|((which, _), (_, end))| (*which, *end)).collect();
        if first.is_empty() {
            return;
        }
        let mut live = self.parent.clone();
        let mut join = |a: usize, b: usize| {
            let (from, to) = (root(&mut live, a), root(&mut live, b));
            live[from] = to;
        };
        for (index, _) in (self.spans.iter().enumerate()).filter(|(_, span)| span.gap().is_none()) {
            join(2 * index, 2 * index + 1);
        }
        let closed = |bridge: &&Bridge| bridge.state == Switch::Closed && self.is_bridge(bridge);
        for bridge in self.bridges.iter().filter(closed) {
            let [a, b] = bridge.ends.map(|(span, end)| 2 * span + end);
            join(a, b);
        }
        let has_cable: BTreeSet<_> = (first.iter())
            .map(|(which, end)| (*which, self.spans[end / 2].chain))
            .collect();
        let reached: BTreeSet<_> = (first.iter())
            .map(|(which, end)| (*which, root(&mut live, *end)))
            .collect();
        for (index, span) in self.spans.iter().enumerate() {
            let (Some(which), Some(chain)) = (self.names.get(&*span.power).copied(), span.chain) else {
                continue;
            };
            let end = 2 * index;
            if !has_cable.contains(&(which, Some(chain))) && reached.contains(&(which, root(&mut live, end)))
            {
                self.more.entry((which, chain)).or_insert(end);
            }
        }
    }

    fn lay_outlets(&mut self) {
        for (index, supplier) in self.suppliers.iter().enumerate() {
            for (outlet, breaker) in supplier.outlets.iter().enumerate() {
                let mut breaker = breaker.clone();
                let before = self.before.breakers();
                if let Some(old) = before.iter().rev().find(|old| old.name == breaker.name) {
                    breaker.state = old.state;
                    breaker.shorted = old.shorted;
                }
                let laid = self.wiring.circuit.add_breaker(breaker);
                self.outlets.insert((index, outlet), laid);
            }
        }
        for (index, supplier) in self.suppliers.iter().enumerate() {
            for (outlet, partner) in supplier.partners.iter().enumerate() {
                let Some(laid) = self.outlets.get(&(index, outlet)).filter(|_| !partner.is_empty()) else {
                    continue;
                };
                let breakers = self.wiring.circuit.breakers_mut();
                let found = breakers.iter().rposition(|breaker| breaker.name == *partner);
                breakers[*laid].partner = found.or(breakers[*laid].partner);
            }
        }
    }

    fn bus(&mut self, supplier: usize) -> usize {
        if let Some(bus) = self.buses.get(&supplier) {
            return *bus;
        }
        let bus = self.wiring.circuit.add_node();
        self.buses.insert(supplier, bus);
        let item = &self.suppliers[supplier];
        if !item.cabin {
            let mut feed = item.feed.clone();
            feed.node = bus;
            let before = self.before.feeds();
            if let Some(old) = before.iter().rev().find(|old| old.name == feed.name) {
                feed.breaker = old.breaker;
                feed.conducting = old.conducting;
            }
            self.wiring.circuit.add_feed(feed);
        }
        bus
    }

    fn cable(&mut self, supplier: usize, node: usize, outlet: Option<usize>) {
        let bus = self.bus(supplier);
        let resistances = &self.wiring.circuit.resistances;
        let resistance = if self.suppliers[supplier].cabin {
            resistances.cabin
        } else {
            resistances.feeder
        };
        let breaker = outlet.and_then(|outlet| self.outlets.get(&(supplier, outlet)).copied());
        self.wiring.circuit.add_branch([bus, node], resistance, breaker);
    }

    fn earth(&mut self, name: &str, node: usize) {
        self.wiring.circuit.add_feed(Feed {
            name: format!("earth:{name}"),
            node,
            voltage: 0.0,
            internal: SWITCH,
            recuperation: true,
            earth: true,
            ..Feed::default()
        });
    }

    fn lay_cables(&mut self) {
        let nearest = std::mem::take(&mut self.nearest).into_iter();
        let nearest = nearest.map(|((supplier, _), (_, end))| (supplier, end));
        let more = std::mem::take(&mut self.more).into_iter();
        for (supplier, end) in nearest.chain(more.map(|((supplier, _), end)| (supplier, end))) {
            let node = self.node(end);
            self.cable(supplier, node, Some(0));
        }
        let suppliers = self.suppliers;
        for (index, supplier) in suppliers.iter().enumerate() {
            for entrance in &supplier.entrances {
                let (span, end) = entrance.to;
                if span >= self.spans.len() {
                    continue;
                }
                let node = self.node(2 * span + end);
                match entrance.state {
                    Switch::Closed => self.cable(index, node, entrance.outlet),
                    Switch::Earthed => self.earth(&supplier.feed.name, node),
                    Switch::Open => {}
                }
            }
        }
    }

    fn lay_bridges(&mut self) {
        let bridges = self.bridges;
        for bridge in bridges {
            if !self.is_bridge(bridge) {
                continue;
            }
            let ends = bridge.ends.map(|(span, end)| self.node(2 * span + end));
            match bridge.state {
                Switch::Closed => {
                    self.wiring
                        .circuit
                        .add_branch(ends, SWITCH + bridge.resistance, None);
                }
                Switch::Earthed => self.earth(&bridge.name, ends[1]),
                Switch::Open => {}
            }
        }
    }

    /// Only parts with a source are in the circuit. A breaker which is open doesn't take the part behind it out: that has no
    /// voltage, which is something else.
    fn keep_powered(&mut self, branches: &[[Option<usize>; 2]]) {
        let circuit = &mut self.wiring.circuit;
        let open = |breaker: &mut Breaker| std::mem::take(&mut breaker.state.open);
        let was: Vec<bool> = circuit.breakers_mut().iter_mut().map(open).collect();
        circuit.settle();
        for (kept, laid) in self.wiring.branches.iter_mut().zip(branches) {
            let [before, after] = *laid;
            let is_powered =
                |branch: &usize, end: usize| circuit.is_powered(circuit.branches()[*branch].ends[end]);
            *kept = [
                before.filter(|branch| is_powered(branch, 0)),
                after.filter(|branch| is_powered(branch, 1)),
            ];
        }
        if was.contains(&true) {
            for (breaker, open) in circuit.breakers_mut().iter_mut().zip(was) {
                breaker.state.open = open;
            }
        }
    }
}
