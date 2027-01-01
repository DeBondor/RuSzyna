// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp, world/eventnames.h, world/MemCell.cpp, world/Track.cpp, simulation/simulation.cpp
//! Puts the events of a scenery together.

mod events;
mod signals;

use std::collections::{HashMap, HashSet};

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId};
use rsz_scenery::config::{Config, Setting};
use rsz_scenery::{
    Comparison, Entry, Event, Item, Launcher, MemoryCell, Name, Operator, Timing, Track, TrackEvents,
    TrackKind, Trigger,
};
use rsz_text::Location;

use crate::cell::{Cell, Contents};
use crate::ids::{LauncherId, PartId, PowerSourceId, SectionId, SoundId};
use crate::launcher::Grid;
use crate::program::{
    CellPlace, Fault, LinkedLauncher, LinkedSection, LinkedTrack, PowerPole, Problem, Program, Subject,
    Wanted,
};

/// The memory cells every scenery has, by which its events learn of the weather and the time.
pub(crate) const BUILT_IN: [&str; 4] = [
    "__simulation.weather",
    "__simulation.time",
    "__simulation.date",
    "__simulation.metar",
];

/// How to put the events together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// All events of a repeated name run when it is called: `joinduplicatedevents` of the original. Otherwise see
    /// [`Problem::RepeatedName`]. A `config` in the scenery has the last word, from its place on.
    pub join_repeated_names: bool,
    /// A track sets off the events named after it (`<track>:event1`), besides those it names: `hiddenevents` of the
    /// original, which a `config` in the scenery may change as well.
    pub events_by_track_name: bool,
    /// Moves the launchers which go off at a time of the day, for a scenery started at another hour.
    pub minutes_later: i32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            join_repeated_names: false,
            events_by_track_name: true,
            minutes_later: 0,
        }
    }
}

/// Only the first event of such a name is kept: a name with a cross, as the `W28` signs give theirs, and those of `W5`,
/// of the horn and of the train protection.
fn keeps_first_only(name: &str) -> bool {
    name.starts_with('#')
        || ["lineinfo:", "_warning", "_shp"]
            .iter()
            .any(|end| name.ends_with(end))
}

struct SectionDraft {
    at: Location,
    name: Name,
    parent: Option<SectionId>,
}

/// Collects the parts of a scenery and makes a [`Program`] of them.
#[derive(Default)]
pub struct Linker {
    options: Options,
    program: Program,
    events: Vec<(Location, Event)>,
    /// The next event of the same name, and whether there is one before.
    chain: Vec<(Option<EventId>, bool)>,
    /// The first events of repeated names, which leave the running to the others.
    leads: HashSet<EventId>,
    /// The first event of each name and the last one so far.
    ends_of_name: HashMap<Name, (EventId, EventId)>,
    track_events: Vec<(Location, TrackEvents, TrackKind)>,
    track_names: HashMap<Name, TrackId>,
    wire_names: HashMap<Name, rsz_core::WireId>,
    wires: u32,
    model_names: HashMap<Name, InstanceId>,
    sound_names: HashMap<Name, SoundId>,
    sounds: u32,
    source_names: HashMap<Name, PowerSourceId>,
    sources: u32,
    cells: Vec<(Location, Option<Name>)>,
    launchers: Vec<(Location, Launcher)>,
    sections: Vec<SectionDraft>,
    /// The level crossings of roads: the names of their cells, and the places.
    crossings: Vec<(Location, Name, DVec3)>,
    /// The poles of power lines, and which of them has each name.
    poles: Vec<PowerPole>,
    pole_names: HashMap<Name, usize>,
    part_ids: HashMap<(InstanceId, Name), PartId>,
    signals: signals::Drafts,
}

/// Tells whether a placed model has a submodel of the name, given in lower case.
pub type HasSubmodel<'a> = dyn Fn(InstanceId, &str) -> bool + 'a;

fn count_up(count: &mut u32) -> u32 {
    let number = *count;
    *count += 1;
    number
}

