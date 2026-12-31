// SPDX-License-Identifier: MPL-2.0
//! How the state of the scripts is saved.
//!
//! What a script holds can't be written down: functions with the variables they share, coroutines in the middle of their work.
//! But all of it follows from what the script was told. So every call into the scripts is kept with the answers it got from the
//! simulation, and a saved state is brought back by making the same calls again, with the answers of then and without touching
//! the simulation. Most events ask the same and are told the same again and again; such calls are kept once.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::{End, EventId, MemCellId, TrackId, VehicleId};
use serde::{Deserialize, Serialize};

use super::guard::Stop;
use crate::files::{self, Folders, MAX_DATA_FILE, MAX_SCRIPT_FILE};
use crate::request::{Kind, Reply, Request, Told};
use crate::world::{CellValues, CircuitId, HandlerCall, NewEvent, SimulationTime, World};

/// The form of the saved states this program writes and reads.
const VERSION: u32 = 2;

/// What a call into the scripts was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum Work {
    /// A script was run: what errors call it, and its text among the files.
    Script { name: String, source: u32 },
    /// The function of an event.
    Handler(HandlerCall),
}

/// Something the scripts were told.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Answer {
    Time(SimulationTime),
    Id(Option<u32>),
    Truth(Option<bool>),
    Number(Option<f64>),
    Text(Option<String>),
    Cell(Option<CellValues>),
    Created(Option<u32>, Vec<HandlerCall>),
    Dispatched(Vec<HandlerCall>),
    File(Option<u32>),
    Written(Option<String>),
    Reply(Reply),
}

/// A call into the scripts, all that came in, and where it was stopped, if it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Call {
    pub work: Work,
    answers: Vec<Answer>,
    pub stop: Option<Stop>,
}

/// What two runs which did the same have in common.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Print {
    /// How many times the scripts were asked for their limits.
    pub asked: u64,
    /// Where the generators of random numbers are.
    pub random: [u64; 2],
    pub handlers: u32,
}

/// A saved state.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Saved {
    version: u32,
    pub seed: u64,
    files: Vec<Vec<u8>>,
    calls: Vec<Vec<u8>>,
    order: Vec<u32>,
    pub print: Print,
}

/// Why the state of the scripts can't be saved.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SaveError {
    /// The scripts were told more than is kept.
    #[error("the scripts did too much to be saved: over {0} bytes of what they were told")]
    TooLong(usize),
}

/// Why a saved state can't be brought back.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RestoreError {
    /// Lua itself couldn't be started.
    #[error("Lua can't be started: {0}")]
    Setup(String),
    /// Not a saved state, or a broken one.
    #[error("not a saved state of scripts")]
    Broken,
    /// It is from another version of the game.
    #[error("the state of the scripts was saved by another version of the game ({0}, this one is {VERSION})")]
    OtherVersion(u32),
    /// The scripts did something else than when it was saved.
    #[error("the scripts don't come to the state which was saved")]
    Diverged,
    /// It took longer than it may.
    #[error("the scripts take too long to come to the state which was saved")]
    TooSlow,
}

/// Texts which are kept once, however often they come.
#[derive(Clone, Debug, Default)]
struct Kept {
    all: Vec<Arc<[u8]>>,
    known: HashMap<Arc<[u8]>, u32>,
    bytes: usize,
}

impl Kept {
    fn of(texts: Vec<Vec<u8>>) -> Self {
        let mut kept = Self::default();
        for text in texts {
            // one which is there twice still has to have its place
            let text: Arc<[u8]> = text.into();
            kept.known.entry(text.clone()).or_insert(kept.all.len() as u32);
            kept.bytes += text.len();
            kept.all.push(text);
        }
        kept
    }

    fn keep(&mut self, text: &[u8]) -> u32 {
        if let Some(&there) = self.known.get(text) {
            return there;
        }
        let number = self.all.len() as u32;
        let text: Arc<[u8]> = text.into();
        self.bytes += text.len();
        self.all.push(text.clone());
        self.known.insert(text, number);
        number
    }

    fn to_vecs(&self) -> Vec<Vec<u8>> {
        self.all.iter().map(|text| text.to_vec()).collect()
    }
}

