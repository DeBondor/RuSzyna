// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, docs/scenery-lua.md
//! The functions which ask the simulation by a [`Request`]: all those of `eu07` but the events, and the newer ones of `eu07.events`.
//! `docs/SCENERY-LUA.md` describes each. An object is given by its handle or, but for `eu07.events`, by its name.

use mlua::{LightUserData, Lua, Table, Value};
use rsz_core::glam::DVec3;
use rsz_core::{End, EventId, InstanceId, MemCellId, TrackId, VehicleId, WireId};

use super::arguments::{Arguments, Failure};
use super::journal::Outside;
use crate::request::{
    Bend, CellCheck, Disconnector, Kind, Launcher, Playing, Request, Seat, SomeValues, Told, Trigger, Watch,
    When,
};
use crate::world::{CellValues, CircuitId, HandlerId, SoundId, SourceId};

/// The longest list a function goes through.
const LIGHTS: i64 = 8;

impl Kind {
    /// An object of the simulation, as a script holds it: a number which looks like an address to Lua. A script can't make one,
    /// nor see what is in it. Two of the same object are equal, and as keys of a table they have the same order everywhere, as
    /// no real address has.
    pub(super) fn give(self, id: u32) -> Value {
        const { assert!(usize::BITS >= 64) };
        let bits = (self as usize) << 32 | id as usize;
        Value::LightUserData(LightUserData(std::ptr::without_provenance_mut(bits)))
    }

    /// The object a value is, if it is one.
    pub(super) fn read(value: &Value) -> Option<(Self, u32)> {
        let Value::LightUserData(LightUserData(address)) = value else {
            return None;
        };
        let bits = address.addr();
        let kind = Self::ALL.into_iter().find(|kind| bits >> 32 == *kind as usize)?;
        Some((kind, bits as u32))
    }
}

/// The arguments of a function, and the simulation they are about.
pub(super) struct Asked<'a, 'l> {
    pub arguments: &'a Arguments<'l>,
    pub world: &'a mut dyn Outside,
    /// The number the function of a launcher gets.
    pub handler: HandlerId,
}

type Results = Result<Vec<Told>, Failure>;
type Function = fn(&mut Asked<'_, '_>) -> Results;

/// How a function is called by the prelude.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    /// As it is.
    Plain,
    /// The argument of this number is a function of the script, which the launcher made is to call.
    Launcher(u8),
}

macro_rules! by_kind {
    ($($method:ident $kind:ident $id:ident;)*) => {$(
        fn $method(&mut self, index: usize) -> Result<$id, Failure> {
            self.object(index, Kind::$kind).map($id)
        }
    )*};
}

impl Asked<'_, '_> {
    /// An object by its handle or its name. One which isn't there is an error of the script.
    fn object(&mut self, index: usize, kind: Kind) -> Result<u32, Failure> {
        let value = self.arguments.value(index);
        self.object_of(&value, kind, |asked| {
            asked
                .arguments
                .expected(index, &format!("{} or its name", kind.handle_name()))
        })
    }

    fn object_of(
        &mut self,
        value: &Value,
        kind: Kind,
        wrong: impl FnOnce(&Self) -> Failure,
    ) -> Result<u32, Failure> {
        match value {
            Value::String(text) => {
                let name = self.arguments.text_of(text)?;
                let found = self.world.find(kind, &name);
                found.ok_or_else(|| Failure::Script(format!("there is no {} \"{name}\"", kind.word())))
            }
            value => match Kind::read(value) {
                Some((own, id)) if own == kind => Ok(id),
                _ => Err(wrong(self)),
            },
        }
    }

    by_kind! {
        event Event EventId;
        track Track TrackId;
        circuit Circuit CircuitId;
        vehicle Vehicle VehicleId;
        cell Cell MemCellId;
        model Model InstanceId;
        sound Sound SoundId;
        source Source SourceId;
        wire Wire WireId;
    }

