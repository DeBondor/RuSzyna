// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_power.cpp
//! The direct-current circuit of a line: nodes joined by branches with resistance, substations as sources with an inner
//! resistance and a rectifier, vehicles as loads, and fast breakers.
//!
//! It falls apart into islands. Each is solved by itself with an `LDLt` factorisation within a narrow envelope, as a line is mostly
//! chains; it is factorised again only when a source or a breaker changes, and otherwise a step costs a walk along the nodes.

use rsz_text::{Files, decode};
use serde::{Deserialize, Serialize};

use super::read::number;
use crate::num::clamp;

/// The least resistance of a branch, ohms: a joint without any would spoil the numbers.
const LEAST: f64 = 1.0e-4;

/// Resistances which aren't those of a type.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resistances {
    /// Of the track, the way back, ohms for a kilometre.
    pub rail: f64,
    /// From a substation to the line, ohms.
    pub feeder: f64,
    /// From a sectioning cabin to the line, ohms.
    pub cabin: f64,
    /// From a node to the rails, siemens, so that a part without a source has a voltage at all.
    pub leakage: f64,
    /// Volts over which braking vehicles don't give energy back.
    pub regeneration_limit: f64,
    /// Of the metals, ohms for a metre of a square millimetre: the copper of contact wires.
    pub contact: f64,
    /// That of copper ropes.
    pub copper: f64,
    /// Aluminium.
    pub aluminium: f64,
}

impl Default for Resistances {
    fn default() -> Self {
        Self {
            rail: 0.015,
            feeder: 0.005,
            cabin: 0.002,
            leakage: 1.0e-9,
            regeneration_limit: 3900.0,
            contact: 0.0182,
            copper: 0.0179,
            aluminium: 0.0287,
        }
    }
}

impl Resistances {
    /// Reads `data/traction_power.txt`, if there is one: `<name> <value>` a line.
    pub fn read(files: &dyn Files, name: &str) -> Self {
        let mut read = Self::default();
        let Ok(file) = files.open(name) else {
            return read;
        };
        for line in decode(file.as_slice()).lines() {
            let mut words = line.split("//").next().unwrap_or_default().split_whitespace();
            let key = words.next().unwrap_or_default();
            let Some(value) = words.next().and_then(number).filter(|value| *value >= 0.0) else {
                continue;
            };
            match key {
                "rail" => read.rail = value,
                "feeder" => read.feeder = value,
                "cabin" => read.cabin = value,
                "leakage" => read.leakage = value.max(1.0e-12),
                "regen_limit" => read.regeneration_limit = value,
                "copper_contact" => read.contact = value,
                "copper_rope" => read.copper = value,
                "aluminium" => read.aluminium = value,
                _ => {}
            }
        }
        read
    }
}

/// How a fast breaker works.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tripping {
    /// Amperes at which it opens. 0: never by itself.
    pub current: f64,
    /// Seconds until it closes again.
    pub reclose: f64,
    /// How many times it does so before it stays open for longer.
    pub repeats: i32,
    /// Seconds it stays open then.
    pub lockout: f64,
}

impl Default for Tripping {
    fn default() -> Self {
        Self {
            current: 0.0,
            reclose: 1.0,
            repeats: 3,
            lockout: 60.0,
        }
    }
}

/// How a fast breaker stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Breaking {
    /// It is open.
    pub open: bool,
    /// It has tried to close too often, and stays open for longer.
    pub locked: bool,
    /// Seconds since it opened or closed.
    pub timer: f64,
    /// How many times in a row it has opened.
    pub trips: i32,
}

/// A substation, or a place joined to the rails.
#[derive(Clone, Debug, PartialEq)]
pub struct Feed {
    /// Its name.
    pub name: String,
    /// Its bus.
    pub node: usize,
    /// Volts without a load.
    pub voltage: f64,
    /// Its inner resistance, ohms.
    pub internal: f64,
    /// It takes energy back.
    pub recuperation: bool,
    /// No substation: a joint to the rails.
    pub earth: bool,
    /// Its own breaker.
    pub tripping: Tripping,
    /// How that stands.
    pub breaker: Breaking,
    /// Its rectifier lets the current through.
    pub conducting: bool,
    /// Amperes into the line.
    pub current: f64,
    /// Volts on its bus.
    pub output: f64,
}