/// All the calls into the scripts so far.
#[derive(Clone, Debug)]
pub(super) struct Journal {
    files: Kept,
    calls: Kept,
    order: Vec<u32>,
    limit: usize,
    /// There was more than is kept: nothing is any more.
    is_full: bool,
}

impl Journal {
    pub fn new(limit: usize) -> Self {
        Self {
            files: Kept::default(),
            calls: Kept::default(),
            order: Vec::new(),
            limit,
            is_full: limit == 0,
        }
    }

    /// Bytes it takes.
    pub fn size(&self) -> usize {
        self.files.bytes + self.calls.bytes + self.order.len() * size_of::<u32>()
    }

    /// Notes the text of a script.
    pub fn source(&mut self, text: &[u8]) -> u32 {
        if self.is_full { 0 } else { self.files.keep(text) }
    }

    fn end(&mut self, call: &Call) {
        if self.is_full {
            return;
        }
        // nothing in it can fail to be written
        let text = postcard::to_stdvec(call).unwrap_or_default();
        let number = self.calls.keep(&text);
        self.order.push(number);
        if self.size() > self.limit {
            self.give_up();
        }
    }

    /// There is more than is kept.
    fn give_up(&mut self) {
        *self = Self {
            is_full: true,
            ..Self::new(self.limit)
        };
    }

    pub fn save(&self, seed: u64, print: Print) -> Result<Vec<u8>, SaveError> {
        if self.is_full {
            return Err(SaveError::TooLong(self.limit));
        }
        let saved = Saved {
            version: VERSION,
            seed,
            files: self.files.to_vecs(),
            calls: self.calls.to_vecs(),
            order: self.order.clone(),
            print,
        };
        Ok(postcard::to_stdvec(&saved).unwrap_or_default())
    }
}

impl Saved {
    pub fn read(text: &[u8]) -> Result<Self, RestoreError> {
        let (version, _) = postcard::take_from_bytes::<u32>(text).map_err(|_| RestoreError::Broken)?;
        if version != VERSION {
            return Err(RestoreError::OtherVersion(version));
        }
        postcard::from_bytes(text).map_err(|_| RestoreError::Broken)
    }

    /// The calls to make again, each once, and their order; and the journal which goes on after them.
    pub fn calls(self, limit: usize) -> Result<(Vec<Call>, Vec<u32>, Journal), RestoreError> {
        let calls = self
            .calls
            .iter()
            .map(|call| postcard::from_bytes(call).map_err(|_| RestoreError::Broken))
            .collect::<Result<Vec<Call>, _>>()?;
        if self.order.iter().any(|&number| calls.len() <= number as usize) {
            return Err(RestoreError::Broken);
        }
        let journal = Journal {
            files: Kept::of(self.files),
            calls: Kept::of(self.calls),
            order: self.order.clone(),
            limit,
            is_full: false,
        };
        Ok((calls, self.order, journal))
    }
}

/// All a script reaches: the simulation and the files.
pub(super) trait Outside: World {
    /// A file of the scenery folder.
    fn read_file(&mut self, path: &str) -> Option<Vec<u8>>;
    /// A file of the data folder.
    fn read_data_file(&mut self, path: &str) -> Option<Vec<u8>>;
    /// Writes a file of the data folder, or says why not.
    fn write_file(&mut self, path: &str, contents: &[u8]) -> Result<(), String>;
}

/// The simulation and the files as they are, with a note of every answer.
pub(super) struct Recorder<'a> {
    world: &'a mut dyn World,
    folders: &'a Folders,
    journal: &'a mut Journal,
    answers: RefCell<Vec<Answer>>,
    /// Bytes the texts of the answers have.
    bytes: Cell<usize>,
}

impl<'a> Recorder<'a> {
    pub fn new(world: &'a mut dyn World, folders: &'a Folders, journal: &'a mut Journal) -> Self {
        Self {
            world,
            folders,
            journal,
            answers: RefCell::default(),
            bytes: Cell::new(0),
        }
    }

    /// The call is over.
    pub fn end(self, work: Work, stop: Option<Stop>) {
        if self.is_over() {
            self.journal.give_up();
        }
        self.journal.end(&Call {
            work,
            answers: self.answers.into_inner(),
            stop,
        });
    }

