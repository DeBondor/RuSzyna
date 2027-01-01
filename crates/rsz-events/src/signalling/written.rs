// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/signals.h, simulation/signals.cpp, world/worldsourcesignal.cpp (read into the definition)
//! The signals written as statements of a scenery, `node ... signal ... endsignal`: what each shows, writes into its memory cell, lights in
//! its models and tells its discs.
//!
//! The linker puts them in, with what they write at the start, and [`Events`](crate::Events) has the table of a running scenery. What
//! changes of a signal is kept in a memory cell of its own, `<signal>:asked`, as a text ([`SignalTable::state_of`]). So a saved drive, a
//! player who joins late and the cells a session tells have it without a word more in any of their formats.

use std::collections::BTreeMap;

use rsz_core::{EventId, InstanceId, MemCellId};
use rsz_scenery::Name;
use rsz_scenery::signal::{Kind, Part, Signal, Standing, Trait};

use super::aliases::{SignalAlias, aliases_of, announcing_event};
use super::cell::{AspectOverride, SignalCell};
use super::found::{Outcome, Shown};
use super::indication::{Aspect, Head, Indication, IntentKind, SignalKind};
use super::network::{SignalDefinition, SignalNetwork, SignalState};
use super::system::{SignallingSystem, system};
use crate::cell::Contents;

/// The states of the lamps of a model, as [`Effect::Lights`](crate::Effect::Lights) has them.
type Lamps = [Option<f32>; 8];
/// The events by which a disc is told what a signal shows, by their number less one.
type Telling = [Option<EventId>; 4];

/// What a signal does outside of itself, with the names resolved.
#[derive(Clone, Debug)]
struct Placed {
    name: Name,
    system: String,
    /// The models it lights, each with its part.
    models: Vec<(Part, InstanceId)>,
    /// The cell drivers read. A repeater has none.
    cell: Option<MemCellId>,
    /// The cell its state is kept in.
    state: Option<MemCellId>,
    /// Its warning discs and repeaters.
    tells: Vec<(Name, Telling)>,
    /// Its events, by what each asks for.
    events: Vec<(&'static str, EventId)>,
}

/// What to write, to light and to set off as a signal has changed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Change {
    /// The cell drivers read, with what is in it now.
    pub cell: Option<(MemCellId, Contents)>,
    /// The cell its state is kept in.
    pub state: Option<(MemCellId, Contents)>,
    pub lights: Vec<(InstanceId, Lamps)>,
    /// The events of the discs which are told.
    pub tells: Vec<EventId>,
}

/// What an event of a signal does where the next signal isn't known.
#[derive(Clone, Debug)]
pub(crate) struct WrittenEvent {
    pub event: EventId,
    pub alias: &'static str,
    pub asked: SignalAlias,
    pub outcome: Outcome,
    /// The aspect goes by the next signal as well.
    pub picks: bool,
}

/// A signal for whoever looks at all of a scenery.
pub(crate) struct WrittenSignal<'a> {
    pub name: &'a Name,
    pub cell: Option<MemCellId>,
    pub head: &'a Head,
    /// The signal it refers to. Empty: none.
    pub refers_to: &'a Name,
    pub tells: Vec<&'a Name>,
    pub events: Vec<WrittenEvent>,
}

/// The signals a scenery writes as statements (`SignalTable`).
#[derive(Clone, Debug, Default)]
pub struct SignalTable {
    networks: BTreeMap<String, SignalNetwork<'static>>,
    /// In the order of the scenery.
    placed: Vec<Placed>,
    names: BTreeMap<Name, usize>,
    states: BTreeMap<MemCellId, usize>,
    /// When the next substitute signal goes out, so that a step in which none does costs nothing.
    next_out: Option<f64>,
}

/// What a signal is, by the word of its statement.
pub(crate) fn kind_of(kind: Kind) -> SignalKind {
    match kind {
        Kind::Main => SignalKind::Main,
        Kind::Block => SignalKind::Block,
        Kind::Distant => SignalKind::Distant,
        Kind::Repeater => SignalKind::Repeater,
        Kind::Shunting => SignalKind::Shunting,
        Kind::Crossing => SignalKind::Crossing,
        Kind::Blocking => SignalKind::Blocking,
        Kind::Hump => SignalKind::Hump,
    }
}