    /// A handle of any kind.
    fn any(&self, index: usize) -> Result<(Kind, u32), Failure> {
        Kind::read(&self.arguments.value(index)).ok_or_else(|| self.arguments.expected(index, "handle"))
    }

    /// The vehicle of a function of the original: a handle, or nil, with which it does nothing.
    fn old_vehicle(&self, index: usize) -> Result<Option<VehicleId>, Failure> {
        Ok(self.arguments.handle(index, Kind::Vehicle)?.map(VehicleId))
    }

    fn number(&self, index: usize) -> Result<f64, Failure> {
        let number = self.arguments.maybe_number(index);
        let number = number.ok_or_else(|| self.arguments.expected(index, "number"))?;
        if number.is_finite() {
            Ok(number)
        } else {
            Err(self.arguments.bad(index, "finite number expected"))
        }
    }

    fn number_or(&self, index: usize, default: f64) -> Result<f64, Failure> {
        match self.arguments.value(index) {
            Value::Nil => Ok(default),
            _ => self.number(index),
        }
    }

    fn maybe(&self, index: usize) -> Result<Option<f64>, Failure> {
        match self.arguments.value(index) {
            Value::Nil => Ok(None),
            _ => self.number(index).map(Some),
        }
    }

    fn numbers<const N: usize>(&self, first: usize) -> Result<[f64; N], Failure> {
        let mut numbers = [0.0; N];
        for (index, number) in (first..).zip(&mut numbers) {
            *number = self.number(index)?;
        }
        Ok(numbers)
    }

    fn truth(&self, index: usize) -> Result<bool, Failure> {
        match self.arguments.value(index) {
            Value::Boolean(value) => Ok(value),
            _ => Err(self.arguments.expected(index, "boolean")),
        }
    }

    fn table(&self, index: usize) -> Result<Table, Failure> {
        match self.arguments.value(index) {
            Value::Table(table) => Ok(table),
            _ => Err(self.arguments.expected(index, "table")),
        }
    }

    /// 0, the front, or 1, the rear.
    pub fn end(&self, index: usize) -> Result<End, Failure> {
        self.arguments.end(index)
    }

    fn slot(&self, index: usize) -> Result<u8, Failure> {
        match self.arguments.whole(index)? {
            slot @ 1..=4 => Ok(slot as u8),
            _ => Err(self.arguments.bad(index, "1 to 4 expected")),
        }
    }

    // the fields of a table are read raw: its metatable may be the script's, which must not run in here

    fn field(&self, table: &Table, name: &str, index: usize) -> Result<Option<f64>, Failure> {
        let value: Value = table.raw_get(name)?;
        self.number_in(&value, name, index)
    }

    fn number_in(&self, value: &Value, name: &str, index: usize) -> Result<Option<f64>, Failure> {
        if matches!(value, Value::Nil) {
            return Ok(None);
        }
        let number = self
            .arguments
            .number_of(value)
            .filter(|number| number.is_finite());
        let problem = || {
            self.arguments
                .bad(index, &format!("a number expected in '{name}'"))
        };
        number.map(Some).ok_or_else(problem)
    }

    fn text_field(&self, table: &Table, name: &str, index: usize) -> Result<Option<String>, Failure> {
        match table.raw_get(name)? {
            Value::Nil => Ok(None),
            Value::String(text) => self.arguments.text_of(&text).map(Some),
            _ => Err(self.arguments.bad(index, &format!("a text expected in '{name}'"))),
        }
    }

    fn values_in(&self, table: &Table, index: usize) -> Result<SomeValues, Failure> {
        Ok(SomeValues {
            text: self.text_field(table, "text", index)?,
            values: [
                self.field(table, "value1", index)?,
                self.field(table, "value2", index)?,
            ],
        })
    }

    fn some_values(&self, index: usize) -> Result<SomeValues, Failure> {
        self.values_in(&self.table(index)?, index)
    }

