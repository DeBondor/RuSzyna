// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_power_scene.cpp, world/catenary_scene.cpp
//! The current of the lines made by types: what a pantograph gets, what the substations give, breakers and disconnectors.
//!
//! A line which no substation of the scenery feeds, nor is joined to one which does, has its nominal voltage and nothing switches
//! it: most sceneries say nothing of what feeds their lines.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rsz_core::WireId;
use rsz_core::glam::DVec3;
use rsz_scenery::{Entry, Item, PowerSource, PowerSourceKind, WireMaterial};
use rsz_text::{Diagnostics, Location, Severity};
use serde::{Deserialize, Serialize};

use super::bypass::Cable;
use super::circuit::{Breaker, Breaking, Circuit, Feed, Resistances, Tripping, root};
use super::entry::{Condition, Disconnector, Switch};
use super::scene::Catenary;
use super::span::plan;
use super::wiring::{Bridge, Entrance, SpanEnd, SpanLoad, Supplier, Wiring, wire};
use crate::num::clamp;

/// Where a connector is, where the scenery doesn't say it, metres from the pole.
const CONNECTOR: f64 = 1.5;
/// How far across a connector goes, metres.
const REACH: f64 = 12.0;
/// The section of a cable between two disconnectors, mm²: two cables of aluminium of 500 mm². An assumption of the original.
const CABLE: f64 = 1000.0;
/// The most spans of one overlap.
const MOST_BESIDE: usize = 16;

/// What has changed in the supply since the scenery was loaded.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SupplyState {
    /// How the disconnectors stand which stand otherwise than at the start, by their place.
    pub switches: BTreeMap<u32, Switch>,
    /// The substations by name: their breaker, and whether the rectifier lets the current through.
    pub feeds: BTreeMap<String, (Breaking, bool)>,
    /// The breakers of the outlets by name, and whether the line behind was found shorted.
    pub breakers: BTreeMap<String, (Breaking, bool)>,
    /// The voltages of the last step at the nodes of the circuit, none after a disconnector was switched since.
    voltages: Vec<f64>,
    /// What the vehicles have drawn since then, by the branches: the current, and that times its place.
    draws: Vec<(u32, f64, f64)>,
}

/// What a vehicle draws from a branch.
#[derive(Clone, Copy, Debug, Default)]
struct Draw {
    current: f64,
    /// That times the place along the branch.
    at_end: f64,
}

/// The current of the lines.
#[derive(Clone, Debug)]
pub struct Supply {
    first_wire: usize,
    spans: Vec<SpanLoad>,
    /// The volts of the spans which no substation feeds.
    nominal: Vec<Option<f64>>,
    suppliers: Vec<Supplier>,
    /// The disconnectors: where each goes in at what, and whether that is the cable of a substation.
    places: Vec<Option<Place>>,
    connectors: Vec<Bridge>,
    switches: Vec<(String, Switch)>,
    initial: Vec<Switch>,
    wiring: Wiring,
    draws: Vec<Draw>,
    resistances: Resistances,
    stale: bool,
}

/// Where a disconnector is.
#[derive(Clone, Copy, Debug)]
enum Place {
    Bridge([SpanEnd; 2]),
    /// Of the supplier with that number, by that outlet.
    Cable(SpanEnd, usize, Option<usize>),
    /// The first end of a cable to the disconnector with that number, and the ohms of the cable. It is closed while both are.
    Bypass([SpanEnd; 2], usize, f64),
}

/// The chains joined with one another, and which of these have a source.
struct Groups {
    parent: Vec<usize>,
    fed: Vec<usize>,
}