impl Default for Feed {
    fn default() -> Self {
        Self {
            name: String::new(),
            node: usize::MAX,
            voltage: 3300.0,
            internal: 0.2,
            recuperation: false,
            earth: false,
            tripping: Tripping::default(),
            breaker: Breaking::default(),
            conducting: true,
            current: 0.0,
            output: 0.0,
        }
    }
}

/// The fast breaker of an outlet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Breaker {
    /// `substation.outlet`.
    pub name: String,
    /// How it works.
    pub tripping: Tripping,
    /// How it stands.
    pub state: Breaking,
    /// The one which opens with it.
    pub partner: Option<usize>,
    /// The last test of the line found it joined to the rails, so it stayed open.
    pub shorted: bool,
    /// Amperes from the bus to the line.
    pub current: f64,
}

/// A piece of the line, or a cable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Branch {
    /// Its nodes.
    pub ends: [usize; 2],
    /// Ohms.
    pub resistance: f64,
    /// Its breaker. While that is open the branch isn't there.
    pub breaker: Option<usize>,
    /// Amperes the vehicles draw from it. Negative: they give energy back.
    pub load: f64,
    /// How much of that goes to its second end.
    pub load_end: f64,
}

/// A part of the circuit joined by branches.
#[derive(Clone, Debug, Default)]
struct Island {
    nodes: Vec<usize>,
    feeds: Vec<usize>,
    factors: Option<Factors>,
    /// The part of the energy given back it took.
    taken: f64,
}

/// The factorised conductances of an island.
#[derive(Clone, Debug)]
struct Factors {
    /// The place in the factors of each node of the island.
    position: Vec<usize>,
    /// The node of the circuit of each place.
    node: Vec<usize>,
    /// The first column of each row, and where the row begins.
    first: Vec<usize>,
    start: Vec<usize>,
    /// The branches, the later place first, and their conductances.
    links: Vec<(usize, usize, f64)>,
    value: Vec<f64>,
    /// How the feeds stood when it was worked out: open, conducting.
    pattern: Vec<(bool, bool)>,
}

/// A direct-current circuit.
#[derive(Clone, Debug, Default)]
pub struct Circuit {
    /// Its resistances.
    pub resistances: Resistances,
    branches: Vec<Branch>,
    feeds: Vec<Feed>,
    breakers: Vec<Breaker>,
    voltages: Vec<f64>,
    /// Whether the islands are those of the branches.
    settled: bool,
    islands: Vec<Island>,
    /// The island of each node, and its number there.
    home: Vec<(usize, usize)>,
    joined: Vec<Vec<usize>>,
}

impl Circuit {
    /// An empty one.
    pub fn new(resistances: Resistances) -> Self {
        Self {
            resistances,
            ..Self::default()
        }
    }

    /// Adds a node.
    pub fn add_node(&mut self) -> usize {
        self.voltages.push(0.0);
        self.settled = false;
        self.voltages.len() - 1
    }

    /// Adds a branch between two nodes.
    pub fn add_branch(&mut self, ends: [usize; 2], resistance: f64, breaker: Option<usize>) -> usize {
        self.branches.push(Branch {
            ends,
            resistance: resistance.max(LEAST),
            breaker,
            load: 0.0,
            load_end: 0.0,
        });
        self.settled = false;
        self.branches.len() - 1
    }

    /// Adds a source.
    pub fn add_feed(&mut self, mut feed: Feed) -> usize {
        feed.internal = feed.internal.max(LEAST);
        self.feeds.push(feed);
        self.settled = false;
        self.feeds.len() - 1
    }