    /// Which of the values of a cell a table names with `true`; all without a table.
    fn chosen(&self, index: usize, values: CellValues) -> Result<SomeValues, Failure> {
        let is_chosen = |name: &str| -> Result<bool, Failure> {
            Ok(match self.arguments.value(index) {
                Value::Nil => true,
                _ => matches!(self.table(index)?.raw_get(name)?, Value::Boolean(true)),
            })
        };
        Ok(SomeValues {
            text: is_chosen("text")?.then_some(values.text),
            values: [
                is_chosen("value1")?.then_some(values.value1),
                is_chosen("value2")?.then_some(values.value2),
            ],
        })
    }

    fn lights(&self, index: usize) -> Result<[Option<f64>; 8], Failure> {
        let table = self.table(index)?;
        let mut lights = [None; 8];
        for (number, light) in (1..=LIGHTS).zip(&mut lights) {
            let value: Value = table.raw_get(number)?;
            *light = self.number_in(&value, &number.to_string(), index)?;
        }
        Ok(lights)
    }

    fn bend(&self, index: usize) -> Result<Bend, Failure> {
        let table = self.table(index)?;
        let to_left = match self.text_field(&table, "side", index)?.as_deref() {
            None => None,
            Some("left") => Some(true),
            Some("right") => Some(false),
            Some(_) => return Err(self.arguments.bad(index, "'side' is \"left\" or \"right\"")),
        };
        Ok(Bend {
            amplitude: self.field(&table, "amplitude", index)?.unwrap_or_default(),
            length: self.field(&table, "length", index)?,
            centre: self.field(&table, "centre", index)?,
            to_left,
        })
    }

    fn clock(&self, index: usize, hour: Option<f64>, minute: Option<f64>) -> Result<When, Failure> {
        let (hour, minute) = (hour.unwrap_or(-1.0) as i32, minute.unwrap_or(0.0) as i32);
        if (0..24).contains(&hour) && (0..60).contains(&minute) {
            Ok(When::At { hour, minute })
        } else {
            Err(self.arguments.bad(index, "no time of a day"))
        }
    }

    fn seconds(&self, index: usize, seconds: f64) -> Result<f64, Failure> {
        if seconds > 0.0 {
            Ok(seconds)
        } else {
            Err(self.arguments.bad(index, "more than 0 seconds expected"))
        }
    }

    /// The table of `launch.add`.
    fn launcher(&mut self, index: usize) -> Result<Launcher, Failure> {
        let table = self.table(index)?;
        let radius = self.field(&table, "radius", index)?;
        let place = match ["x", "y", "z"].map(|name| self.field(&table, name, index)) {
            [Ok(None), Ok(None), Ok(None)] if radius.is_none() => None,
            [x, y, z] => {
                let whole = x?.zip(y?).zip(z?).zip(radius);
                let whole = whole.map(|(((x, y), z), radius)| (DVec3::new(x, y, z), radius));
                Some(whole.ok_or_else(|| {
                    self.arguments
                        .bad(index, "a place has 'x', 'y', 'z' and 'radius'")
                })?)
            }
        };
        let trigger = match (
            self.text_field(&table, "key", index)?,
            self.field(&table, "radio", index)?,
        ) {
            (Some(key), None) => {
                let mut keys = key.chars();
                match (keys.next(), keys.next()) {
                    (Some(key), None) if key.is_ascii_graphic() || key == ' ' => Some(Trigger::Key(key)),
                    _ => return Err(self.arguments.bad(index, "'key' is one character")),
                }
            }
            (None, Some(radio)) if radio == 1.0 || radio == 3.0 => Some(Trigger::Radio(radio as i32)),
            (None, None) => None,
            _ => {
                return Err(self
                    .arguments
                    .bad(index, "either 'key', or 'radio', which is 1 or 3"));
            }
        };
        let is_true = |name: &str| -> Result<bool, Failure> {
            Ok(matches!(table.raw_get(name)?, Value::Boolean(true)))
        };
        let every = self.field(&table, "every", index)?;
        let hour = self.field(&table, "hour", index)?;
        let when = match (is_true("once")?, every, hour) {
            (true, None, None) => When::Once,
            (false, Some(every), None) => When::Every(self.seconds(index, every)?),
            (false, None, Some(hour)) => {
                self.clock(index, Some(hour), self.field(&table, "minute", index)?)?
            }
            (false, None, None) if trigger.is_some() => When::Never,
            (false, None, None) => {
                return Err(self.arguments.bad(
                    index,
                    "nothing sets it off: 'key', 'radio', 'once', 'every' or 'hour' expected",
                ));
            }
            _ => return Err(self.arguments.bad(index, "one of 'once', 'every' and 'hour'")),
        };
        let check = match table.raw_get("cell")? {
            Value::Nil => None,
            cell => {
                let wrong = |asked: &Self| {
                    asked
                        .arguments
                        .bad(index, "a memory cell or its name expected in 'cell'")
                };
                Some(CellCheck {
                    cell: MemCellId(self.object_of(&cell, Kind::Cell, wrong)?),
                    equals: self.values_in(&table, index)?,
                })
            }
        };
        Ok(Launcher {
            place,
            trigger,
            when,
            check,
            by_train: is_true("by_train")?,
        })
    }

