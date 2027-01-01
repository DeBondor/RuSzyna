// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Traction.cpp, scene/scene.cpp
//! The overhead wire: its spans joined to one another, and the resistance from each to the substations which feed it.

use std::collections::{BTreeMap, HashMap, HashSet};

use rsz_core::WireId;
use rsz_core::glam::DVec3;
use rsz_scenery::{Entry, Item, Name, PowerSourceKind};
use rsz_text::{Diagnostics, Location, Severity};
use serde::{Deserialize, Serialize};

use crate::cells::{self, CELL, Cells, Key};
use crate::parted::{Kept, Parted};
use crate::power::{Source, SourceId, SourceState};

/// Ends nearer than that on each axis are one, metres.
const JOINED: f64 = 0.025;

/// The span is the last one of its run.
const LAST: u8 = 1;
/// The span is the last but one, or marked as such.
const LAST_BUT_ONE: u8 = 2;

/// A span of the overhead wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wire {
    /// Its name.
    pub name: Option<Name>,
    /// Where the scenery has it.
    #[serde(with = "located")]
    pub at: Location,
    /// The ends of the contact wire.
    pub ends: [DVec3; 2],
    /// From the first end to the second.
    pub along: DVec3,
    /// The voltage where nothing feeds it, volts.
    pub nominal_voltage: f64,
    /// The greatest current, amperes: for the source made up when the scenery has none.
    pub max_current: f64,
    /// Ohms for a metre.
    pub resistivity: f32,
    /// The flags of damage. 128: broken.
    pub damage: i32,
    /// The section it belongs to.
    pub section: Option<SourceId>,
    /// The substation connected right to it.
    pub fed_by: Option<SourceId>,
    /// The substation which feeds it from the side of each end.
    pub power: [Option<SourceId>; 2],
    /// The resistance of the wire up to there, ohms. Negative: not known.
    pub resistance: [f32; 2],
    /// The next span at each end, and the end of that one.
    pub links: [Option<(WireId, u8)>; 2],
    /// The next span over the same track, for a pantograph to pass on to. They make a ring.
    pub parallel: Option<WireId>,
    /// How the power comes to it: 1 and 2 as bits for the side of the first and of the second end, 4 for a span connected to
    /// a substation, or to another run. For drawing.
    pub feed: u8,
    last: u8,
}

/// The place in a file as plain values.
mod located {
    use rsz_text::Location;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(at: &Location, to: S) -> Result<S::Ok, S::Error> {
        (&*at.file, at.line).serialize(to)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Location, D::Error> {
        let (file, line) = <(String, u32)>::deserialize(from)?;
        Ok(Location::new(file, line))
    }
}

impl Kept for Wire {
    /// Spans one after the other are of one file.
    fn share(things: &mut [Self]) {
        let mut known: HashSet<Name> = HashSet::new();
        for file in things.iter_mut().map(|wire| &mut wire.at.file) {
            match known.get(file) {
                Some(same) => *file = same.clone(),
                None => {
                    known.insert(file.clone());
                }
            }
        }
    }
}

impl Wire {
    fn new(source: &rsz_scenery::Traction, at: Location) -> Self {
        let ends = source.contact;
        Self {
            name: source.node.name.clone(),
            at,
            ends,
            along: ends[1] - ends[0],
            nominal_voltage: source.nominal_voltage,
            max_current: source.max_current,
            resistivity: source.resistivity as f32,
            damage: source.damage,
            section: None,
            fed_by: None,
            power: [None; 2],
            resistance: [-1.0; 2],
            links: [None; 2],
            parallel: None,
            feed: 0,
            last: 0,
        }
    }

    /// The level direction across the span, a unit vector, or none for one which goes straight up. The wind blows the wire along
    /// it.
    pub fn across(&self) -> DVec3 {
        let (x, z) = (self.along.x, self.along.z);
        let length = (x * x + z * z).sqrt();
        if length < 0.01 {
            return DVec3::ZERO;
        }
        DVec3::new(-z / length, 0.0, x / length)
    }

    /// Whether a pantograph on it has to look for another wire at every step: it is one of the last two of its run, or there is
    /// another one beside it.
    pub(crate) fn is_uncertain(&self) -> bool {
        self.last & (LAST | LAST_BUT_ONE) != 0 || self.parallel.is_some()
    }

    fn middle(&self) -> DVec3 {
        self.ends[1] * 0.5 + self.ends[0] * 0.5
    }

