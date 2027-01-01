// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.h, world/EvLaunch.h, world/Track.h
//! What a scenery says about its events, with the names resolved.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId};
use rsz_scenery::{
    Animation, Buckle, CellValues, Command, Comparison, DisconnectorState, Name, Parts, Timing, Trigger,
};
use rsz_text::{Diagnostics, Location, Severity};

use crate::cell::Cell;
use crate::ids::{LauncherId, PartId, PowerSourceId, SectionId, SoundId};
use crate::launcher::Grid;
use crate::run::Question;
use crate::signalling::SignalTable;
use crate::world::{Effect, SceneNode};

/// What has to hold for an event to run, with its targets resolved.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Test {
    pub probability: Option<f32>,
    pub occupied: bool,
    pub free: bool,
    pub tracks: Vec<TrackId>,
    pub cells: Vec<MemCellId>,
    /// Empty: nothing is compared.
    pub comparison: Comparison,
}

/// What an event does, with its targets resolved.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    /// What it needs is missing.
    Nothing,
    Write {
        cells: Vec<MemCellId>,
        values: CellValues,
        add: bool,
        test: Test,
    },
    Copy {
        source: MemCellId,
        parts: Parts,
        cells: Vec<MemCellId>,
    },
    Get(MemCellId),
    Put {
        position: DVec3,
        command: Command,
        text: Name,
        values: [f64; 2],
    },
    WhoIs {
        question: Question,
        parts: Parts,
        cells: Vec<MemCellId>,
    },
    /// All cells if there are none.
    Log(Vec<MemCellId>),
    Multiple {
        /// The event, and whether it runs when the test fails.
        children: Vec<(EventId, bool)>,
        test: Test,
        /// Something may run when the test fails: the number of the `else` words is odd.
        has_else: bool,
    },
    Switch {
        tracks: Vec<TrackId>,
        state: i32,
        speed: Option<f32>,
        lag: Option<f32>,
    },
    TrackVelocity(Vec<TrackId>, f32),
    TrackBuckle(Vec<TrackId>, Buckle),
    Disconnector(Vec<Name>, DisconnectorState),
    Sound {
        sounds: Vec<SoundId>,
        mode: i32,
        channel: i32,
    },
    Texture {
        models: Vec<InstanceId>,
        slot: u8,
        skin: Name,
        cell: Option<MemCellId>,
    },
    Animation {
        models: Vec<InstanceId>,
        parts: Vec<PartId>,
        animation: Animation,
    },
    Lights(Vec<InstanceId>, [Option<f32>; 8]),
    Voltage(Vec<PowerSourceId>, f32),
    Visible(Vec<SceneNode>, bool),
    Friction(f32),
    Message(String),
    /// Asks a signal written as a statement for an aspect, by the place of the signal and what the event is called after it.
    Signal(usize, &'static str),
}

/// An event with its place among those of the same name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Linked {
    pub name: Name,
    pub delay: f64,
    pub random_delay: f64,
    pub departure_delay: Option<f64>,
    /// It never runs: something it needs is missing, or others of its name run in its place.
    pub ignored: bool,
    /// Drivers read it ahead; it doesn't go into the queue.
    pub passive: bool,
    /// The next event of the same name.
    pub next: Option<EventId>,
    /// The first of its name, put into the queue as the scenery loads.
    pub at_start: bool,
    pub act: Act,
}