    fn ask(&mut self, request: Request) -> Results {
        self.world.ask(&request).map_err(Failure::Script)
    }

    /// The number of the function, and the launcher.
    fn watch(&mut self, watch: Watch) -> Results {
        let handler = self.handler;
        let mut results = self.ask(Request::Watch(watch, handler))?;
        results.insert(0, Told::Number(f64::from(handler.0)));
        Ok(results)
    }

    fn find(&mut self, kind: Kind) -> Results {
        let name = self.arguments.text(1)?;
        let found = self.world.find(kind, &name);
        Ok(vec![found.map_or(Told::Nil, |id| Told::Object(kind, id))])
    }

    fn animate(&mut self, request: fn(InstanceId, String, [f64; 4]) -> Request, usual_speed: f64) -> Results {
        let (model, submodel) = (self.model(1)?, self.arguments.text(2)?);
        let [x, y, z] = self.numbers(3)?;
        let speed = self.number_or(6, usual_speed)?;
        self.ask(request(model, submodel.to_lowercase(), [x, y, z, speed]))
    }

    /// `f(vehicle)` of the original: nothing for nil.
    fn of_old_vehicle(&mut self, request: fn(VehicleId) -> Request) -> Results {
        match self.old_vehicle(1)? {
            Some(vehicle) => self.ask(request(vehicle)),
            None => Ok(vec![]),
        }
    }

    fn give_timetable(&mut self, vehicle: VehicleId) -> Results {
        let text = self.arguments.text(2)?;
        // what isn't finite is a reason of the driver's, as in the original
        let number = |index: usize| match self.arguments.value(index) {
            Value::Nil => Ok(0.0),
            _ => (self.arguments.maybe_number(index)).ok_or_else(|| self.arguments.expected(index, "number")),
        };
        let (speed, minutes) = (number(3)?, number(4)?);
        self.ask(Request::Timetable {
            vehicle,
            text,
            speed,
            minutes,
        })
    }
}

const fn plain(name: &'static str, function: Function) -> (&'static str, Form, Function) {
    (name, Form::Plain, function)
}

const fn launcher(name: &'static str, handler: u8, function: Function) -> (&'static str, Form, Function) {
    (name, Form::Launcher(handler), function)
}