impl Linker {
    /// Without anything yet.
    pub fn new(options: Options) -> Self {
        let mut linker = Self {
            options,
            ..Self::default()
        };
        for name in BUILT_IN {
            linker.add_cell(
                Location::new("", 0),
                &MemoryCell {
                    node: rsz_scenery::Node {
                        name: Some(name.into()),
                        ..Default::default()
                    },
                    ..MemoryCell::default()
                },
                false,
            );
        }
        linker
    }

    /// Puts a whole scenery together.
    pub fn link<'e>(
        entries: impl IntoIterator<Item = &'e Entry>,
        options: &Options,
        has_submodel: &HasSubmodel<'_>,
    ) -> Program {
        let mut linker = Self::new(*options);
        for entry in entries {
            linker.add(entry);
        }
        linker.finish(has_submodel)
    }

    /// Adds an entry of the scenery. They have to come in the order of the text.
    pub fn add(&mut self, entry: &Entry) {
        match &entry.item {
            Item::Track(track) => self.add_track(&entry.at, track),
            Item::Traction(wire) => {
                let id = rsz_core::WireId(count_up(&mut self.wires));
                if let Some(name) = &wire.node.name {
                    self.wire_names.insert(name.clone(), id);
                }
            }
            Item::PowerSource(source) => {
                let id = PowerSourceId(count_up(&mut self.sources));
                if let Some(name) = &source.node.name {
                    self.source_names.insert(name.clone(), id);
                }
            }
            Item::Model(model) => {
                let id = InstanceId(self.program.models.len() as u32);
                self.program
                    .models
                    .push((model.node.name.clone(), model.position));
                if let Some(name) = &model.node.name {
                    self.model_names.insert(name.clone(), id);
                    // the events reach the newest of a name
                    if let Some(pole) = self.pole_names.remove(name) {
                        self.poles[pole].name = None;
                    }
                }
            }
            Item::Sound(sound) => {
                let id = SoundId(count_up(&mut self.sounds));
                if let Some(name) = &sound.node.name {
                    self.sound_names.insert(name.clone(), id);
                }
            }
            Item::MemoryCell(cell) => self.add_cell(entry.at.clone(), cell, true),
            Item::Launcher(launcher) => self.launchers.push((entry.at.clone(), Launcher::clone(launcher))),
            Item::Event(event) => {
                self.add_event(&entry.at, event);
            }
            Item::Signal(signal) => self.add_signal(&entry.at, signal),
            Item::Isolated(section) => {
                let id = self.section(&entry.at, &section.name);
                for member in &section.members {
                    // only the tracks before it, as in the original
                    match self.track_names.get(member) {
                        Some(track) => self.program.tracks[track.index()].sections.push(id),
                        None => self.fault(
                            &entry.at,
                            Subject::Section(section.name.clone()),
                            missing(Wanted::Track, member),
                        ),
                    }
                }
            }
            Item::Area(area) => {
                let id = self.section(&entry.at, &area.name);
                for member in &area.members {
                    let inner = self.section(&entry.at, member);
                    self.put_inside(&entry.at, inner, id);
                }
            }
            Item::Config(words) => self.configure(words),
            Item::Lua(_) => self.program.scripted = true,
            Item::Other {
                kind,
                node,
                place,
                words,
            } if &**kind == "crossing" => {
                if let Some(name) = cell_of_crossing(node.name.as_deref(), words) {
                    self.crossings
                        .push((entry.at.clone(), name, place.moved(first_point(words))));
                }
            }
            Item::Other {
                kind,
                node,
                place,
                words,
            } if &**kind == "powerpole" => {
                // of two poles with a name the first one is shown
                let name = node
                    .name
                    .clone()
                    .filter(|name| !self.pole_names.contains_key(name));
                if let Some(name) = &name {
                    self.pole_names.insert(name.clone(), self.poles.len());
                }
                self.poles.push(PowerPole {
                    name,
                    position: place.moved(first_point(words)),
                    lights: lights_of_pole(words),
                });
            }
            _ => {}
        }
    }

    /// Takes over the settings of a scenery which are about events.
    fn configure(&mut self, words: &[String]) {
        for setting in Config::read(words).settings {
            match setting {
                Setting::JoinRepeatedEvents(join) => self.options.join_repeated_names = join,
                Setting::EventsByTrackName(yes) => self.options.events_by_track_name = yes,
                _ => {}
            }
        }
    }

    fn fault(&mut self, at: &Location, subject: Subject, problem: Problem) {
        self.program.faults.push(Fault {
            at: at.clone(),
            subject,
            problem,
        });
    }

    fn add_track(&mut self, at: &Location, track: &Track) {
        let id = TrackId(self.program.tracks.len() as u32);
        let sections = track.sections.iter().map(|name| self.section(at, name)).collect();
        self.program.tracks.push(LinkedTrack {
            name: track.node.name.clone(),
            sections,
            ..LinkedTrack::default()
        });
        self.track_events
            .push((at.clone(), track.events.clone(), track.kind));
        if let Some(name) = &track.node.name {
            self.track_names.insert(name.clone(), id);
        }
    }

    fn add_cell(&mut self, at: Location, cell: &MemoryCell, written: bool) {
        let id = MemCellId(self.program.cells.len() as u32);
        let contents = Contents::new(cell.text.clone(), cell.values);
        self.program.cells.push(CellPlace {
            name: cell.node.name.clone(),
            position: cell.position,
            track: None,
            sent: None,
            initial: match written {
                true => Cell::written(contents),
                // the original doesn't look for a command in a cell it makes itself
                false => Cell::default(),
            },
            made: !written,
            hidden: false,
        });
        self.cells.push((at, cell.track.clone()));
        if let Some(name) = &cell.node.name {
            self.program.cell_names.insert(name.clone(), id);
        }
    }

    /// Nothing for one which is left out, because its name has one already.
    fn add_event(&mut self, at: &Location, event: &Event) -> Option<EventId> {
        let id = EventId(self.events.len() as u32);
        match self.ends_of_name.get_mut(&event.name) {
            Some(_) if keeps_first_only(&event.name) => return None,
            Some((first, last)) => {
                self.chain[last.index()].0 = Some(id);
                *last = id;
                self.chain.push((None, true));
                // whether the first one runs is decided anew with each event which follows it
                if self.options.join_repeated_names {
                    self.leads.remove(first);
                } else {
                    self.leads.insert(*first);
                    self.fault(at, Subject::Event(event.name.clone()), Problem::RepeatedName);
                }
            }
            None => {
                self.ends_of_name.insert(event.name.clone(), (id, id));
                self.program.event_names.insert(event.name.clone(), id);
                self.chain.push((None, false));
            }
        }
        self.events.push((at.clone(), event.clone()));
        Some(id)
    }

    /// The section of the name, made if there was none.
    fn section(&mut self, at: &Location, name: &Name) -> SectionId {
        if let Some(id) = self.program.section_names.get(name) {
            return *id;
        }
        let id = SectionId(self.sections.len() as u32);
        self.sections.push(SectionDraft {
            at: at.clone(),
            name: name.clone(),
            parent: None,
        });
        self.program.section_names.insert(name.clone(), id);
        id
    }

    fn put_inside(&mut self, at: &Location, inner: SectionId, outer: SectionId) {
        // the original would count the axles round and round until its stack ended
        let mut above = Some(outer);
        while let Some(section) = above {
            if section == inner {
                let name = self.sections[inner.index()].name.clone();
                self.fault(at, Subject::Section(name), Problem::SectionLoop);
                return;
            }
            above = self.sections[section.index()].parent;
        }
        self.sections[inner.index()].parent = Some(outer);
    }

    /// Resolves the names.
    pub fn finish(mut self, has_submodel: &HasSubmodel<'_>) -> Program {
        self.make_cells_of_crossings();
        self.link_signals();
        self.link_tracks();
        self.link_sections();
        self.number_poles();
        self.link_events(has_submodel);
        self.link_launchers();
        self.link_cells();
        self.program.make_fingerprint();
        self.program
    }

    /// Makes the memory cells of the level crossings which have none in the scenery, for its events to close them by and to
    /// learn whether they are closed.
    fn make_cells_of_crossings(&mut self) {
        for (at, name, position) in std::mem::take(&mut self.crossings) {
            if self.program.cell(&name).is_none() {
                let cell = MemoryCell {
                    node: rsz_scenery::Node {
                        name: Some(name),
                        ..Default::default()
                    },
                    position,
                    ..MemoryCell::default()
                };
                self.add_cell(at, &cell, false);
            }
        }
    }

    /// The poles of power lines are models to the events, with the numbers after those of the models.
    fn number_poles(&mut self) {
        for pole in std::mem::take(&mut self.poles) {
            let id = InstanceId((self.program.models.len() + self.program.poles.len()) as u32);
            if let Some(name) = &pole.name {
                self.model_names.insert(name.clone(), id);
            }
            self.program.poles.push(pole);
        }
    }

    /// The event of a name nobody has to give. Where the scenery has scripts one of theirs may have it.
    fn event_named(&mut self, name: &str) -> Option<EventId> {
        let known = self.program.event_names.get(name).copied();
        known.or_else(|| {
            let scripted = self.program.scripted;
            scripted.then(|| self.program.add_absent(name, self.chain.len()))
        })
    }

    /// The event of a name the scenery gives outright. It is a fault when there is none, but where the scenery has scripts: then it is one
    /// if none of them makes it.
    fn event_wanted(&mut self, at: &Location, subject: Subject, name: &Name) -> Option<EventId> {
        if let Some(event) = self.program.event_names.get(name) {
            return Some(*event);
        }
        if !self.program.scripted {
            self.fault(at, subject, missing(Wanted::Event, name));
            return None;
        }
        let problem = missing(Wanted::Event, name);
        let at = at.clone();
        self.program
            .wanted
            .push((name.clone(), Fault { at, subject, problem }));
        self.event_named(name)
    }

    fn link_tracks(&mut self) {
        let drafts = std::mem::take(&mut self.track_events);
        for (index, (at, events, kind)) in drafts.iter().enumerate() {
            let name = self.program.tracks[index].name.clone();
            let mut linked: [[Vec<EventId>; 3]; 2] = Default::default();
            // the original goes through event0, eventall0, event1, eventall1, event2, eventall2
            for which in 0..3 {
                for (names, linked) in [&events.driven, &events.any].into_iter().zip(&mut linked) {
                    for event in &names[which] {
                        let event = self.event_wanted(at, Subject::Track(name.clone()), event);
                        linked[which].extend(event);
                    }
                }
            }
            if self.options.events_by_track_name
                && let Some(name) = &name
            {
                for (kind, linked) in ["event", "eventall"].into_iter().zip(&mut linked) {
                    for (which, linked) in linked.iter_mut().enumerate() {
                        linked.extend(self.event_named(&format!("{name}:{kind}{which}")));
                    }
                }
            }
            if let (true, Some(name)) = (self.program.scripted, &name) {
                // those which the tracks set off by themselves
                let own: &[&str] = match kind {
                    TrackKind::Switch => &["forced+", "forced-"],
                    TrackKind::Table => &["joined", "done"],
                    _ => &[],
                };
                for what in own {
                    self.event_named(&format!("{name}:{what}"));
                }
            }
            let track = &mut self.program.tracks[index];
            [track.driven, track.any] = linked;
        }
    }

    fn link_sections(&mut self) {
        for draft in std::mem::take(&mut self.sections) {
            let mut event = |what: &str| self.event_named(&format!("{}:{what}", draft.name));
            let (busy, free, more, fewer) = (event("busy"), event("free"), event("inc"), event("dec"));
            let cell = match self.program.cell(&draft.name) {
                Some(cell) => cell,
                None => {
                    let cell = MemoryCell {
                        node: rsz_scenery::Node {
                            name: Some(draft.name.clone()),
                            ..Default::default()
                        },
                        ..MemoryCell::default()
                    };
                    self.add_cell(draft.at, &cell, false);
                    MemCellId(self.program.cells.len() as u32 - 1)
                }
            };
            self.program.sections.push(LinkedSection {
                name: draft.name,
                parent: draft.parent,
                cell,
                busy,
                free,
                more,
                fewer,
            });
        }
    }

    fn link_launchers(&mut self) {
        let mut near = Vec::new();
        for (index, (at, launcher)) in std::mem::take(&mut self.launchers).into_iter().enumerate() {
            let id = LauncherId(index as u32);
            let subject = Subject::Launcher(launcher.node.name.clone());
            let condition = launcher.condition.as_ref().and_then(|check| {
                let equal = |value: f64| (Operator::Equal, value);
                let comparison = Comparison {
                    text: check.text.clone().map(|text| (Operator::Equal, text)),
                    values: check.values.map(|value| value.map(equal)),
                    ..Comparison::default()
                };
                if comparison.is_empty() || &*check.cell == "none" {
                    return None;
                }
                let cell = self.program.cell(&check.cell);
                if cell.is_none() {
                    // it goes off whatever happens
                    self.fault(&at, subject.clone(), missing(Wanted::MemoryCell, &check.cell));
                }
                Some((cell?, comparison))
            });
            let [event, shift_event] = [&launcher.event, &launcher.shift_event]
                .map(|name| self.event_wanted(&at, subject.clone(), name.as_ref()?));
            let radius = match launcher.radius {
                radius if radius > 0.0 => radius * radius,
                radius => radius,
            };
            if launcher.is_global() {
                self.program.everywhere.push(id);
            } else if !matches!(launcher.trigger, Some(Trigger::Radio(_)))
                && !near_the_world(launcher.position)
            {
                self.fault(&at, subject.clone(), Problem::OutsideWorld);
            } else if !matches!(launcher.trigger, Some(Trigger::Radio(_))) {
                near.push((id, launcher.position, launcher.radius));
            }
            if matches!(launcher.trigger, Some(Trigger::Radio(_))) {
                self.program.radio.push(id);
            }
            self.program.launchers.push(LinkedLauncher {
                name: launcher.node.name.clone(),
                position: launcher.position,
                radius,
                trigger: launcher.trigger,
                timing: match launcher.timing.moved(self.options.minutes_later) {
                    // the original keeps "once" as this very interval
                    Timing::Every(10_000.0) => Timing::Once,
                    timing => timing,
                },
                event,
                shift_event,
                condition,
                by_train: launcher.by_train,
            });
        }
        self.program.grid = Grid::new(near);
    }

    fn link_cells(&mut self) {
        for (index, (at, track)) in std::mem::take(&mut self.cells).into_iter().enumerate() {
            let name = self.program.cells[index].name.clone();
            let sent = (name.as_ref()).and_then(|name| self.event_named(&format!("{name}:sent")));
            let found = track
                .as_ref()
                .and_then(|name| self.track_names.get(name).copied());
            if let (Some(track), None) = (&track, found) {
                self.fault(&at, Subject::MemoryCell(name), missing(Wanted::Track, track));
            }
            let cell = &mut self.program.cells[index];
            (cell.sent, cell.track) = (sent, found);
        }
    }
}