/// What a signal is, by its statement (`world_source_signal::ReadSignal`).
pub(crate) fn definition_of(signal: &Signal) -> SignalDefinition {
    let has = |wanted: Trait| signal.traits.contains(&wanted);
    let head = Head {
        kind: kind_of(signal.kind),
        lamps: signal.lamps.clone(),
        stripes: signal.stripes.clone(),
        arms: signal.arms.clamp(0, i32::from(u8::MAX)) as u8,
        entry: signal.place == Some(Standing::Entry),
        exit: signal.place == Some(Standing::Exit),
        exit_to_automatic_block: false,
        last_automatic: has(Trait::LastAutomatic),
        four_aspect_block: has(Trait::FourAspects),
        shunting: has(Trait::Shunting),
        freight_may_pass_at_stop: has(Trait::FreightMayPass),
        speed_indicators: signal.speeds.clone(),
        speed_plate: signal.speed_plate,
        left_track_indicator: has(Trait::LeftTrack),
        dependent_on_next: !has(Trait::Independent),
        cancelled: has(Trait::Cancelled),
        short_block: has(Trait::ShortBlock),
        short_block_after_next: has(Trait::ShortBlockAfterNext),
    };
    let own = signal.own.iter().map(|own| {
        let cell = own.cell.as_ref();
        let differs = AspectOverride {
            cell: cell.map(|(command, [first, second])| SignalCell::new(command, *first, *second)),
            lights: own.lights.clone(),
        };
        (Name::from(&*own.aspect), differs)
    });
    let usual = SignalDefinition::new(signal.node.name.as_deref().unwrap_or_default(), head);
    SignalDefinition {
        refers_to: signal.refers_to.as_deref().unwrap_or_default().into(),
        distance: signal.distance.unwrap_or(usual.distance),
        overrides: own.collect(),
        ..usual
    }
}

/// The end of the name of its memory cell. A repeater has none.
pub(crate) fn cell_suffix(kind: SignalKind) -> Option<&'static str> {
    match kind {
        SignalKind::Repeater => None,
        SignalKind::Distant => Some("_sem_distmem"),
        _ => Some("_sem_mem"),
    }
}

/// The end of the name of the event by which drivers read the cell.
pub(crate) fn reading_suffix(kind: SignalKind) -> Option<&'static str> {
    Some(match cell_suffix(kind)? {
        "_sem_mem" => "_sem_info",
        _ => "_sem_distinfo",
    })
}

/// The states of the lamps of a model out of the values of the event `lights`: -1 leaves a lamp as it is.
fn lamps_of(values: &[i32]) -> Lamps {
    let mut lamps = Lamps::default();
    for (lamp, value) in lamps.iter_mut().zip(values) {
        *lamp = (*value != -1).then_some(*value as f32);
    }
    lamps
}

/// What a signal lights in its models.
fn lights(
    network: &SignalNetwork<'_>,
    name: &str,
    models: &[(Part, InstanceId)],
) -> Vec<(InstanceId, Lamps)> {
    let (Some(definition), Some(state)) = (network.definition(name), network.find(name)) else {
        return Vec::new();
    };
    let values = network.lights(name);
    // the lamps from the top, a place without a lamp left out as in the models, then the stripes
    let count = definition.head.lamps.chars().filter(|lamp| *lamp != 'x').count();
    let (lamps, stripes) = values.split_at(count.min(values.len()));
    let left_track = [i32::from(state.shown.left_track)];
    let values = |part: Part| match part {
        Part::Lamps => lamps,
        Part::Stripes => stripes,
        Part::LeftTrack => &left_track[..],
    };
    models
        .iter()
        .map(|(part, model)| (*model, lamps_of(values(*part))))
        .collect()
}

/// The word for what isn't there in the text of a state.
const NOTHING: &str = "-";

/// The state of a signal as a text and two numbers: what it was asked for, whether the indicator of the other track is to be lit, then what
/// it shows with its indicators; and when its substitute signal goes out.
fn written(state: &SignalState) -> Contents {
    let number = |number: Option<i32>| number.map_or_else(|| NOTHING.to_owned(), |number| number.to_string());
    let word = |word: &str| if word.is_empty() { NOTHING } else { word }.to_owned();
    let shown = &state.shown;
    let words = [
        word(state.event.as_deref().unwrap_or_default()),
        u8::from(state.asked.intent.left_track).to_string(),
        word(&shown.name),
        number(shown.speed_indicator),
        number(shown.speed_indicator_ahead),
        u8::from(shown.left_track).to_string(),
    ];
    Contents::new(words.join(" "), [state.substitute_until.unwrap_or(-1.0), 0.0])
}