impl Linked {
    /// It runs at once, without the queue, which could lose an addition.
    pub fn is_instant(&self) -> bool {
        self.delay == 0.0 && matches!(self.act, Act::Write { add: true, .. })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CellPlace {
    pub name: Option<Name>,
    pub position: DVec3,
    pub track: Option<TrackId>,
    /// The event `<name>:sent`, set off when a driver took the command.
    pub sent: Option<EventId>,
    pub initial: Cell,
    /// The scenery doesn't have it.
    pub made: bool,
    /// The state of a signal is kept in it: no matter of the scenery.
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LinkedLauncher {
    pub name: Option<Name>,
    pub position: DVec3,
    /// Squared, but for a negative one, which stands for any distance.
    pub radius: f64,
    pub trigger: Option<Trigger>,
    pub timing: Timing,
    pub event: Option<EventId>,
    pub shift_event: Option<EventId>,
    pub condition: Option<(MemCellId, Comparison)>,
    pub by_train: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LinkedSection {
    pub name: Name,
    pub parent: Option<SectionId>,
    pub cell: MemCellId,
    pub busy: Option<EventId>,
    pub free: Option<EventId>,
    pub more: Option<EventId>,
    pub fewer: Option<EventId>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LinkedTrack {
    pub name: Option<Name>,
    pub driven: [Vec<EventId>; 3],
    pub any: [Vec<EventId>; 3],
    pub sections: Vec<SectionId>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Part {
    pub model: InstanceId,
    pub submodel: Name,
    /// The event `<model>.<submodel>:done`.
    pub done: Option<EventId>,
}

/// What a track sets events off for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Passage {
    /// A vehicle stands on it: `event0`.
    Standing,
    /// A vehicle leaves it by its start: `event1`.
    ByStart,
    /// A vehicle leaves it by its end: `event2`.
    ByEnd,
}

impl Passage {
    /// All of them.
    pub const ALL: [Self; 3] = [Self::Standing, Self::ByStart, Self::ByEnd];
}

/// What a name was to be the name of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)]
pub enum Wanted {
    MemoryCell,
    Track,
    Event,
    Sound,
    Model,
    Submodel,
    PowerSource,
    /// A model, a track or a wire.
    Node,
}

impl fmt::Display for Wanted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MemoryCell => "memory cell",
            Self::Track => "track",
            Self::Event => "event",
            Self::Sound => "sound",
            Self::Model => "model",
            Self::Submodel => "submodel",
            Self::PowerSource => "power source",
            Self::Node => "node",
        })
    }
}

/// What has a fault.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Subject {
    Event(Name),
    Track(Option<Name>),
    MemoryCell(Option<Name>),
    Launcher(Option<Name>),
    Section(Name),
    Signal(Name),
}

impl fmt::Display for Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, name) = match self {
            Self::Event(name) => ("event", Some(name)),
            Self::Section(name) => ("section", Some(name)),
            Self::Signal(name) => ("signal", Some(name)),
            Self::Track(name) => ("track", name.as_ref()),
            Self::MemoryCell(name) => ("memory cell", name.as_ref()),
            Self::Launcher(name) => ("event launcher", name.as_ref()),
        };
        match name {
            Some(name) => write!(f, "the {kind} \"{name}\""),
            None => write!(f, "a {kind} without a name"),
        }
    }
}

/// What is wrong.
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum Problem {
    /// There is nothing of the name.
    #[error("can't find the {wanted} \"{name}\"")]
    Missing {
        /// What was looked for.
        wanted: Wanted,
        /// Its name.
        name: Name,
    },
    /// Several events have one name, and they aren't joined: the first doesn't run, and it is the one the name calls, so
    /// the name does nothing. Those of the others with a negative delay run at the start, a first one which is a
    /// `multiple` runs, and a first one which is an `addvalues` without a delay passes the call on.
    #[error("has the name of an event before it")]
    RepeatedName,
    /// The test of the tracks passes every time, because the event has no targets.
    #[error("has no track to test, so the test passes every time")]
    NoTrackToTest,
    /// The test of the tracks passes every time, because a target isn't a track.
    #[error("tests \"{0}\", which isn't a track, so the test passes every time")]
    NotATrack(Name),
    /// The comparison is off, because a cell it is about is missing.
    #[error("compares a memory cell which doesn't exist, so nothing is compared")]
    ComparisonOff,
    /// An area would be inside of itself.
    #[error("would be inside of itself, the area is left out")]
    SectionLoop,
    /// It is too far from the middle of the world to be reached.
    #[error("is outside of the world")]
    OutsideWorld,
    /// Two signals have one name: the second one is left out.
    #[error("has the name of a signal before it and is left out")]
    RepeatedSignal,
    /// A signal makes a memory cell whose name another one has already.
    #[error("has the name of a memory cell before it")]
    RepeatedCell,
    /// The statement of a signal describes an aspect which its head can't show.
    #[error("can't show the aspect \"{0}\" its statement describes")]
    UnusedAspect(Name),
    /// The signal is a semaphore or a disc which moves: it speaks to drivers, but its model stays as it is.
    #[error("doesn't move the arms of its model yet")]
    ArmsStay,
    /// A signal tells something what it shows which has no events for it.
    #[error("tells \"{0}\" what it shows, which is no warning disc nor repeater")]
    TellsNobody(Name),
}