    /// Adds a breaker for branches to name.
    pub fn add_breaker(&mut self, breaker: Breaker) -> usize {
        self.breakers.push(breaker);
        self.settled = false;
        self.breakers.len() - 1
    }

    /// How many nodes there are.
    pub fn nodes(&self) -> usize {
        self.voltages.len()
    }

    /// The branches.
    pub fn branches(&self) -> &[Branch] {
        &self.branches
    }

    /// The sources.
    pub fn feeds(&self) -> &[Feed] {
        &self.feeds
    }

    /// The breakers of the outlets.
    pub fn breakers(&self) -> &[Breaker] {
        &self.breakers
    }

    /// The breakers, to be changed. The circuit is split anew at the next step.
    pub fn breakers_mut(&mut self) -> &mut [Breaker] {
        self.settled = false;
        &mut self.breakers
    }

    /// The sources, to be changed.
    pub fn feeds_mut(&mut self) -> &mut [Feed] {
        self.settled = false;
        &mut self.feeds
    }

    /// Puts a load on a branch for the next step, amperes, at a place from its first end (0) to the second one (1).
    pub fn add_load(&mut self, branch: usize, current: f64, position: f64) {
        if let Some(branch) = self.branches.get_mut(branch) {
            branch.load += current;
            branch.load_end += current * clamp(position, 0.0, 1.0);
        }
    }

    /// Takes all the loads off.
    pub fn clear_loads(&mut self) {
        for branch in &mut self.branches {
            branch.load = 0.0;
            branch.load_end = 0.0;
        }
    }

    /// The voltage of a node, volts.
    pub fn voltage(&self, node: usize) -> f64 {
        self.voltages.get(node).copied().unwrap_or(0.0)
    }

    /// The voltage at a place of a branch, volts, for a vehicle which draws so many amperes just there.
    pub fn voltage_at(&self, branch: usize, position: f64, current: f64) -> f64 {
        let Some(branch) = self.branches.get(branch) else {
            return 0.0;
        };
        let position = clamp(position, 0.0, 1.0);
        let ends = branch.ends.map(|node| self.voltage(node));
        // the current comes from both ends, through the resistance up to each
        let drop = current * branch.resistance * position * (1.0 - position);
        (ends[0] * (1.0 - position) + ends[1] * position - drop).max(0.0)
    }

    /// The current in a branch from its first end to the second one, amperes.
    pub fn current(&self, branch: usize) -> f64 {
        match self.branches.get(branch) {
            Some(item) if !self.is_open(item) => {
                (self.voltage(item.ends[0]) - self.voltage(item.ends[1])) / item.resistance
            }
            _ => 0.0,
        }
    }

    fn is_open(&self, branch: &Branch) -> bool {
        let breaker = branch.breaker.and_then(|breaker| self.breakers.get(breaker));
        breaker.is_some_and(|breaker| breaker.state.open)
    }

    /// The part of the circuit a node is in. None before [`Circuit::settle`].
    pub fn island(&self, node: usize) -> Option<usize> {
        let home = self.home.get(node).filter(|_| self.settled)?;
        Some(home.0)
    }

    fn feeds_of(&self, node: usize) -> impl Iterator<Item = &Feed> {
        let island = self.island(node).map(|island| &self.islands[island]);
        let feeds = island.map_or(&[][..], |island| &island.feeds);
        feeds.iter().map(|feed| &self.feeds[*feed])
    }

    /// Whether the part of a node has a source or a joint to the rails.
    pub fn is_powered(&self, node: usize) -> bool {
        self.feeds_of(node).next().is_some()
    }

    /// Whether the part of a node has a source.
    pub fn is_fed(&self, node: usize) -> bool {
        self.feeds_of(node).any(|feed| !feed.earth)
    }

    /// Whether the part of a node is joined to the rails.
    pub fn is_earthed(&self, node: usize) -> bool {
        self.feeds_of(node).any(|feed| feed.earth)
    }

    /// The first by name of the sources of the part a node is in: that doesn't change when another part does.
    pub fn feed_name(&self, node: usize) -> Option<&str> {
        let names = self.feeds_of(node).filter(|feed| !feed.earth).map(|feed| &*feed.name);
        names.min()
    }

