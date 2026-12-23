// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The lines of a scenery put together: the places its brackets and anchors hold the wires at, and the spans between them.

use std::collections::HashMap;

use rsz_core::glam::DVec3;
use rsz_core::{WireId, math};
use rsz_scenery::{Entry, Item, Name, Node, PowerSource, PowerSourceKind, SpanEnd, Traction, WireMaterial};
use rsz_text::{Diagnostics, Files, Location, Reader, Severity};

use super::cable::{SpanInput, solve_span};
use super::entry::{
    Anchor, Chain, Condition, Disconnector, Earthing, Gantry, Plan, Substation, Suspension, Wreck,
};
use super::overlap;
use super::span::plan;
use super::support::{HINGE, Kind, Supports};
use super::tension::{ALUMINIUM, COPPER, Device, Ends, SET_AT, Tension, TensionInput, swing};
use super::types::{LineType, Types};
use crate::num::{clamp, lerp};

/// The most words read of one file.
const MOST_WORDS: usize = 4_000_000;
/// The kinds of nodes which are read here.
const KINDS: [&str; 7] = [
    "suspension",
    "chain",
    "gantry",
    "anchor",
    "earthing",
    "disconnector",
    "substation",
];
/// Half the length of a section insulator in the contact wires and in the messenger, metres: for one wire of resin, of ceramic.
const RESIN: [f64; 2] = [1.453, 0.4742];
const CERAMIC: [f64; 2] = [0.5, 0.55];
/// The insulators of an insulated overlap: half their length, and how far from the pole they are.
const OVERLAP: [f64; 2] = [0.4742, 2.0];
/// How far the second wire of a bracket for two lines is from the first one, metres.
const SECOND_NET: f64 = 0.4;
/// The resistance of a wire whose type isn't known, ohms for a kilometre, instead of the 0.01 sceneries have.
const USUAL_RESISTANCE: f64 = 0.075;

/// What a scenery says of its lines, file by file: the names in one file mean nothing in another one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plans {
    /// The name of each file and what it has.
    pub files: Vec<(String, Plan)>,
}

impl Plans {
    /// Takes the nodes of a scenery, and reads the files its `catenary` directives name. `files` finds them in `scenery/`.
    pub fn read<'a>(
        entries: impl IntoIterator<Item = &'a Entry>,
        files: &dyn Files,
        diagnostics: &Diagnostics,
    ) -> Self {
        let mut plans = Self::default();
        // the nodes of a file come one by one, so its chains are looked at once all are there
        let mut inline = Vec::new();
        for entry in entries {
            let mut faults = Vec::new();
            match &entry.item {
                Item::Other {
                    kind,
                    node,
                    place,
                    words,
                } if KINDS.contains(&&**kind) => {
                    let (max, min) = (node.range_max.to_string(), node.range_min.to_string());
                    let end = format!("end{kind}");
                    let name = node.name.as_deref().unwrap_or("none");
                    let mut all = vec!["node", &max, &min, name, &**kind];
                    all.extend(words.iter().map(String::as_str));
                    all.push(&end);
                    let mut plan = Plan::read(&all, &entry.at.file, false, &mut faults);
                    plan.shift(place.offset());
                    inline.push(plans.file(&entry.at.file, plan));
                }
                Item::CatenarySkin(skin) => {
                    let plan = Plan {
                        skin: skin.to_string(),
                        ..Plan::default()
                    };
                    plans.file(&entry.at.file, plan);
                }
                Item::Catenary { file, place } => {
                    let mut plan = read_file(files, file, &entry.at, diagnostics, &mut faults);
                    plan.shift(place.offset());
                    plans.file(file, plan);
                }
                _ => {}
            }
            tell(&faults, &entry.at, diagnostics);
        }
        inline.sort_unstable();
        inline.dedup();
        for index in inline {
            let (name, plan) = &mut plans.files[index];
            let mut faults = Vec::new();
            plan.check_chains(name, &mut faults);
            tell(&faults, &Location::new(name.as_str(), 0), diagnostics);
        }
        plans
    }

    /// Adds to what is known of a file.
    fn file(&mut self, name: &str, plan: Plan) -> usize {
        let known = self.files.iter().position(|(file, _)| file == name);
        let index = known.unwrap_or_else(|| {
            self.files.push((name.to_owned(), Plan::default()));
            self.files.len() - 1
        });
        self.files[index].1.append(plan);
        index
    }

    /// The symbols of the types which are named.
    pub fn types(&self) -> impl Iterator<Item = &str> {
        self.files.iter().flat_map(|(_, plan)| {
            let anchors = plan.anchors.iter().map(|anchor| &*anchor.kind);
            plan.chains.iter().map(|chain| &*chain.kind).chain(anchors)
        })
    }

    /// Whether there is anything.
    pub fn is_empty(&self) -> bool {
        self.files.iter().all(|(_, plan)| {
            plan.suspensions.is_empty() && plan.gantries.is_empty() && plan.anchors.is_empty()
        })
    }
}

