// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The lines of a scenery put together: the places its brackets and anchors hold the wires at, and the spans between them.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::WireId;
use rsz_core::glam::DVec3;
use rsz_scenery::{Entry, Includes, Item, Node, PowerSource, PowerSourceKind, Traction};
use rsz_text::{Diagnostics, Location, Severity};

use super::entry::{
    Anchor, Chain, Condition, Disconnector, Earthing, Gantry, Plan, Substation, Suspension, Wreck,
};
use super::fitted::{Stock, luck};
use super::overlap;
use super::plans::Plans;
use super::support::Supports;
use super::tension::Device;
use super::types::{LineType, Types};

/// A suspension in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    /// The number of its file.
    pub file: usize,
    /// What the scenery says of it.
    pub entry: Suspension,
    /// The chain whose wires it holds, and the number of its point there.
    pub chain: Option<(usize, usize)>,
    /// It holds only the messenger, for others in a chain which hold the contact wires.
    pub rope_only: bool,
    /// The turn on its hinges, by the temperature and by hand, radians.
    pub turn: f64,
    /// How much that moves the contact wires and the messenger.
    pub moved: [DVec3; 2],
}

/// An anchor in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Moored {
    /// The number of its file.
    pub file: usize,
    /// What the scenery says of it.
    pub entry: Anchor,
    /// Its device. None: it can't be put up.
    pub device: Option<Device>,
    /// The type of the pole it is on.
    pub pole: String,
    /// The pole is its own.
    pub own_pole: bool,
    /// The chain which ends at it, and whether that begins there.
    pub chain: Option<(usize, bool)>,
}

/// A chain in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Strung {
    /// The number of its file.
    pub file: usize,
    /// What the scenery says of it.
    pub entry: Chain,
    /// Its spans. None: an end of it isn't known.
    pub spans: Vec<Option<usize>>,
    /// The place of its type among the types.
    pub(super) offset: usize,
}

/// A span between two points of a chain.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// The number of its chain.
    pub chain: usize,
    /// Its number there.
    pub number: usize,
    /// As a span of the scenery would say it.
    pub traction: Traction,
    /// Its place among the entries of [`Catenary::entries`]. None: it has no contact wire.
    pub wire: Option<usize>,
    /// The span of another chain beside it, or over it at a switch.
    pub beside: Option<usize>,
}

/// Where a point of a chain is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub contact: DVec3,
    pub rope: DVec3,
    pub anchored: bool,
    /// Something holds the contact wire, and the messenger, here. What nothing holds goes straight on to the next point.
    pub known: [bool; 2],
}

/// The lines of a scenery made by types.
#[derive(Clone, Debug)]
pub struct Catenary {
    /// The names of the files.
    pub files: Vec<String>,
    /// The types.
    pub types: Types,
    /// The sizes of what stands.
    pub supports: Supports,
    /// The suspensions.
    pub suspensions: Vec<Held>,
    /// The anchors.
    pub anchors: Vec<Moored>,
    /// The chains.
    pub chains: Vec<Strung>,
    /// The spans of all of them.
    pub spans: Vec<Span>,
    /// The portals, each with the number of its file.
    pub gantries: Vec<(usize, Gantry)>,
    /// The ropes along the poles.
    pub earthings: Vec<(usize, Earthing)>,
    /// The disconnectors.
    pub disconnectors: Vec<(usize, Disconnector)>,
    /// The substations.
    pub substations: Vec<(usize, Substation)>,
    /// The temperature it was put together at, degrees.
    pub temperature: f64,
    /// The number plates of the supports are drawn: `gfx.catenary.pole_numbers` of the original, on at first.
    pub number_plates: bool,
    /// Its brackets, anchors and portals are put together of the models of their parts, where there are any. Otherwise they are drawn as
    /// plain shapes, which costs less; the wires hang alike.
    pub shows_parts: bool,
    /// The number of the first span among the wires of the scenery.
    pub(super) first_wire: usize,
    pub(super) names: HashMap<(usize, String), usize>,
    anchor_names: HashMap<(usize, String), usize>,
    pub(super) chain_names: HashMap<(usize, String), usize>,
    /// What the brackets are put together from, where an installation has the parts.
    pub(super) stock: Option<Arc<Stock>>,
    /// The spans which have a span as their [`Span::beside`].
    pub(super) beside_of: HashMap<usize, Vec<usize>>,
    /// The connections to feeders by their span: the place on the contact wire, and the one on the feeder.
    pub(super) taps: HashMap<usize, Vec<[DVec3; 2]>>,
    entries: Vec<Entry>,
}