    /// Finds the parts again after a change.
    pub fn settle(&mut self) {
        if self.settled {
            return;
        }
        let count = self.voltages.len();
        let mut parent: Vec<usize> = (0..count).collect();
        self.joined = vec![Vec::new(); count];
        for (index, branch) in self.branches.iter().enumerate() {
            let [a, b] = branch.ends;
            if a >= count || b >= count || self.is_open(branch) {
                continue;
            }
            self.joined[a].push(index);
            if a != b {
                self.joined[b].push(index);
            }
            let (from, to) = (root(&mut parent, a), root(&mut parent, b));
            parent[from] = to;
        }
        self.islands.clear();
        self.home = vec![(0, 0); count];
        let mut numbers = vec![usize::MAX; count];
        for node in 0..count {
            let top = root(&mut parent, node);
            if numbers[top] == usize::MAX {
                numbers[top] = self.islands.len();
                self.islands.push(Island {
                    taken: 1.0,
                    ..Island::default()
                });
            }
            let island = &mut self.islands[numbers[top]];
            self.home[node] = (numbers[top], island.nodes.len());
            island.nodes.push(node);
        }
        for (index, feed) in self.feeds.iter().enumerate() {
            if let Some((island, _)) = self.home.get(feed.node) {
                self.islands[*island].feeds.push(index);
            }
        }
        self.settled = true;
    }

    /// A step: the voltages under the loads there are, the rectifiers, and the breakers after `dt` seconds.
    pub fn solve(&mut self, dt: f64) {
        self.settle();
        for island in 0..self.islands.len() {
            self.solve_island(island);
        }
        for feed in &mut self.feeds {
            let voltage = self.voltages.get(feed.node).copied().unwrap_or(0.0);
            feed.step(voltage, dt);
        }
        if self.step_breakers(dt) {
            self.settled = false;
        }
    }

    fn solve_island(&mut self, index: usize) {
        let island = &self.islands[index];
        let feeds = &island.feeds;
        if feeds.iter().all(|feed| self.feeds[*feed].breaker.open) {
            for node in &island.nodes {
                self.voltages[*node] = 0.0;
            }
            return;
        }
        let factors = match self.islands[index].factors.take() {
            Some(factors) => factors,
            None => {
                let mut factors = self.profile(index);
                self.factorise(index, &mut factors);
                factors
            }
        };
        let mut factors = factors;
        let (load, given) = self.loads(index, &factors);
        let gives = given.iter().any(|value| *value != 0.0);
        let limit = self.resistances.regeneration_limit;
        let mut scale = 1.0;
        let mut x = Vec::new();
        for _ in 0..8 {
            x = self.linear(index, &mut factors, &load, &given, scale);
            if self.switch_rectifiers(index, &factors, &x) {
                continue;
            }
            // the line doesn't take all of the energy given back. The voltage goes with the part it takes in a straight line,
            // so two solutions tell which one keeps it at the limit
            if gives && highest(&x) > limit + 0.5 {
                let top = highest(&x);
                let bottom = highest(&self.linear(index, &mut factors, &load, &given, 0.0));
                scale = if top > bottom {
                    (scale * (limit - bottom) / (top - bottom)).max(0.0)
                } else {
                    0.0
                };
                x = self.linear(index, &mut factors, &load, &given, scale);
                self.switch_rectifiers(index, &factors, &x);
            }
            break;
        }
        for (node, voltage) in factors.node.iter().zip(&x) {
            self.voltages[*node] = *voltage;
        }
        let island = &mut self.islands[index];
        island.taken = scale;
        island.factors = Some(factors);
    }

    /// The part of the energy given back which the line around a node took in the last step, 0 to 1.
    pub fn taken(&self, node: usize) -> f64 {
        self.island(node).map_or(1.0, |island| self.islands[island].taken)
    }