impl Supply {
    /// Of the lines, and the power sources among the entries of the scenery which feed them.
    pub fn new<'a>(
        line: &Catenary,
        entries: impl IntoIterator<Item = &'a Entry>,
        resistances: Resistances,
        diagnostics: &Diagnostics,
    ) -> Self {
        let mut sources = HashMap::new();
        for entry in entries {
            if let Item::PowerSource(source) = &entry.item
                && let Some(name) = &source.node.name
            {
                sources.insert(name.to_string(), source);
            }
        }
        let spans = loads(line, &resistances);
        // the outlet each disconnector of a feeder belongs to
        let mut outlets = HashMap::new();
        let mut used: BTreeSet<&str> = spans.iter().map(|span| &*span.power).collect();
        for (_, station) in &line.substations {
            for (index, outlet) in station.outlets.iter().enumerate() {
                if !outlet.disconnector.is_empty() {
                    let owner = (&*station.head.name, index);
                    outlets.entry(&*outlet.disconnector).or_insert(owner);
                    used.insert(&station.head.name);
                }
            }
        }
        let suppliers: Vec<Supplier> = (used.iter())
            .filter_map(|name| supplier(line, name).or_else(|| of_scenery(name, sources.get(*name)?)))
            .collect();
        let numbers: HashMap<&str, usize> = suppliers
            .iter()
            .enumerate()
            .map(|(index, item)| (&*item.feed.name, index))
            .collect();
        let cables = line.bypass_cables(diagnostics);
        let place = |(index, (file, item)): (usize, &(usize, Disconnector))| {
            let place = if let Some(Cable::Other(other)) = cables[index] {
                return line.bypass(index, other, resistances.aluminium, diagnostics);
            } else if cables[index] == Some(Cable::Nothing) {
                return None;
            } else if item.is_feeder() {
                line.end_at(*file, &item.from).map(|from| {
                    let outlet = outlets.get(&*item.head.name);
                    let owner = outlet.map_or(&*spans[from.0].power, |(owner, _)| owner);
                    let number = numbers.get(owner).copied().unwrap_or(usize::MAX);
                    Place::Cable(from, number, outlet.map(|(_, outlet)| *outlet))
                })
            } else {
                line.ends_of(*file, item).map(Place::Bridge)
            };
            if place.is_none() {
                let at = Location::new(line.files[*file].as_str(), 0);
                let name = &item.head.name;
                let message = match item.from == item.to {
                    true => format!(
                        "disconnector \"{name}\" goes from \"{}\" to itself with no section insulator there, it does nothing",
                        item.from[1]
                    ),
                    false => {
                        format!("disconnector \"{name}\" points at a chain or a suspension which isn't there")
                    }
                };
                diagnostics.report(Severity::Error, at, message);
            }
            place
        };
        let places: Vec<_> = line.disconnectors.iter().enumerate().map(place).collect();
        let connectors = line.connectors();
        let nominal = nominal(line, &spans, &suppliers, &places, &connectors);
        let named = |(_, item): &(usize, Disconnector)| (item.head.name.clone(), item.state);
        let switches: Vec<_> = line.disconnectors.iter().map(named).collect();
        let mut supply = Self {
            first_wire: line.first_wire,
            spans,
            nominal,
            suppliers,
            places,
            connectors,
            initial: switches.iter().map(|(_, state)| *state).collect(),
            switches,
            wiring: Wiring::default(),
            draws: Vec::new(),
            resistances,
            stale: true,
        };
        supply.rewire();
        let cut = supply.cut_off();
        if cut > 0 {
            let message = format!(
                "{cut} of {} spans of the overhead line are cut off from their substation and have no voltage",
                supply.spans.len()
            );
            diagnostics.report(Severity::Info, Location::new("", 0), message);
        }
        supply
    }

    /// How many spans have no voltage: a substation feeds their line, but nothing gets to them as the disconnectors stand.
    pub fn cut_off(&self) -> usize {
        let spans = self.nominal.iter().zip(&self.wiring.branches);
        spans
            .filter(|(nominal, branches)| nominal.is_none() && branches.iter().all(Option::is_none))
            .count()
    }

    fn rewire(&mut self) {
        let mut suppliers = self.suppliers.clone();
        let mut bridges = Vec::new();
        for (place, (name, state)) in self.places.iter().zip(&self.switches) {
            match *place {
                Some(Place::Bridge(ends)) => bridges.push(Bridge {
                    name: name.clone(),
                    ends,
                    state: *state,
                    resistance: 0.0,
                }),
                Some(Place::Bypass([a, b], other, resistance)) => {
                    let (other_name, other_state) = &self.switches[other];
                    let both = [*state, *other_state];
                    bridges.push(Bridge {
                        name: format!("{name}-{other_name}"),
                        ends: [a, b],
                        state: match both {
                            [Switch::Closed, Switch::Closed] => Switch::Closed,
                            _ => Switch::Open,
                        },
                        resistance,
                    });
                    // an earthed one shorts its own side
                    for (name, state, ends) in [(name, state, [b, a]), (other_name, other_state, [a, b])] {
                        if *state == Switch::Earthed {
                            bridges.push(Bridge {
                                name: name.clone(),
                                ends,
                                state: *state,
                                resistance: 0.0,
                            });
                        }
                    }
                }
                Some(Place::Cable(to, owner, outlet)) => {
                    if let Some(owner) = suppliers.get_mut(owner) {
                        owner.entrances.push(Entrance {
                            to,
                            state: *state,
                            outlet,
                        });
                    }
                }
                None => {}
            }
        }
        bridges.extend(self.connectors.iter().cloned());
        let before = std::mem::take(&mut self.wiring.circuit);
        self.wiring = wire(&self.spans, &suppliers, &bridges, self.resistances, &before);
        self.draws = vec![Draw::default(); self.wiring.circuit.branches().len()];
        self.stale = false;
    }

    /// Ends a step of the physics, seconds: what was drawn in it is the load of the next one.
    pub fn update(&mut self, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        if self.stale {
            self.rewire();
        }
        let circuit = &mut self.wiring.circuit;
        if circuit.feeds().is_empty() {
            return;
        }
        circuit.clear_loads();
        for (branch, draw) in self.draws.iter_mut().enumerate() {
            let draw = std::mem::take(draw);
            if draw.current != 0.0 {
                circuit.add_load(branch, draw.current, draw.at_end / draw.current);
            }
        }
        circuit.solve(dt);
    }

    /// The voltage a vehicle gets which draws so many amperes at a place along a wire, 0 to 1; a negative current it gives back.
    /// None for a wire which isn't of these lines: [`crate::Wires::voltage`] knows it.
    pub fn voltage(&mut self, wire: WireId, along: f64, current: f64) -> Option<f64> {
        let span = wire.index().checked_sub(self.first_wire)?;
        if let Some(volts) = self.nominal.get(span)? {
            return Some(*volts);
        }
        // behind an open disconnector, or past a section insulator, there may be nothing
        let Some((branch, position)) = self.wiring.locate(span, along) else {
            return Some(0.0);
        };
        if let Some(draw) = self.draws.get_mut(branch).filter(|_| current.is_finite()) {
            draw.current += current;
            draw.at_end += current * position;
        }
        Some(self.wiring.circuit.voltage_at(branch, position, current))
    }

    /// Switches the disconnectors with a name, as an event does. Tells whether there is one.
    pub fn switch(&mut self, name: &str, state: Switch) -> bool {
        let mut found = false;
        for item in self
            .switches
            .iter_mut()
            .filter(|item| item.0.eq_ignore_ascii_case(name))
        {
            self.stale |= item.1 != state;
            item.1 = state;
            found = true;
        }
        found
    }

    /// How a disconnector stands, by its place in [`Catenary::disconnectors`].
    pub fn switch_state(&self, index: usize) -> Option<Switch> {
        self.switches.get(index).map(|(_, state)| *state)
    }

    /// How the disconnector with a name stands: the first of them, as all of a name are switched together.
    pub fn state_of(&self, name: &str) -> Option<Switch> {
        let mut named = self
            .switches
            .iter()
            .filter(|item| item.0.eq_ignore_ascii_case(name));
        named.next().map(|(_, state)| *state)
    }

    /// A substation: its current, its voltage and its breaker.
    pub fn feed(&self, name: &str) -> Option<&Feed> {
        let feeds = self.wiring.circuit.feeds();
        (feeds.iter().find(|feed| feed.name == name))
            .or_else(|| feeds.iter().find(|feed| feed.name.eq_ignore_ascii_case(name)))
    }

    /// The breaker of an outlet, `substation.outlet`.
    pub fn breaker(&self, name: &str) -> Option<&Breaker> {
        self.wiring
            .circuit
            .breakers()
            .iter()
            .find(|breaker| breaker.name == name)
    }

    /// The circuit, for a look at it.
    pub fn circuit(&self) -> &Circuit {
        &self.wiring.circuit
    }

    /// Whether a wire has the nominal voltage of its chain, as no substation feeds it.
    pub fn is_nominal(&self, wire: WireId) -> bool {
        let span = wire.index().checked_sub(self.first_wire);
        span.and_then(|span| self.nominal.get(span))
            .is_some_and(Option::is_some)
    }

    /// The name of the substation which feeds the part of the line a wire is in, and whether that part is joined to the rails.
    pub fn part(&mut self, wire: WireId, along: f64) -> Option<(String, bool)> {
        if self.stale {
            self.rewire();
        }
        let span = wire.index().checked_sub(self.first_wire)?;
        let (branch, _) = self.wiring.locate(span, along)?;
        let circuit = &mut self.wiring.circuit;
        circuit.settle();
        let node = circuit.branches()[branch].ends[0];
        Some((circuit.feed_name(node)?.to_owned(), circuit.is_earthed(node)))
    }

    /// What has changed since the scenery was loaded.
    pub fn save(&self) -> SupplyState {
        let circuit = &self.wiring.circuit;
        let switches = self.switches.iter().zip(&self.initial).enumerate();
        let quiet = |state: &Breaking| !state.open && state.trips == 0;
        SupplyState {
            switches: switches
                .filter(|(_, ((_, state), initial))| state != *initial)
                .map(|(index, ((_, state), _))| (index as u32, *state))
                .collect(),
            feeds: (circuit.feeds().iter())
                .filter(|feed| !feed.earth && !(quiet(&feed.breaker) && feed.conducting))
                .map(|feed| (feed.name.clone(), (feed.breaker, feed.conducting)))
                .collect(),
            breakers: (circuit.breakers().iter())
                .filter(|breaker| !quiet(&breaker.state) || breaker.shorted)
                .map(|breaker| (breaker.name.clone(), (breaker.state, breaker.shorted)))
                .collect(),
            voltages: match self.stale {
                true => Vec::new(),
                false => circuit.voltages().to_vec(),
            },
            draws: (self.draws.iter().enumerate())
                .filter(|(_, draw)| !self.stale && draw.current != 0.0)
                .map(|(branch, draw)| (branch as u32, draw.current, draw.at_end))
                .collect(),
        }
    }

    /// Puts back what [`Supply::save`] gave.
    pub fn restore(&mut self, state: &SupplyState) {
        for (index, (item, initial)) in self.switches.iter_mut().zip(&self.initial).enumerate() {
            item.1 = state.switches.get(&(index as u32)).copied().unwrap_or(*initial);
        }
        self.rewire();
        for feed in self
            .wiring
            .circuit
            .feeds_mut()
            .iter_mut()
            .filter(|feed| !feed.earth)
        {
            let kept = state.feeds.get(&feed.name).copied();
            (feed.breaker, feed.conducting) = kept.unwrap_or((Breaking::default(), true));
        }
        for breaker in self.wiring.circuit.breakers_mut() {
            let kept = state.breakers.get(&breaker.name).copied();
            (breaker.state, breaker.shorted) = kept.unwrap_or_default();
        }
        self.wiring.circuit.set_voltages(&state.voltages);
        for (branch, current, at_end) in &state.draws {
            let sound = current.is_finite() && at_end.is_finite();
            if let Some(draw) = self.draws.get_mut(*branch as usize).filter(|_| sound) {
                *draw = Draw {
                    current: *current,
                    at_end: *at_end,
                };
            }
        }
    }
}

