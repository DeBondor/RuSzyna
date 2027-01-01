// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tools/signalling/signal_templates.py, docs/signalling.md in what the names and the lamps of the templates mean
//! The signals of a scenery, understood from its events: what each can show, by which event, and what the signals tell each other.
//!
//! A template gives every aspect an event of its own (`<signal>_s10`, `_os1`, `_ms2`), which writes the memory cell drivers read and
//! lights the lamps. The names say what is meant and the lights which lamp has which colour, so nothing of the models is needed.
//! The events stay the truth: nothing is changed here.

use std::collections::{BTreeMap, BTreeSet};

use rsz_core::{EventId, InstanceId, MemCellId};
use rsz_scenery::Name;

use super::aliases::SignalAlias;
use super::cell::cell_of;
use super::indication::{Aspect, Head, Indication, SignalKind};
use super::lamps::{Lights, head_of};
use super::system::SignallingSystem;
use super::{CellContext, SignalCell, WrittenSignal};
use crate::cell::Contents;
use crate::program::{Act, Program, Test};

/// What comes so long after the event of an aspect isn't a part of it any more, seconds: `_wyg_sz` takes the substitute signal back.
const PART_WITHIN: f64 = 30.0;
/// The ends of the names of the memory cells of signals, of warning discs, and of signals once more.
const CELL_ENDS: [&str; 3] = ["_sem_mem", "_sem_distmem", "_sem"];
/// The most events one aspect is made of.
const MOST_PARTS: usize = 64;

/// What an event of an aspect does, as far as it is told without running it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// What it writes into the cell of the signal. Nothing of what stays as it was.
    pub text: Option<Name>,
    /// The same of the numbers.
    pub values: [Option<f64>; 2],
    /// The lamps it sets. Nothing for those which stay.
    pub lights: Lights,
}

impl Outcome {
    /// Whether a cell and lamps look as after the event. `lamps` has the lamps of a model.
    fn fits_lamps(&self, lamps: &impl Fn(InstanceId) -> Option<[f32; 8]>) -> bool {
        !self.lights.is_empty()
            && self.lights.iter().all(|(model, wanted)| {
                let now = lamps(*model);
                now.is_some_and(|now| {
                    let mut pairs = wanted.iter().zip(now);
                    // below 0 the event leaves the lamp alone
                    pairs.all(|(wanted, now)| wanted.is_none_or(|wanted| wanted < 0.0 || wanted == now))
                })
            })
    }

    fn fits_cell(&self, cell: &Contents) -> bool {
        let text = self
            .text
            .as_ref()
            .is_some_and(|text| text.eq_ignore_ascii_case(&cell.text));
        let mut values = self.values.iter().zip(cell.values);
        text && values.all(|(wanted, now)| wanted.is_none_or(|wanted| wanted == now))
    }
}

/// An event which makes a signal show an aspect.
#[derive(Clone, Debug, PartialEq)]
pub struct AspectEvent {
    /// The event.
    pub event: EventId,
    /// Its name without that of the signal, as the template means it: `s10`.
    pub alias: Name,
    /// What it asks for in the words of the system. Nothing: the system has no such aspect for this head.
    pub asked: Option<SignalAlias>,
    /// What it does.
    pub outcome: Outcome,
    /// It picks the aspect by the next signal: `_s2` of `sso5zpcpby` gives S2, S3, S4 or S5.
    pub picks: bool,
    /// It is a part of another one (`<signal>-s10`) and not to be called from outside.
    pub is_inner: bool,
}

impl AspectEvent {
    /// The aspect. Nothing for the dark signal and for one the system doesn't know.
    pub fn aspect(&self) -> Option<&Aspect> {
        self.asked.as_ref()?.request.aspect.as_ref()
    }
}

/// Why a signal isn't understood, or not wholly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Doubt {
    /// It has a memory cell, and no event is called after an aspect.
    NoAspects,
    /// Its events aren't those of any kind of signal of the system.
    NoKind,
    /// Some events are called after aspects which the head can't show.
    OddAspects,
    /// Some events write something else into the cell than the system has for their aspects.
    OddCell,
}

