// SPDX-License-Identifier: MPL-2.0
//! A small simulation for the scripts of the tests.
#![allow(dead_code, reason = "each test file uses its part")]

use rsz_core::{End, EventId, MemCellId, TrackId, VehicleId};
use rsz_script::request::{Kind, Reply, Request, Told, Watch};
use rsz_script::{
    Cause, CellValues, CircuitId, Folders, HandlerCall, Level, Limits, LogLine, NewEvent, SceneryScripts,
    ScriptError, SimulationTime, World,
};

#[derive(Default)]
pub struct Yard {
    /// The events of the scenery, and those of the scripts; the former have no handler.
    pub events: Vec<(String, Option<NewEvent>)>,
    pub queue: Vec<(HandlerCall, f64)>,
    /// Events of the scenery which were called.
    pub called: Vec<(String, Option<VehicleId>, f64)>,
    pub tracks: Vec<(String, bool)>,
    pub circuits: Vec<(String, bool)>,
    pub cells: Vec<(String, CellValues)>,
    pub commands: Vec<(VehicleId, CellValues)>,
    pub trainsets: Vec<String>,
    pub time: SimulationTime,
    /// Vehicles which are gone.
    pub gone: Vec<VehicleId>,
    /// What was asked for by a request.
    pub asked: Vec<Request>,
    /// What the requests are answered with, the next one first; nothing when there is none left.
    pub replies: Vec<Reply>,
    /// The launchers with their functions.
    pub launchers: Vec<(Watch, u32)>,
}

fn place<T>(list: &[(String, T)], name: &str) -> Option<u32> {
    list.iter()
        .position(|(there, _)| there == name)
        .map(|index| index as u32)
}

impl World for Yard {
    fn exists(&self, kind: Kind, id: u32) -> bool {
        match kind {
            Kind::Vehicle => !self.gone.contains(&VehicleId(id)),
            Kind::Launcher => self.launchers.iter().any(|(_, own)| *own == id),
            _ => true,
        }
    }
    fn find(&mut self, kind: Kind, name: &str) -> Option<u32> {
        match kind {
            Kind::Event => place(&self.events, name),
            Kind::Track => place(&self.tracks, name),
            Kind::Circuit => place(&self.circuits, name),
            Kind::Cell => place(&self.cells, name),
            // the others have their numbers for their names
            _ => name.strip_prefix("no ")?.parse().ok(),
        }
    }
    fn ask(&mut self, request: &Request) -> Reply {
        self.asked.push(request.clone());
        match request {
            Request::Watch(watch, handler) => {
                self.launchers.push((watch.clone(), handler.0));
                return Ok(vec![Told::Object(Kind::Launcher, handler.0)]);
            }
            Request::StopWatch(launcher) => self.launchers.retain(|(_, own)| *own != launcher.0),
            _ => {}
        }
        if self.replies.is_empty() {
            Ok(vec![])
        } else {
            self.replies.remove(0)
        }
    }
    fn time(&self) -> SimulationTime {
        self.time
    }
    fn find_event(&self, name: &str) -> Option<EventId> {
        place(&self.events, name).map(EventId)
    }
    fn event_name(&self, event: EventId) -> Option<String> {
        self.events.get(event.index()).map(|(name, _)| name.clone())
    }
    fn create_event(&mut self, event: NewEvent, now: &mut Vec<HandlerCall>) -> Option<EventId> {
        if self.find_event(&event.name).is_some() {
            return None;
        }
        let id = EventId(self.events.len() as u32);
        let starts = event.name.contains("onstart");
        self.events.push((event.name.clone(), Some(event)));
        if starts {
            self.dispatch_event(id, None, 0.0, now);
        }
        Some(id)
    }
    fn dispatch_event(
        &mut self,
        event: EventId,
        activator: Option<VehicleId>,
        delay: f64,
        now: &mut Vec<HandlerCall>,
    ) {
        match self.events.get(event.index()) {
            Some((_, Some(made))) => {
                let call = HandlerCall {
                    handler: made.handler,
                    by: Cause::Event(event),
                    activator,
                };
                if made.delay == 0.0 && made.random_delay == 0.0 {
                    now.push(call);
                } else {
                    self.queue.push((call, made.delay + delay));
                }
            }
            Some((name, None)) => self.called.push((name.clone(), activator, delay)),
            None => {}
        }
    }
    fn find_track(&self, name: &str) -> Option<TrackId> {
        place(&self.tracks, name).map(TrackId)
    }
    fn track_occupied(&self, track: TrackId) -> Option<bool> {
        self.tracks.get(track.index()).map(|(_, busy)| *busy)
    }
    fn find_circuit(&mut self, name: &str) -> Option<CircuitId> {
        if place(&self.circuits, name).is_none() {
            self.circuits.push((name.to_owned(), false));
        }
        place(&self.circuits, name).map(CircuitId)
    }
    fn circuit_occupied(&self, circuit: CircuitId) -> Option<bool> {
        self.circuits.get(circuit.0 as usize).map(|(_, busy)| *busy)
    }
    fn circuit_length(&self, name: &str) -> Option<f64> {
        place(&self.circuits, name).map(|index| if index == 0 { 312.5 } else { 0.0 })
    }
    fn train_name(&self, vehicle: VehicleId) -> Option<String> {
        (vehicle.0 == 7).then(|| "tlk 5310".to_owned())
    }
    fn vehicle_name(&self, vehicle: VehicleId) -> Option<String> {
        Some(format!("wagon {}", vehicle.0))
    }
    fn send_command(&mut self, vehicle: VehicleId, command: &CellValues) {
        self.commands.push((vehicle, command.clone()));
    }
    fn next_circuit(&self, _: VehicleId, end: End) -> Option<String> {
        (end == End::Rear).then(|| "it2".to_owned())
    }
    fn spawn_trainset(&mut self, definition: &str) {
        self.trainsets.push(definition.to_owned());
    }
    fn find_cell(&self, name: &str) -> Option<MemCellId> {
        place(&self.cells, name).map(MemCellId)
    }
    fn read_cell(&self, cell: MemCellId) -> Option<CellValues> {
        self.cells.get(cell.index()).map(|(_, values)| values.clone())
    }
    fn write_cell(&mut self, cell: MemCellId, values: &CellValues) {
        if let Some((_, there)) = self.cells.get_mut(cell.index()) {
            *there = values.clone();
        }
    }
}

