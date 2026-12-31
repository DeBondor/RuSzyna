// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, scripting/luaprogram.cpp
//! The arguments scripts give to the functions of the host, checked as the original checks them.

use mlua::{IntoLua, Lua, LuaString, MultiValue, Value};
use rsz_core::End;

use super::host::{decode, type_name};
use super::number;
use crate::request::Kind;

/// The longest text a script gives to the simulation: a name, the text of a memory cell, a definition of trainsets.
pub const MAX_TEXT: usize = 64 * 1024;

/// Why an operation didn't work: the script's fault, or Lua's (out of memory).
pub(crate) enum Failure {
    Script(String),
    /// Something of the scenery isn't there: a line of the log, and no error, as in the original.
    Missing(String),
    Lua(mlua::Error),
}

impl From<mlua::Error> for Failure {
    fn from(error: mlua::Error) -> Self {
        Failure::Lua(error)
    }
}

/// The results. An object which isn't there is a nil; the original gives no value at all, of which `tostring` and the like
/// make an error.
pub(crate) type Answer = Result<Vec<Value>, Failure>;

/// The arguments of an operation, checked as the functions of the original check them.
pub(crate) struct Arguments<'a> {
    lua: &'a Lua,
    name: &'static str,
    values: Vec<Value>,
}

impl<'a> Arguments<'a> {
    /// Those of a function of this name.
    pub fn new(lua: &'a Lua, name: &'static str, values: MultiValue) -> Self {
        Self {
            lua,
            name,
            values: values.into_iter().collect(),
        }
    }

    /// An argument by its number, from 1; nil when it isn't given.
    pub fn value(&self, index: usize) -> Value {
        self.values.get(index - 1).cloned().unwrap_or(Value::Nil)
    }

    /// What is wrong with an argument.
    pub fn bad(&self, index: usize, problem: &str) -> Failure {
        Failure::Script(format!("bad argument #{index} to '{}' ({problem})", self.name))
    }

    /// An argument is of the wrong type.
    pub fn expected(&self, index: usize, what: &str) -> Failure {
        let got = match self.values.get(index - 1) {
            None => "no value",
            Some(value) => type_name(value),
        };
        self.bad(index, &format!("{what} expected, got {got}"))
    }

    /// The bytes of a string, or of the text of a number.
    pub fn bytes(&self, index: usize) -> Result<mlua::LuaString, Failure> {
        match self.value(index) {
            Value::String(text) => Ok(text),
            Value::Integer(value) => Ok(self.lua.create_string(number::text_of(value as f64))?),
            Value::Number(value) => Ok(self.lua.create_string(number::text_of(value))?),
            _ => Err(self.expected(index, "string")),
        }
    }

    /// A text for the simulation, at most [`MAX_TEXT`] bytes.
    pub fn text(&self, index: usize) -> Result<String, Failure> {
        let text = self.bytes(index)?;
        let text = text.as_bytes();
        if text.len() > MAX_TEXT {
            return Err(self.bad(index, &format!("longer than {MAX_TEXT} bytes")));
        }
        Ok(decode(&text))
    }

    /// The same of a text which is no argument by itself.
    pub fn text_of(&self, text: &LuaString) -> Result<String, Failure> {
        let text = text.as_bytes();
        if text.len() > MAX_TEXT {
            let problem = format!("a text given to '{}' is longer than {MAX_TEXT} bytes", self.name);
            return Err(Failure::Script(problem));
        }
        Ok(decode(&text))
    }

    /// An object by its handle: `None` for nil or nothing, what the find functions give for a missing object.
    pub fn handle(&self, index: usize, kind: Kind) -> Result<Option<u32>, Failure> {
        match self.value(index) {
            Value::Nil => Ok(None),
            value => match Kind::read(&value) {
                Some((own, id)) if own == kind => Ok(Some(id)),
                _ => Err(self.expected(index, kind.handle_name())),
            },
        }
    }

    /// All the objects among the arguments, by their handles.
    pub fn handles(&self) -> impl Iterator<Item = (usize, Kind, u32)> + '_ {
        let handles = (1..).zip(&self.values);
        handles.filter_map(|(index, value)| Kind::read(value).map(|(kind, id)| (index, kind, id)))
    }

    /// An end of a vehicle: 0 the front, 1 the rear.
    pub fn end(&self, index: usize) -> Result<End, Failure> {
        match self.maybe_number(index) {
            None => Err(self.expected(index, "number")),
            // luaL_checkinteger cuts the fraction off
            Some(end) if end.trunc() == 0.0 => Ok(End::Front),
            Some(end) if end.trunc() == 1.0 => Ok(End::Rear),
            Some(_) => Err(self.bad(index, "0 (front) or 1 (rear) expected")),
        }
    }

    /// As `lua_tonumber`: 0 for what isn't a number.
    pub fn number(&self, index: usize) -> f64 {
        self.maybe_number(index).unwrap_or(0.0)
    }

    /// A number, or the text of one.
    pub fn maybe_number(&self, index: usize) -> Option<f64> {
        self.number_of(&self.value(index))
    }

    /// The same of a value which is no argument by itself.
    pub fn number_of(&self, value: &Value) -> Option<f64> {
        match value {
            Value::Integer(value) => Some(*value as f64),
            Value::Number(value) => Some(*value),
            Value::String(text) => number::parse(&text.as_bytes()),
            _ => None,
        }
    }

    /// A time; it has to be finite.
    pub fn seconds(&self, index: usize) -> Result<f64, Failure> {
        let seconds = self.number(index);
        if seconds.is_finite() {
            Ok(seconds)
        } else {
            Err(self.bad(index, "finite number expected"))
        }
    }

    /// As `luaL_checkinteger`: a number with its fraction cut off. What is beyond an `i32` ends at its limits.
    pub fn whole(&self, index: usize) -> Result<i32, Failure> {
        match self.maybe_number(index) {
            // `as` keeps to the limits, and makes 0 of what is no number
            Some(value) => Ok(value as i32),
            None => Err(self.expected(index, "number")),
        }
    }

    /// The same, with a value for one which isn't given.
    pub fn whole_or(&self, index: usize, default: i32) -> Result<i32, Failure> {
        match self.value(index) {
            Value::Nil => Ok(default),
            _ => self.whole(index),
        }
    }
}

/// What a function of the host gives to the prelude: nil and the results, or what is wrong.
pub(crate) fn results(lua: &Lua, answer: Answer) -> mlua::Result<MultiValue> {
    match answer {
        Ok(results) => Ok(std::iter::once(Value::Nil).chain(results).collect()),
        // the function which can say it has done so
        Err(Failure::Missing(_)) => Ok([Value::Nil].into_iter().collect()),
        Err(Failure::Script(problem)) => Ok([problem.into_lua(lua)?].into_iter().collect()),
        Err(Failure::Lua(error)) => Err(error),
    }
}