/// A signal of a scenery.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundSignal {
    /// Its name.
    pub name: Name,
    /// The memory cell drivers read it from. A repeater has none.
    pub cell: Option<MemCellId>,
    /// What it can show.
    pub head: Head,
    /// By what it shows it, in the order of their names.
    pub events: Vec<AspectEvent>,
    /// The signals after it which it asks by their memory cells, or which tell it what they show. More than one where the scenery picks
    /// between routes itself.
    pub next: Vec<usize>,
    /// Of a warning disc or a repeater: the signal it tells of.
    pub belongs_to: Option<usize>,
    /// What isn't understood of it.
    pub doubts: BTreeSet<Doubt>,
}

/// What a signal shows now.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// The aspect. Nothing where only the memory cell tells anything.
    pub aspect: Option<Aspect>,
    /// What it tells a train, by the instruction where the aspect is known and by the cell where it isn't.
    pub told: Indication,
}

impl FoundSignal {
    /// Whether something was made of it.
    pub fn is_understood(&self) -> bool {
        !self.doubts.contains(&Doubt::NoAspects) && !self.doubts.contains(&Doubt::NoKind)
    }

    /// The event which shows an aspect, to be called from outside.
    pub fn event_of(&self, aspect: &str) -> Option<&AspectEvent> {
        let mut events = self.events.iter().filter(|event| !event.is_inner);
        events.find(|event| event.aspect().is_some_and(|own| &*own.name == aspect))
    }

    /// What it shows, by its lamps and its cell as they are now. Nothing: neither tells anything.
    pub fn shown(
        &self,
        system: &dyn SignallingSystem,
        cell: Option<&Contents>,
        lamps: impl Fn(InstanceId) -> Option<[f32; 8]>,
    ) -> Option<Shown> {
        // an event which leaves most to others fits too much
        let known = || {
            self.events
                .iter()
                .filter(|event| !event.picks && event.asked.is_some())
        };
        let fits_cell = |event: &&AspectEvent| {
            cell.is_some_and(|cell| self.cell.is_some() && event.outcome.fits_cell(cell))
        };
        let fits_lamps = |event: &&AspectEvent| event.outcome.fits_lamps(&lamps);
        let found = known()
            .find(|event| fits_lamps(event) && fits_cell(event))
            // the cell is what trains go by: lamps which say otherwise are lit by somebody who told nobody
            .or_else(|| known().find(|event| fits_cell(event) && event.outcome.lights.is_empty()))
            .or_else(|| known().find(fits_lamps).filter(|_| self.cell.is_none()));
        if let Some(asked) = found.and_then(|event| event.asked.as_ref()) {
            let aspect = asked.request.aspect.clone().unwrap_or_default();
            return Some(Shown {
                told: system.interpret(&aspect, &self.head),
                aspect: Some(aspect),
            });
        }
        let told = Indication::of_cell(&cell?.text, cell?.values)?;
        Some(Shown { aspect: None, told })
    }
}

/// The kinds of names the templates have for the events of aspects.
fn alias_of(tail: &str) -> Option<&str> {
    let known = |start: &str, ends: &[&str]| tail.strip_prefix(start).is_some_and(|end| ends.contains(&end));
    let is_aspect = known(
        "s",
        &[
            "1", "1a", "2", "3", "4", "5", "5a", "6", "7", "8", "9", "10", "11", "12", "13", "10a", "11a",
            "12a", "13a", "4new", "4old", "v40", "z", "z1", "z2", "bls2", "bls10", "r1", "r2", "r3",
        ],
    ) || known("m", &["s1", "s2", "s15", "s40", "40", "1", "2"])
        || known(
            "o",
            &[
                "s1", "s2", "s3", "s4", "s4old", "d1", "d2", "d3", "d4", "t1", "t2", "t3",
            ],
        )
        || known("osp", &["1", "2"])
        || known("sp", &["1", "2", "3", "4", "4old"])
        || known("z", &["1", "2"])
        || matches!(tail, "uszk" | "ciemny" | "off");
    is_aspect.then_some(tail)
}

/// Whether the event puts the lamps out: many things have one of the name which are no signals.
fn is_dark(alias: &str) -> bool {
    matches!(alias, "uszk" | "ciemny" | "off")
}

/// The name of a signal and of its aspect out of that of an event, and whether it is one from within: `st_a_s10`, `st_a-s10`.
fn split(name: &str) -> Option<(&str, &str, bool)> {
    let at = name.rfind(['_', '-'])?;
    let (signal, tail) = (&name[..at], &name[at + 1..]);
    let alias = alias_of(tail).filter(|_| !signal.is_empty())?;
    Some((signal, alias, name.as_bytes()[at] == b'-'))
}

