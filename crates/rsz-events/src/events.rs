// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp, world/MemCell.cpp, world/Track.cpp, simulation/simulation.cpp
//! The events as they run.

use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, MemCellId, TrackId, VehicleId};
use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

use crate::cell::{Cell, Contents};
use crate::heard::Ear;
use crate::launcher::Observer;
use crate::program::{Act, Passage, Program};
use crate::signalling::SignalTable;
use crate::state::{Mismatch, State};
use crate::world::{Note, World};

/// A step of the simulation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    /// Seconds from the start of the simulation.
    pub now: f64,
    /// Seconds from the step before.
    pub dt: f64,
    /// The hour of the day.
    pub hour: i32,
    /// The minute of the hour.
    pub minute: i32,
    /// The second of the minute.
    pub second: f64,
}

/// What a driver reads from an event ahead: a signal, a sign or a memory cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sign<'a> {
    /// The command: its text and its numbers.
    pub command: &'a Name,
    /// The two numbers.
    pub values: [f64; 2],
    /// Where the sign or the cell is.
    pub position: DVec3,
    /// The cell it is read from. A sign with a command of its own has none.
    pub cell: Option<MemCellId>,
    /// The cell has a command for a train which stands before it, see [`Events::take_command`].
    pub to_take: bool,
}

/// The events of a scenery, running.
///
/// Every step has two parts. [`Events::begin_step`] comes before the vehicles move and [`Events::finish_step`] after:
/// what the vehicles set off in between runs at the end of the same step, as in the original.
#[derive(Clone, Debug)]
pub struct Events {
    pub(crate) program: Arc<Program>,
    pub(crate) state: State,
    /// What the scripts are to be told. No part of the state: they save it with theirs.
    pub(crate) ear: Ear,
    /// The signals written as statements, if the scenery has any. All that changes of them is in memory cells of the state.
    pub(crate) signals: Option<Arc<SignalTable>>,
}

impl Events {
    /// At the start of the scenery: the events which run by themselves are in the queue. The draws go by the seed.
    pub fn new(program: Arc<Program>, seed: u64) -> Self {
        let state = State::new(&program, seed);
        let ear = Ear::default();
        let signals = program.signals.clone();
        let mut events = Self {
            program,
            state,
            ear,
            signals,
        };
        events.queue_first();
        events
    }

    /// Goes on from a state, one which came over the network or from a file.
    pub fn from_state(program: Arc<Program>, state: State) -> Result<Self, Mismatch> {
        state.check(&program)?;
        let ear = Ear::default();
        let signals = crate::signals::as_in(&program, &state);
        Ok(Self {
            program,
            state,
            ear,
            signals,
        })
    }

    /// All that changes as the events run.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// What the scenery says.
    pub fn program(&self) -> &Arc<Program> {
        &self.program
    }

    /// Begins a step: what the launchers set off in the step before goes into the queue, and the parts of models move.
    pub fn begin_step(&mut self, world: &mut dyn World, moment: Moment) {
        self.state.moment = moment;
        for event in std::mem::take(&mut self.state.posted) {
            self.launch(world, event, None);
        }
        self.move_parts(world);
    }

    /// Finishes a step: the events whose time has come run, and then the launchers are looked at. The original has one
    /// observer; with more, a launcher goes by whoever is near it.
    pub fn finish_step(&mut self, world: &mut dyn World, observers: &[Observer]) {
        self.run_queue(world);
        self.poll_global_launchers(world, observers);
        self.poll_near_launchers(world, observers);
        self.update_signals(world);
    }

    pub(crate) fn cell_now<'a>(program: &'a Program, state: &'a State, id: MemCellId) -> Option<&'a Cell> {
        let written = &program.cells.get(id.index())?.initial;
        Some(state.cells.get(&id).unwrap_or(written))
    }

    /// What a memory cell has now.
    pub fn cell(&self, cell: MemCellId) -> Option<&Contents> {
        Self::cell_now(&self.program, &self.state, cell).map(|cell| &cell.contents)
    }

    /// Changes a memory cell. Returns false for one which isn't there.
    pub(crate) fn change_cell(&mut self, id: MemCellId, change: impl FnOnce(&mut Cell)) -> bool {
        let Some(place) = self.program.cells.get(id.index()) else {
            return false;
        };
        let cell = (self.state.cells)
            .entry(id)
            .or_insert_with(|| place.initial.clone());
        change(cell);
        if *cell == place.initial {
            self.state.cells.remove(&id);
        }
        true
    }