/// The state out of its text. Nothing for a text which can't be one of this head: it may come from a file or from the line.
fn read(contents: &Contents, system: &dyn SignallingSystem, head: &Head) -> Option<SignalState> {
    let words: Vec<&str> = contents.text.split(' ').collect();
    let [event, left, shown, indicator, ahead, left_shown] = words[..] else {
        return None;
    };
    let flag = |word: &str| match word {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    };
    let number = |word: &str| match word {
        NOTHING => Some(None),
        word => word.parse().ok().map(Some),
    };
    let event = Some(event).filter(|event| *event != NOTHING);
    let mut asked = match event {
        Some(event) => {
            let alias = SignalAlias::read(event, system, head)?;
            alias.left_track.is_none().then_some(alias.request)?
        }
        None => Default::default(),
    };
    asked.light_left_track(flag(left)?);
    let name = if shown == NOTHING { "" } else { shown };
    if !name.is_empty() && !system.can_show(name, head) {
        return None;
    }
    let until = contents.values[0];
    Some(SignalState {
        asked,
        event: event.map(Into::into),
        substitute_until: (until.is_finite() && until >= 0.0).then_some(until),
        shown: Aspect {
            name: name.into(),
            speed_indicator: number(indicator)?,
            speed_indicator_ahead: number(ahead)?,
            left_track: flag(left_shown)?,
        },
    })
}

impl SignalTable {
    /// Adds a signal. False: there is one of the name already, or no such signalling system. One of the automatic block starts with the
    /// green, whose event works only from the orange later on.
    pub(crate) fn add(&mut self, signal: &Signal) -> bool {
        let definition = definition_of(signal);
        let name = definition.name.clone();
        let Some(rules) = system(&signal.system).filter(|_| !self.names.contains_key(&name)) else {
            return false;
        };
        let network = self.networks.entry(signal.system.clone());
        let network = network.or_insert_with(|| SignalNetwork::new(rules));
        let is_block = definition.head.kind == SignalKind::Block;
        network.add(definition);
        if is_block {
            network.begin_with(&name, "s2");
        }
        self.names.insert(name.clone(), self.placed.len());
        self.placed.push(Placed {
            name,
            system: signal.system.clone(),
            models: Vec::new(),
            cell: None,
            state: None,
            tells: Vec::new(),
            events: Vec::new(),
        });
        true
    }