fn tell(faults: &[String], at: &Location, diagnostics: &Diagnostics) {
    for fault in faults {
        diagnostics.report(Severity::Error, at.clone(), fault.clone());
    }
}

fn read_file(
    files: &dyn Files,
    name: &str,
    at: &Location,
    diagnostics: &Diagnostics,
    faults: &mut Vec<String>,
) -> Plan {
    let mut words = Vec::new();
    match Reader::open(files, "scenery/", name, diagnostics) {
        Ok(mut reader) => {
            while let Some(token) = reader.token_cased() {
                if words.len() >= MOST_WORDS {
                    break;
                }
                words.push(token.text.to_owned());
            }
        }
        Err(fault) => {
            let message = format!("can't open the catenary file \"{name}\": {fault}");
            diagnostics.report(Severity::Error, at.clone(), message);
            return Plan::default();
        }
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    Plan::read(&words, name, true, faults)
}

/// A suspension in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    /// The number of its file.
    pub file: usize,
    /// What the scenery says of it.
    pub entry: Suspension,
    /// The chain whose wires it holds, and the number of its point there.
    pub chain: Option<(usize, usize)>,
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
    known: [bool; 2],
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
    /// The number of the first span among the wires of the scenery.
    pub(super) first_wire: usize,
    pub(super) names: HashMap<(usize, String), usize>,
    anchor_names: HashMap<(usize, String), usize>,
    pub(super) chain_names: HashMap<(usize, String), usize>,
    /// The spans which have a span as their [`Span::beside`].
    pub(super) beside_of: HashMap<usize, Vec<usize>>,
    entries: Vec<Entry>,
}