    /// The loads and what is given back, by the places of the factors.
    fn loads(&self, index: usize, factors: &Factors) -> (Vec<f64>, Vec<f64>) {
        let nodes = &self.islands[index].nodes;
        let mut load = vec![0.0; nodes.len()];
        let mut given = vec![0.0; nodes.len()];
        for node in nodes {
            for branch in self.joined[*node].iter().map(|branch| &self.branches[*branch]) {
                if branch.load == 0.0 {
                    continue;
                }
                // a branch is met at both of its ends
                let share = if branch.ends[0] == branch.ends[1] {
                    branch.load
                } else if *node == branch.ends[1] {
                    branch.load_end
                } else {
                    branch.load - branch.load_end
                };
                let to = if branch.load > 0.0 { &mut load } else { &mut given };
                to[factors.position[self.home[*node].1]] += share;
            }
        }
        (load, given)
    }

    fn pattern(&self, index: usize) -> impl Iterator<Item = (bool, bool)> {
        let feeds = self.islands[index].feeds.iter().map(|feed| &self.feeds[*feed]);
        feeds.map(|feed| (feed.breaker.open, feed.conducting))
    }

    fn linear(
        &self,
        index: usize,
        factors: &mut Factors,
        load: &[f64],
        given: &[f64],
        scale: f64,
    ) -> Vec<f64> {
        if !self.pattern(index).eq(factors.pattern.iter().copied()) {
            self.factorise(index, factors);
        }
        let mut x = vec![0.0; load.len()];
        for feed in self.islands[index].feeds.iter().map(|feed| &self.feeds[*feed]) {
            if feed.is_on() {
                x[factors.position[self.home[feed.node].1]] += feed.voltage / feed.internal;
            }
        }
        for (x, (load, given)) in x.iter_mut().zip(load.iter().zip(given)) {
            *x -= load + scale * given;
        }
        factors.substitute(&mut x);
        x
    }

    /// A rectifier doesn't let the current back, and starts again when the line is lower than its substation. Tells whether one
    /// changed.
    fn switch_rectifiers(&mut self, index: usize, factors: &Factors, x: &[f64]) -> bool {
        let mut changed = false;
        for feed in &self.islands[index].feeds {
            let feed = &mut self.feeds[*feed];
            if feed.breaker.open {
                continue;
            }
            let voltage = x[factors.position[self.home[feed.node].1]];
            if feed.conducting && !feed.recuperation && voltage > feed.voltage + 1.0e-6 {
                feed.conducting = false;
                changed = true;
            } else if !feed.conducting && (feed.recuperation || voltage < feed.voltage - 1.0e-6) {
                feed.conducting = true;
                changed = true;
            }
        }
        changed
    }

    /// The numbering of an island which keeps the factors narrow, and their envelope.
    fn profile(&self, index: usize) -> Factors {
        let nodes = &self.islands[index].nodes;
        let mut beside: Vec<Vec<(usize, f64)>> = vec![Vec::new(); nodes.len()];
        for node in nodes {
            for branch in self.joined[*node].iter().map(|branch| &self.branches[*branch]) {
                let [a, b] = branch.ends;
                // met first from the end with the lower number, as the original does
                if *node != a.min(b) || a == b {
                    continue;
                }
                let (a, b) = (self.home[a].1, self.home[b].1);
                beside[a].push((b, 1.0 / branch.resistance));
                beside[b].push((a, 1.0 / branch.resistance));
            }
        }
        let order = narrow_order(&beside);
        let count = nodes.len();
        let mut position = vec![0; count];
        for (place, local) in order.iter().enumerate() {
            position[*local] = place;
        }
        let mut first: Vec<usize> = (0..count).collect();
        let mut links = Vec::new();
        for (a, beside) in beside.iter().enumerate() {
            for (b, conductance) in beside {
                let (a, b) = (position[a], position[*b]);
                if a > b {
                    first[a] = first[a].min(b);
                    links.push((a, b, *conductance));
                }
            }
        }
        let mut start = vec![0; count + 1];
        for row in 0..count {
            start[row + 1] = start[row] + (row - first[row] + 1);
        }
        Factors {
            position,
            node: order.iter().map(|local| nodes[*local]).collect(),
            first,
            start,
            links,
            value: Vec::new(),
            pattern: Vec::new(),
        }
    }

