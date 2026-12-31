// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, scripting/luasandbox.cpp
//! What the functions of `eu07` do. The prelude calls [`Api::call`] with the number of the operation and the arguments of the
//! script, and gets what is wrong with them, or nil and the results.

use std::sync::{Arc, Mutex, PoisonError};

use mlua::{IntoLua, Lua, MultiValue, Value};
use rsz_core::{EventId, MemCellId, Rng, TrackId, VehicleId};

use super::arguments::{Answer, Arguments, Failure, results};
use super::full::{Asked, FUNCTIONS, Form, to_lua};
use super::guard::Guard;
use super::host::decode;
use super::journal::Outside;
use super::{Level, Log, clock};
use crate::request::{Kind, Told};
use crate::world::{Cause, CellValues, CircuitId, HandlerCall, HandlerId, NewEvent};

/// How many events all the scripts of a scenery make; the memory limit doesn't see them.
pub const MAX_EVENTS: u32 = 65_536;
/// Bytes of the names of those events together, for the same reason.
pub const MAX_EVENT_NAMES: usize = 4 * 1024 * 1024;

macro_rules! operations {
    ($($operation:ident $name:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Operation { $($operation),* }
        impl Operation {
            const ALL: &[(Operation, &str)] = &[$((Operation::$operation, $name)),*];
        }
    };
}

operations! {
    EventCreate "event_create",
    EventFind "event_find",
    EventExists "event_exists",
    EventName "event_getname",
    EventDispatch "event_dispatch",
    EventDispatchNamed "event_dispatch_n",
    TrackFind "track_find",
    TrackOccupied "track_isoccupied",
    TrackOccupiedNamed "track_isoccupied_n",
    CircuitFind "isolated_find",
    CircuitOccupied "isolated_isoccupied",
    CircuitOccupiedNamed "isolated_isoccupied_n",
    CircuitLength "isolated_getlength",
    TrainName "train_getname",
    VehicleName "dynobj_getname",
    VehicleCommand "dynobj_putvalues",
    VehicleNextCircuit "dynobj_getnextisolated",
    SpawnTrainset "spawn_trainset",
    CellFind "memcell_find",
    CellRead "memcell_read",
    CellReadNamed "memcell_read_n",
    CellUpdate "memcell_update",
    CellUpdateNamed "memcell_update_n",
    Random "random",
    WriteLog "writelog",
    WriteErrorLog "writeerrorlog",
    HandlerFailed "handler_failed",
    ReadFile "read_file",
    ReadDataFile "read_data_file",
    WriteFile "write_file",
    Time "time",
    Clock "clock",
    Date "date",
    TimeBetween "difftime",
}

/// The names of the operations, in the order of their numbers (from 1).
pub fn operation_names() -> impl Iterator<Item = &'static str> {
    Operation::ALL.iter().map(|(_, name)| *name)
}

/// The names of the functions which ask by a request, in the order of their numbers, which follow those of the operations; and the place of
/// the function of the script among the arguments of those which make a launcher, else 0.
pub fn function_names() -> impl Iterator<Item = (&'static str, u8)> {
    FUNCTIONS.iter().map(|(name, form, _)| match form {
        Form::Plain => (*name, 0),
        Form::Launcher(place) => (*name, *place),
    })
}

/// The arguments which are objects of the simulation.
impl Arguments<'_> {
    fn vehicle(&self, index: usize) -> Result<Option<VehicleId>, Failure> {
        Ok(self.handle(index, Kind::Vehicle)?.map(VehicleId))
    }

    /// The fields of the table of values, from the index on; what is missing is empty or 0.
    fn cell_values(&self, index: usize) -> Result<CellValues, Failure> {
        let text = match self.value(index) {
            Value::String(_) | Value::Integer(_) | Value::Number(_) => self.text(index)?,
            _ => String::new(),
        };
        Ok(CellValues {
            text,
            value1: self.number(index + 1),
            value2: self.number(index + 2),
        })
    }
}

/// The state of the functions between the calls.
pub struct Api {
    guard: Guard,
    log: Arc<Mutex<Log>>,
    pub rng: Rng,
    events_made: u32,
    /// The functions given to events and launchers so far.
    pub handlers: u32,
    /// Bytes of the names of the events made.
    names: usize,
}

impl Api {
    pub fn new(guard: Guard, log: Arc<Mutex<Log>>, seed: u64) -> Self {
        Self {
            guard,
            log,
            rng: Rng::named(seed, "lua"),
            events_made: 0,
            handlers: 0,
            names: 0,
        }
    }

    fn report(&self, level: Level, text: &str) {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .add(level, text);
    }

    fn missing(&self, what: &str, name: &str) -> Answer {
        self.report(Level::Error, &format!("missing {what}: {name}"));
        Ok(vec![Value::Nil])
    }