/// Takes the entries of all files. A name which is there twice in one file is told, and the second entry left out: the file may be
/// included twice.
fn gather<T>(
    plans: &mut [(String, Plan)],
    kind: &str,
    take: impl Fn(&mut Plan) -> Vec<T>,
    name: impl Fn(&T) -> &str,
    diagnostics: &Diagnostics,
) -> (Vec<(usize, T)>, HashMap<(usize, String), usize>) {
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
                if entry.skin.is_empty() {
                    entry.skin.clone_from(&plan.skin);
                }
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
            first_wire: wires,
            names,
            anchor_names,
            chain_names,
            beside_of: HashMap::new(),
            entries: Vec::new(),
        };
        line.find_chains();
        line.raise_ropes();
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
        self.suspension_index(file, name).map(|index| &self.suspensions[index])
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
                let card = self.supports.card(entry.card, entry.execution).map(|card| card.height);
                let line = held.chain.and_then(|(chain, _)| self.line_type(&self.chains[chain].entry));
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
        let chain = anchor.chain.map(|(chain, _)| self.chains[chain].entry.condition)?;
        let own = anchor.entry.wreck;
        match (chain, own) {
            (Condition::Whole, _) | (_, Some(Wreck::Working)) => None,
            (_, Some(wreck)) => Some(wreck),
            (Condition::NoWires, None) => {
                let whole = chance(&anchor.entry.head.name, anchor.entry.pole.at) < 0.5;
                Some(if whole { Wreck::Whole } else { Wreck::Cut })
            }
            (Condition::Looted, None) => Some(Wreck::Looted),
            (Condition::PolesOnly, None) => Some(Wreck::Gone),
            _ => Some(Wreck::Construction),
        }
    }

    /// The contact wires and the messenger of the support a chain begins or ends with, and the way there from its middle anchor.
    fn last_support(&self, chain: usize, start: bool) -> Option<[DVec3; 2]> {
        let chain = &self.chains[chain];
        let names = &chain.entry.suspensions;
        let name = if start { names.first() } else { names.last() }?;
        let entry = &self.suspension(chain.file, name)?.entry;
        Some([entry.at?, entry.rope?])
    }

    /// Metres along a chain between two of its suspensions, and on to a place.
    fn way(&self, chain: &Strung, from: usize, to: usize, on: Option<DVec3>) -> Option<f64> {
        let at = |place: usize| self.suspension(chain.file, &chain.entry.suspensions[place])?.entry.at;
        let mut last = at(from)?;
        let mut sum = 0.0;
        let step: isize = if to >= from { 1 } else { -1 };
        let mut place = from;
        while place != to {
            place = place.checked_add_signed(step)?;
            let next = at(place)?;
            sum += plan(last, next);
            last = next;
        }
        Some(sum + on.map_or(0.0, |on| plan(last, on)))
    }

    fn moor(&mut self, index: usize, diagnostics: &Diagnostics) {
        let anchor = &self.anchors[index];
        let entry = &anchor.entry;
        let complain = |what: String| {
            let at = Location::new(self.files[anchor.file].as_str(), 0);
            diagnostics.report(Severity::Error, at, format!("anchor \"{}\" {what}", entry.head.name));
        };
        let (kind, foot, own) = if !entry.on.is_empty() {
            let found = self.suspension(anchor.file, &entry.on).and_then(|held| held.entry.pole.clone());
            let Some(pole) = found else {
                complain(format!(
                    "is on the pole of suspension \"{}\", which isn't in the file or has no pole",
                    entry.on
                ));
                return;
            };
            (pole.kind, pole.at, false)
        } else if let Some((name, leg)) = &entry.portal {
            let named = |(file, gantry): &&(usize, Gantry)| *file == anchor.file && gantry.head.name == *name;
            let found = self.gantries.iter().find(named).map(|(_, gantry)| gantry);
            let Some(gantry) = found.filter(|gantry| !gantry.masts[*leg].is_empty()) else {
                complain(format!(
                    "is on mast {} of gantry \"{name}\", which isn't in the file or has no such mast",
                    leg + 1
                ));
                return;
            };
            (gantry.masts[*leg].clone(), gantry.points[*leg], false)
        } else {
            (entry.pole.kind.clone(), entry.pole.at, true)
        };
        let size = self.supports.pole(&kind);
        let chain = anchor.chain.map(|(chain, start)| (&self.chains[chain], start));
        let kind_of_line = chain.map_or(&*entry.kind, |(chain, _)| match chain.entry.kind.is_empty() {
            true => &*entry.kind,
            false => &*chain.entry.kind,
        });
        let usual = LineType {
            messenger_tension: 15_000.0,
            contact_tension: 15_000.0,
            ..LineType::default()
        };
        let line = self.types.find(kind_of_line).unwrap_or(&usual);
        let support = anchor.chain.and_then(|(chain, start)| self.last_support(chain, start));
        let toward = support.map_or(entry.toward, |support| support[0]);
        let run = (toward - foot).with_y(0.0);
        let toward = if run.length() > 0.5 { run.normalize() } else { DVec3::Z };
        let card = entry.device.get(..4).unwrap_or_default();
        let fixed = ["0403", "0404", "0405", "0406", "0408", "0418", "0453", "0463"].contains(&card);
        let holds = match card {
            "0404" => [false, true],
            "0405" | "0406" | "0408" | "0418" => [true, false],
            // with the contact wires at another device it holds the messenger alone
            _ => match chain {
                Some((chain, start)) => {
                    let end = usize::from(!start);
                    let name = &entry.head.name;
                    let apart = !chain.entry.contact_anchors[end].is_empty();
                    let contact = chain.entry.contact_anchors[end] == *name;
                    [!apart || !contact || chain.entry.anchors[end] == *name, !apart || contact]
                }
                None => [true; 2],
            },
        };
        let count = chain.map_or(0, |(chain, _)| chain.entry.suspensions.len());
        let length = chain.and_then(|(chain, _)| self.way(chain, 0, count.checked_sub(1)?, None));
        let middle = chain.and_then(|(chain, start)| {
            let middle = chain.entry.suspensions.iter().position(|name| *name == chain.entry.middle)?;
            self.way(chain, middle, if start { 0 } else { count - 1 }, Some(foot))
        });
        let input = TensionInput {
            fixed,
            holds,
            temperature: self.temperature,
            distance: middle.unwrap_or(entry.distance),
            elongation: entry.elongation,
            missing: entry.missing,
            ground: entry.ground,
            height: entry.height,
            span: length.map_or(0.0, |length| length / (count.max(2) - 1) as f64),
            aluminium: chain.is_some_and(|(chain, _)| chain.entry.material == "al"),
        };
        let tension = Tension::new(line, &input);
        let across = if size.width > 0.0 { size.width } else { size.depth_at(tension.height) };
        let rope_height = match (entry.rope_height > 0.0, support) {
            (true, _) => entry.rope_height,
            (false, Some(support)) if holds[1] => tension.height + (support[1].y - support[0].y),
            (false, Some(support)) => support[1].y - foot.y,
            (false, None) => tension.height + line.height,
        };
        let mut device = Device {
            tension,
            foot,
            toward,
            face: 0.5 * across,
            rope_height,
            holds,
            ends: Ends::default(),
        };
        let far = foot + toward * 60.0 + DVec3::Y * tension.height;
        let [contact, rope] = support.unwrap_or([far, far + DVec3::Y * line.height]);
        device.aim(line, [rope, contact]);
        let anchor = &mut self.anchors[index];
        (anchor.pole, anchor.own_pole, anchor.device) = (kind, own, Some(device));
    }

    /// Turns a bracket on its hinges: in a chain held fast in the middle the messenger moves along the track with the temperature,
    /// the farther from there the more.
    fn swing(&mut self, index: usize) {
        let held = &self.suspensions[index];
        let entry = &held.entry;
        let hinge = entry.pole.as_ref().and_then(|_| self.hinge(entry));
        let (Some(at), Some(rope), Some(hinge)) = (entry.at, entry.rope, hinge) else {
            return;
        };
        let arm = (at - hinge).with_y(0.0);
        let reach = arm.length();
        if reach < 0.5 || Kind::of(entry.card) != Kind::Hinged {
            return;
        }
        // seen from above, a turn to the left moves the wires this way
        let aside = DVec3::new(arm.z, 0.0, -arm.x) / reach;
        let shift = self.shift(held).map_or(0.0, |shift| shift.dot(aside));
        let turn = swing(shift, reach) + entry.turn.to_radians();
        if turn == 0.0 {
            return;
        }
        let (sin, cos) = (math::sin(turn), math::cos(turn));
        let moved = |point: DVec3| {
            let out = (point - hinge).with_y(0.0);
            let turned = DVec3::new(out.x * cos + out.z * sin, 0.0, out.z * cos - out.x * sin);
            turned - out
        };
        let moved = [moved(at), moved(rope)];
        let held = &mut self.suspensions[index];
        (held.turn, held.moved) = (turn, moved);
    }

    /// The upright a bracket turns about, at the foot of its pole.
    pub(super) fn hinge(&self, entry: &Suspension) -> Option<DVec3> {
        let at = entry.at?;
        let Some(pole) = &entry.pole else {
            return entry.attach;
        };
        let way = (at - pole.at).with_y(0.0).try_normalize()?;
        let face = 0.5 * self.supports.pole(&pole.kind).depth_at(at.y - pole.at.y);
        Some(entry.spread.unwrap_or(pole.at).with_y(pole.at.y) + way * (face + HINGE))
    }

    /// How far the messenger has moved at a suspension. None outside of a chain held fast in the middle.
    fn shift(&self, held: &Held) -> Option<DVec3> {
        let (chain, point) = held.chain?;
        let chain = &self.chains[chain];
        let names = &chain.entry.suspensions;
        let from = names.iter().position(|name| *name == chain.entry.middle)?;
        let place = point - chain.offset;
        if place == from {
            return Some(DVec3::ZERO);
        }
        let along = self.way(chain, from, place, None)?;
        let before = if place > from { place - 1 } else { place + 1 };
        let last = self.suspension(chain.file, &names[before])?.entry.at?;
        let run = (held.entry.at? - last).with_y(0.0);
        if run.length() < 1e-3 {
            return Some(DVec3::ZERO);
        }
        let alpha = if chain.entry.material == "al" { ALUMINIUM } else { COPPER };
        let mut shift = alpha * along * (self.temperature - SET_AT);
        // for want of weights the line is shorter on this side
        let end = usize::from(place > from);
        let device = self.anchor(chain.file, &chain.entry.anchors[end]).and_then(|anchor| anchor.device);
        if let Some(device) = device.filter(|device| !device.tension.grounded && device.tension.shortening > 1e-6)
        {
            let last = if end == 1 { names.len() - 1 } else { 0 };
            let total = self.way(chain, from, last, Some(device.ends.messenger))?;
            if total > 1.0 {
                shift -= device.tension.shortening * (along / total).min(1.0);
            }
        }
        Some(run.normalize() * shift)
    }

    /// What holds a chain at one of its points, without what goes on straight.
    fn held_at(&self, chain: &Strung, point: usize) -> Option<Place> {
        let entry = &chain.entry;
        let Some(name) = entry.suspension_at(point) else {
            let end = usize::from(point > 0 || entry.anchors[0].is_empty());
            let name = &entry.anchors[end];
            if point >= entry.points() || name.is_empty() {
                return None;
            }
            let ends = self.anchor(chain.file, name)?.device?.ends;
            let contact = match entry.contact_anchors[end].as_str() {
                "" => ends.contact,
                name => self.anchor(chain.file, name)?.device?.ends.contact,
            };
            return Some(Place {
                contact,
                rope: ends.messenger,
                anchored: true,
                known: [true; 2],
            });
        };
        let held = self.suspension(chain.file, name)?;
        let mut place = Place {
            contact: held.entry.at? + held.moved[0],
            rope: held.entry.rope? + held.moved[1],
            anchored: false,
            known: [true; 2],
        };
        let other = self.other_rope(chain, point, name);
        if entry.is_second_net(name) {
            // the second clamps of the bracket, on the side away from the pole
            let mast = held.entry.pole.as_ref().map(|pole| pole.at).or(held.entry.attach);
            let run = mast.map_or(DVec3::ZERO, |mast| (place.contact - mast).with_y(0.0));
            let aside = run.normalize_or_zero() * SECOND_NET;
            place.contact += aside;
            place.rope += aside;
            place.known[1] = held.entry.card / 10 == 102 || other.is_some();
        }
        place.rope = other.unwrap_or(place.rope);
        Some(place)
    }

    /// The messenger at a point where another suspension holds it.
    fn other_rope(&self, chain: &Strung, point: usize, name: &str) -> Option<DVec3> {
        let entry = &chain.entry;
        let holder = entry.messenger_holder(name);
        if holder == name {
            return None;
        }
        let own = self.suspension(chain.file, name)?.entry.at?;
        let holding = &self.suspension(chain.file, holder)?.entry;
        let rope = holding.rope?;
        // one which holds it at the points beside too has it go straight through; alone it bends the messenger
        let place = point - chain.offset;
        let beside = |place: Option<usize>| place.and_then(|place| entry.suspensions.get(place));
        let next = beside(Some(place + 1));
        let before = beside(place.checked_sub(1));
        let same = |name: Option<&String>| name.is_some_and(|name| entry.messenger_holder(name) == holder);
        if !same(next) && !same(before) {
            return Some(rope);
        }
        let at = |name: Option<&String>| {
            let found = name.and_then(|name| self.suspension(chain.file, name)?.entry.at);
            found.unwrap_or(own)
        };
        let run = (at(next) - at(before)).with_y(0.0);
        if run.length() < 0.1 {
            return Some(rope);
        }
        let along = run.normalize();
        Some(rope + along * (own - holding.at?).with_y(0.0).dot(along))
    }

    /// A point of a chain. What nothing holds there goes straight between the points beside which do hold it.
    pub(super) fn place(&self, chain: &Strung, point: usize) -> Option<Place> {
        let mut place = self.held_at(chain, point)?;
        for which in 0..2 {
            if place.known[which] {
                continue;
            }
            let of = |place: &Place| if which == 0 { place.contact } else { place.rope };
            let known = |point: usize| {
                let place = self.held_at(chain, point).filter(|place| place.known[which]);
                place.map(|place| of(&place))
            };
            let before = (0..point).rev().find_map(known);
            let after = (point + 1..chain.entry.points()).find_map(known);
            let Some((a, b)) = before.zip(after) else { continue };
            let run = (b - a).with_y(0.0);
            let t = (place.contact - a).dot(run) / run.length_squared().max(1e-9);
            let straight = a.lerp(b, clamp(t, 0.0, 1.0));
            if which == 0 {
                place.contact = straight;
            } else {
                place.rope = straight;
            }
        }
        Some(place)
    }

    fn is_pull_off(&self, chain: &Strung, point: usize) -> bool {
        let held = chain.entry.suspension_at(point).and_then(|name| self.suspension(chain.file, name));
        held.is_some_and(|held| Kind::of(held.entry.card) == Kind::PullOff)
    }

    /// The spans between two supports which a span is one of, where pull-offs divide them: the first and the last point, the metres
    /// from the first one, and all of them.
    fn divided(&self, chain: &Strung, span: usize) -> Option<(usize, usize, f64, f64)> {
        let points = chain.entry.points();
        let pulled = |point| self.is_pull_off(chain, point);
        if span + 1 >= points || (!pulled(span) && !pulled(span + 1)) {
            return None;
        }
        let first = (0..=span).rev().find(|point| !pulled(*point))?;
        let last = (span + 1..points).find(|point| !pulled(*point))?;
        let (mut full, mut offset) = (0.0, 0.0);
        let mut before = self.held_at(chain, first)?.contact;
        for point in first..=last {
            let at = self.held_at(chain, point)?.contact;
            full += plan(before, at);
            if point == span {
                offset = full;
            }
            before = at;
        }
        (full > 1.0).then_some((first, last, offset, full))
    }

    /// A pull-off doesn't carry the line, so the messenger is there as high as it hangs between the supports.
    fn hang_pull_offs(&mut self, index: usize) {
        let mut ropes = Vec::new();
        let chain = &self.chains[index];
        let line = self.line_type(&chain.entry);
        for span in 0..chain.entry.points().saturating_sub(1) {
            let Some((first, last, _, full)) = self.divided(chain, span).filter(|run| run.0 == span) else {
                continue;
            };
            let ends = [first, last].map(|point| self.held_at(chain, point));
            let [Some(start), Some(end)] = ends else { continue };
            let heights = [start, end].map(|place| place.rope.y - place.contact.y);
            let solve = |line: &LineType, stitched: bool| {
                let input = SpanInput {
                    length: full,
                    gaps: self.types.gaps(&line.hangers, full),
                    heights: heights.map(|height| height.max(0.0)),
                    stitched: [stitched; 2],
                    stitches: [None; 2],
                };
                solve_span(line, &input, 1.0).ok()
            };
            let solved = line.and_then(|line| solve(line, true).or_else(|| solve(line, false)));
            let mut along = 0.0;
            let mut before = start.contact;
            for point in first + 1..last {
                let name = chain.entry.suspension_at(point).unwrap_or_default();
                let Some(held) = self.suspension_index(chain.file, name) else {
                    continue;
                };
                let entry = &self.suspensions[held].entry;
                let (Some(at), Some(rope)) = (entry.at, entry.rope) else {
                    continue;
                };
                along += plan(before, at);
                before = at;
                let t = clamp(along / full, 0.0, 1.0);
                // without a type about 0.3 m in 72 m, by the square of the length
                let part = full / 72.0;
                let mut height = lerp(heights[0], heights[1], t) - 1.2 * part * part * t * (1.0 - t);
                if let Some(solved) = &solved {
                    let two = solved.messenger.windows(2).find(|two| two[1].x >= along);
                    if let Some([a, b]) = two.or(solved.messenger.windows(2).last()) {
                        let u = clamp((along - a.x) / (b.x - a.x).max(1e-9), 0.0, 1.0);
                        height = lerp(a.y, b.y, u);
                    }
                }
                ropes.push((held, DVec3::new(rope.x, at.y + height.max(0.05), rope.z)));
            }
        }
        for (held, rope) in ropes {
            self.suspensions[held].entry.rope = Some(rope);
        }
    }

    /// The part of its tension a span has where the weights of the nearer anchor are not all there.
    fn tension_share(&self, chain: &Strung, span: usize) -> Option<f64> {
        let points = chain.entry.points();
        let mut along = vec![0.0];
        for point in 1..points {
            let [a, b] = [point - 1, point].map(|point| self.place(chain, point));
            along.push(along[point - 1] + plan(a?.contact, b?.contact));
        }
        let middle = 0.5 * (along[span] + along[span + 1]);
        let fast = chain.entry.point_of(&chain.entry.middle);
        let mut best = (f64::MAX, 1.0);
        for end in 0..2 {
            // held fast in the middle, a side has the tension of its own anchor
            if fast.is_some_and(|fast| if end == 0 { span >= fast } else { span < fast }) {
                continue;
            }
            let Some(anchor) = self.anchor(chain.file, &chain.entry.anchors[end]) else {
                continue;
            };
            let Some(device) = anchor.device.filter(|device| !device.tension.grounded) else {
                continue;
            };
            let reach = if end == 0 { middle } else { along[points - 1] - middle };
            if reach <= anchor.entry.distance && reach < best.0 {
                best = (reach, device.tension.share);
            }
        }
        ((best.1 - 1.0).abs() >= 1e-3 && best.1 > 0.0).then_some(best.1)
    }

    /// Makes the spans of all chains.
    fn string(&mut self, diagnostics: &Diagnostics) {
        for index in 0..self.chains.len() {
            let chain = &self.chains[index];
            let count = chain.entry.points().saturating_sub(1);
            if chain.entry.is_too_short() {
                continue;
            }
            // most lines have all their weights, and to look for those which don't costs a walk along the chain for each span
            let weighed = chain.entry.anchors.iter().any(|name| {
                let device = self.anchor(chain.file, name).and_then(|anchor| anchor.device);
                device.is_some_and(|device| device.tension.share < 1.0)
            });
            let places: Vec<_> = (0..=count).map(|point| self.place(chain, point)).collect();
            let spans: Vec<Option<Traction>> = (0..count)
                .map(|span| {
                    let ends = [places[span]?, places[span + 1]?];
                    let share = if weighed { self.tension_share(chain, span) } else { None };
                    Some(self.traction(chain, span, ends, share))
                })
                .collect();
            if spans.iter().any(Option::is_none) {
                let message = format!(
                    "chain \"{}\": a suspension or an anchor of it has no place; its spans there are left out",
                    chain.entry.head.name
                );
                let at = Location::new(self.files[chain.file].as_str(), 0);
                diagnostics.report(Severity::Error, at, message);
            }
            let numbers = spans.into_iter().enumerate().map(|(number, traction)| {
                self.spans.push(Span {
                    chain: index,
                    number,
                    traction: traction?,
                    wire: None,
                    beside: None,
                });
                Some(self.spans.len() - 1)
            });
            let numbers = numbers.collect();
            self.chains[index].spans = numbers;
        }
    }

    /// A span as a node of the scenery says it.
    fn traction(&self, chain: &Strung, span: usize, ends: [Place; 2], share: Option<f64>) -> Traction {
        let entry = &chain.entry;
        let line = self.line_type(entry);
        // to the millimetre, as the original writes it
        let round = |at: DVec3| (at * 1000.0).round() / 1000.0;
        let contact = ends.map(|end| round(end.contact));
        let messenger = ends.map(|end| round(end.rope));
        let anchored = ends[0].anchored || ends[1].anchored;
        let mut power = &entry.power;
        for insulator in entry.insulators.iter().filter(|insulator| !insulator.power.is_empty()) {
            if entry.point_of(&insulator.after).is_some_and(|point| point < span) {
                power = &insulator.power;
            }
        }
        let resistance = match (entry.resistivity as f32) == 0.01 {
            true => USUAL_RESISTANCE,
            false => entry.resistivity,
        };
        let raised: f64 = (0..2).map(|end| messenger[end].y - contact[end].y).sum();
        let mut traction = Traction {
            node: Node {
                range_max: entry.head.range_max,
                range_min: entry.head.range_min,
                name: Some(self.span_name(entry, span)),
            },
            supply: power.as_str().into(),
            nominal_voltage: entry.voltage,
            max_current: entry.current,
            resistivity: resistance * 0.001,
            material: match entry.material.as_str() {
                "none" => WireMaterial::None,
                "al" => WireMaterial::Aluminium,
                _ => WireMaterial::Copper,
            },
            wire_thickness: entry.thickness as f32,
            damage: entry.state,
            contact,
            messenger,
            sag: raised * 0.5 - entry.hangers[0],
            wires: entry.hangers[2] as i32,
            wire_offset: entry.hangers[3] as f32,
            visible: true,
            line_type: (!entry.kind.is_empty()).then(|| entry.kind.as_str().into()),
            ..Traction::default()
        };
        if !anchored && entry.hangers[1] > 0.0 {
            let length = contact[0].distance(contact[1]);
            traction.sections = clamp(length / entry.hangers[1], 0.0, 100_000.0) as u32;
        }
        if let Some((line, share)) = line.zip(share) {
            // daN, whole ones
            let tension = |newtons: f64| (0.1 * newtons * share).round();
            traction.tension = [tension(line.messenger_tension), tension(line.contact_tension)];
        }
        for (end, to) in traction.ends.iter_mut().enumerate() {
            let name = entry.suspension_at(span + end);
            let held = name.and_then(|name| self.suspension(chain.file, name));
            let second = ends[end].anchored.then(|| {
                let name = &entry.anchors[usize::from(span + end > 0)];
                self.anchor(chain.file, name)?.device?.ends.second
            });
            *to = SpanEnd {
                second_messenger: second.flatten().map(round),
                spread: 0.0,
                no_stitch: held.is_some_and(|held| held.entry.no_stitch),
            };
        }
        traction.pull = self.divided(chain, span).map(|(_, _, from, full)| [from, full]);
        let gaps = self.gaps(chain, span, contact);
        [traction.contact_gap, traction.messenger_gap] = gaps.map_or([None; 2], |gaps| gaps.map(Some));
        traction
    }

    pub(super) fn span_name(&self, chain: &Chain, span: usize) -> Name {
        if chain.head.name.is_empty() {
            return "none".into();
        }
        format!("{}_{}", chain.head.name, span + 1).to_lowercase().into()
    }

    /// The gaps of the contact wires and of the messenger of a span with a section insulator, or with the insulators of an
    /// insulated overlap, metres in plan from its first end.
    fn gaps(&self, chain: &Strung, span: usize, ends: [DVec3; 2]) -> Option<[[f64; 2]; 2]> {
        let entry = &chain.entry;
        let level = plan(ends[0], ends[1]);
        let length = ends[0].distance(ends[1]).max(1e-3);
        let gap = |middle: f64, half: f64| [middle - half * level / length, middle + half * level / length];
        let insulator = entry.insulators.iter().find(|item| entry.point_of(&item.after) == Some(span));
        if let Some(insulator) = insulator {
            let half = if insulator.ceramic { CERAMIC } else { RESIN };
            let margin = half[0].max(half[1]) / length;
            let t = insulator.at.map_or(0.5, |at| {
                clamp(at / length, margin.min(0.5), (1.0 - margin).max(0.5))
            });
            return Some(half.map(|half| gap(t * level, half)));
        }
        let count = entry.points();
        for (end, isolation) in entry.isolated.iter().enumerate() {
            let last = if end == 0 { 0 } else { count.saturating_sub(2) };
            let Some(isolation) = isolation.filter(|item| !item.hidden) else {
                continue;
            };
            if entry.anchors[end].is_empty() || count < 2 || span != last {
                continue;
            }
            let from = isolation.at.unwrap_or(OVERLAP[1]);
            let t = clamp(from / length, (0.5 / length).min(0.5), (1.0 - 0.5 / length).max(0.5));
            let middle = if end == 0 { 1.0 - t } else { t } * level;
            return Some([gap(middle, OVERLAP[0]); 2]);
        }
        None
    }

    fn make_entries(&mut self) {
        let entry = |file: &str, item: Item| Entry {
            at: Location::new(file, 0),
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
                max_current: station.outlets.iter().map(|outlet| station.trip(outlet)).sum::<f64>().max(3000.0),
                fast_breaker_time: 1.0,
                fast_breaker_repeats: 3,
                slow_breaker_time: 60.0,
                kind,
                ..PowerSource::default()
            };
            self.entries.push(entry(&self.files[*file], Item::PowerSource(source)));
        }
    }
}

/// Drawn of a name and a place, the same way for every player, 0 to 1.
pub(super) fn chance(name: &str, at: DVec3) -> f64 {
    let place = format!("{name}@{} {}", (at.x * 10.0).floor(), (at.z * 10.0).floor());
    rsz_core::Rng::named(0, &place).unit()
}
