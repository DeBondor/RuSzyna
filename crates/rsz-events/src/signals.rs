// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/signals.cpp (SceneryOutput, SignalEvent::run_, SignalTable::Update)
//! The signals written as statements as the events run: their events, and what they write, light and tell.

use std::sync::Arc;

use rsz_core::{EventId, MemCellId};

use crate::events::Events;
use crate::program::Program;
use crate::signalling::{Change, SignalTable};
use crate::state::State;
use crate::world::{Effect, Note, World};

/// The signals as a state has them.
pub(crate) fn as_in(program: &Program, state: &State) -> Option<Arc<SignalTable>> {
    let mut signals = program.signals.clone()?;
    for (id, cell) in &state.cells {
        if signals.is_state(*id) {
            Arc::make_mut(&mut signals).take_over(*id, &cell.contents);
        }
    }
    Some(signals)
}

impl Events {
    /// The signals written as statements (`node ... signal ... endsignal`) as they are now. Nothing for a scenery without any. Who needs
    /// them beside the events may keep them: it costs no more than a count.
    pub fn written_signals(&self) -> Option<&Arc<SignalTable>> {
        self.signals.as_ref()
    }

    /// Asks a signal for what its event is called after.
    pub(crate) fn ask_signal(&mut self, world: &mut dyn World, event: EventId, signal: usize, alias: &str) {
        let now = self.state.moment.now;
        let Some(signals) = &mut self.signals else { return };
        let (is_taken, changes) = Arc::make_mut(signals).ask_by_alias(signal, alias, now);
        self.show_signals(world, changes);
        if !is_taken {
            let name = self.signals.as_ref().and_then(|signals| signals.name_of(signal));
            if let Some(signal) = name {
                world.note(Note::CantShow { event, signal });
            }
        }
    }

    /// Puts out the substitute signals whose time is over.
    pub(crate) fn update_signals(&mut self, world: &mut dyn World) {
        let now = self.state.moment.now;
        if let Some(signals) = self.signals.as_mut().filter(|signals| signals.is_due(now)) {
            let changes = Arc::make_mut(signals).update(now);
            self.show_signals(world, changes);
        }
    }

    /// Writes the cells and lights the models of all signals anew, by what was asked of each: for a state put into a scenery which has
    /// changed since. Nobody is told, for those who would be have it in their own states.
    pub fn restore_signals(&mut self, world: &mut dyn World) {
        if let Some(signals) = &mut self.signals {
            let changes = Arc::make_mut(signals).restore();
            self.show_signals(world, changes);
        }
    }

    fn show_signals(&mut self, world: &mut dyn World, changes: Vec<Change>) {
        for change in changes {
            for (cell, holds) in change.cell.into_iter().chain(change.state) {
                let values = holds.values.map(Some);
                self.change_cell(cell, |cell| cell.update(Some(&holds.text), values, false));
            }
            for (model, lights) in change.lights {
                world.apply(Effect::Lights { model, lights });
            }
            for event in change.tells {
                self.launch(world, event, None);
            }
        }
    }

    /// The cell was written from outside. If the state of a signal is kept in it, the signal is as it says now: what it wrote and lit comes
    /// by itself.
    pub(crate) fn follow_cell(&mut self, cell: MemCellId) {
        if let Some(signals) = self.signals.as_mut().filter(|signals| signals.is_state(cell))
            && let Some(now) = Self::cell_now(&self.program, &self.state, cell)
        {
            Arc::make_mut(signals).take_over(cell, &now.contents);
        }
    }
}

#[cfg(test)]
mod tests;