    /// The handles the function of an event or a launcher is called with.
    pub fn handler_arguments(call: &HandlerCall) -> (Value, Value) {
        let activator = call.activator.map(|vehicle| Kind::Vehicle.give(vehicle.0));
        let by = match call.by {
            Cause::Event(event) => Kind::Event.give(event.0),
            Cause::Launcher(launcher) => Kind::Launcher.give(launcher.0),
        };
        (by, activator.unwrap_or(Value::Nil))
    }

    fn next_handler(&self) -> Result<HandlerId, Failure> {
        let next = self.handlers.checked_add(1);
        let full = || Failure::Script("the scripts gave more functions than can be counted".into());
        next.map(HandlerId).ok_or_else(full)
    }

    /// Does what one of [`FUNCTIONS`] is for.
    fn call_function(
        &mut self,
        lua: &Lua,
        world: &mut dyn Outside,
        index: usize,
        arguments: &Arguments,
    ) -> Answer {
        let Some((_, form, function)) = FUNCTIONS.get(index) else {
            return Err(Failure::Script("no such operation".into()));
        };
        let handler = self.next_handler()?;
        let mut asked = Asked {
            arguments,
            world,
            handler,
        };
        let told = match function(&mut asked) {
            Err(Failure::Missing(what)) => {
                self.report(Level::Error, &what);
                return Ok(vec![Value::Nil]);
            }
            told => told?,
        };
        if *form != Form::Plain {
            self.handlers = handler.0;
        }
        let size: usize = told.iter().map(Told::size).sum();
        self.guard.charge(size as u64);
        let results = told.into_iter().map(|told| to_lua(lua, told));
        Ok(results.collect::<mlua::Result<_>>()?)
    }

    /// Does the operation: nil and its results, or what is wrong.
    pub fn call(
        &mut self,
        lua: &Lua,
        world: &mut dyn Outside,
        number: usize,
        arguments: MultiValue,
    ) -> mlua::Result<MultiValue> {
        let Some(index) = number.checked_sub(1) else {
            return Err(mlua::Error::runtime("no such operation"));
        };
        let operation = Operation::ALL.get(index).copied();
        let function = index.wrapping_sub(Operation::ALL.len());
        let name = match operation {
            Some((_, name)) => name,
            None => FUNCTIONS.get(function).map_or("?", |(name, ..)| {
                // the functions of the original are called as there
                name.strip_prefix("events.").unwrap_or(name)
            }),
        };
        let arguments = Arguments::new(lua, name, arguments);
        // every other function would do something with it
        if name != "exists"
            && let Some((index, kind, _)) =
                (arguments.handles()).find(|(_, kind, id)| kind.may_be_gone() && !world.exists(*kind, *id))
        {
            let gone = arguments.bad(index, &format!("the {} is gone", kind.word()));
            return results(lua, Err(gone));
        }
        let answer = match operation {
            Some((operation, _)) => self.perform(lua, world, operation, &arguments),
            None => self.call_function(lua, world, function, &arguments),
        };
        results(lua, answer)
    }

