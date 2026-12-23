// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, scripting/luasandbox.cpp
//! What the functions of `eu07` do. The prelude calls [`Api::call`] with the number of the operation and the arguments of the
//! script, and gets what is wrong with them, or nil and the results.

use std::sync::{Arc, Mutex, PoisonError};

use mlua::{IntoLua, LightUserData, Lua, MultiValue, Table, Value};
use rsz_core::{End, EventId, MemCellId, Rng, TrackId, VehicleId};

use super::guard::Guard;
use super::host::{decode, type_name};
use super::journal::Outside;
use super::{Level, Log, clock, number};
use crate::world::{CellValues, CircuitId, HandlerCall, HandlerId, NewEvent};

/// The longest text a script gives to the simulation: a name, the text of a memory cell, a definition of trainsets.
pub const MAX_TEXT: usize = 64 * 1024;
/// How many events all the scripts of a scenery make; the memory limit doesn't see them.
pub const MAX_EVENTS: u32 = 65_536;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HandleKind {
    Event = 1,
    Track,
    Circuit,
    Vehicle,
    Cell,
}

impl HandleKind {
    fn name(self) -> &'static str {
        match self {
            HandleKind::Event => "eu07.event",
            HandleKind::Track => "eu07.track",
            HandleKind::Circuit => "eu07.isolated",
            HandleKind::Vehicle => "eu07.vehicle",
            HandleKind::Cell => "eu07.memcell",
        }
    }

    /// An object of the simulation, as a script holds it: a number which looks like an address to Lua. A script can't make one,
    /// nor see what is in it. Two of the same object are equal, and as keys of a table they have the same order everywhere, as
    /// no real address has.
    fn give(self, id: u32) -> Value {
        const { assert!(usize::BITS >= 64) };
        let bits = (self as usize) << 32 | id as usize;
        Value::LightUserData(LightUserData(std::ptr::without_provenance_mut(bits)))
    }

    /// The id of the object, if the value is one of this kind.
    fn take(self, value: &Value) -> Option<u32> {
        let Value::LightUserData(LightUserData(address)) = value else {
            return None;
        };
        let bits = address.addr();
        (bits >> 32 == self as usize).then_some(bits as u32)
    }
}

/// Why an operation didn't work: the script's fault, or Lua's (out of memory).
enum Failure {
    Script(String),
    Lua(mlua::Error),
}

impl From<mlua::Error> for Failure {
    fn from(error: mlua::Error) -> Self {
        Failure::Lua(error)
    }
}

/// The results. An object which isn't there is a nil; the original gives no value at all, of which `tostring` and the like
/// make an error.
type Answer = Result<Vec<Value>, Failure>;

/// The arguments of an operation, checked as the functions of the original check them.
struct Arguments<'a> {
    lua: &'a Lua,
    name: &'static str,
    values: Vec<Value>,
}

impl Arguments<'_> {
    fn value(&self, index: usize) -> Value {
        self.values.get(index - 1).cloned().unwrap_or(Value::Nil)
    }

    fn bad(&self, index: usize, problem: &str) -> Failure {
        Failure::Script(format!("bad argument #{index} to '{}' ({problem})", self.name))
    }

    fn expected(&self, index: usize, what: &str) -> Failure {
        let got = match self.values.get(index - 1) {
            None => "no value",
            Some(value) => type_name(value),
        };
        self.bad(index, &format!("{what} expected, got {got}"))
    }

    /// The bytes of a string, or of the text of a number.
    fn bytes(&self, index: usize) -> Result<mlua::LuaString, Failure> {
        match self.value(index) {
            Value::String(text) => Ok(text),
            Value::Integer(value) => Ok(self.lua.create_string(number::text_of(value as f64))?),
            Value::Number(value) => Ok(self.lua.create_string(number::text_of(value))?),
            _ => Err(self.expected(index, "string")),
        }
    }

    fn text(&self, index: usize) -> Result<String, Failure> {
        let text = self.bytes(index)?;
        let text = text.as_bytes();
        if text.len() > MAX_TEXT {
            return Err(self.bad(index, &format!("longer than {MAX_TEXT} bytes")));
        }
        Ok(decode(&text))
    }

    /// As `lua_tonumber`: 0 for what isn't a number.
    fn number(&self, index: usize) -> f64 {
        self.maybe_number(index).unwrap_or(0.0)
    }

    fn maybe_number(&self, index: usize) -> Option<f64> {
        match self.value(index) {
            Value::Integer(value) => Some(value as f64),
            Value::Number(value) => Some(value),
            Value::String(text) => number::parse(&text.as_bytes()),
            _ => None,
        }
    }

    fn seconds(&self, index: usize) -> Result<f64, Failure> {
        let seconds = self.number(index);
        if seconds.is_finite() {
            Ok(seconds)
        } else {
            Err(self.bad(index, "finite number expected"))
        }
    }

    /// The id of the object: `None` for nil or nothing, what the find functions give for a missing object.
    fn handle(&self, index: usize, kind: HandleKind) -> Result<Option<u32>, Failure> {
        match self.value(index) {
            Value::Nil => Ok(None),
            value => kind.take(&value).map(Some).ok_or_else(|| self.expected(index, kind.name())),
        }
    }

    fn vehicle(&self, index: usize) -> Result<Option<VehicleId>, Failure> {
        Ok(self.handle(index, HandleKind::Vehicle)?.map(VehicleId))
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
    pub events_made: u32,
}