/// Whether the name is that of a thing of the signal: `a1_sem_info` is of `a1`, and `a10_s1` isn't.
fn is_of(name: &str, signal: &str) -> bool {
    let rest = name.strip_prefix(signal);
    rest.is_some_and(|rest| !rest.starts_with(|letter: char| letter.is_alphanumeric()))
}

/// What the parts of an event of an aspect do together.
#[derive(Default)]
struct Parts {
    outcome: Outcome,
    /// The cells written, with how the first of them is.
    written: Vec<MemCellId>,
    picks: bool,
    /// Cells which its conditions ask.
    asked: Vec<MemCellId>,
    /// Events of other signals it sets off.
    others: Vec<EventId>,
}

struct Reader<'a> {
    program: &'a Program,
    signals: &'a BTreeMap<&'a str, BTreeMap<Name, (EventId, bool)>>,
}

impl Reader<'_> {
    /// Whether an event is of another signal than this one.
    fn is_foreign(&self, name: &str, signal: &str) -> bool {
        !is_of(name, signal)
            || split(name).is_some_and(|(own, ..)| own != signal && self.signals.contains_key(own))
    }

    fn parts(&self, signal: &str, event: EventId) -> Parts {
        let mut parts = Parts::default();
        let mut left = vec![(event, true)];
        let mut seen = BTreeSet::new();
        for _ in 0..MOST_PARTS {
            let Some((id, is_first)) = left.pop() else { break };
            let Some(linked) = self.program.events.get(id.index()) else {
                continue;
            };
            if !seen.insert(id) || (!is_first && linked.delay >= PART_WITHIN) {
                continue;
            }
            if self.is_foreign(&linked.name, signal) {
                parts.others.push(id);
                continue;
            }
            match &linked.act {
                Act::Multiple { children, test, .. } => {
                    parts.asked.extend(compared(test));
                    let then = children.iter().filter(|(_, otherwise)| !otherwise);
                    let is_choice = |child: &EventId| {
                        let act = self.program.events.get(child.index()).map(|child| &child.act);
                        matches!(act, Some(Act::Multiple { test, .. }) if !compared(test).is_empty())
                    };
                    let choices = then.clone().filter(|(child, _)| is_choice(child)).count();
                    parts.picks |= choices > 1;
                    let all: Vec<EventId> = then.map(|(child, _)| *child).collect();
                    for child in all.into_iter().rev() {
                        if choices > 1 && is_choice(&child) {
                            // which of them runs isn't known, but whom they ask is
                            if let Some(Act::Multiple { test, .. }) =
                                self.program.events.get(child.index()).map(|child| &child.act)
                            {
                                parts.asked.extend(compared(test));
                            }
                        } else {
                            left.push((child, false));
                        }
                    }
                }
                Act::Write {
                    cells,
                    values,
                    add: false,
                    ..
                } => {
                    parts.written.extend(cells);
                    if values.text.is_some() {
                        parts.outcome.text.clone_from(&values.text);
                    }
                    for (own, new) in parts.outcome.values.iter_mut().zip(values.values) {
                        *own = new.or(*own);
                    }
                }
                Act::Lights(models, lamps) => {
                    for model in models {
                        let own = parts.outcome.lights.entry(*model).or_default();
                        for (own, new) in own.iter_mut().zip(lamps) {
                            *own = new.or(*own);
                        }
                    }
                }
                _ => {}
            }
        }
        parts
    }
}

fn compared(test: &Test) -> &[MemCellId] {
    if test.comparison.is_empty() {
        &[]
    } else {
        &test.cells
    }
}

/// The signals of a scenery.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoundSignals {
    all: Vec<FoundSignal>,
    names: BTreeMap<Name, usize>,
    cells: BTreeMap<MemCellId, usize>,
}