/// A fault of the scenery found as its events were put together.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    /// Where the statement with the fault begins.
    pub at: Location,
    /// What has it.
    pub subject: Subject,
    /// What it is.
    pub problem: Problem,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.subject, self.problem)
    }
}

/// An event which a `multiple` event sets off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChildEvent {
    /// The event.
    pub event: EventId,
    /// It stands after an `else`: it is set off when the condition doesn't hold.
    pub otherwise: bool,
}

/// A pole of a power line, as far as it is for events.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerPole {
    /// Its name, if events find it by it.
    pub name: Option<Name>,
    /// Its foot.
    pub position: DVec3,
    /// The state all its lights begin with.
    pub lights: f32,
}

/// The events, the memory cells, the launchers and the insulated sections of a scenery.
#[derive(Debug, Default)]
pub struct Program {
    pub(crate) events: Vec<Linked>,
    pub(crate) event_names: HashMap<Name, EventId>,
    pub(crate) cells: Vec<CellPlace>,
    pub(crate) cell_names: HashMap<Name, MemCellId>,
    pub(crate) launchers: Vec<LinkedLauncher>,
    pub(crate) grid: Grid,
    /// Those which go off at a time of the day wherever the player is.
    pub(crate) everywhere: Vec<LauncherId>,
    pub(crate) radio: Vec<LauncherId>,
    pub(crate) sections: Vec<LinkedSection>,
    pub(crate) section_names: HashMap<Name, SectionId>,
    pub(crate) tracks: Vec<LinkedTrack>,
    pub(crate) parts: Vec<Part>,
    pub(crate) models: Vec<(Option<Name>, DVec3)>,
    /// Their numbers follow those of the models.
    pub(crate) poles: Vec<PowerPole>,
    pub(crate) setup: Vec<Effect>,
    pub(crate) changing_velocity: Vec<TrackId>,
    pub(crate) faults: Vec<Fault>,
    pub(crate) fingerprint: u64,
    /// The scenery has scripts, whose events it may call by their names.
    pub(crate) scripted: bool,
    /// The names of events which aren't there and which it calls; their numbers follow those of the events.
    pub(crate) absent: Vec<Name>,
    pub(crate) absent_names: HashMap<Name, EventId>,
    /// Those which it names outright.
    pub(crate) wanted: Vec<(Name, Fault)>,
    /// The signals written as statements, as they are at the start. Nothing for a scenery without any.
    pub(crate) signals: Option<Arc<SignalTable>>,
}

impl Program {
    /// The poles of power lines. Events name them as they do models, and their numbers follow those of the models.
    pub fn poles(&self) -> impl Iterator<Item = (InstanceId, &PowerPole)> {
        (self.models.len() as u32..).map(InstanceId).zip(&self.poles)
    }

    /// A pole by its number, with its place among the poles. None for a model.
    pub fn pole(&self, id: InstanceId) -> Option<(usize, &PowerPole)> {
        let place = id.index().checked_sub(self.models.len())?;
        Some((place, self.poles.get(place)?))
    }

    /// The submodels which events turn or shift, with the models they are of. Each once.
    pub fn moved_submodels(&self) -> impl Iterator<Item = (InstanceId, &Name)> {
        self.parts.iter().map(|part| (part.model, &part.submodel))
    }