    fn perform(
        &mut self,
        lua: &Lua,
        world: &mut dyn Outside,
        operation: Operation,
        arguments: &Arguments,
    ) -> Answer {
        let given = |kind: Kind, id: u32| Ok(vec![kind.give(id)]);
        let truth = |value: Option<bool>| Ok(vec![value.map_or(Value::Nil, Value::Boolean)]);
        let text = |value: Option<String>| match value {
            Some(value) => Ok(vec![value.into_lua(lua)?]),
            None => Ok(vec![Value::Nil]),
        };
        match operation {
            Operation::EventCreate => self.create_event(lua, world, arguments),
            Operation::EventFind => {
                let name = arguments.text(1)?;
                match world.find_event(&name) {
                    Some(event) => given(Kind::Event, event.0),
                    None => self.missing("event", &name),
                }
            }
            Operation::EventExists => truth(Some(world.find_event(&arguments.text(1)?).is_some())),
            Operation::EventName => {
                let event = arguments.handle(1, Kind::Event)?.map(EventId);
                text(event.and_then(|event| world.event_name(event)))
            }
            Operation::EventDispatch | Operation::EventDispatchNamed => {
                self.dispatch_event(lua, world, operation, arguments)
            }
            Operation::TrackFind => {
                let name = arguments.text(1)?;
                match world.find_track(&name) {
                    Some(track) => given(Kind::Track, track.0),
                    None => self.missing("track", &name),
                }
            }
            Operation::TrackOccupied => {
                let track = arguments.handle(1, Kind::Track)?.map(TrackId);
                truth(track.and_then(|track| world.track_occupied(track)))
            }
            Operation::TrackOccupiedNamed => {
                let name = arguments.text(1)?;
                match world.find_track(&name) {
                    Some(track) => truth(world.track_occupied(track)),
                    None => self.missing("track", &name),
                }
            }
            Operation::CircuitFind => {
                let name = arguments.text(1)?;
                match world.find_circuit(&name) {
                    Some(circuit) => given(Kind::Circuit, circuit.0),
                    None => self.missing("isolated", &name),
                }
            }
            Operation::CircuitOccupied => {
                let circuit = arguments.handle(1, Kind::Circuit)?.map(CircuitId);
                truth(circuit.and_then(|circuit| world.circuit_occupied(circuit)))
            }
            Operation::CircuitOccupiedNamed => {
                let name = arguments.text(1)?;
                match world.find_circuit(&name) {
                    Some(circuit) => truth(world.circuit_occupied(circuit)),
                    None => self.missing("isolated", &name),
                }
            }
            Operation::CircuitLength => {
                let length = world
                    .circuit_length(&arguments.text(1)?)
                    .filter(|length| *length > 0.0);
                Ok(vec![length.map_or(Value::Nil, Value::Number)])
            }
            Operation::TrainName => text(
                arguments
                    .vehicle(1)?
                    .and_then(|vehicle| world.train_name(vehicle)),
            ),
            Operation::VehicleName => text(
                arguments
                    .vehicle(1)?
                    .and_then(|vehicle| world.vehicle_name(vehicle)),
            ),
            Operation::VehicleCommand => {
                let vehicle = arguments.vehicle(1)?;
                let command = arguments.cell_values(2)?;
                if let Some(vehicle) = vehicle {
                    world.send_command(vehicle, &command);
                }
                Ok(vec![])
            }
            Operation::VehicleNextCircuit => {
                let vehicle = arguments.vehicle(1)?;
                let end = arguments.end(2)?;
                text(vehicle.and_then(|vehicle| world.next_circuit(vehicle, end)))
            }
            Operation::SpawnTrainset => {
                world.spawn_trainset(&arguments.text(1)?);
                Ok(vec![])
            }
            Operation::CellFind => {
                let name = arguments.text(1)?;
                match world.find_cell(&name) {
                    Some(cell) => given(Kind::Cell, cell.0),
                    None => self.missing("memcell", &name),
                }
            }
            Operation::CellRead | Operation::CellReadNamed => {
                let cell = if operation == Operation::CellRead {
                    arguments.handle(1, Kind::Cell)?.map(MemCellId)
                } else {
                    let name = arguments.text(1)?;
                    let cell = world.find_cell(&name);
                    if cell.is_none() {
                        self.missing("memcell", &name)?;
                    }
                    cell
                };
                // no cell: a table without a text, and with zeros
                Ok(match cell.and_then(|cell| world.read_cell(cell)) {
                    Some(values) => vec![
                        values.text.into_lua(lua)?,
                        Value::Number(values.value1),
                        Value::Number(values.value2),
                    ],
                    None => vec![Value::Nil, Value::Number(0.0), Value::Number(0.0)],
                })
            }
            Operation::CellUpdate => {
                let cell = arguments.handle(1, Kind::Cell)?.map(MemCellId);
                let values = arguments.cell_values(2)?;
                if let Some(cell) = cell {
                    world.write_cell(cell, &values);
                }
                Ok(vec![])
            }
            Operation::CellUpdateNamed => {
                let name = arguments.text(1)?;
                let values = arguments.cell_values(2)?;
                match world.find_cell(&name) {
                    Some(cell) => world.write_cell(cell, &values),
                    None => return self.missing("memcell", &name),
                }
                Ok(vec![])
            }
            Operation::Random => {
                let (low, high) = (arguments.number(1), arguments.number(2));
                Ok(vec![Value::Number(self.rng.range(low.min(high), low.max(high)))])
            }
            Operation::WriteLog | Operation::WriteErrorLog => {
                let level = if operation == Operation::WriteLog {
                    Level::Info
                } else {
                    Level::Error
                };
                self.report(level, &decode(&arguments.bytes(1)?.as_bytes()));
                Ok(vec![])
            }
            Operation::HandlerFailed => {
                let event = arguments.handle(1, Kind::Event)?.map(EventId);
                let name = event.and_then(|event| world.event_name(event));
                let name = name.as_deref().unwrap_or("?");
                self.report(Level::Error, &format!("event {name}: {}", arguments.text(2)?));
                Ok(vec![])
            }
            Operation::ReadFile | Operation::ReadDataFile => {
                let path = arguments.text(1)?;
                let contents = if operation == Operation::ReadFile {
                    world.read_file(&path)
                } else {
                    world.read_data_file(&path)
                };
                self.guard
                    .charge(1000 + contents.as_ref().map_or(0, |contents| contents.len() as u64 / 16));
                Ok(match contents {
                    Some(contents) => vec![Value::String(lua.create_string(contents)?)],
                    None => vec![Value::Nil],
                })
            }
            Operation::WriteFile => {
                let path = arguments.text(1)?;
                let contents = arguments.bytes(2)?;
                // the whole folder is gone through
                self.guard.charge(20_000);
                Ok(match world.write_file(&path, &contents.as_bytes()) {
                    Ok(()) => vec![Value::Boolean(true)],
                    Err(problem) => vec![Value::Nil, problem.into_lua(lua)?],
                })
            }
            Operation::Time => {
                let table = match arguments.value(1) {
                    Value::Nil => None,
                    Value::Table(table) => Some(table),
                    _ => return Err(arguments.expected(1, "table")),
                };
                match clock::time(world.time(), table.as_ref())? {
                    Ok(time) => Ok(vec![Value::Number(time)]),
                    Err(problem) => Err(Failure::Script(problem)),
                }
            }
            Operation::Clock => Ok(vec![Value::Number(world.time().seconds)]),
            Operation::Date => {
                let format = match arguments.value(1) {
                    Value::Nil => None,
                    _ => Some(arguments.bytes(1)?),
                };
                let time = match arguments.value(2) {
                    Value::Nil => world.time().date as f64,
                    _ => arguments
                        .maybe_number(2)
                        .ok_or_else(|| arguments.expected(2, "number"))?,
                };
                let format = format.as_ref().map(|format| format.as_bytes());
                let date = clock::date(lua, format.as_deref().unwrap_or(b"%c"), time)?;
                date.map(|date| vec![date]).map_err(Failure::Script)
            }
            Operation::TimeBetween => {
                let later = arguments
                    .maybe_number(1)
                    .ok_or_else(|| arguments.expected(1, "number"))?;
                Ok(vec![Value::Number(later - arguments.number(2))])
            }
        }
    }