impl Api {
    pub fn new(guard: Guard, log: Arc<Mutex<Log>>, seed: u64) -> Self {
        Self {
            guard,
            log,
            rng: Rng::named(seed, "lua"),
            events_made: 0,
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

    /// The handles an event's function is called with.
    pub fn handler_arguments(call: &HandlerCall) -> (Value, Value) {
        let activator = call.activator.map(|vehicle| HandleKind::Vehicle.give(vehicle.0));
        (HandleKind::Event.give(call.event.0), activator.unwrap_or(Value::Nil))
    }

    /// Does the operation: nil and its results, or what is wrong.
    pub fn call(
        &mut self,
        lua: &Lua,
        world: &mut dyn Outside,
        number: usize,
        arguments: MultiValue,
    ) -> mlua::Result<MultiValue> {
        let Some(&(operation, name)) = number.checked_sub(1).and_then(|index| Operation::ALL.get(index))
        else {
            return Err(mlua::Error::runtime("no such operation"));
        };
        let arguments = Arguments {
            lua,
            name,
            values: arguments.into_iter().collect(),
        };
        match self.perform(lua, world, operation, &arguments) {
            Ok(results) => Ok(std::iter::once(Value::Nil).chain(results).collect()),
            Err(Failure::Script(problem)) => Ok([problem.into_lua(lua)?].into_iter().collect()),
            Err(Failure::Lua(error)) => Err(error),
        }
    }

    fn perform(
        &mut self,
        lua: &Lua,
        world: &mut dyn Outside,
        operation: Operation,
        arguments: &Arguments,
    ) -> Answer {
        let given = |kind: HandleKind, id: u32| Ok(vec![kind.give(id)]);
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
                    Some(event) => given(HandleKind::Event, event.0),
                    None => self.missing("event", &name),
                }
            }
            Operation::EventExists => truth(Some(world.find_event(&arguments.text(1)?).is_some())),
            Operation::EventName => {
                let event = arguments.handle(1, HandleKind::Event)?.map(EventId);
                text(event.and_then(|event| world.event_name(event)))
            }
            Operation::EventDispatch | Operation::EventDispatchNamed => {
                self.dispatch_event(lua, world, operation, arguments)
            }
            Operation::TrackFind => {
                let name = arguments.text(1)?;
                match world.find_track(&name) {
                    Some(track) => given(HandleKind::Track, track.0),
                    None => self.missing("track", &name),
                }
            }
            Operation::TrackOccupied => {
                let track = arguments.handle(1, HandleKind::Track)?.map(TrackId);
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
                    Some(circuit) => given(HandleKind::Circuit, circuit.0),
                    None => self.missing("isolated", &name),
                }
            }
            Operation::CircuitOccupied => {
                let circuit = arguments.handle(1, HandleKind::Circuit)?.map(CircuitId);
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
                let end = match arguments.maybe_number(2) {
                    None => return Err(arguments.expected(2, "number")),
                    // luaL_checkinteger cuts the fraction off
                    Some(end) if end.trunc() == 0.0 => End::Front,
                    Some(end) if end.trunc() == 1.0 => End::Rear,
                    Some(_) => return Err(arguments.bad(2, "0 (front) or 1 (rear) expected")),
                };
                text(vehicle.and_then(|vehicle| world.next_circuit(vehicle, end)))
            }
            Operation::SpawnTrainset => {
                world.spawn_trainset(&arguments.text(1)?);
                Ok(vec![])
            }
            Operation::CellFind => {
                let name = arguments.text(1)?;
                match world.find_cell(&name) {
                    Some(cell) => given(HandleKind::Cell, cell.0),
                    None => self.missing("memcell", &name),
                }
            }
            Operation::CellRead | Operation::CellReadNamed => {
                let cell = if operation == Operation::CellRead {
                    arguments.handle(1, HandleKind::Cell)?.map(MemCellId)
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
                let cell = arguments.handle(1, HandleKind::Cell)?.map(MemCellId);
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
                let event = arguments.handle(1, HandleKind::Event)?.map(EventId);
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
                    _ => arguments.maybe_number(2).ok_or_else(|| arguments.expected(2, "number"))?,
                };
                let format = format.as_ref().map(|format| format.as_bytes());
                let date = clock::date(lua, format.as_deref().unwrap_or(b"%c"), time)?;
                date.map(|date| vec![date]).map_err(Failure::Script)
            }
            Operation::TimeBetween => {
                let later = arguments.maybe_number(1).ok_or_else(|| arguments.expected(1, "number"))?;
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
        self.events_made += 1;
        let handler = HandlerId(self.events_made);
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
        let event = event.map_or(Value::Nil, |event| HandleKind::Event.give(event.0));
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
            arguments.handle(1, HandleKind::Event)?.map(EventId)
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
