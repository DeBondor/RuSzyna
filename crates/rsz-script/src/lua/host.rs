// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/luasandbox.cpp, scripting/luaprogram.cpp
//! The functions of the prelude which don't need the simulation: the limits, the log, random numbers and `bit`. None of
//! them raises an error; what is wrong comes back as text, and the prelude raises it at the line of the script.

use std::sync::{Arc, Mutex, PoisonError};

use mlua::{FromLuaMulti, Function, IntoLuaMulti, Lua, MultiValue, Table, Value};
use rsz_core::Rng;

use super::guard::{Guard, collector_off};
use super::{Level, Log};
use crate::pattern;

/// Text of a script or of its files: UTF-8, or else Windows-1250, in which the older content is written.
pub fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1250
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
    }
}

/// What an error says, without the traces the Lua library adds.
pub fn error_text(error: &mlua::Error) -> String {
    match error {
        mlua::Error::CallbackError { cause, .. } | mlua::Error::WithContext { cause, .. } => {
            error_text(cause)
        }
        mlua::Error::RuntimeError(text) => text
            .split("\nstack traceback:")
            .next()
            .unwrap_or_default()
            .to_owned(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::MemoryError(_) => "not enough memory".to_owned(),
        other => other.to_string(),
    }
}

/// A function for the prelude, which turns its arguments and results into those of Rust with the collector off too.
fn make<A, R, F>(lua: &Lua, function: F) -> mlua::Result<Function>
where
    A: FromLuaMulti,
    R: IntoLuaMulti,
    F: Fn(&Lua, A) -> mlua::Result<R> + Send + 'static,
{
    lua.create_function(move |lua, arguments: MultiValue| {
        collector_off(lua, || {
            function(lua, A::from_lua_multi(arguments, lua)?)?.into_lua_multi(lua)
        })
    })
}

/// The table `host` of the prelude.
pub fn functions(lua: &Lua, guard: &Guard, log: &Arc<Mutex<Log>>, seed: u64) -> mlua::Result<Table> {
    let host = lua.create_table()?;
    let charging = guard.clone();
    let charge = move |_: &Lua, instructions: f64| {
        Ok(charging
            .charge(instructions as u64)
            .map(|reason| reason.to_string()))
    };
    host.raw_set("charge", make(lua, charge)?)?;
    let asked = guard.clone();
    let stopped = move |_: &Lua, ()| Ok(asked.stopped().map(|reason| reason.to_string()));
    host.raw_set("stopped", make(lua, stopped)?)?;
    host.raw_set(
        "message_of",
        make(lua, |_, problem: Value| Ok(message_of(&problem)))?,
    )?;
    host.raw_set(
        "rename",
        make(lua, |_, (problem, name): (mlua::LuaString, mlua::LuaString)| {
            let name = format!("to '{}'", decode(&name.as_bytes()));
            Ok(decode(&problem.as_bytes()).replacen("to 'call'", &name, 1))
        })?,
    )?;
    let log = log.clone();
    let write = move |_: &Lua, text: mlua::LuaString| {
        log.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .add(Level::Info, &decode(&text.as_bytes()));
        Ok(())
    };
    host.raw_set("log", make(lua, write)?)?;
    host.raw_set("bad_date", make(lua, |_, format: Value| Ok(bad_date(&format)))?)?;

    let guard = guard.clone();
    let refuse = move |_: &Lua, (name, subject, pattern, plain): (String, Value, Value, Value)| {
        Ok(refuse_pattern(&guard, &name, &subject, &pattern, &plain))
    };
    host.raw_set("pattern", make(lua, refuse)?)?;

    let rng = Arc::new(Mutex::new(Rng::named(seed, "lua math.random")));
    let drawn = rng.clone();
    let unit = move |_: &Lua, ()| Ok(drawn.lock().unwrap_or_else(PoisonError::into_inner).unit());
    host.raw_set("unit", make(lua, unit)?)?;
    let reseed = move |_: &Lua, seed: f64| {
        *rng.lock().unwrap_or_else(PoisonError::into_inner) = Rng::named(seed.to_bits(), "lua math.random");
        Ok(())
    };
    host.raw_set("reseed", make(lua, reseed)?)?;
    host.raw_set("bit", bit_library(lua)?)?;
    Ok(host)
}

fn message_of(problem: &Value) -> Option<String> {
    match problem {
        Value::Error(error) => Some(error_text(error)),
        _ => None,
    }
}

/// Why a pattern function isn't to be called: see [`crate::pattern`].
fn refuse_pattern(
    guard: &Guard,
    name: &str,
    subject: &Value,
    pattern: &Value,
    plain: &Value,
) -> Option<String> {
    // a number is a short text; anything else the library refuses
    let (Value::String(subject), Value::String(pattern)) = (subject, pattern) else {
        return None;
    };
    let (subject, pattern) = (subject.as_bytes(), pattern.as_bytes());
    // the clock as well: a few hundred of the worst patterns allowed fit between two calls of the hook
    if let Some(reason) = guard.charge(subject.len() as u64 / 16) {
        return Some(reason.to_string());
    }
    let plain = name == "find" && !matches!(plain, Value::Nil | Value::Boolean(false));
    (pattern::cost(&pattern, &subject, plain, name != "gmatch") > pattern::MAX_COST).then(|| {
        format!(
            "string.{name}: the pattern may take too long on a subject of {} bytes",
            subject.len()
        )
    })
}

/// The conversions of `strftime` in C89, which every C library knows: the Microsoft one ends the program on others.
const DATE_CONVERSIONS: &[u8] = b"aAbBcdHIjmMpSUwWxXyYZ%";

fn bad_date(format: &Value) -> Option<String> {
    let Value::String(format) = format else {
        return None;
    };
    let format = format.as_bytes();
    let mut characters = format.iter();
    while let Some(character) = characters.next() {
        if *character != b'%' {
            continue;
        }
        // a lone % at the end is text
        let conversion = characters.next()?;
        if !DATE_CONVERSIONS.contains(conversion) {
            return Some(format!(
                "os.date: unknown conversion '%{}'",
                conversion.escape_ascii()
            ));
        }
    }
    None
}

/// The 32 bits of a number, as LuaJIT takes them: rounded to a whole one, modulo 2^32.
fn to_bits(number: f64) -> u32 {
    // `as` makes 0 of what isn't finite
    number.round_ties_even().rem_euclid(4_294_967_296.0) as u32
}

type BitOperation = fn(u32, u32) -> u32;
type BitChange = fn(u32) -> u32;

/// The library `bit` of LuaJIT, which Lua 5.1 doesn't have.
fn bit_library(lua: &Lua) -> mlua::Result<Table> {
    let bit = lua.create_table()?;
    let folds: [(&str, BitOperation); 3] = [
        ("band", |a, b| a & b),
        ("bor", |a, b| a | b),
        ("bxor", |a, b| a ^ b),
    ];
    for (name, fold) in folds {
        let function = make(lua, move |lua, arguments: MultiValue| {
            let mut result = None;
            for index in 0..arguments.len().max(1) {
                match bits_of(lua, &arguments, index, name) {
                    Ok(bits) => result = Some(result.map_or(bits, |before| fold(before, bits))),
                    Err(problem) => return Ok((Some(problem), None)),
                }
            }
            Ok((None, result.map(|bits| f64::from(bits as i32))))
        })?;
        bit.raw_set(name, function)?;
    }
    let shifts: [(&str, BitOperation); 5] = [
        ("lshift", |a, n| a << (n & 31)),
        ("rshift", |a, n| a >> (n & 31)),
        ("arshift", |a, n| ((a as i32) >> (n & 31)) as u32),
        ("rol", |a, n| a.rotate_left(n & 31)),
        ("ror", |a, n| a.rotate_right(n & 31)),
    ];
    for (name, shift) in shifts {
        let function = make(lua, move |lua, arguments: MultiValue| {
            let both = bits_of(lua, &arguments, 0, name)
                .and_then(|bits| Ok(shift(bits, bits_of(lua, &arguments, 1, name)?)));
            Ok(match both {
                Ok(bits) => (None, Some(f64::from(bits as i32))),
                Err(problem) => (Some(problem), None),
            })
        })?;
        bit.raw_set(name, function)?;
    }
    let singles: [(&str, BitChange); 3] = [("tobit", |a| a), ("bnot", |a| !a), ("bswap", u32::swap_bytes)];
    for (name, single) in singles {
        let function = make(lua, move |lua, arguments: MultiValue| {
            Ok(match bits_of(lua, &arguments, 0, name) {
                Ok(bits) => (None, Some(f64::from(single(bits) as i32))),
                Err(problem) => (Some(problem), None),
            })
        })?;
        bit.raw_set(name, function)?;
    }
    let to_hex = make(lua, |lua, arguments: MultiValue| {
        let digits = match arguments.get(1) {
            None | Some(Value::Nil) => Ok(8),
            Some(_) => bits_of(lua, &arguments, 1, "tohex").map(|bits| bits as i32),
        };
        Ok(
            match bits_of(lua, &arguments, 0, "tohex").and_then(|bits| Ok((bits, digits?))) {
                Ok((bits, digits)) => {
                    let text = if digits < 0 {
                        format!("{bits:08X}")
                    } else {
                        format!("{bits:08x}")
                    };
                    let shown = digits.unsigned_abs().min(8) as usize;
                    (None, text.get(8 - shown..).map(str::to_owned))
                }
                Err(problem) => (Some(problem), None),
            },
        )
    })?;
    bit.raw_set("tohex", to_hex)?;
    Ok(bit)
}

fn bits_of(lua: &Lua, arguments: &MultiValue, index: usize, name: &str) -> Result<u32, String> {
    let value = arguments.get(index).cloned().unwrap_or(Value::Nil);
    let got = value.type_name();
    match lua.coerce_number(value) {
        Ok(Some(number)) => Ok(to_bits(number)),
        _ => Err(format!(
            "bad argument #{} to '{name}' (number expected, got {got})",
            index + 1
        )),
    }
}