    /// The texts of this call alone are more than is kept of all. A script may ask for the same long text in every line, so
    /// this isn't left to the end of the call.
    fn is_over(&self) -> bool {
        self.bytes.get() > self.journal.limit
    }

    fn note(&self, answer: Answer) {
        if self.journal.is_full || self.is_over() {
            return;
        }
        let text = match &answer {
            Answer::Text(Some(text)) | Answer::Written(Some(text)) => text.len(),
            Answer::Cell(Some(values)) => values.text.len(),
            Answer::Reply(Ok(told)) => told.iter().map(Told::size).sum(),
            Answer::Reply(Err(why)) => why.len(),
            _ => 0,
        };
        self.bytes.set(self.bytes.get() + text);
        let mut answers = self.answers.borrow_mut();
        if self.is_over() {
            // it can't be saved any more
            *answers = Vec::new();
        } else {
            answers.push(answer);
        }
    }

    fn file(&mut self, contents: Option<Vec<u8>>) -> Option<Vec<u8>> {
        let number = contents.as_ref().map(|contents| self.journal.source(contents));
        if self.journal.size() > self.journal.limit {
            self.journal.give_up();
        }
        self.note(Answer::File(number));
        contents
    }
}

/// The answers of a call which was made before. Whatever the scripts do goes nowhere.
pub(super) struct Replay<'a> {
    answers: &'a [Answer],
    files: &'a [Arc<[u8]>],
    next: Cell<usize>,
    diverged: Cell<bool>,
}

impl<'a> Replay<'a> {
    pub fn new(call: &'a Call, journal: &'a Journal) -> Self {
        Self {
            answers: &call.answers,
            files: &journal.files.all,
            next: Cell::new(0),
            diverged: Cell::new(false),
        }
    }

    /// Whether the scripts asked for all that they were told then, and nothing else.
    pub fn is_same(&self) -> bool {
        !self.diverged.get() && self.next.get() == self.answers.len()
    }

    fn next<T: Default>(&self, take: impl FnOnce(&Answer) -> Option<T>) -> T {
        let answer = self.answers.get(self.next.get()).and_then(take);
        self.next.set(self.next.get() + 1);
        answer.unwrap_or_else(|| {
            self.diverged.set(true);
            T::default()
        })
    }

    fn file(&self) -> Option<Vec<u8>> {
        self.next(|answer| match answer {
            Answer::File(None) => Some(None),
            Answer::File(Some(number)) => Some(Some(self.files.get(*number as usize)?.to_vec())),
            _ => None,
        })
    }
}

/// The text of a script which was run then.
pub(super) fn source(journal: &Journal, number: u32) -> Option<Arc<[u8]>> {
    journal.files.all.get(number as usize).cloned()
}