    fn factorise(&self, index: usize, factors: &mut Factors) {
        let count = factors.first.len();
        factors.value.clear();
        factors.value.resize(factors.start[count], 0.0);
        for row in 0..count {
            let at = factors.at(row, row);
            factors.value[at] = self.resistances.leakage;
        }
        for (row, column, conductance) in factors.links.clone() {
            for place in [row, column] {
                let at = factors.at(place, place);
                factors.value[at] += conductance;
            }
            let at = factors.at(row, column);
            factors.value[at] -= conductance;
        }
        for feed in self.islands[index].feeds.iter().map(|feed| &self.feeds[*feed]) {
            if feed.is_on() {
                let row = factors.position[self.home[feed.node].1];
                let at = factors.at(row, row);
                factors.value[at] += 1.0 / feed.internal;
            }
        }
        factors.decompose();
        factors.pattern = self.pattern(index).collect();
    }

    /// The breakers of the outlets after a step. Tells whether one switched.
    fn step_breakers(&mut self, dt: f64) -> bool {
        for breaker in &mut self.breakers {
            breaker.current = 0.0;
        }
        for index in 0..self.branches.len() {
            let current = self.current(index);
            let which = self.branches[index].breaker;
            if let Some(breaker) = which.and_then(|breaker| self.breakers.get_mut(breaker)) {
                breaker.current += current;
            }
        }
        let mut changed = false;
        for index in 0..self.breakers.len() {
            self.breakers[index].state.timer += dt;
            changed |= if self.breakers[index].state.open {
                self.step_open(index)
            } else {
                self.step_closed(index)
            };
        }
        changed
    }

    fn step_closed(&mut self, index: usize) -> bool {
        let breaker = &mut self.breakers[index];
        let state = &mut breaker.state;
        // quiet for longer than the long break: its trips are forgotten
        if state.trips > 0 && state.timer > breaker.tripping.lockout {
            state.trips = 0;
        }
        if breaker.tripping.current <= 0.0 || breaker.current.abs() <= breaker.tripping.current {
            return false;
        }
        breaker.trip(true);
        let partner = breaker.partner;
        if let Some(partner) = partner.and_then(|partner| self.breakers.get_mut(partner))
            && !partner.state.open
        {
            partner.trip(false);
        }
        true
    }

    /// It tries to close: the line behind it is tested first.
    fn step_open(&mut self, index: usize) -> bool {
        if self.breakers[index].state.timer < self.breakers[index].tripping.wait(&self.breakers[index].state) {
            return false;
        }
        let shorted = self.is_line_shorted(index);
        let breaker = &mut self.breakers[index];
        let state = &mut breaker.state;
        breaker.shorted = shorted;
        state.timer = 0.0;
        if shorted {
            if !state.locked {
                state.trips = state.trips.saturating_add(1);
                state.locked = state.trips > breaker.tripping.repeats;
            }
            return false;
        }
        state.close();
        true
    }

    fn is_line_shorted(&self, breaker: usize) -> bool {
        let branches = self.branches.iter().filter(|branch| branch.breaker == Some(breaker));
        branches
            .filter_map(|branch| self.island(branch.ends[1]))
            .any(|island| self.islands[island].feeds.iter().any(|feed| self.feeds[*feed].earth))
    }
}

impl Tripping {
    fn wait(&self, state: &Breaking) -> f64 {
        if state.locked { self.lockout } else { self.reclose }
    }
}

impl Breaking {
    fn close(&mut self) {
        self.open = false;
        self.timer = 0.0;
        if std::mem::take(&mut self.locked) {
            self.trips = 0;
        }
    }
}