    /// The end at a point with nothing joined to it.
    fn free_end(&self, point: DVec3) -> Option<u8> {
        let meets = |end: usize| {
            let apart = (point - self.ends[end]).abs();
            self.links[end].is_none() && apart.x < JOINED && apart.y < JOINED && apart.z < JOINED
        };
        if meets(0) {
            Some(0)
        } else if meets(1) {
            Some(1)
        } else {
            None
        }
    }
}

/// A breaker which has opened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opened {
    /// The source.
    pub source: SourceId,
    /// How long it stays open at least, seconds.
    pub seconds: f64,
}

/// What has changed in the power since the scenery was loaded: the sources which differ.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerState {
    /// The sources.
    pub sources: BTreeMap<SourceId, SourceState>,
}

/// The overhead wire of a scenery and what feeds it.
#[derive(Clone, Debug, Default)]
pub struct Wires {
    pub(crate) wires: Parted<Wire>,
    names: HashMap<Name, WireId>,
    /// The spans by the cells they hang over.
    pub(crate) near: Cells,
    sources: Vec<Source>,
    source_names: HashMap<Name, SourceId>,
    live: Vec<SourceState>,
}

/// What is needed only while the spans are being joined.
#[derive(Default)]
struct Joining<'a> {
    supplies: Vec<&'a Name>,
    parallels: Vec<Option<&'a Name>>,
    /// The spans by their ends.
    ends: Cells,
    /// How far from the middle of a cell what is in it reaches. The original looks for power only in the cells which reach the
    /// place.
    areas: HashMap<Key, f32>,
}

impl Joining<'_> {
    fn enclose(&mut self, middle: DVec3, points: impl IntoIterator<Item = DVec3>) {
        if !cells::is_place(middle) {
            return;
        }
        let key = cells::key(middle);
        let found = cells::of_section(middle).find(|(cell, _)| *cell == key);
        let Some((_, centre)) = found else { return };
        let mut radius = 0.0_f32;
        for point in points {
            radius = radius.max((middle - point).length() as f32);
        }
        let reach = ((centre - middle).length() + f64::from(radius)) as f32;
        let area = self.areas.entry(key).or_insert(bare_area());
        *area = area.max(reach);
    }
}

/// How far a cell with nothing in it reaches: to its corners.
fn bare_area() -> f32 {
    (0.5 * std::f64::consts::SQRT_2 * CELL) as f32
}

/// An end of a run looking for power beside it.
struct Loose {
    wire: usize,
    /// The end which has a neighbour.
    end: usize,
    /// The spans of the same section around, and the end of each from which its power would come, the nearest first.
    around: Vec<(usize, usize)>,
}

