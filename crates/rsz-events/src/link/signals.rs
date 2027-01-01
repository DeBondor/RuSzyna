// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp (deserialize_signal, report_signals), simulation/signals.cpp (ShowAll, Untold)
//! Puts in the signals written as statements: the memory cell and the events of each, as its template would have them, its models and the
//! discs it tells.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::{EventId, MemCellId};
use rsz_scenery::signal::Signal;
use rsz_scenery::{Action, Event, MemoryCell, Name};
use rsz_text::Location;

use super::{Linker, missing};
use crate::cell::Cell;
use crate::program::{Problem, Subject, Wanted};
use crate::signalling::{SignalTable, cell_suffix, reading_suffix};
use crate::world::Effect;

/// The delay of the event which reads the cell, seconds.
const READING_DELAY: f64 = 1.0;
/// What follows the name of a signal in the name of the cell its state is kept in.
const STATE_SUFFIX: &str = ":asked";
/// The name left where a parameter of a template wasn't given: no signal is meant.
const NOBODY: &str = "none";

/// The signals so far.
#[derive(Default)]
pub(super) struct Drafts {
    table: SignalTable,
    written: Vec<(Location, Name, Signal)>,
    /// Which signal each of their events asks, by its place, and for what.
    asked: HashMap<EventId, (usize, &'static str)>,
}

impl Drafts {
    pub fn asked_by(&self, event: EventId) -> Option<(usize, &'static str)> {
        self.asked.get(&event).copied()
    }
}

/// An event of a signal.
fn event(name: String, delay: f64, targets: Vec<Name>, action: Action) -> Event {
    Event {
        ignored: name.starts_with("none_"),
        name: name.into(),
        delay,
        random_delay: 0.0,
        departure_delay: None,
        targets,
        action,
    }
}

/// A memory cell without anything in it.
fn cell(name: &str, position: rsz_core::glam::DVec3) -> MemoryCell {
    MemoryCell {
        node: rsz_scenery::Node {
            name: Some(name.into()),
            ..Default::default()
        },
        position,
        ..MemoryCell::default()
    }
}

impl Linker {
    /// Adds a signal with its memory cell and its events, which are numbered where its statement stands.
    pub(super) fn add_signal(&mut self, at: &Location, signal: &Signal) {
        let name: Name = signal.node.name.clone().unwrap_or_default();
        let subject = Subject::Signal(name.clone());
        if signal.arms > 0 {
            self.fault(at, subject.clone(), Problem::ArmsStay);
        }
        if !self.signals.table.add(signal) {
            self.fault(at, subject, Problem::RepeatedSignal);
            return;
        }
        for aspect in self.signals.table.unused_aspects(&name) {
            self.fault(at, subject.clone(), Problem::UnusedAspect(aspect));
        }
        let kind = crate::signalling::kind_of(signal.kind);
        if let (Some(suffix), Some(reading)) = (cell_suffix(kind), reading_suffix(kind)) {
            let of_signal = format!("{name}{suffix}");
            if self.program.cell(&of_signal).is_some() {
                let subject = Subject::MemoryCell(Some(of_signal.as_str().into()));
                self.fault(at, subject, Problem::RepeatedCell);
            }
            self.add_cell(at.clone(), &cell(&of_signal, signal.position), false);
            let targets = vec![of_signal.into()];
            let reading = format!("{name}{reading}");
            self.add_event(at, &event(reading, READING_DELAY, targets, Action::GetValues));
        }
        let place = self.signals.table.find(&name).unwrap_or_default();
        for alias in self.signals.table.events_of(&name) {
            // what it does stands beside it: the scenery has no such action
            let asking = event(format!("{name}_{alias}"), 0.0, Vec::new(), Action::LogValues);
            if let Some(id) = self.add_event(at, &asking) {
                self.signals.asked.insert(id, (place, alias));
                self.signals.table.set_event(&name, alias, id);
            }
        }
        self.signals.written.push((at.clone(), name, signal.clone()));
    }

    /// Resolves what the signals write, light and tell, and puts into their cells and models what they show at the start.
    pub(super) fn link_signals(&mut self) {
        for (at, name, signal) in std::mem::take(&mut self.signals.written) {
            let subject = Subject::Signal(name.clone());
            let mut models = Vec::new();
            let mut lost: Vec<&str> = Vec::new();
            for (part, model) in &signal.models {
                match self.model_names.get(&**model) {
                    Some(id) => models.push((*part, *id)),
                    None if lost.contains(&&**model) => {}
                    None => {
                        lost.push(model);
                        let model = model.as_str().into();
                        self.fault(&at, subject.clone(), missing(Wanted::Model, &model));
                    }
                }
            }
            let tells = signal.tells.iter().map(|told| {
                let told = Name::from(told.as_str());
                let events = self.events_which_tell(&at, &subject, &told);
                (told, events)
            });
            let tells = tells.collect();
            let suffix = cell_suffix(crate::signalling::kind_of(signal.kind));
            let read = suffix.and_then(|suffix| self.program.cell(&format!("{name}{suffix}")));
            let state = MemCellId(self.program.cells.len() as u32);
            let of_state = cell(&format!("{name}{STATE_SUFFIX}"), signal.position);
            self.add_cell(at, &of_state, false);
            self.program.cells[state.index()].hidden = true;
            (self.signals.table).resolve(&name, [read, Some(state)], models, tells);
        }
        for change in self.signals.table.show_all() {
            for (cell, holds) in change.cell.into_iter().chain(change.state) {
                self.program.cells[cell.index()].initial = Cell::written(holds);
            }
            let lit = (change.lights.into_iter()).map(|(model, lights)| Effect::Lights { model, lights });
            self.program.setup.extend(lit);
        }
        if self.signals.table.names().next().is_some() {
            self.program.signals = Some(Arc::new(std::mem::take(&mut self.signals.table)));
        }
    }

    /// The events by which a disc learns what a signal shows: `_os1` to `_os4`, or `_sp1` to `_sp4`.
    fn events_which_tell(&mut self, at: &Location, subject: &Subject, told: &Name) -> [Option<EventId>; 4] {
        let known = |linker: &Self, number: usize| {
            let mut kinds = ["os", "sp"].into_iter();
            kinds.find_map(|kind| linker.program.event(&format!("{told}_{kind}{number}")))
        };
        let is_known = known(self, 1).is_some();
        if !is_known && !self.program.scripted && &**told != NOBODY {
            self.fault(at, subject.clone(), Problem::TellsNobody(told.clone()));
        }
        if !is_known && self.program.scripted && &**told != NOBODY {
            // a script may make them
            self.event_wanted(at, subject.clone(), &format!("{told}_os1").into());
        }
        [1, 2, 3, 4].map(|number| {
            let of_script = |linker: &mut Self| {
                let is_meant = linker.program.scripted && &**told != NOBODY;
                is_meant
                    .then(|| linker.event_named(&format!("{told}_os{number}")))
                    .flatten()
            };
            known(self, number).or_else(|| of_script(self))
        })
    }
}