/// The number of what has a name in a file.
type Names = HashMap<(usize, String), usize>;

/// Takes the entries of all files. A name which is there twice in one file is told, and the second entry left out: the file may be
/// included twice.
fn gather<T>(
    plans: &mut [(String, Plan)],
    kind: &str,
    take: impl Fn(&mut Plan) -> Vec<T>,
    name: impl Fn(&T) -> &str,
    diagnostics: &Diagnostics,
) -> (Vec<(usize, T)>, Names) {
    let (mut all, mut names) = (Vec::new(), HashMap::new());
    for (file, (file_name, plan)) in plans.iter_mut().enumerate() {
        for item in take(plan) {
            let key = (file, name(&item).to_owned());
            if !key.1.is_empty() {
                if names.contains_key(&key) {
                    let message = format!(
                        "{kind} \"{}\" is defined more than once (the file is included twice?); the copy is skipped",
                        key.1
                    );
                    diagnostics.report(Severity::Error, Location::new(file_name.as_str(), 0), message);
                    continue;
                }
                names.insert(key, all.len());
            }
            all.push((file, item));
        }
    }
    (all, names)
}

impl Catenary {
    /// Puts the lines together at a temperature, degrees. `wires` is the number of `traction` nodes of the scenery: the spans come
    /// after them. See [`Catenary::entries`].
    pub fn new(
        mut plans: Plans,
        types: Types,
        supports: Supports,
        wires: usize,
        temperature: f64,
        diagnostics: &Diagnostics,
    ) -> Self {
        for (_, plan) in &mut plans.files {
            for entry in &mut plan.suspensions {
                entry.file_skin.clone_from(&plan.skin);
            }
        }
        let files = &mut plans.files;
        let (suspensions, names) = gather(
            files,
            "suspension",
            |plan| std::mem::take(&mut plan.suspensions),
            |entry| &entry.head.name,
            diagnostics,
        );
        let (anchors, anchor_names) = gather(
            files,
            "anchor",
            |plan| std::mem::take(&mut plan.anchors),
            |entry| &entry.head.name,
            diagnostics,
        );
        let (chains, chain_names) = gather(
            files,
            "chain",
            |plan| std::mem::take(&mut plan.chains),
            |entry| &entry.head.name,
            diagnostics,
        );
        let (gantries, _) = gather(
            files,
            "gantry",
            |plan| std::mem::take(&mut plan.gantries),
            |entry| &entry.head.name,
            diagnostics,
        );
        let (earthings, _) = gather(
            files,
            "earthing",
            |plan| std::mem::take(&mut plan.earthings),
            |entry| &entry.head.name,
            diagnostics,
        );
        let (disconnectors, _) = gather(
            files,
            "disconnector",
            |plan| std::mem::take(&mut plan.disconnectors),
            |entry| &entry.head.name,
            diagnostics,
        );
        let (substations, _) = gather(
            files,
            "substation",
            |plan| std::mem::take(&mut plan.substations),
            |entry| &entry.head.name,
            diagnostics,
        );
        let mut line = Self {
            files: plans.files.into_iter().map(|(name, _)| name).collect(),
            types,
            supports,
            suspensions: suspensions
                .into_iter()
                .map(|(file, entry)| Held {
                    file,
                    entry,
                    chain: None,
                    rope_only: false,
                    turn: 0.0,
                    moved: [DVec3::ZERO; 2],
                })
                .collect(),
            anchors: anchors
                .into_iter()
                .map(|(file, entry)| Moored {
                    file,
                    entry,
                    device: None,
                    pole: String::new(),
                    own_pole: false,
                    chain: None,
                })
                .collect(),
            chains: chains
                .into_iter()
                .map(|(file, entry)| Strung {
                    file,
                    offset: entry.first(),
                    entry,
                    spans: Vec::new(),
                })
                .collect(),
            spans: Vec::new(),
            gantries,
            earthings,
            disconnectors,
            substations,
            temperature,
            number_plates: true,
            shows_parts: true,
            first_wire: wires,
            names,
            anchor_names,
            chain_names,
            stock: None,
            beside_of: HashMap::new(),
            taps: HashMap::new(),
            entries: Vec::new(),
        };
        line.find_chains();
        line.raise_ropes();
        line.stock = Stock::new(&line).map(Arc::new);
        for anchor in 0..line.anchors.len() {
            line.moor(anchor, diagnostics);
        }
        for suspension in 0..line.suspensions.len() {
            line.swing(suspension);
        }
        for chain in 0..line.chains.len() {
            line.hang_pull_offs(chain);
        }
        line.string(diagnostics);
        overlap::link(&mut line);
        line.find_taps();
        line.make_entries();
        line
    }