    /// Puts values into a memory cell from outside of the events; what isn't given stays. Nobody is told, unlike with
    /// `updatevalues`. Returns false for a cell which isn't there.
    pub fn write_cell(&mut self, cell: MemCellId, text: Option<&Name>, values: [Option<f64>; 2]) -> bool {
        let is_there = self.change_cell(cell, |cell| cell.update(text, values, false));
        self.follow_cell(cell);
        is_there
    }

    /// What a driver reads from the event ahead. Nothing for an event which isn't for reading.
    pub fn sign(&self, event: EventId) -> Option<Sign<'_>> {
        match &self.program.events.get(event.index())?.act {
            Act::Put {
                position,
                text,
                values,
                ..
            } => Some(Sign {
                command: text,
                values: *values,
                position: *position,
                cell: None,
                to_take: false,
            }),
            Act::Get(id) => {
                let cell = Self::cell_now(&self.program, &self.state, *id)?;
                Some(Sign {
                    command: &cell.contents.text,
                    values: cell.contents.values,
                    position: self.program.cell_position(*id)?,
                    cell: Some(*id),
                    to_take: cell.to_send,
                })
            }
            _ => None,
        }
    }

    /// A driver whose train stands before the cell takes the command it has. The cell doesn't give the same one again,
    /// and its event `<cell>:sent` is set off.
    pub fn take_command(&mut self, world: &mut dyn World, cell: MemCellId) -> Option<Contents> {
        let now = Self::cell_now(&self.program, &self.state, cell)?;
        let (contents, was_to_send) = (now.contents.clone(), now.to_send);
        if was_to_send {
            self.change_cell(cell, |cell| cell.to_send = false);
            if let Some(sent) = self.program.cells[cell.index()].sent {
                self.launch(world, sent, None);
            }
        }
        Some(contents)
    }

    /// Sets off the event of the name. Returns false if there is none, or if it didn't take the call.
    pub fn launch_named(&mut self, world: &mut dyn World, name: &str, by: Option<VehicleId>) -> bool {
        match self.program.event(name) {
            Some(event) => self.launch(world, event, by),
            None => {
                self.tell_called(name, by, 0.0, None);
                false
            }
        }
    }

    /// Tells the scenery of something which happened: puts it into the memory cell of the name and sets off the event of
    /// the name, those of them which are there. `__simulation.derailment` and `<vehicle>:derailed`,
    /// `__simulation.bufferstop` and `<track>:bufferstop`, `__simulation.runthrough` are such names.
    pub fn announce(
        &mut self,
        world: &mut dyn World,
        name: &str,
        contents: &Contents,
        by: Option<VehicleId>,
    ) {
        if let Some(cell) = self.program.cell(name) {
            self.write_cell(cell, Some(&contents.text), contents.values.map(Some));
        }
        self.launch_named(world, name, by);
    }

    /// Sets off the events of a track. `driven` picks those for a vehicle with a driver in charge, else those for any
    /// vehicle go. With `most_delay` only those go whose delay isn't longer: -1 when a vehicle is put on the track at the
    /// start, for the events which run at the start.
    pub fn launch_of_track(
        &mut self,
        world: &mut dyn World,
        track: TrackId,
        passage: Passage,
        driven: bool,
        vehicle: VehicleId,
        most_delay: Option<f64>,
    ) {
        let program = Arc::clone(&self.program);
        for event in program.track_events(track, passage, driven) {
            let Some(delay) = program.event_delay(*event) else {
                if let Some(name) = program.name_of_absent(*event) {
                    self.tell_called(name, Some(vehicle), 0.0, most_delay);
                }
                continue;
            };
            if most_delay.is_none_or(|most| delay <= most) {
                self.launch(world, *event, Some(vehicle));
            }
        }
    }

    /// Writes memory cells to the log.
    pub(crate) fn tell_cell(&self, world: &mut dyn World, id: MemCellId) {
        if let Some(cell) = Self::cell_now(&self.program, &self.state, id) {
            world.note(Note::Cell {
                name: self.program.cell_name(id),
                contents: &cell.contents,
            });
        }
    }
}

#[cfg(test)]
mod tests;