/// The name of the memory cell a level crossing is told by: the one it gives, or `<crossing>:block`.
fn cell_of_crossing(crossing: Option<&str>, words: &[String]) -> Option<Name> {
    let given = words
        .iter()
        .skip(3)
        .skip_while(|word| !word.eq_ignore_ascii_case("memcell"))
        .nth(1)
        .map(|name| name.to_lowercase())
        .filter(|name| name != "none");
    given
        .or_else(|| crossing.map(|name| format!("{name}:block")))
        .map(Into::into)
}

/// The three numbers a node begins with.
fn first_point(words: &[String]) -> DVec3 {
    let mut numbers = words.iter().map(|word| word.parse().unwrap_or(0.0));
    DVec3::from([(); 3].map(|()| numbers.next().unwrap_or(0.0)))
}

/// The state all lights of a pole begin with: on at dusk where the entry says nothing.
fn lights_of_pole(words: &[String]) -> f32 {
    let mut words = words
        .iter()
        .skip_while(|word| !word.eq_ignore_ascii_case("lights"));
    words.nth(1).and_then(|word| word.parse().ok()).unwrap_or(3.0)
}

fn missing(wanted: Wanted, name: &Name) -> Problem {
    Problem::Missing {
        wanted,
        name: name.clone(),
    }
}

/// Within the region of the original, 500 km wide and long.
fn near_the_world(position: DVec3) -> bool {
    const HALF: f64 = 250_000.0;
    (-HALF..HALF).contains(&position.x) && (-HALF..HALF).contains(&position.z)
}

#[cfg(test)]
mod tests;