    /// The place of a signal in the order of the scenery.
    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }

    /// The name of the one at a place.
    pub(crate) fn name_of(&self, place: usize) -> Option<&Name> {
        self.placed.get(place).map(|placed| &placed.name)
    }

    fn of(&self, place: usize) -> Option<(&Placed, &SignalNetwork<'static>, &SignalDefinition)> {
        let placed = self.placed.get(place)?;
        let network = self.networks.get(&placed.system)?;
        Some((placed, network, network.definition(&placed.name)?))
    }

    /// The events a signal answers to, by their names without its own.
    pub(crate) fn events_of(&self, name: &str) -> Vec<&'static str> {
        let own = self.find(name).and_then(|place| self.of(place));
        own.map_or_else(Vec::new, |(_, network, definition)| {
            aliases_of(network.system(), &definition.head)
        })
    }

    /// The aspects a statement describes which its signal never shows, for its head can't.
    pub(crate) fn unused_aspects(&self, name: &str) -> Vec<Name> {
        let Some((_, network, definition)) = self.find(name).and_then(|place| self.of(place)) else {
            return Vec::new();
        };
        // the empty name is the signal with its lamps out
        let described = definition.overrides.keys().filter(|aspect| !aspect.is_empty());
        described
            .filter(|aspect| !network.system().can_show(aspect, &definition.head))
            .cloned()
            .collect()
    }

    /// Which event of the scenery asks a signal for what.
    pub(crate) fn set_event(&mut self, name: &str, alias: &'static str, event: EventId) {
        if let Some(place) = self.find(name) {
            self.placed[place].events.push((alias, event));
        }
    }

    /// Where a signal writes, what it lights and whom it tells.
    pub(crate) fn resolve(
        &mut self,
        name: &str,
        cells: [Option<MemCellId>; 2],
        models: Vec<(Part, InstanceId)>,
        tells: Vec<(Name, Telling)>,
    ) {
        let Some(place) = self.find(name) else { return };
        let placed = &mut self.placed[place];
        [placed.cell, placed.state] = cells;
        (placed.models, placed.tells) = (models, tells);
        if let Some(state) = placed.state {
            self.states.insert(state, place);
        }
    }

    /// What a signal keeps, writes and lights now, without telling its discs.
    fn change(&self, place: usize) -> Option<Change> {
        let (placed, network, _) = self.of(place)?;
        let cell = network.cell(&placed.name);
        Some(Change {
            cell: placed
                .cell
                .zip(cell)
                .map(|(cell, holds)| (cell, Contents::new(holds.command, holds.values))),
            state: placed.state.zip(network.find(&placed.name).map(written)),
            lights: lights(network, &placed.name, &placed.models),
            tells: Vec::new(),
        })
    }

    /// The events which tell the discs of a signal what it shows.
    fn tells(&self, place: usize) -> Vec<EventId> {
        let Some((placed, network, definition)) = self.of(place).filter(|own| !own.0.tells.is_empty()) else {
            return Vec::new();
        };
        let Some(told) = network.indication_of(&placed.name) else {
            return Vec::new();
        };
        let number = announcing_event(&told, definition.head.kind);
        let events = placed.tells.iter().filter_map(|(_, events)| events[number - 1]);
        events.collect()
    }

    /// Takes the signals which changed, each with what it does.
    fn take_changes(&mut self, are_told: bool) -> Vec<Change> {
        let changed: Vec<Name> = self
            .networks
            .values_mut()
            .flat_map(SignalNetwork::take_changed)
            .collect();
        self.next_out = (self.networks.values())
            .filter_map(SignalNetwork::next_out)
            .reduce(f64::min);
        let places = changed.iter().filter_map(|name| self.find(name));
        places
            .filter_map(|place| {
                let change = self.change(place)?;
                let tells = if are_told { self.tells(place) } else { Vec::new() };
                Some(Change { tells, ..change })
            })
            .collect()
    }

    /// What all signals write and light before the first step. The discs aren't told: the scenery has them as they are at the start.
    pub(crate) fn show_all(&mut self) -> Vec<Change> {
        for network in self.networks.values_mut() {
            network.take_changed();
        }
        // in the order of their names
        self.names
            .values()
            .filter_map(|place| self.change(*place))
            .collect()
    }

    /// Asks a signal by what its event is called after. False: it can't show that now. What changed is to be done either way.
    pub(crate) fn ask_by_alias(&mut self, place: usize, alias: &str, now: f64) -> (bool, Vec<Change>) {
        let Some(placed) = self.placed.get(place) else {
            return (false, Vec::new());
        };
        let network = self.networks.get_mut(&placed.system);
        let taken = network.is_some_and(|network| network.ask_by_alias(&placed.name, alias, now));
        // the indicator of the other track says nothing to the discs, and a repeater keeps what it is told by sp1 to sp4
        let are_told = !alias.starts_with("w24") && !alias.starts_with("sp");
        (taken, self.take_changes(are_told))
    }

    /// Whether a substitute signal is to go out by now.
    pub(crate) fn is_due(&self, now: f64) -> bool {
        self.next_out.is_some_and(|until| now >= until)
    }

    /// Puts out the substitute signals whose time is over.
    pub(crate) fn update(&mut self, now: f64) -> Vec<Change> {
        for network in self.networks.values_mut() {
            network.update(now);
        }
        self.take_changes(true)
    }

    /// Asks every signal again for what it was asked for, as the original does it with a saved drive: for a scenery in which the signals
    /// aren't what they were.
    pub(crate) fn restore(&mut self) -> Vec<Change> {
        let names: Vec<_> = self
            .placed
            .iter()
            .map(|placed| (&placed.name, &placed.system))
            .collect();
        for (name, system) in names {
            if let Some(network) = self.networks.get_mut(system)
                && let Some(state) = network.find(name).cloned()
            {
                network.restore(name, state.asked, state.substitute_until);
            }
        }
        self.take_changes(false)
    }

    /// Whether a memory cell is one in which the state of a signal is kept.
    pub(crate) fn is_state(&self, cell: MemCellId) -> bool {
        self.states.contains_key(&cell)
    }

    /// Takes the state of a signal over from its cell. One which makes no sense changes nothing.
    pub(crate) fn take_over(&mut self, cell: MemCellId, contents: &Contents) {
        let Some((placed, network, definition)) = self.states.get(&cell).and_then(|place| self.of(*place))
        else {
            return;
        };
        let Some(state) = read(contents, network.system(), &definition.head) else {
            return;
        };
        let (name, system) = (placed.name.clone(), placed.system.clone());
        if let Some(network) = self.networks.get_mut(&system) {
            network.put_back(&name, state);
        }
        self.next_out = (self.networks.values())
            .filter_map(SignalNetwork::next_out)
            .reduce(f64::min);
    }

    /// The names, in their order.
    pub fn names(&self) -> impl Iterator<Item = &Name> {
        self.names.keys()
    }

    /// What is asked of a signal and what it shows.
    pub fn state_of(&self, name: &str) -> Option<&SignalState> {
        let (placed, network, _) = self.of(self.find(name)?)?;
        network.find(&placed.name)
    }

    /// What the signal of a memory cell (`<signal>_sem_mem`, `<signal>_sem_distmem`) tells, with its head, while the cell holds what the
    /// signal wrote there: an event of the scenery may write to it too, and then that counts.
    pub fn told_by(&self, cell: &str, held: &SignalCell) -> Option<(Indication, Head)> {
        let (name, suffix) = cell.split_at(cell.rfind("_sem_")?);
        let (_, network, definition) = self.of(self.find(name)?)?;
        let is_own = cell_suffix(definition.head.kind) == Some(suffix);
        (is_own && network.cell(name).as_ref() == Some(held))
            .then(|| Some((network.indication_of(name)?, definition.head.clone())))?
    }

    /// What a signal shows and what that means, with what its cell holds now. Nothing for a signal which isn't one of these. Where the
    /// scenery wrote something else into the cell, that is what trains go by.
    pub fn shown(&self, name: &str, cell: Option<&Contents>) -> Option<Shown> {
        let (_, network, _) = self.of(self.find(name)?)?;
        let own = network.cell(name);
        if let Some(held) = cell
            && own.is_none_or(|own| own.command != held.text || own.values != held.values)
        {
            let told = Indication::of_cell(&held.text, held.values)?;
            return Some(Shown { aspect: None, told });
        }
        Some(Shown {
            aspect: Some(network.find(name)?.shown.clone()),
            told: network.indication_of(name)?,
        })
    }

    /// All signals with what their events do, in the order of their names.
    pub(crate) fn signals(&self) -> impl Iterator<Item = WrittenSignal<'_>> {
        self.names.values().filter_map(|place| {
            let (placed, network, definition) = self.of(*place)?;
            let has_next = definition.head.dependent_on_next && network.find(&definition.refers_to).is_some();
            let events = (placed.events.iter())
                .filter_map(|(alias, event)| {
                    written_event(placed, network.system(), definition, has_next, (alias, *event))
                })
                .collect();
            Some(WrittenSignal {
                name: &placed.name,
                cell: placed.cell,
                head: &definition.head,
                refers_to: &definition.refers_to,
                tells: placed.tells.iter().map(|(name, _)| name).collect(),
                events,
            })
        })
    }
}