impl World for Recorder<'_> {
    fn exists(&self, kind: Kind, id: u32) -> bool {
        let exists = self.world.exists(kind, id);
        self.note(Answer::Truth(Some(exists)));
        exists
    }
    fn find(&mut self, kind: Kind, name: &str) -> Option<u32> {
        let found = self.world.find(kind, name);
        self.note(Answer::Id(found));
        found
    }
    fn ask(&mut self, request: &Request) -> Reply {
        let reply = self.world.ask(request);
        self.note(Answer::Reply(reply.clone()));
        reply
    }
    fn time(&self) -> SimulationTime {
        let time = self.world.time();
        self.note(Answer::Time(time));
        time
    }
    fn find_event(&self, name: &str) -> Option<EventId> {
        let event = self.world.find_event(name);
        self.note(Answer::Id(event.map(|event| event.0)));
        event
    }
    fn event_name(&self, event: EventId) -> Option<String> {
        let name = self.world.event_name(event);
        self.note(Answer::Text(name.clone()));
        name
    }
    fn create_event(&mut self, event: NewEvent, now: &mut Vec<HandlerCall>) -> Option<EventId> {
        let before = now.len();
        let made = self.world.create_event(event, now);
        let calls = now.get(before..).unwrap_or_default().to_vec();
        self.note(Answer::Created(made.map(|event| event.0), calls));
        made
    }
    fn dispatch_event(
        &mut self,
        event: EventId,
        activator: Option<VehicleId>,
        delay: f64,
        now: &mut Vec<HandlerCall>,
    ) {
        let before = now.len();
        self.world.dispatch_event(event, activator, delay, now);
        let calls = now.get(before..).unwrap_or_default().to_vec();
        self.note(Answer::Dispatched(calls));
    }
    fn find_track(&self, name: &str) -> Option<TrackId> {
        let track = self.world.find_track(name);
        self.note(Answer::Id(track.map(|track| track.0)));
        track
    }
    fn track_occupied(&self, track: TrackId) -> Option<bool> {
        let occupied = self.world.track_occupied(track);
        self.note(Answer::Truth(occupied));
        occupied
    }
    fn find_circuit(&mut self, name: &str) -> Option<CircuitId> {
        let circuit = self.world.find_circuit(name);
        self.note(Answer::Id(circuit.map(|circuit| circuit.0)));
        circuit
    }
    fn circuit_occupied(&self, circuit: CircuitId) -> Option<bool> {
        let occupied = self.world.circuit_occupied(circuit);
        self.note(Answer::Truth(occupied));
        occupied
    }
    fn circuit_length(&self, name: &str) -> Option<f64> {
        let length = self.world.circuit_length(name);
        self.note(Answer::Number(length));
        length
    }
    fn train_name(&self, vehicle: VehicleId) -> Option<String> {
        let name = self.world.train_name(vehicle);
        self.note(Answer::Text(name.clone()));
        name
    }
    fn vehicle_name(&self, vehicle: VehicleId) -> Option<String> {
        let name = self.world.vehicle_name(vehicle);
        self.note(Answer::Text(name.clone()));
        name
    }
    fn send_command(&mut self, vehicle: VehicleId, command: &CellValues) {
        self.world.send_command(vehicle, command);
    }
    fn next_circuit(&self, vehicle: VehicleId, end: End) -> Option<String> {
        let name = self.world.next_circuit(vehicle, end);
        self.note(Answer::Text(name.clone()));
        name
    }
    fn spawn_trainset(&mut self, definition: &str) {
        self.world.spawn_trainset(definition);
    }
    fn find_cell(&self, name: &str) -> Option<MemCellId> {
        let cell = self.world.find_cell(name);
        self.note(Answer::Id(cell.map(|cell| cell.0)));
        cell
    }
    fn read_cell(&self, cell: MemCellId) -> Option<CellValues> {
        let values = self.world.read_cell(cell);
        self.note(Answer::Cell(values.clone()));
        values
    }
    fn write_cell(&mut self, cell: MemCellId, values: &CellValues) {
        self.world.write_cell(cell, values);
    }
}

impl Outside for Recorder<'_> {
    fn read_file(&mut self, path: &str) -> Option<Vec<u8>> {
        let folder = self.folders.scenery.as_deref();
        let contents = folder.and_then(|folder| files::read_file(folder, path, MAX_SCRIPT_FILE));
        self.file(contents)
    }
    fn read_data_file(&mut self, path: &str) -> Option<Vec<u8>> {
        let folder = self.folders.data.as_deref();
        let contents = folder.and_then(|folder| files::read_file(folder, path, MAX_DATA_FILE));
        self.file(contents)
    }
    fn write_file(&mut self, path: &str, contents: &[u8]) -> Result<(), String> {
        let written = files::write_data_file(self.folders.data.as_deref(), path, contents);
        let written = written.map_err(|error| error.to_string());
        self.note(Answer::Written(written.clone().err()));
        written
    }
}

macro_rules! answers {
    ($($take:ident $kind:ident $type:ty;)*) => {
        impl Replay<'_> {
            $(fn $take(&self) -> $type {
                self.next(|answer| match answer {
                    Answer::$kind(value) => Some(value.clone()),
                    _ => None,
                })
            })*
        }
    };
}

answers! {
    told_time Time SimulationTime;
    told_id Id Option<u32>;
    told_truth Truth Option<bool>;
    told_number Number Option<f64>;
    told_text Text Option<String>;
    told_cell Cell Option<CellValues>;
    told_calls Dispatched Vec<HandlerCall>;
    told_written Written Option<String>;
}