impl Breaker {
    /// Opens it. One which opens with its partner doesn't count it.
    fn trip(&mut self, counted: bool) {
        self.state.open = true;
        self.state.timer = 0.0;
        self.current = 0.0;
        if counted {
            self.state.trips = self.state.trips.saturating_add(1);
            self.state.locked = self.state.trips > self.tripping.repeats;
        }
    }
}

impl Feed {
    fn is_on(&self) -> bool {
        !self.breaker.open && self.conducting
    }

    fn step(&mut self, voltage: f64, dt: f64) {
        self.current = if self.is_on() {
            (self.voltage - voltage) / self.internal
        } else {
            0.0
        };
        self.output = if self.breaker.open { 0.0 } else { voltage };
        self.breaker.timer += dt;
        if self.breaker.open {
            if self.breaker.timer >= self.tripping.wait(&self.breaker) {
                self.breaker.close();
                self.conducting = true;
            }
            return;
        }
        if self.breaker.trips > 0 && self.breaker.timer > self.tripping.lockout {
            self.breaker.trips = 0;
        }
        if self.tripping.current > 0.0 && self.current.abs() > self.tripping.current {
            self.breaker.open = true;
            self.breaker.timer = 0.0;
            self.breaker.trips = self.breaker.trips.saturating_add(1);
            self.breaker.locked = self.breaker.trips > self.tripping.repeats;
        }
    }
}

impl Factors {
    fn at(&self, row: usize, column: usize) -> usize {
        self.start[row] + (column - self.first[row])
    }

    /// `LDLt` in place: `L` under the diagonal, `D` on it.
    fn decompose(&mut self) {
        for i in 0..self.first.len() {
            let from = self.first[i];
            for j in from..i {
                let mut sum = self.value[self.at(i, j)];
                for k in from.max(self.first[j])..j {
                    sum -=
                        self.value[self.at(i, k)] * self.value[self.at(j, k)] * self.value[self.at(k, k)];
                }
                let at = self.at(i, j);
                self.value[at] = sum / self.value[self.at(j, j)];
            }
            let at = self.at(i, i);
            let mut diagonal = self.value[at];
            for k in from..i {
                let value = self.value[self.at(i, k)];
                diagonal -= value * value * self.value[self.at(k, k)];
            }
            self.value[at] = diagonal;
        }
    }

    fn substitute(&self, x: &mut [f64]) {
        let count = self.first.len();
        for i in 0..count {
            for k in self.first[i]..i {
                x[i] -= self.value[self.at(i, k)] * x[k];
            }
        }
        for (i, x) in x.iter_mut().enumerate() {
            *x /= self.value[self.at(i, i)];
        }
        for i in (0..count).rev() {
            for k in self.first[i]..i {
                x[k] -= self.value[self.at(i, k)] * x[i];
            }
        }
    }
}

fn highest(values: &[f64]) -> f64 {
    values.iter().copied().fold(0.0, f64::max)
}

/// The one which stands for all joined with an item.
pub(super) fn root(parent: &mut [usize], mut item: usize) -> usize {
    while parent[item] != item {
        parent[item] = parent[parent[item]];
        item = parent[item];
    }
    item
}

/// The reverse Cuthill-McKee order: breadth first from a node with the fewest neighbours, those with fewer first, and backwards.
fn narrow_order(beside: &[Vec<(usize, f64)>]) -> Vec<usize> {
    let count = beside.len();
    let mut order = Vec::with_capacity(count);
    let mut placed = vec![false; count];
    while order.len() < count {
        let free = (0..count).filter(|node| !placed[*node]);
        let Some(start) = free.min_by_key(|node| beside[*node].len()) else {
            break;
        };
        placed[start] = true;
        let mut head = order.len();
        order.push(start);
        while head < order.len() {
            let mut next = Vec::new();
            for (node, _) in &beside[order[head]] {
                if !std::mem::replace(&mut placed[*node], true) {
                    next.push(*node);
                }
            }
            next.sort_by_key(|node| beside[*node].len());
            order.extend(next);
            head += 1;
        }
    }
    order.reverse();
    order
}