/// All of them, by their names below `eu07`. The prelude calls them by their places here.
pub(super) const FUNCTIONS: &[(&str, Form, Function)] = &[
    // the newer ones of the original
    plain("events.dynobj_settimetable", |a| match a.old_vehicle(1)? {
        Some(vehicle) => a.give_timetable(vehicle),
        None => Ok(vec![Told::Nil, "no vehicle".into()]),
    }),
    plain("events.dynobj_getcabs", |a| {
        a.of_old_vehicle(Request::VehicleCabs)
    }),
    plain("events.dynobj_getlength", |a| {
        a.of_old_vehicle(Request::VehicleLength)
    }),
    plain("events.dynobj_getenginetype", |a| {
        a.of_old_vehicle(Request::VehicleEngine)
    }),
    plain("events.dynobj_getvelocity", |a| {
        a.of_old_vehicle(Request::VehicleSpeed)
    }),
    plain("events.dynobj_getcoupler", |a| {
        let (vehicle, end) = (a.old_vehicle(1)?, a.end(2)?);
        match vehicle {
            Some(vehicle) => a.ask(Request::VehicleCoupled(vehicle, end)),
            None => Ok(vec![]),
        }
    }),
    plain("events.model_settexture_n", |a| {
        let (name, slot, skin) = (a.arguments.text(1)?, a.slot(2)?, a.arguments.text(3)?);
        let model = a.world.find(Kind::Model, &name);
        let model = model.ok_or_else(|| Failure::Missing(format!("missing model: {name}")))?;
        a.ask(Request::ModelSetSkin(InstanceId(model), slot, skin))
    }),
    // any object
    plain("exists", |a| {
        let (kind, id) = a.any(1)?;
        Ok(vec![a.world.exists(kind, id).into()])
    }),
    plain("name", |a| {
        let (kind, id) = a.any(1)?;
        a.ask(Request::Name(kind, id))
    }),
    plain("position", |a| {
        let (kind, id) = a.any(1)?;
        a.ask(Request::Position(kind, id))
    }),
    // memory cells
    plain("cell.find", |a| a.find(Kind::Cell)),
    plain("cell.get", |a| {
        let cell = a.cell(1)?;
        let values = a.world.read_cell(cell).unwrap_or_default();
        Ok(vec![Told::table([
            ("text", values.text.into()),
            ("value1", values.value1.into()),
            ("value2", values.value2.into()),
        ])])
    }),
    plain("cell.set", |a| {
        let request = Request::CellUpdate(a.cell(1)?, a.some_values(2)?);
        a.ask(request)
    }),
    plain("cell.add", |a| {
        let request = Request::CellAdd(a.cell(1)?, a.some_values(2)?);
        a.ask(request)
    }),
    plain("cell.copy", |a| {
        let (from, to) = (a.cell(1)?, a.cell(2)?);
        let values = a.world.read_cell(from).unwrap_or_default();
        let request = Request::CellUpdate(to, a.chosen(3, values)?);
        a.ask(request)
    }),
    plain("cell.send", |a| {
        let request = Request::CellSend(a.cell(1)?, a.vehicle(2)?);
        a.ask(request)
    }),
    plain("cell.log", |a| {
        let cell = a.cell(1)?;
        a.ask(Request::CellLog(cell))
    }),
    // models
    plain("model.find", |a| a.find(Kind::Model)),
    plain("model.lights", |a| {
        let model = a.model(1)?;
        a.ask(Request::ModelLights(model))
    }),
    plain("model.set_lights", |a| {
        let request = Request::ModelSetLights(a.model(1)?, a.lights(2)?);
        a.ask(request)
    }),
    plain("model.skin", |a| {
        let request = Request::ModelSkin(a.model(1)?, a.slot(2)?);
        a.ask(request)
    }),
    plain("model.set_skin", |a| {
        let request = Request::ModelSetSkin(a.model(1)?, a.slot(2)?, a.arguments.text(3)?);
        a.ask(request)
    }),
    plain("model.show", |a| {
        let request = Request::Show(Kind::Model, a.model(1)?.0, a.truth(2)?);
        a.ask(request)
    }),
    plain("model.is_shown", |a| {
        let model = a.model(1)?;
        a.ask(Request::ModelIsShown(model))
    }),
    plain("model.turn", |a| a.animate(Request::ModelTurn, 0.0)),
    plain("model.shift", |a| a.animate(Request::ModelShift, 0.0)),
    plain("model.part", |a| {
        let (model, submodel) = (a.model(1)?, a.arguments.text(2)?);
        a.ask(Request::ModelPart(model, submodel.to_lowercase()))
    }),
    plain("model.play", |a| {
        let (model, clip, pace) = (a.model(1)?, a.arguments.text(2)?, a.number_or(3, 1.0)?);
        a.ask(Request::ModelPlay(model, clip, pace))
    }),
    plain("model.stop", |a| {
        let model = a.model(1)?;
        a.ask(Request::ModelPlay(model, String::new(), 0.0))
    }),
    plain("model.set_channel", |a| {
        let (model, channel, value) = (a.model(1)?, a.arguments.text(2)?, a.number(3)?);
        a.ask(Request::ModelSetChannel(model, channel, value))
    }),
    plain("model.channel", |a| {
        let (model, channel) = (a.model(1)?, a.arguments.text(2)?);
        a.ask(Request::ModelChannel(model, channel))
    }),
    // sounds
    plain("sound.find", |a| a.find(Kind::Sound)),
    plain("sound.play", |a| {
        let sound = a.sound(1)?;
        a.ask(Request::Sound(sound, Playing::Once))
    }),
    plain("sound.loop", |a| {
        let sound = a.sound(1)?;
        a.ask(Request::Sound(sound, Playing::Loop))
    }),
    plain("sound.stop", |a| {
        let sound = a.sound(1)?;
        a.ask(Request::Sound(sound, Playing::Stop))
    }),
    plain("sound.radio", |a| {
        let (sound, channel) = (a.sound(1)?, a.arguments.whole(2)?);
        if channel < 1 {
            return Err(a.arguments.bad(2, "a channel from 1 on expected"));
        }
        a.ask(Request::Sound(sound, Playing::Radio(channel)))
    }),
    // tracks
    plain("track.find", |a| a.find(Kind::Track)),
    plain("track.kind", |a| {
        let track = a.track(1)?;
        a.ask(Request::TrackKind(track))
    }),
    plain("track.is_free", |a| {
        let track = a.track(1)?;
        let taken = a.world.track_occupied(track).unwrap_or_default();
        Ok(vec![(!taken).into()])
    }),
    plain("track.vehicles", |a| {
        let track = a.track(1)?;
        a.ask(Request::TrackVehicles(track))
    }),
    plain("track.length", |a| {
        let track = a.track(1)?;
        a.ask(Request::TrackLength(track))
    }),
    plain("track.limit", |a| {
        let track = a.track(1)?;
        a.ask(Request::TrackLimit(track))
    }),
    plain("track.set_limit", |a| {
        let request = Request::TrackSetLimit(a.track(1)?, a.number(2)?);
        a.ask(request)
    }),
    plain("track.state", |a| {
        let track = a.track(1)?;
        a.ask(Request::TrackState(track))
    }),
    plain("track.throw", |a| {
        let request = Request::TrackThrow {
            track: a.track(1)?,
            state: a.arguments.whole(2)?,
            speed: a.maybe(3)?,
            lag: a.maybe(4)?,
        };
        a.ask(request)
    }),
    plain("track.buckle", |a| {
        let request = Request::TrackBuckle(a.track(1)?, a.bend(2)?);
        a.ask(request)
    }),
    plain("track.show", |a| {
        let request = Request::Show(Kind::Track, a.track(1)?.0, a.truth(2)?);
        a.ask(request)
    }),
    plain("track.friction", |a| a.ask(Request::Friction)),
    plain("track.set_friction", |a| {
        let friction = a.number(1)?;
        if friction <= 0.0 {
            return Err(a.arguments.bad(1, "more than 0 expected"));
        }
        a.ask(Request::SetFriction(friction))
    }),
    // isolated circuits
    plain("circuit.find", |a| a.find(Kind::Circuit)),
    plain("circuit.is_free", |a| {
        let circuit = a.circuit(1)?;
        let taken = a.world.circuit_occupied(circuit).unwrap_or_default();
        Ok(vec![(!taken).into()])
    }),
    plain("circuit.axles", |a| {
        let circuit = a.circuit(1)?;
        a.ask(Request::CircuitAxles(circuit))
    }),
    // the overhead line
    plain("line.find_source", |a| a.find(Kind::Source)),
    plain("line.find_wire", |a| a.find(Kind::Wire)),
    plain("line.voltage", |a| {
        let source = a.source(1)?;
        a.ask(Request::SourceVoltage(source))
    }),
    plain("line.set_voltage", |a| {
        let request = Request::SourceSetVoltage(a.source(1)?, a.number(2)?);
        a.ask(request)
    }),
    plain("line.show", |a| {
        let request = Request::Show(Kind::Wire, a.wire(1)?.0, a.truth(2)?);
        a.ask(request)
    }),
    plain("line.disconnector", |a| {
        let name = a.arguments.text(1)?;
        let state = match a.arguments.text(2)?.as_str() {
            "closed" => Disconnector::Closed,
            "open" => Disconnector::Open,
            "earthed" => Disconnector::Earthed,
            _ => {
                return Err(a.arguments.bad(2, "\"closed\", \"open\" or \"earthed\" expected"));
            }
        };
        a.ask(Request::Disconnect(name, state))
    }),
    // vehicles
    plain("vehicle.find", |a| a.find(Kind::Vehicle)),
    plain("vehicle.all", |a| a.ask(Request::Vehicles)),
    plain("vehicle.type", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleType(vehicle))
    }),
    plain("vehicle.length", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleLength(vehicle))
    }),
    plain("vehicle.engine", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleEngine(vehicle))
    }),
    plain("vehicle.speed", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleSpeed(vehicle))
    }),
    plain("vehicle.cabs", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleCabs(vehicle))
    }),
    plain("vehicle.coupled", |a| {
        let request = Request::VehicleCoupled(a.vehicle(1)?, a.end(2)?);
        a.ask(request)
    }),
    plain("vehicle.train", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleTrain(vehicle))
    }),
    plain("vehicle.track", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleTrack(vehicle))
    }),
    plain("vehicle.load", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleLoad(vehicle))
    }),
    plain("vehicle.power", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehiclePower(vehicle))
    }),
    plain("vehicle.destination", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleDestination(vehicle))
    }),
    plain("vehicle.direction", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleDirection(vehicle))
    }),
    plain("vehicle.driver", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleDriver(vehicle))
    }),
    plain("vehicle.has_player", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::VehicleHasPlayer(vehicle))
    }),
    // the drivers
    plain("driver.order", |a| {
        let vehicle = a.vehicle(1)?;
        let command = CellValues {
            text: a.arguments.text(2)?,
            value1: a.number_or(3, 0.0)?,
            value2: a.number_or(4, 0.0)?,
        };
        let place = match a.arguments.value(5) {
            Value::Nil => None,
            _ => Some(DVec3::from(a.numbers::<3>(5)?)),
        };
        a.ask(Request::Order(vehicle, command, place))
    }),
    plain("driver.seat", |a| {
        let vehicle = a.vehicle(1)?;
        let seat = match a.arguments.text(2)?.as_str() {
            "front" => Seat::Front,
            "rear" => Seat::Rear,
            "none" => Seat::Nowhere,
            _ => {
                return Err(a.arguments.bad(2, "\"front\", \"rear\" or \"none\" expected"));
            }
        };
        a.ask(Request::Crew(vehicle, seat))
    }),
    plain("driver.timetable", |a| {
        let vehicle = a.vehicle(1)?;
        a.give_timetable(vehicle)
    }),
    plain("driver.train", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::DriverFacts(vehicle))
    }),
    plain("driver.departure", |a| {
        let vehicle = a.vehicle(1)?;
        a.ask(Request::Departure(vehicle))
    }),
    // the weather and the screen
    plain("weather.now", |a| a.ask(Request::Weather)),
    plain("weather.set_overcast", |a| {
        let overcast = a.number(1)?;
        a.ask(Request::SetOvercast(overcast))
    }),
    plain("weather.set_visibility", |a| {
        let metres = a.number(1)?;
        a.ask(Request::SetVisibility(metres))
    }),
    plain("weather.set", |a| {
        let (text, seconds) = (a.arguments.text(1)?, a.number_or(2, 0.0)?);
        a.ask(Request::SetWeather(text, seconds))
    }),
    plain("screen.message", |a| {
        let text = a.arguments.text(1)?;
        a.ask(Request::Message(text))
    }),
    // launchers
    launcher("launch.add", 2, |a| {
        let launcher = a.launcher(1)?;
        a.watch(Watch::Launcher(launcher))
    }),
    launcher("launch.at", 3, |a| {
        let when = a.clock(1, Some(a.number(1)?), Some(a.number(2)?))?;
        a.watch(Watch::Launcher(timed(when)))
    }),
    launcher("launch.every", 2, |a| {
        let seconds = a.seconds(1, a.number(1)?)?;
        a.watch(Watch::Launcher(timed(When::Every(seconds))))
    }),
    launcher("launch.after", 2, |a| {
        let seconds = a.number(1)?;
        let vehicle = match a.arguments.value(3) {
            Value::Nil => None,
            _ => Some(a.vehicle(3)?),
        };
        a.watch(Watch::After(seconds, vehicle))
    }),
    launcher("launch.enter", 2, |a| {
        let track = a.track(1)?;
        a.watch(Watch::Enter(track))
    }),
    launcher("launch.leave", 2, |a| {
        let track = a.track(1)?;
        a.watch(Watch::Leave(track))
    }),
    launcher("launch.taken", 2, |a| {
        let circuit = a.circuit(1)?;
        a.watch(Watch::Taken(circuit))
    }),
    launcher("launch.freed", 2, |a| {
        let circuit = a.circuit(1)?;
        a.watch(Watch::Freed(circuit))
    }),
    launcher("launch.ran", 2, |a| {
        let event = a.event(1)?;
        a.watch(Watch::Ran(event))
    }),
    launcher("launch.changed", 2, |a| {
        let cell = a.cell(1)?;
        a.watch(Watch::Changed(cell))
    }),
    launcher("launch.clicked", 2, |a| {
        let model = a.model(1)?;
        a.watch(Watch::Clicked(model))
    }),
    plain("launch.stop", |a| {
        let launcher = a.arguments.handle(1, Kind::Launcher)?;
        let launcher = launcher.ok_or_else(|| a.arguments.expected(1, Kind::Launcher.handle_name()))?;
        a.ask(Request::StopWatch(crate::world::LauncherId(launcher)))?;
        // the number of its function
        Ok(vec![Told::Number(f64::from(launcher))])
    }),
];

fn timed(when: When) -> Launcher {
    Launcher {
        place: None,
        trigger: None,
        when,
        check: None,
        by_train: false,
    }
}

/// An answer as Lua gets it.
pub(super) fn to_lua(lua: &Lua, told: Told) -> mlua::Result<Value> {
    Ok(match told {
        Told::Nil => Value::Nil,
        Told::Truth(value) => Value::Boolean(value),
        Told::Number(value) => Value::Number(value),
        Told::Text(value) => Value::String(lua.create_string(value)?),
        Told::Object(kind, id) => kind.give(id),
        Told::List(items) => {
            let table = lua.create_table()?;
            for (index, item) in (1..).zip(items) {
                table.raw_set(index, to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
        Told::Table(fields) => {
            let table = lua.create_table()?;
            for (name, item) in fields {
                table.raw_set(name, to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
    })
}