pub fn cell(text: &str, value1: f64, value2: f64) -> CellValues {
    CellValues {
        text: text.into(),
        value1,
        value2,
    }
}

/// The scripts, and the yard they work in.
pub struct Scene {
    pub scripts: SceneryScripts,
    pub yard: Yard,
}

impl Scene {
    pub fn new() -> Self {
        Self::with(Folders::default(), Limits::default())
    }

    pub fn with(folders: Folders, limits: Limits) -> Self {
        let yard = Yard {
            events: vec![("semafor_s1".into(), None)],
            tracks: vec![("tor1".into(), true), ("tor2".into(), false)],
            circuits: vec![("it1".into(), true), ("it2".into(), false)],
            cells: vec![
                ("km".into(), cell("SetVelocity", 40.0, -1.5)),
                ("out".into(), cell("", 0.0, 0.0)),
            ],
            ..Yard::default()
        };
        Self {
            scripts: SceneryScripts::new(folders, limits, 5).unwrap(),
            yard,
        }
    }

    pub fn run(&mut self, code: &str) -> Result<(), ScriptError> {
        self.scripts
            .run_source("test.lua", code.as_bytes(), &mut self.yard)
    }

    /// The value of an expression (or of what the code returns) as text, or `error: ` and the message.
    pub fn value(&mut self, code: &str) -> String {
        let code = format!("print((function() {code}\nend)())");
        if let Err(error) = self.run(&code) {
            return format!("error: {error}");
        }
        self.log().pop().map_or(String::new(), |line| line.text)
    }

    pub fn log(&mut self) -> Vec<LogLine> {
        self.scripts.take_log()
    }

    pub fn errors(&mut self) -> Vec<String> {
        self.log()
            .into_iter()
            .filter(|line| line.level == Level::Error)
            .map(|line| line.text)
            .collect()
    }

    /// Runs what waits in the queue.
    pub fn run_queue(&mut self) -> Vec<Result<(), ScriptError>> {
        let queue = std::mem::take(&mut self.yard.queue);
        queue
            .into_iter()
            .map(|(call, _)| self.scripts.call_handler(call, &mut self.yard))
            .collect()
    }
}

pub fn assert_has(text: &str, part: &str) {
    assert!(text.contains(part), "{text:?} has no {part:?}");
}