impl FoundSignals {
    /// Looks for them among the events of a scenery. The list is in the order of the names.
    pub fn of(program: &Program, system: &dyn SignallingSystem) -> Self {
        let mut groups: BTreeMap<&str, BTreeMap<Name, (EventId, bool)>> = BTreeMap::new();
        for (name, event) in &program.event_names {
            if let Some((signal, alias, is_inner)) = split(name) {
                let known = groups.entry(signal).or_default().entry(alias.into());
                // "a_s1" is the one to be called and "a-s1" a part of it
                let own = known.or_insert((*event, is_inner));
                if own.1 && !is_inner {
                    *own = (*event, false);
                }
            }
        }
        // those written as statements are known already, and their events say nothing
        let written: Vec<WrittenSignal<'_>> = (program.written_signals())
            .map(|signals| signals.signals().collect())
            .unwrap_or_default();
        groups.retain(|name, _| written.iter().all(|signal| **signal.name != **name));
        let mut found = Self::default();
        let mut links = Vec::new();
        groups.retain(|_, events| events.keys().any(|alias| !is_dark(alias)));
        // "a_light_s1" is a part of the signal "a", and "a_b_s1" the stop of a signal "a_b", which has a cell or a model
        let models: BTreeSet<&str> = (program.models.iter())
            .filter_map(|model| model.0.as_deref())
            .collect();
        let has_things = |name: &str| {
            let mut cells = CELL_ENDS.iter();
            models.contains(name) || cells.any(|end| program.cell(&format!("{name}{end}")).is_some())
        };
        let is_within = |name: &str| {
            let mut cuts = name.match_indices(['_', '-']);
            cuts.any(|(at, _)| groups.contains_key(&name[..at]))
        };
        let parts: BTreeSet<&str> = (groups.keys().copied())
            .filter(|name| is_within(name) && !has_things(name))
            .collect();
        groups.retain(|name, _| !parts.contains(name));
        let reader = Reader {
            program,
            signals: &groups,
        };
        for (name, events) in &groups {
            let Some((signal, link)) = read(&reader, system, name, events) else {
                continue;
            };
            let place = found.all.len();
            found.names.insert(signal.name.clone(), place);
            if let Some(cell) = signal.cell {
                found.cells.entry(cell).or_insert(place);
            }
            found.all.push(signal);
            links.push(link);
        }
        let first_written = found.all.len();
        found.add_written(&written);
        found.add_unnamed(program);
        found.join(program, &links, first_written..first_written + written.len());
        found.join_written(&written, first_written);
        found
    }