impl World for Replay<'_> {
    fn exists(&self, _: Kind, _: u32) -> bool {
        self.told_truth().unwrap_or_default()
    }
    fn find(&mut self, _: Kind, _: &str) -> Option<u32> {
        self.told_id()
    }
    fn ask(&mut self, _: &Request) -> Reply {
        let reply = self.next(|answer| match answer {
            Answer::Reply(reply) => Some(Some(reply.clone())),
            _ => None,
        });
        // it asked for something else than then: what it does from now on doesn't count
        reply.unwrap_or_else(|| Err(String::new()))
    }
    fn time(&self) -> SimulationTime {
        self.told_time()
    }
    fn find_event(&self, _: &str) -> Option<EventId> {
        self.told_id().map(EventId)
    }
    fn event_name(&self, _: EventId) -> Option<String> {
        self.told_text()
    }
    fn create_event(&mut self, _: NewEvent, now: &mut Vec<HandlerCall>) -> Option<EventId> {
        let (event, calls) = self.next(|answer| match answer {
            Answer::Created(event, calls) => Some((*event, calls.clone())),
            _ => None,
        });
        now.extend(calls);
        event.map(EventId)
    }
    fn dispatch_event(&mut self, _: EventId, _: Option<VehicleId>, _: f64, now: &mut Vec<HandlerCall>) {
        now.extend(self.told_calls());
    }
    fn find_track(&self, _: &str) -> Option<TrackId> {
        self.told_id().map(TrackId)
    }
    fn track_occupied(&self, _: TrackId) -> Option<bool> {
        self.told_truth()
    }
    fn find_circuit(&mut self, _: &str) -> Option<CircuitId> {
        self.told_id().map(CircuitId)
    }
    fn circuit_occupied(&self, _: CircuitId) -> Option<bool> {
        self.told_truth()
    }
    fn circuit_length(&self, _: &str) -> Option<f64> {
        self.told_number()
    }
    fn train_name(&self, _: VehicleId) -> Option<String> {
        self.told_text()
    }
    fn vehicle_name(&self, _: VehicleId) -> Option<String> {
        self.told_text()
    }
    fn send_command(&mut self, _: VehicleId, _: &CellValues) {}
    fn next_circuit(&self, _: VehicleId, _: End) -> Option<String> {
        self.told_text()
    }
    fn spawn_trainset(&mut self, _: &str) {}
    fn find_cell(&self, _: &str) -> Option<MemCellId> {
        self.told_id().map(MemCellId)
    }
    fn read_cell(&self, _: MemCellId) -> Option<CellValues> {
        self.told_cell()
    }
    fn write_cell(&mut self, _: MemCellId, _: &CellValues) {}
}

impl Outside for Replay<'_> {
    fn read_file(&mut self, _: &str) -> Option<Vec<u8>> {
        self.file()
    }
    fn read_data_file(&mut self, _: &str) -> Option<Vec<u8>> {
        self.file()
    }
    fn write_file(&mut self, _: &str, _: &[u8]) -> Result<(), String> {
        self.told_written().map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_of_one_call_are_dropped_as_soon_as_they_are_too_much() {
        let folders = Folders::default();
        let nothing = Journal::new(0);
        let call = |answers| Call {
            work: Work::Script {
                name: String::new(),
                source: 0,
            },
            answers,
            stop: None,
        };
        let asked = call(Vec::new());
        for (texts, is_kept) in [(9, true), (100, false)] {
            let mut journal = Journal::new(10_000);
            let mut world = Replay::new(&asked, &nothing);
            let recorder = Recorder::new(&mut world, &folders, &mut journal);
            for _ in 0..texts {
                recorder.note(Answer::Text(Some("x".repeat(1000))));
                assert!(recorder.answers.borrow().len() <= 10);
            }
            recorder.end(asked.work.clone(), None);
            assert_eq!(!journal.is_full, is_kept);
        }
        // files are kept by themselves, and count at once too
        let mut journal = Journal::new(10_000);
        let mut world = Replay::new(&asked, &nothing);
        let mut recorder = Recorder::new(&mut world, &folders, &mut journal);
        for number in 0..100_u8 {
            recorder.file(Some(vec![number; 1000]));
            assert!(recorder.journal.size() <= 10_000);
        }
    }
}