impl Wires {
    /// Joins the spans of a scenery and works out how each is fed. A [`WireId`] is the number of a span among the spans of the
    /// entries.
    pub fn new<'a>(entries: impl IntoIterator<Item = &'a Entry>, diagnostics: &Diagnostics) -> Self {
        let mut wires = Self::default();
        let mut joining = Joining::default();
        for entry in entries {
            match &entry.item {
                Item::Traction(source) => {
                    let id = WireId::from(wires.wires.len());
                    let wire = Wire::new(source, entry.at.clone());
                    if let Some(name) = crate::network::named(&wire.name) {
                        wires.names.insert(name.clone(), id);
                    }
                    for end in wire.ends {
                        joining.ends.insert(id.0, end);
                    }
                    joining.enclose(wire.middle(), wire.ends);
                    joining.supplies.push(&source.supply);
                    joining.parallels.push(source.parallel.as_ref());
                    let (low, high) = (wire.ends[0].min(wire.ends[1]), wire.ends[0].max(wire.ends[1]));
                    wires.near.insert_box(id.0, low, high);
                    wires.wires.push(wire);
                }
                Item::PowerSource(source) => wires.add_source(Source::read(source)),
                Item::Track(track) => {
                    if let Some(path) = track.paths.first().map(|path| &path.whole) {
                        let half =
                            (path.start * 4.0 + path.control1 * 3.0 + path.control2 * 3.0 + path.end * 4.0)
                                / 8.0;
                        let ends = track
                            .paths
                            .iter()
                            .flat_map(|path| [path.whole.start, path.whole.end]);
                        joining.enclose((path.start + half + path.end) / 3.0, ends);
                    }
                }
                _ => {}
            }
        }
        wires.join(&joining, diagnostics);
        wires
    }

    fn add_source(&mut self, source: Source) {
        let id = SourceId(self.sources.len() as u32);
        if let Some(name) = crate::network::named(&source.name) {
            self.source_names.insert(name.clone(), id);
        }
        self.live.push(SourceState::new(source.nominal_voltage));
        self.sources.push(source);
    }

    fn join(&mut self, joining: &Joining<'_>, diagnostics: &Diagnostics) {
        for (index, supply) in joining.supplies.iter().enumerate() {
            self.supply(index, supply, diagnostics);
        }
        // from the last one to the first: where two could be joined, that decides which one is
        for index in (0..self.wires.len()).rev() {
            for end in 0..2 {
                self.join_end(index, end, joining, diagnostics);
            }
        }
        let mut loose = Vec::new();
        for index in 0..self.wires.len() {
            let last = self.find_last(index);
            if self.wires[index].resistance[0] == 0.0 {
                // connected to a substation: its power goes both ways
                self.spread_both(index);
            } else if last {
                loose.push(index);
            }
        }
        for (index, parallel) in joining.parallels.iter().enumerate() {
            if let Some(name) = parallel.filter(|name| !name.is_empty()) {
                self.put_beside(index, name, diagnostics);
            }
        }
        // the runs which overlap take the power from one another; what gets it may have it for the next one
        let mut loose: Vec<_> = loose
            .into_iter()
            .filter_map(|index| self.look_around(index, joining))
            .collect();
        loop {
            let before = loose.len();
            loose.retain(|end| !self.take_power(end));
            if loose.len() == before {
                break;
            }
        }
    }

    /// Connects a span to the source it names.
    fn supply(&mut self, index: usize, name: &Name, diagnostics: &Diagnostics) {
        if let Some(source) = self.source_names.get(name) {
            self.connect(index, *source);
            return;
        }
        // a span with an insulator has "*"
        if &**name == "*" || &**name == "none" {
            return;
        }
        let wire = &self.wires[index];
        diagnostics.report(
            Severity::Error,
            wire.at.clone(),
            format!(
                "traction \"{}\": there is no power source \"{name}\"; one of {} V and {} A is made up",
                wire.name.as_deref().unwrap_or("none"),
                wire.nominal_voltage,
                wire.max_current
            ),
        );
        // the original doesn't connect it to this span, only to the next ones which name it
        let source = Source::make_up(name.clone(), wire.nominal_voltage, wire.max_current);
        self.add_source(source);
    }

    fn connect(&mut self, index: usize, source: SourceId) {
        let wire = &mut self.wires[index];
        if self.sources[source.index()].kind == PowerSourceKind::Section {
            wire.section = Some(source);
        } else {
            wire.fed_by = Some(source);
            wire.power = [Some(source); 2];
            wire.resistance = [0.0; 2];
        }
    }

    fn join_end(&mut self, index: usize, end: usize, joining: &Joining<'_>, diagnostics: &Diagnostics) {
        if self.wires[index].links[end].is_some() {
            return;
        }
        let point = self.wires[index].ends[end];
        let found = (joining.ends.at(point).iter().map(|other| *other as usize))
            .filter(|other| *other != index)
            .find_map(|other| Some((other, self.wires[other].free_end(point)?)));
        let Some((other, other_end)) = found else { return };
        self.wires[index].links[end] = Some((WireId::from(other), other_end));
        self.wires[other].links[usize::from(other_end)] = Some((WireId::from(index), end as u8));
        // both belong to a section: a substation can't be there, the original makes sure of it nevertheless
        let (mine, theirs) = (self.wires[index].section, self.wires[other].section);
        if mine.is_some() && theirs.is_some() && mine != theirs {
            diagnostics.report(
                Severity::Error,
                self.wires[index].at.clone(),
                format!(
                    "traction \"{}\": it is joined to a wire of another section at {:.2} {:.2} {:.2}",
                    self.wires[index].name.as_deref().unwrap_or("none"),
                    point.x,
                    point.y,
                    point.z
                ),
            );
        }
    }

    /// Marks a span as the last one of its run, or the last but one. Gives whether it is the last.
    fn find_last(&mut self, index: usize) -> bool {
        let mut last = 0;
        for link in self.wires[index].links {
            match link {
                None => last |= LAST,
                Some((next, end)) => {
                    if self.wires[next.index()].links[usize::from(1 - end)].is_none() {
                        last |= LAST_BUT_ONE;
                    }
                }
            }
        }
        self.wires[index].last = last;
        last & LAST != 0
    }

    /// Takes the power of a span connected to a substation to its neighbours on both sides.
    fn spread_both(&mut self, index: usize) {
        let wire = &self.wires[index];
        // say that there is half of it in the span itself
        let resistance = 0.5 * f64::from(wire.resistivity) * wire.along.length();
        for end in 0..2 {
            if self.wires[index].resistance[end] == 0.0 {
                self.spread(index, end, resistance, None);
            }
        }
    }

    /// Takes the power of a span, or a given one, to the spans past one of its ends, up to the first which has some from that
    /// side.
    fn spread(&mut self, index: usize, end: usize, mut resistance: f64, source: Option<SourceId>) {
        let wire = &mut self.wires[index];
        if source.is_some() {
            wire.power[end ^ 1] = source;
        }
        let source = wire.power[end ^ 1];
        wire.feed = 4;
        let mut next = wire.links[end];
        // with no source a ring of wires would be gone round for ever, as it is in the original
        for _ in 0..2 * self.wires.len() {
            let Some((wire, from)) = next else { return };
            let (wire, from) = (&mut self.wires[wire.index()], usize::from(from));
            if wire.power[from].is_some() {
                return;
            }
            if wire.feed != 4 {
                wire.feed = if wire.fed_by.is_some() {
                    4
                } else {
                    wire.feed | 1 << from
                };
            }
            wire.power[from] = source;
            wire.resistance[from] = resistance as f32;
            resistance += f64::from(wire.resistivity) * wire.along.length();
            next = wire.links[from ^ 1];
        }
    }

    /// Puts a span into the ring of those over the same track.
    fn put_beside(&mut self, index: usize, name: &Name, diagnostics: &Diagnostics) {
        if &**name == "none" || &**name == "*" {
            // not said which: as if it were the last but one, so that it is looked for
            self.wires[index].last |= LAST_BUT_ONE;
            return;
        }
        if self.wires[index].parallel.is_some() {
            return;
        }
        match self.names.get(name) {
            Some(other) => {
                let next = self.wires[other.index()].parallel.unwrap_or(*other);
                self.wires[index].parallel = Some(next);
                self.wires[other.index()].parallel = Some(WireId::from(index));
            }
            None => diagnostics.report(
                Severity::Error,
                self.wires[index].at.clone(),
                format!(
                    "traction \"{}\": there is no wire \"{name}\" to be parallel to",
                    self.wires[index].name.as_deref().unwrap_or("none")
                ),
            ),
        }
    }

    /// The spans the last one of a run could take power from. A span with no neighbour at all stays without.
    fn look_around(&self, index: usize, joining: &Joining<'_>) -> Option<Loose> {
        let wire = &self.wires[index];
        let end = wire.links.iter().position(Option::is_some)?;
        let point = wire.ends[end ^ 1];
        let mut around = Vec::new();
        for (cell, centre) in cells::of_section(point) {
            let reach = f64::from(joining.areas.get(&cell).copied().unwrap_or(bare_area()));
            if (centre - point).length_squared() > reach * reach {
                continue;
            }
            for other in joining.ends.of(cell) {
                let (other, id) = (&self.wires[*other as usize], WireId(*other));
                let neighbour = wire.links.iter().flatten().any(|(next, _)| *next == id);
                if id.index() == index || other.section != wire.section || neighbour {
                    continue;
                }
                let side = if other.along.dot(wire.along) >= 0.0 {
                    end ^ 1
                } else {
                    end
                };
                let distance = (other.middle() - point).length_squared() as f32;
                if distance < f32::MAX {
                    around.push((distance, id.index(), side));
                }
            }
        }
        // of two as near the first one found
        around.sort_by(|a, b| a.0.total_cmp(&b.0));
        Some(Loose {
            wire: index,
            end,
            around: around.into_iter().map(|(_, wire, side)| (wire, side)).collect(),
        })
    }

    /// Gives the end of a run the power of the nearest span beside it which has some.
    fn take_power(&mut self, loose: &Loose) -> bool {
        let found = loose.around.iter().find_map(|(wire, side)| {
            let wire = &self.wires[*wire];
            let source = wire.power[*side]?;
            (wire.resistance[*side] >= 0.0).then_some((source, wire.resistance[*side]))
        });
        let Some((source, resistance)) = found else {
            return false;
        };
        self.spread(loose.wire, loose.end, f64::from(resistance), Some(source));
        true
    }

    /// All the spans; a [`WireId`] is a place in the list.
    pub fn wires(&self) -> &Parted<Wire> {
        &self.wires
    }

    /// Divides the spans into parts which can be let go of, as [`Network::divide`](crate::Network::divide) does the tracks.
    pub fn divide(&mut self, count: usize, part_of: impl Fn(&Wire) -> usize) {
        self.wires.divide(count, |_, wire| part_of(wire));
    }

    /// Lets go of a part of the spans. It comes back by itself when somebody looks at one of them.
    pub fn release_part(&mut self, part: usize) -> bool {
        self.wires.release(part)
    }

    /// Whether anybody looked at a span of the part since this was asked last.
    pub fn take_asked(&mut self, part: usize) -> bool {
        self.wires.take_asked(part)
    }

    /// A span.
    pub fn wire(&self, wire: WireId) -> Option<&Wire> {
        self.wires.get(wire.index())
    }

    /// The span with a name, the last one if there are several.
    pub fn find(&self, name: &str) -> Option<WireId> {
        self.names.get(name).copied()
    }

    /// The power sources; a [`SourceId`] is a place in the list. After those of the scenery come the ones made up for wires
    /// which name a source there isn't.
    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    /// The source with a name, the last one if there are several.
    pub fn find_source(&self, name: &str) -> Option<SourceId> {
        self.source_names.get(name).copied()
    }

    /// What changes in a source.
    pub fn source_state(&self, source: SourceId) -> Option<&SourceState> {
        self.live.get(source.index())
    }

    /// Sets the voltage of a source, volts, as an event does.
    pub fn set_voltage(&mut self, source: SourceId, voltage: f64) {
        if let Some(state) = self.live.get_mut(source.index()) {
            state.nominal_voltage = voltage;
        }
    }

    /// Ends a step of the physics: what was drawn in it is the load of the next one. Tells which breakers opened.
    pub fn update(&mut self, dt: f64, opened: &mut Vec<Opened>) {
        for (index, (source, state)) in self.sources.iter().zip(&mut self.live).enumerate() {
            opened.extend(state.step(source, dt).map(|seconds| Opened {
                source: SourceId(index as u32),
                seconds,
            }));
        }
    }

    /// The voltage a vehicle gets from a span, volts, and the load it puts on the substations. It tells the voltage it had in
    /// the step before and the current it takes, amperes; a negative one it gives back.
    pub fn voltage(&mut self, wire: WireId, voltage: f64, current: f64) -> f64 {
        let Some(wire) = self.wires.get(wire.index()) else {
            return 0.0;
        };
        if wire.section.is_none() && wire.fed_by.is_none() {
            return wire.nominal_voltage;
        }
        let load = if current != 0.0 {
            voltage / current
        } else {
            10_000.0
        };
        let open = |source: &SourceId| self.live[source.index()].is_open();
        let cut_off = wire.power.iter().flatten().any(open);
        let mut draw = |source: SourceId, resistance| {
            self.live[source.index()].draw(&self.sources[source.index()], resistance)
        };
        if let Some(source) = wire.fed_by {
            return if load != 0.0 {
                draw(source, load) * load
            } else {
                0.0
            };
        }
        if cut_off {
            return 0.0;
        }
        let [first, second] = wire.resistance.map(f64::from);
        match wire.power {
            [Some(one), Some(other)] => {
                if first > 0.0 && second > 0.0 {
                    // from a triangle of resistances to a star
                    let to_first = load + first + load * first / second;
                    let to_second = load + second + load * second / first;
                    let one = draw(one, to_first);
                    let other = draw(other, to_second);
                    (one + other) * load
                } else if first >= 0.0 {
                    draw(one, load + first) * load
                } else if second >= 0.0 {
                    draw(other, load + second) * load
                } else {
                    0.0
                }
            }
            [Some(one), _] if first >= 0.0 => draw(one, load + first) * load,
            [_, Some(other)] if second >= 0.0 => draw(other, load + second) * load,
            _ => 0.0,
        }
    }

    /// The sources which have changed since the scenery was loaded.
    pub fn save(&self) -> PowerState {
        let changed = |(index, (source, state)): (usize, (&Source, &SourceState))| {
            (*state != SourceState::new(source.nominal_voltage)).then_some((SourceId(index as u32), *state))
        };
        PowerState {
            sources: self
                .sources
                .iter()
                .zip(&self.live)
                .enumerate()
                .filter_map(changed)
                .collect(),
        }
    }

    /// Puts the sources back as they were saved.
    pub fn restore(&mut self, state: &PowerState) {
        for (index, (source, live)) in self.sources.iter().zip(&mut self.live).enumerate() {
            let saved = state.sources.get(&SourceId(index as u32));
            *live = saved.copied().unwrap_or(SourceState::new(source.nominal_voltage));
        }
    }
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