/// What an event does to the signal alone. Nothing for those of the indicator of the other track, which show no aspect.
fn written_event(
    placed: &Placed,
    rules: &dyn SignallingSystem,
    definition: &SignalDefinition,
    has_next: bool,
    (alias, event): (&'static str, EventId),
) -> Option<WrittenEvent> {
    let asked =
        SignalAlias::read(alias, rules, &definition.head).filter(|asked| asked.left_track.is_none())?;
    let mut alone = SignalNetwork::new(rules);
    alone.add(SignalDefinition {
        refers_to: Name::default(),
        ..definition.clone()
    });
    alone.ask(&definition.name, asked.request.clone(), 0.0);
    let cell = alone.cell(&definition.name);
    let lasting = placed.models.iter().filter(|(part, _)| *part != Part::LeftTrack);
    let lasting: Vec<_> = lasting.copied().collect();
    let request = &asked.request;
    let picks = has_next && !request.dark && {
        let after = |values| {
            let next = Indication::of_cell("SetVelocity", values);
            rules.compose(&request.intent, next.as_ref(), &definition.head)
        };
        let is_led = matches!(definition.head.kind, SignalKind::Distant | SignalKind::Repeater);
        (is_led || request.intent.kind == IntentKind::Proceed) && after([0.0, 0.0]) != after([-1.0, -1.0])
    };
    Some(WrittenEvent {
        event,
        alias,
        outcome: Outcome {
            text: cell.as_ref().map(|cell| cell.command.clone()),
            values: cell.map_or([None; 2], |cell| cell.values.map(Some)),
            lights: lights(&alone, &definition.name, &lasting).into_iter().collect(),
        },
        asked,
        picks,
    })
}

#[cfg(test)]
mod tests;