    /// The calls of the events which ran at once, for the prelude to make.
    fn calls(lua: &Lua, calls: &[HandlerCall]) -> mlua::Result<Value> {
        let list = lua.create_table()?;
        for call in calls {
            let (event, activator) = Self::handler_arguments(call);
            let item = lua.create_table()?;
            item.raw_set(1, call.handler.0)?;
            item.raw_set(2, event)?;
            item.raw_set(3, activator)?;
            list.raw_push(item)?;
        }
        Ok(Value::Table(list))
    }

    /// The number of the handler, the event (nil when the scenery refused it), and the calls to make now.
    fn create_event(&mut self, lua: &Lua, world: &mut dyn Outside, arguments: &Arguments) -> Answer {
        let name = arguments.text(1)?;
        let (delay, random_delay) = (arguments.seconds(2)?, arguments.seconds(3)?);
        if self.events_made >= MAX_EVENTS {
            return Err(Failure::Script(format!(
                "event_create: the scripts made {MAX_EVENTS} events already"
            )));
        }
        if self.names + name.len() > MAX_EVENT_NAMES {
            return Err(Failure::Script(format!(
                "event_create: the names of the events would take over {MAX_EVENT_NAMES} bytes"
            )));
        }
        let handler = self.next_handler()?;
        self.names += name.len();
        self.events_made += 1;
        self.handlers = handler.0;
        let mut now = Vec::new();
        let event = world.create_event(
            NewEvent {
                name,
                delay,
                random_delay,
                handler,
            },
            &mut now,
        );
        let event = event.map_or(Value::Nil, |event| Kind::Event.give(event.0));
        Ok(vec![
            Value::Number(f64::from(handler.0)),
            event,
            Self::calls(lua, &now)?,
        ])
    }

    fn dispatch_event(
        &mut self,
        lua: &Lua,
        world: &mut dyn Outside,
        operation: Operation,
        arguments: &Arguments,
    ) -> Answer {
        let named = operation == Operation::EventDispatchNamed;
        let name = if named { arguments.text(1)? } else { String::new() };
        let event = if named {
            world.find_event(&name)
        } else {
            arguments.handle(1, Kind::Event)?.map(EventId)
        };
        let activator = arguments.vehicle(2)?;
        let delay = arguments.seconds(3)?;
        let Some(event) = event else {
            return if named {
                self.missing("event", &name)
            } else {
                Ok(vec![])
            };
        };
        let mut now = Vec::new();
        world.dispatch_event(event, activator, delay, &mut now);
        Ok(if now.is_empty() {
            vec![]
        } else {
            vec![Self::calls(lua, &now)?]
        })
    }
}