    /// The spans with contact wires as `traction` nodes, and the substations as power sources: put them after the entries of the
    /// scenery for [`crate::Wires::new`]. A [`WireId`] of one is found by [`Catenary::span_of`].
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The span a wire of the scenery is. None for the older ones.
    pub fn span_of(&self, wire: WireId) -> Option<usize> {
        let place = wire.index().checked_sub(self.first_wire)?;
        // the spans without contact wires have no entry, so the place is at or after its number
        let near = self.spans.get(place..)?;
        let found = near.iter().position(|span| span.wire == Some(place))?;
        Some(place + found)
    }

    /// The wire of the scenery a span is.
    pub fn wire_of(&self, span: usize) -> Option<WireId> {
        Some(WireId::from(self.first_wire + self.spans.get(span)?.wire?))
    }

    /// The type of a chain.
    pub fn line_type(&self, chain: &Chain) -> Option<&LineType> {
        self.types.find(&chain.kind)
    }

    pub(super) fn suspension(&self, file: usize, name: &str) -> Option<&Held> {
        self.suspension_index(file, name)
            .map(|index| &self.suspensions[index])
    }

    pub(super) fn suspension_index(&self, file: usize, name: &str) -> Option<usize> {
        // the key of the map is owned, so a look-up makes one
        self.names.get(&(file, name.to_owned())).copied()
    }

    pub(super) fn anchor(&self, file: usize, name: &str) -> Option<&Moored> {
        let index = self.anchor_names.get(&(file, name.to_owned()))?;
        Some(&self.anchors[*index])
    }

    fn find_chains(&mut self) {
        for (index, chain) in self.chains.iter().enumerate() {
            for (place, name) in chain.entry.suspensions.iter().enumerate() {
                if chain.entry.is_second_net(name) {
                    continue;
                }
                if let Some(found) = self.names.get(&(chain.file, name.clone())) {
                    let held = &mut self.suspensions[*found];
                    held.chain = held.chain.or(Some((index, place + chain.offset)));
                }
            }
            for (_, holder) in &chain.entry.messenger_from {
                if let Some(found) = self.names.get(&(chain.file, holder.clone())) {
                    self.suspensions[*found].rope_only = !chain.entry.suspensions.contains(holder);
                }
            }
            for end in 0..2 {
                for name in [&chain.entry.anchors[end], &chain.entry.contact_anchors[end]] {
                    if let Some(found) = self.anchor_names.get(&(chain.file, name.clone())) {
                        let anchor = &mut self.anchors[*found];
                        anchor.chain = anchor.chain.or(Some((index, end == 0)));
                    }
                }
            }
        }
    }

    /// Gives every suspension its messenger: told, or over the contact wire by the height of its card or of the type of its line,
    /// and moved along the bracket as the scenery says.
    fn raise_ropes(&mut self) {
        for index in 0..self.suspensions.len() {
            let held = &self.suspensions[index];
            let entry = &held.entry;
            let Some(at) = entry.at else { continue };
            let height = || {
                let card = self
                    .supports
                    .card(entry.card, entry.execution)
                    .map(|card| card.height);
                let line = held
                    .chain
                    .and_then(|(chain, _)| self.line_type(&self.chains[chain].entry));
                card.or(line.map(|line| line.height)).unwrap_or(1.70)
            };
            let mut rope = entry.rope.unwrap_or_else(|| at + DVec3::Y * height());
            let mast = entry.pole.as_ref().map(|pole| pole.at).or(entry.attach);
            if let Some(mast) = mast.filter(|_| entry.rope_shift != 0.0) {
                let run = (mast - at).with_y(0.0);
                if run.length() > 1e-3 {
                    rope += run.normalize() * entry.rope_shift;
                }
            }
            self.suspensions[index].entry.rope = Some(rope);
        }
    }