    /// Those written as statements.
    fn add_written(&mut self, written: &[WrittenSignal<'_>]) {
        for signal in written {
            let place = self.all.len();
            self.names.insert(signal.name.clone(), place);
            if let Some(cell) = signal.cell {
                self.cells.insert(cell, place);
            }
            let events = signal.events.iter().map(|event| AspectEvent {
                event: event.event,
                alias: event.alias.into(),
                asked: Some(event.asked.clone()),
                outcome: event.outcome.clone(),
                picks: event.picks,
                is_inner: false,
            });
            self.all.push(FoundSignal {
                name: signal.name.clone(),
                cell: signal.cell,
                head: signal.head.clone(),
                events: events.collect(),
                next: Vec::new(),
                belongs_to: None,
                doubts: BTreeSet::new(),
            });
        }
    }

    /// Joins them by what they refer to and whom they tell. They come one after the other from `first` on.
    fn join_written(&mut self, written: &[WrittenSignal<'_>], first: usize) {
        let is_disc = |kind: SignalKind| matches!(kind, SignalKind::Distant | SignalKind::Repeater);
        for (own, signal) in (first..).zip(written) {
            if let Some(other) = self.find(signal.refers_to).filter(|other| *other != own) {
                if is_disc(signal.head.kind) {
                    self.all[own].belongs_to = Some(other);
                } else if signal.head.kind.is_for_trains() && !self.all[own].next.contains(&other) {
                    self.all[own].next.push(other);
                }
            }
            if is_disc(signal.head.kind) {
                // a repeater of the signal a disc belongs to is told by the disc
                continue;
            }
            for told in &signal.tells {
                if let Some(other) = self
                    .find(told)
                    .filter(|other| is_disc(self.all[*other].head.kind))
                {
                    self.all[other].belongs_to = Some(own);
                }
            }
        }
    }

    /// Those with the cell of a signal and no event of an aspect.
    fn add_unnamed(&mut self, program: &Program) {
        for (number, place) in program.cells.iter().enumerate() {
            let cell = MemCellId::from(number);
            let named = place
                .name
                .as_ref()
                .and_then(|name| CELL_ENDS.iter().find_map(|end| name.strip_suffix(end)));
            let Some(name) = named.filter(|name| !name.is_empty() && !place.made) else {
                continue;
            };
            let text = &place.initial.contents.text;
            let is_signal = Indication::of_cell(text, place.initial.contents.values).is_some();
            if !is_signal || self.names.contains_key(name) || self.cells.contains_key(&cell) {
                continue;
            }
            self.names.insert(name.into(), self.all.len());
            self.cells.insert(cell, self.all.len());
            self.all.push(FoundSignal {
                name: name.into(),
                cell: Some(cell),
                head: Head::default(),
                events: Vec::new(),
                next: Vec::new(),
                belongs_to: None,
                doubts: BTreeSet::from([Doubt::NoAspects]),
            });
        }
    }

    /// Joins them by what they ask and tell each other, as the parameters of the templates do from the seventh on.
    /// Those at the places `written` say themselves what they are.
    fn join(&mut self, program: &Program, links: &[Link], written: std::ops::Range<usize>) {
        let mut next = vec![BTreeSet::new(); self.all.len()];
        for (own, link) in links.iter().enumerate() {
            let asked = link.asked.iter().filter_map(|cell| self.cells.get(cell));
            for other in asked.filter(|other| **other != own) {
                let is_told_by_disc = self.all[*other].head.kind == SignalKind::Distant;
                if !is_told_by_disc && self.all[own].head.kind != SignalKind::Crossing {
                    next[own].insert(*other);
                }
            }
            for event in &link.others {
                let name = program.event_name(*event).map(|name| &**name);
                let Some((other, alias, _)) = name.and_then(split) else {
                    continue;
                };
                let Some(other) = self.names.get(other).copied().filter(|other| *other != own) else {
                    continue;
                };
                match self.all[other].head.kind {
                    SignalKind::Distant | SignalKind::Repeater
                        if !matches!(
                            self.all[own].head.kind,
                            SignalKind::Distant | SignalKind::Repeater
                        ) =>
                    {
                        self.all[other].belongs_to = Some(own);
                    }
                    // a repeater of the signal a disc belongs to is told by the disc
                    SignalKind::Distant | SignalKind::Repeater => {}
                    // told what this one shows: it stands before it
                    SignalKind::Main | SignalKind::Block if alias_tells_the_rear(alias) => {
                        next[other].insert(own);
                    }
                    _ => {}
                }
            }
        }
        for (signal, next) in self.all.iter_mut().zip(next) {
            signal.next = next.into_iter().collect();
        }
        let of_block: Vec<bool> = (self.all.iter())
            .map(|signal| {
                let mut next = signal.next.iter();
                next.any(|next| self.all[*next].head.kind == SignalKind::Block)
            })
            .collect();
        for (place, (signal, is_exit)) in self.all.iter_mut().zip(of_block).enumerate() {
            if is_exit && !written.contains(&place) && signal.head.kind == SignalKind::Main {
                (signal.head.exit, signal.head.exit_to_automatic_block) = (true, true);
            }
        }
    }

    /// All of them.
    pub fn all(&self) -> &[FoundSignal] {
        &self.all
    }

    /// The place in the list of the one of a name.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }

    /// The place in the list of the one drivers read from a cell.
    pub fn of_cell(&self, cell: MemCellId) -> Option<usize> {
        self.cells.get(&cell).copied()
    }
}

/// Whether the event tells a signal what the one after it shows.
fn alias_tells_the_rear(alias: &str) -> bool {
    alias.starts_with("os")
        || alias.starts_with("sbls")
        || matches!(alias, "s2" | "s3" | "s5" | "s5a" | "ciemny")
}

struct Link {
    asked: Vec<MemCellId>,
    others: Vec<EventId>,
}

/// Makes a signal of the events called after it. Nothing: they are of something else which only is called so.
fn read(
    reader: &Reader<'_>,
    system: &dyn SignallingSystem,
    name: &str,
    events: &BTreeMap<Name, (EventId, bool)>,
) -> Option<(FoundSignal, Link)> {
    let parts: Vec<(&Name, EventId, bool, Parts)> = (events.iter())
        .map(|(alias, (event, is_inner))| (alias, *event, *is_inner, reader.parts(name, *event)))
        .collect();
    let mut written: BTreeMap<MemCellId, usize> = BTreeMap::new();
    for cell in parts
        .iter()
        .flat_map(|part| part.3.written.iter().collect::<BTreeSet<_>>())
    {
        *written.entry(*cell).or_default() += 1;
    }
    let most = written.values().max().copied();
    let cell = written
        .iter()
        .find(|(_, count)| Some(**count) == most)
        .map(|(cell, _)| *cell);
    let speaks = |part: &Parts| {
        let text = part.outcome.text.as_deref();
        text.is_some_and(|text| Indication::of_cell(text, [0.0; 2]).is_some())
    };
    let speaks = parts.iter().any(|part| speaks(&part.3));
    let cell = cell.filter(|_| speaks);
    let outcomes: Vec<(&str, &Outcome)> = (parts.iter())
        .filter(|part| !part.3.picks)
        .map(|part| (&**part.0, &part.3.outcome))
        .collect();
    let made = head_of(
        name,
        reader.program,
        &outcomes,
        events.keys().map(|alias| &**alias),
    );
    let (head, aliases) = made.unwrap_or_default();
    // things which only are called so: they tell a train nothing and don't look like a disc either
    let is_disc = matches!(head.kind, SignalKind::Distant | SignalKind::Repeater) && !head.lamps.is_empty();
    if cell.is_none() && !is_disc {
        return None;
    }
    let mut doubts = BTreeSet::new();
    if aliases.is_empty() {
        doubts.insert(Doubt::NoKind);
    }
    let mut link = Link {
        asked: Vec::new(),
        others: Vec::new(),
    };
    let mut made = Vec::new();
    for (alias, event, is_inner, part) in parts {
        link.asked.extend(part.asked);
        link.others.extend(part.others);
        let meant = aliases.get(&**alias).map_or(&**alias, |meant| meant.as_str());
        let asked = (!aliases.is_empty())
            .then(|| SignalAlias::read(meant, system, &head))
            .flatten();
        if asked.is_none() && !aliases.is_empty() {
            doubts.insert(Doubt::OddAspects);
        }
        let aspect = asked.as_ref().and_then(|asked| asked.request.aspect.as_ref());
        if let (Some(aspect), Some(asked), false) = (aspect, &asked, part.picks) {
            let context = CellContext {
                shunting_speed: asked
                    .request
                    .shunting_speed
                    .unwrap_or(CellContext::default().shunting_speed),
                distance: CellContext::default().distance,
            };
            let wanted = cell_of(&system.interpret(aspect, &head), head.kind, context);
            if cell.is_some() && !writes(&part.outcome, wanted.as_ref()) {
                doubts.insert(Doubt::OddCell);
            }
        }
        made.push(AspectEvent {
            event,
            alias: meant.into(),
            asked,
            outcome: part.outcome,
            picks: part.picks,
            is_inner,
        });
    }
    let signal = FoundSignal {
        name: name.into(),
        cell,
        head,
        events: made,
        next: Vec::new(),
        belongs_to: None,
        doubts,
    };
    Some((signal, link))
}

/// Whether an event writes the cell of the system. What it leaves as it was isn't against it.
fn writes(outcome: &Outcome, wanted: Option<&SignalCell>) -> bool {
    let Some(wanted) = wanted else {
        return outcome.text.is_none();
    };
    let text = outcome.text.as_ref();
    let mut values = outcome.values.iter().zip(wanted.values);
    text.is_none_or(|text| text.eq_ignore_ascii_case(&wanted.command))
        && values.all(|(own, wanted)| own.is_none_or(|own| own == wanted))
}

/// The memory cell a driver reads at an event of a track: of the event itself, or of what a `multiple` sets off, as at the older warning
/// discs of level crossings.
pub fn cell_read_at(program: &Program, event: EventId) -> Option<MemCellId> {
    match &program.events.get(event.index())?.act {
        Act::Get(cell) => Some(*cell),
        Act::Multiple { children, .. } => {
            children
                .iter()
                .find_map(|(child, _)| match &program.events.get(child.index())?.act {
                    Act::Get(cell) => Some(*cell),
                    _ => None,
                })
        }
        _ => None,
    }
}

/// The events which throw a switch and do nothing else, to its two paths: the scenery's own way to do it.
pub fn switch_events(program: &Program) -> BTreeMap<rsz_core::TrackId, [Option<EventId>; 2]> {
    let mut known: BTreeMap<rsz_core::TrackId, [Option<EventId>; 2]> = BTreeMap::new();
    for (number, event) in program.events.iter().enumerate() {
        let id = EventId::from(number);
        if event.ignored || program.event(&event.name) != Some(id) || event.next.is_some() {
            continue;
        }
        if let Act::Switch { tracks, state, .. } = &event.act
            && let [track] = tracks[..]
        {
            let slot = &mut known.entry(track).or_default()[(state & 1) as usize];
            slot.get_or_insert(id);
        }
    }
    known
}

#[cfg(test)]
mod tests;