    /// The models which events hide or show, as often as events do.
    pub fn hidden_models(&self) -> impl Iterator<Item = InstanceId> {
        let nodes = self.events.iter().flat_map(|event| match &event.act {
            Act::Visible(nodes, _) => nodes.as_slice(),
            _ => &[],
        });
        nodes.filter_map(|node| match node {
            SceneNode::Model(model) => Some(*model),
            _ => None,
        })
    }

    /// The event of the name; the first one, if there are more.
    pub fn event(&self, name: &str) -> Option<EventId> {
        self.event_names.get(name).copied()
    }

    /// The name of an event.
    pub fn event_name(&self, event: EventId) -> Option<&Name> {
        let known = self.events.get(event.index()).map(|event| &event.name);
        known.or_else(|| self.name_of_absent(event))
    }

    /// How many events there are.
    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    /// The next event of the same name. It runs right after this one, for the same vehicle.
    pub fn next_of_name(&self, event: EventId) -> Option<EventId> {
        self.events.get(event.index())?.next
    }

    /// The events a `multiple` sets off, in the order of the text. None for an event of another type.
    pub fn children(&self, event: EventId) -> impl Iterator<Item = ChildEvent> + '_ {
        let children = match self.events.get(event.index()).map(|event| &event.act) {
            Some(Act::Multiple { children, .. }) => children.as_slice(),
            _ => &[],
        };
        children
            .iter()
            .map(|&(event, otherwise)| ChildEvent { event, otherwise })
    }

    /// Drivers read the event ahead, and it never runs: a signal, a speed limit, a place to stop at.
    pub fn is_passive(&self, event: EventId) -> bool {
        self.events.get(event.index()).is_some_and(|event| event.passive)
    }

    /// The event never runs (`m_ignored`): something it needs is missing, or others of its name run in its place. Whoever lists the
    /// queue leaves it out.
    pub fn is_ignored(&self, event: EventId) -> bool {
        self.events.get(event.index()).is_some_and(|event| event.ignored)
    }

    /// Seconds from being set off to running, as the scenery gives them. Negative for an event which also runs at the
    /// start.
    pub fn event_delay(&self, event: EventId) -> Option<f64> {
        self.events.get(event.index()).map(|event| event.delay)
    }

    /// The memory cell of the name; the last one, if there are more. An insulated section has one of its own name.
    pub fn cell(&self, name: &str) -> Option<MemCellId> {
        self.cell_names.get(name).copied()
    }

    /// The name of a memory cell.
    pub fn cell_name(&self, cell: MemCellId) -> Option<&Name> {
        self.cells.get(cell.index())?.name.as_ref()
    }

    /// The track a memory cell of the scenery belongs to: the one its commands are given for.
    pub fn cell_track(&self, cell: MemCellId) -> Option<TrackId> {
        self.cells.get(cell.index())?.track
    }

    /// Where a memory cell is.
    pub fn cell_position(&self, cell: MemCellId) -> Option<DVec3> {
        self.cells.get(cell.index()).map(|cell| cell.position)
    }

    /// Whether the scenery has no such cell and it was made for something which needs one: for the weather and the time, for an
    /// insulated section, for a level crossing. Who writes a scenery down leaves these out.
    pub fn is_made(&self, cell: MemCellId) -> bool {
        self.cells.get(cell.index()).is_some_and(|cell| cell.made)
    }

    /// Whether the simulation keeps something of its own in the memory cell: the state of a signal written as a statement. Who lists the
    /// cells of a scenery leaves these out, and who tells of changes doesn't.
    pub fn is_hidden(&self, cell: MemCellId) -> bool {
        self.cells.get(cell.index()).is_some_and(|cell| cell.hidden)
    }

    /// The signals written as statements (`node ... signal ... endsignal`), as they are at the start.
    pub fn written_signals(&self) -> Option<&SignalTable> {
        self.signals.as_deref()
    }

    /// How many memory cells there are, with those made for the insulated sections.
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// The insulated section of the name.
    pub fn section(&self, name: &str) -> Option<SectionId> {
        self.section_names.get(name).copied()
    }

    /// The name of an insulated section.
    pub fn section_name(&self, section: SectionId) -> Option<&Name> {
        self.sections.get(section.index()).map(|section| &section.name)
    }

    /// The insulated sections the track belongs to.
    pub fn sections_of(&self, track: TrackId) -> &[SectionId] {
        self.tracks
            .get(track.index())
            .map_or(&[], |track| &track.sections)
    }

    /// The events a track sets off: those for a vehicle with a driver, or those for any vehicle.
    pub fn track_events(&self, track: TrackId, passage: Passage, driven: bool) -> &[EventId] {
        let Some(track) = self.tracks.get(track.index()) else {
            return &[];
        };
        let [standing, by_start, by_end] = if driven { &track.driven } else { &track.any };
        match passage {
            Passage::Standing => standing,
            Passage::ByStart => by_start,
            Passage::ByEnd => by_end,
        }
    }

    /// Whether the track sets off any event at all. Most don't.
    pub fn has_track_events(&self, track: TrackId) -> bool {
        self.tracks.get(track.index()).is_some_and(|track| {
            let mut events = track.driven.iter().chain(&track.any);
            events.any(|events| !events.is_empty())
        })
    }

    /// What is to be done to the world before the first step: the blades of switches put in place.
    pub fn setup(&self) -> &[Effect] {
        &self.setup
    }

    /// The switches an event throws, by itself or by what a `multiple` sets off, each once. For a map or a server which has to know who
    /// may launch it.
    pub fn thrown_by(&self, event: EventId) -> Vec<TrackId> {
        let mut seen = std::collections::BTreeSet::new();
        let mut open = vec![event];
        let mut thrown = Vec::new();
        while let Some(event) = open.pop() {
            // a `multiple` may go round in a circle
            if !seen.insert(event) {
                continue;
            }
            match self.events.get(event.index()).map(|event| &event.act) {
                Some(Act::Switch { tracks, .. }) => thrown.extend(tracks.iter().copied()),
                Some(Act::Multiple { .. }) => open.extend(self.children(event).map(|child| child.event)),
                _ => {}
            }
            open.extend(self.next_of_name(event));
        }
        thrown.sort_unstable();
        thrown.dedup();
        thrown
    }

    /// The tracks whose speed limit events change; a driver has to look at them again and again.
    pub fn changing_velocity(&self) -> &[TrackId] {
        &self.changing_velocity
    }

    /// The faults, in the order they were found.
    pub fn faults(&self) -> &[Fault] {
        &self.faults
    }

    /// Hands the faults over to a collector.
    pub fn report(&self, diagnostics: &Diagnostics) {
        for fault in &self.faults {
            let severity = match fault.problem {
                Problem::RepeatedName | Problem::ArmsStay => Severity::Warning,
                _ => Severity::Error,
            };
            diagnostics.report(severity, fault.at.clone(), fault.to_string());
        }
    }

    /// A number which tells one scenery from another, and the same for everybody who read the same one.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    pub(crate) fn make_fingerprint(&mut self) {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut add = |bytes: &[u8]| {
            // the length as well, so that "ab" and "c" differ from "a" and "bc"
            for byte in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
                hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        for event in &self.events {
            add(event.name.as_bytes());
            add(&event.delay.to_bits().to_le_bytes());
            add(&[u8::from(event.ignored), u8::from(event.passive)]);
        }
        add(b"cells");
        for cell in &self.cells {
            add(cell.name.as_deref().unwrap_or_default().as_bytes());
            add(cell.initial.contents.text.as_bytes());
            for value in cell.initial.contents.values {
                add(&value.to_bits().to_le_bytes());
            }
        }
        for count in [
            self.launchers.len(),
            self.sections.len(),
            self.tracks.len(),
            self.parts.len(),
            self.models.len(),
        ] {
            add(&(count as u64).to_le_bytes());
        }
        // a scenery without any keeps its number
        if !self.poles.is_empty() {
            add(b"poles");
            add(&(self.poles.len() as u64).to_le_bytes());
        }
        self.fingerprint = hash;
    }
}