/// The spans with contact wires as the circuit sees them, in the order of their wires.
fn loads(line: &Catenary, resistances: &Resistances) -> Vec<SpanLoad> {
    let electric = || {
        line.spans
            .iter()
            .enumerate()
            .filter(|(_, span)| span.wire.is_some())
    };
    // the spans which are beside each other, all of those joined that way
    let mut parent: Vec<usize> = (0..line.spans.len()).collect();
    for (index, span) in electric() {
        if let Some(beside) = span.beside {
            let (from, to) = (root(&mut parent, index), root(&mut parent, beside));
            parent[from] = to;
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, _) in electric() {
        groups.entry(root(&mut parent, index)).or_default().push(index);
    }
    electric()
        .map(|(index, span)| {
            let chain = &line.chains[span.chain];
            let traction = &span.traction;
            let ends = traction.contact;
            let wire = |number: Option<usize>| {
                let span = number.and_then(|number| *chain.spans.get(number)?);
                span.and_then(|span| line.spans[span].wire)
            };
            let before = wire(span.number.checked_sub(1)).map(|span| (span, 1));
            let after = wire(Some(span.number + 1)).map(|span| (span, 0));
            let group = groups
                .get(&root(&mut parent, index))
                .map_or(&[][..], Vec::as_slice);
            let beside = group
                .iter()
                .filter(|other| line.spans[**other].chain != span.chain && line.is_shorted(index, **other));
            let level = plan(ends[0], ends[1]);
            SpanLoad {
                power: line.source_name(&traction.supply),
                ends,
                next: [before, after],
                parallel: beside
                    .take(MOST_BESIDE)
                    .filter_map(|other| line.spans[*other].wire)
                    .collect(),
                resistivity: resistivity(line, span.chain, traction, resistances),
                gap: (traction.contact_gap.filter(|_| level > 1e-3))
                    .map(|gap| gap.map(|at| clamp(at / level, 0.0, 1.0))),
                chain: Some(span.chain),
            }
        })
        .collect()
}

/// The wires of a span side by side, ohms for a metre.
fn resistivity(
    line: &Catenary,
    chain: usize,
    span: &rsz_scenery::Traction,
    resistances: &Resistances,
) -> f64 {
    if let Some(kind) = line.line_type(&line.chains[chain].entry) {
        let aluminium = span.material == WireMaterial::Aluminium;
        let metal = |copper: f64| if aluminium { resistances.aluminium } else { copper };
        let contact = kind.contacts as f64 * kind.contact.area * 1.0e6 / metal(resistances.contact);
        let messenger = kind.messengers as f64 * kind.messenger.area * 1.0e6 / metal(resistances.copper);
        if contact + messenger > 0.0 {
            return 1.0 / (contact + messenger);
        }
    }
    if span.resistivity > 0.0 {
        span.resistivity
    } else {
        0.075e-3
    }
}

/// A substation of the lines.
fn supplier(line: &Catenary, name: &str) -> Option<Supplier> {
    let (_, station) = line
        .substations
        .iter()
        .find(|(_, station)| station.head.name == name)?;
    let outlet = |outlet: &super::entry::Outlet| Breaker {
        name: format!("{name}.{}", outlet.name),
        tripping: Tripping {
            current: station.trip(outlet),
            reclose: outlet.reclose,
            repeats: outlet.repeat,
            lockout: outlet.lockout,
        },
        ..Breaker::default()
    };
    Some(Supplier {
        feed: Feed {
            name: name.to_owned(),
            voltage: station.voltage,
            internal: station.internal,
            recuperation: station.recuperation,
            ..Feed::default()
        },
        at: station.at,
        cabin: station.cabin,
        each_part: false,
        placeless: false,
        entrances: Vec::new(),
        outlets: station.outlets.iter().map(outlet).collect(),
        partners: station
            .outlets
            .iter()
            .map(|outlet| outlet.partner.clone())
            .collect(),
    })
}

/// A power source of the scenery which a chain names.
fn of_scenery(name: &str, source: &PowerSource) -> Option<Supplier> {
    Some(Supplier {
        feed: Feed {
            name: name.to_owned(),
            voltage: source.nominal_voltage,
            internal: source.internal_resistance,
            recuperation: source.kind == PowerSourceKind::Recuperation,
            tripping: Tripping {
                current: source.max_current,
                reclose: source.fast_breaker_time,
                repeats: source.fast_breaker_repeats,
                lockout: source.slow_breaker_time,
            },
            ..Feed::default()
        },
        at: source.position,
        cabin: source.kind == PowerSourceKind::Section,
        each_part: true,
        placeless: source.position == DVec3::ZERO && source.kind != PowerSourceKind::Section,
        ..Supplier::default()
    })
}

impl Groups {
    fn join(&mut self, a: Option<usize>, b: Option<usize>) {
        if let (Some(a), Some(b)) = (a, b) {
            let (from, to) = (root(&mut self.parent, a), root(&mut self.parent, b));
            self.parent[from] = to;
        }
    }
}

/// The voltage of the chain for every span which no substation feeds, nor anything joined to it whatever way the disconnectors
/// stand.
fn nominal(
    line: &Catenary,
    spans: &[SpanLoad],
    suppliers: &[Supplier],
    places: &[Option<Place>],
    connectors: &[Bridge],
) -> Vec<Option<f64>> {
    let mut groups = Groups {
        parent: (0..line.chains.len()).collect(),
        fed: Vec::new(),
    };
    let names: BTreeSet<&str> = suppliers.iter().map(|supplier| &*supplier.feed.name).collect();
    for place in places.iter().flatten() {
        match place {
            Place::Bridge([(a, _), (b, _)]) | Place::Bypass([(a, _), (b, _)], ..) => {
                groups.join(spans[*a].chain, spans[*b].chain)
            }
            Place::Cable((span, _), owner, _) if *owner < suppliers.len() => {
                groups.fed.extend(spans[*span].chain);
            }
            Place::Cable(..) => {}
        }
    }
    for connector in connectors {
        let [(a, _), (b, _)] = connector.ends;
        groups.join(spans[a].chain, spans[b].chain);
    }
    for span in spans {
        for other in &span.parallel {
            groups.join(span.chain, spans[*other].chain);
        }
        if names.contains(&*span.power) {
            groups.fed.extend(span.chain);
        }
    }
    let fed: BTreeSet<usize> = std::mem::take(&mut groups.fed)
        .into_iter()
        .map(|chain| root(&mut groups.parent, chain))
        .collect();
    let electric = line.spans.iter().filter(|span| span.wire.is_some());
    electric
        .map(|span| {
            let volts = span.traction.nominal_voltage;
            (!fed.contains(&root(&mut groups.parent, span.chain))).then_some(volts)
        })
        .collect()
}

impl Catenary {
    /// The end of a span with a contact wire at a point of a chain: of the one which begins there, or else of the one which ends.
    fn end_at(&self, file: usize, place: &[String; 2]) -> Option<SpanEnd> {
        let chain = self.chain_names.get(&(file, place[0].clone()))?;
        let chain = &self.chains[*chain];
        let point = chain.entry.point_of(&place[1])?;
        let wire = |number: usize| self.spans[(*chain.spans.get(number)?)?].wire;
        let before = || Some((wire(point.checked_sub(1)?)?, 1));
        wire(point).map(|span| (span, 0)).or_else(before)
    }

    /// The cable from a disconnector to another one. None, and it is told, where an end of it leads nowhere.
    fn bypass(&self, a: usize, b: usize, aluminium: f64, diagnostics: &Diagnostics) -> Option<Place> {
        let end = |index: usize| {
            let (file, item) = &self.disconnectors[index];
            let at = self.end_at(*file, &item.from);
            let chain = self.chain_names.get(&(*file, item.from[0].clone()));
            let place = chain.and_then(|chain| {
                let chain = &self.chains[*chain];
                self.place(chain, chain.entry.point_of(&item.from[1])?)
            });
            let found = at.zip(place);
            if found.is_none() {
                let message = format!(
                    "disconnector \"{}\" points at a chain or a suspension which isn't there",
                    item.head.name
                );
                diagnostics.report(
                    Severity::Error,
                    Location::new(self.files[*file].as_str(), 0),
                    message,
                );
            }
            found
        };
        let ((a, from), (to_end, to)) = (end(a)?, end(b)?);
        let length = plan(from.contact, to.contact);
        Some(Place::Bypass([a, to_end], b, length * aluminium / CABLE))
    }

    /// Both places of a disconnector.
    fn ends_of(&self, file: usize, item: &Disconnector) -> Option<[SpanEnd; 2]> {
        if item.from != item.to {
            return Some([self.end_at(file, &item.from)?, self.end_at(file, &item.to)?]);
        }
        // from a point to itself: over the section insulator beside it
        let chain = &self.chains[*self.chain_names.get(&(file, item.from[0].clone()))?];
        let point = chain.entry.point_of(&item.from[1])?;
        let insulated = |number: &usize| {
            let mut places = chain
                .entry
                .insulators
                .iter()
                .map(|item| chain.entry.point_of(&item.after));
            places.any(|place| place == Some(*number))
        };
        let number = [Some(point), point.checked_sub(1)]
            .into_iter()
            .flatten()
            .find(insulated)?;
        let span = self.spans[(*chain.spans.get(number)?)?].wire?;
        Some([(span, 0), (span, 1)])
    }

    /// The side of a span a place is on: of its section insulator, or of its middle.
    fn side_at(&self, span: usize, at: DVec3) -> usize {
        let traction = &self.spans[span].traction;
        let [a, b] = traction.contact;
        let run = (b - a).with_y(0.0);
        let length = run.length().max(1e-3);
        let along = (at - a).dot(run) / length;
        let middle = traction
            .contact_gap
            .map_or(0.5 * length, |gap| 0.5 * (gap[0] + gap[1]));
        usize::from(along >= middle)
    }

    /// The connectors between chains, right or by a feeder.
    pub(super) fn connectors(&self) -> Vec<Bridge> {
        let mut bridges = Vec::new();
        let mut feeders: BTreeMap<(usize, &str), Vec<SpanEnd>> = BTreeMap::new();
        let bridge = |ends| Bridge {
            name: "connection".to_owned(),
            ends,
            state: Switch::Closed,
            resistance: 0.0,
        };
        for chain in &self.chains {
            if chain.entry.condition != Condition::Whole {
                continue;
            }
            for connection in &chain.entry.connections {
                let Some((here, at)) = self.connector_place(chain, connection) else {
                    continue;
                };
                let Some(wire) = self.spans[here].wire else {
                    continue;
                };
                let from = (wire, self.side_at(here, at));
                if connection.feeder {
                    feeders
                        .entry((chain.file, &connection.other))
                        .or_default()
                        .push(from);
                    continue;
                }
                let other = self.chain_names.get(&(chain.file, connection.other.clone()));
                let there = other.and_then(|other| self.nearest_span(&self.chains[*other].spans, at));
                if let Some((span, wire)) = there.and_then(|span| Some((span, self.spans[span].wire?)))
                    && span != here
                {
                    bridges.push(bridge([from, (wire, self.side_at(span, at))]));
                }
            }
        }
        // those at one feeder are joined by it
        for ends in feeders.values() {
            bridges.extend(ends.windows(2).map(|two| bridge([two[0], two[1]])));
        }
        bridges
    }

    /// The span a connector is in, and its place on the contact wire.
    pub(super) fn connector_place(
        &self,
        chain: &super::scene::Strung,
        connection: &super::entry::Connection,
    ) -> Option<(usize, DVec3)> {
        let point = chain.entry.point_of(&connection.after)?;
        let span = (*chain.spans.get(point)?)?;
        let [a, b] = self.spans[span].traction.contact;
        let level = plan(a, b);
        let t = clamp(connection.at.unwrap_or(CONNECTOR) / level.max(1e-3), 0.0, 1.0);
        Some((span, a + (b - a) * t))
    }

    /// The span of a chain which passes nearest to a place, square to it.
    pub(super) fn nearest_span(&self, spans: &[Option<usize>], at: DVec3) -> Option<usize> {
        let across = |span: usize| {
            let [a, b] = self.spans[span].traction.contact;
            let run = (b - a).with_y(0.0);
            let t = (at - a).dot(run) / run.length_squared().max(1e-6);
            let off = (at - (a + (b - a) * t)).with_y(0.0).length();
            ((0.0..=1.0).contains(&t) && off < REACH).then_some(off)
        };
        let near = spans
            .iter()
            .flatten()
            .filter_map(|span| Some((across(*span)?, *span)));
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, span)| span)
    }
}