    /// What is left of an anchor. None: it works.
    pub(super) fn wreck(&self, anchor: &Moored) -> Option<Wreck> {
        let chain = anchor
            .chain
            .map(|(chain, _)| self.chains[chain].entry.condition)?;
        let own = anchor.entry.wreck;
        match (chain, own) {
            (Condition::Whole, _) | (_, Some(Wreck::Working)) => None,
            (_, Some(wreck)) => Some(wreck),
            (Condition::NoWires, None) => {
                let at = anchor.entry.pole.at;
                let name = &anchor.entry.head.name;
                let key = format!("{name}@{} {}", (at.x * 10.0).floor(), (at.z * 10.0).floor());
                Some(if luck(&key, 6) < 0.5 {
                    Wreck::Whole
                } else {
                    Wreck::Cut
                })
            }
            (Condition::Looted, None) => Some(Wreck::Looted),
            (Condition::PolesOnly, None) => Some(Wreck::Gone),
            _ => Some(Wreck::Construction),
        }
    }

    /// Nothing at all is left of an anchor, not even a pole of its own.
    pub(super) fn is_cleared(&self, anchor: &Moored) -> bool {
        let condition = anchor
            .chain
            .map(|(chain, _)| self.chains[chain].entry.condition)
            .unwrap_or_default();
        let stands = matches!(
            condition,
            Condition::Whole | Condition::NoWires | Condition::Looted
        );
        let is_own = anchor.entry.on.is_empty() && anchor.entry.portal.is_none();
        self.wreck(anchor) == Some(Wreck::Gone) && !(stands && is_own)
    }

    fn make_entries(&mut self) {
        let entry = |file: &str, item: Item| Entry {
            at: Location::new(file, 0),
            from: Includes::default(),
            template: None,
            group: None,
            item,
        };
        let mut count = 0;
        for index in 0..self.spans.len() {
            let chain = &self.chains[self.spans[index].chain];
            // without its contact wire no pantograph gets to it, and no current goes through
            if chain.entry.condition != Condition::Whole {
                continue;
            }
            let file = &self.files[chain.file];
            let span = &self.spans[index];
            let mut traction = span.traction.clone();
            traction.parallel = traction.parallel.or_else(|| {
                let beside = &self.spans[span.beside?];
                Some(self.span_name(&self.chains[beside.chain].entry, beside.number))
            });
            self.entries.push(entry(file, Item::Traction(Box::new(traction))));
            self.spans[index].wire = Some(count);
            count += 1;
        }
        for (file, station) in &self.substations {
            let kind = match (station.cabin, station.recuperation) {
                (true, _) => PowerSourceKind::Section,
                (false, true) => PowerSourceKind::Recuperation,
                (false, false) => PowerSourceKind::Supply,
            };
            let source = PowerSource {
                node: Node {
                    range_max: station.head.range_max,
                    range_min: station.head.range_min,
                    name: Some(station.head.name.as_str().into()),
                },
                position: station.at,
                nominal_voltage: station.voltage,
                internal_resistance: station.internal,
                max_current: station
                    .outlets
                    .iter()
                    .map(|outlet| station.trip(outlet))
                    .sum::<f64>()
                    .max(3000.0),
                fast_breaker_time: 1.0,
                fast_breaker_repeats: 3,
                slow_breaker_time: 60.0,
                kind,
                ..PowerSource::default()
            };
            self.entries
                .push(entry(&self.files[*file], Item::PowerSource(source)));
        }
    }
}

/// Drawn of a name and a place, the same way for every player, 0 to 1.
pub(super) fn chance(name: &str, at: DVec3) -> f64 {
    let place = format!("{name}@{} {}", (at.x * 10.0).floor(), (at.z * 10.0).floor());
    rsz_core::Rng::named(0, &place).unit()
}
