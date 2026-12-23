// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/wasmprogram.cpp
//! The screens in WebAssembly, run by an interpreter in Rust. A module reaches the functions of `eu07` and its own memory,
//! nothing else. Its instructions are paid for with fuel, and so is the work the host does for it.

use std::collections::HashMap;

use rsz_pyhost::{Value, Values};
use wasmi::errors::ErrorKind;
use wasmi::{
    Caller, Config, EnforcedLimits, Engine, Error, Extern, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, TrapCode, TypedFunc,
};

use super::files::ScriptPlace;
use super::{Drawn, MAX_SIDE, Output, Picture, PostStep, ScreenError, ScreenKind, ScreenLimits, in_order};
use crate::lua::host::decode;
use crate::lua::{LogLine, StopReason};

/// The most calls of functions inside of each other.
const MAX_DEPTH: usize = 1000;
/// Bytes of the values the functions work with, all together. The original has 64 KiB of narrower ones.
const MAX_STACK: usize = 1024 * 1024;
/// The most entries of the tables of a module, which hold its functions.
const MAX_TABLE: usize = 100_000;

/// What the functions of the host work with.
struct Host {
    place: ScriptPlace,
    kind: ScreenKind,
    limits: StoreLimits,
    output: Output,
    values: HashMap<String, Value>,
    now: f64,
    /// A picture is being drawn: commands are taken, and there are values.
    is_drawing: bool,
}

type Call<'a> = Caller<'a, Host>;

/// Takes the fuel for work done here.
fn pay(call: &mut Call, work: u64) -> Result<(), Error> {
    let left = call.get_fuel()?;
    call.set_fuel(left.saturating_sub(work))?;
    if left < work {
        Err(TrapCode::OutOfFuel.into())
    } else {
        Ok(())
    }
}

fn outside() -> Error {
    Error::from(TrapCode::MemoryOutOfBounds)
}

fn memory(call: &Call) -> Result<Memory, Error> {
    call.get_export("memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| Error::new("the module exports no memory"))
}

/// A stretch of the memory of the module.
fn range(start: u32, length: usize) -> std::ops::Range<usize> {
    let start = start as usize;
    // one which is too long is refused by whoever takes it out of the memory
    start..start.saturating_add(length)
}

fn read<'a>(call: &'a Call, start: u32, length: usize) -> Result<&'a [u8], Error> {
    memory(call)?
        .data(call)
        .get(range(start, length))
        .ok_or_else(outside)
}

fn write(call: &mut Call, start: u32, bytes: &[u8]) -> Result<(), Error> {
    let memory = memory(call)?;
    let place = memory
        .data_mut(call)
        .get_mut(range(start, bytes.len()))
        .ok_or_else(outside)?;
    place.copy_from_slice(bytes);
    Ok(())
}

fn text(call: &mut Call, start: u32, length: u32) -> Result<String, Error> {
    // what isn't there isn't paid for
    read(call, start, length as usize)?;
    pay(call, 50 + u64::from(length) / 16)?;
    Ok(decode(read(call, start, length as usize)?))
}

fn value(call: &mut Call, key: u32, length: u32) -> Result<Option<Value>, Error> {
    let key = text(call, key, length)?;
    Ok(call.data().values.get(&key).cloned())
}

/// Copies what fits into the buffer of the module and gives the whole length. A buffer at 0 takes nothing.
fn fill(call: &mut Call, buffer: u32, capacity: u32, bytes: &[u8]) -> Result<i32, Error> {
    pay(call, bytes.len() as u64 / 16)?;
    if buffer != 0 {
        // as the original, which looks at the whole buffer
        read(call, buffer, capacity as usize)?;
        let fits = bytes.len().min(capacity as usize);
        write(call, buffer, &bytes[..fits])?;
    }
    Ok(i32::try_from(bytes.len()).unwrap_or(i32::MAX))
}

fn number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Float(value)) => *value,
        Some(Value::Integer(value)) => *value as f64,
        Some(Value::Bool(value)) => f64::from(u8::from(*value)),
        _ => 0.0,
    }
}

fn sides<const N: usize>(sides: [i32; N]) -> Option<[usize; N]> {
    sides
        .iter()
        .all(|side| (1..=MAX_SIDE as i32).contains(side))
        .then(|| sides.map(|side| side as usize))
}

/// Does a step to an image in the memory of the module; the target may be over the source.
fn post(
    call: &mut Call,
    source: u32,
    size: [usize; 2],
    target: u32,
    step: PostStep,
    work: u64,
) -> Result<i32, Error> {
    let [width, height] = size;
    let (new_width, new_height) = step.size_after((width, height));
    // the target first: work which has nowhere to go isn't done
    read(call, target, new_width * new_height * 4)?;
    let pixels = read(call, source, width * height * 4)?.to_vec();
    pay(call, work)?;
    let Some(result) = step.apply(&pixels, width, height) else {
        return Ok(0);
    };
    write(call, target, &result)?;
    Ok(1)
}

fn linker(engine: &Engine) -> Result<Linker<Host>, Error> {
    let mut linker = Linker::new(engine);
    linker.func_wrap("eu07", "value_type", |mut call: Call, key: u32, length: u32| {
        Ok::<i32, Error>(match value(&mut call, key, length)? {
            None => 0,
            Some(Value::Float(_)) => 1,
            Some(Value::Integer(_)) => 2,
            Some(Value::Bool(_)) => 3,
            Some(Value::Text(_)) => 4,
            Some(Value::Points(_)) => 5,
        })
    })?;
    linker.func_wrap("eu07", "get_float", |mut call: Call, key: u32, length: u32| {
        Ok::<f64, Error>(number(value(&mut call, key, length)?.as_ref()))
    })?;
    linker.func_wrap("eu07", "get_int", |mut call: Call, key: u32, length: u32| {
        // `as` keeps to the limits, and makes 0 of what is no number
        Ok::<i32, Error>(number(value(&mut call, key, length)?.as_ref()) as i32)
    })?;
    linker.func_wrap("eu07", "get_bool", |mut call: Call, key: u32, length: u32| {
        Ok::<i32, Error>(i32::from(number(value(&mut call, key, length)?.as_ref()) != 0.0))
    })?;
    linker.func_wrap(
        "eu07",
        "get_string",
        |mut call: Call, key: u32, length: u32, buffer: u32, capacity: u32| match value(
            &mut call, key, length,
        )? {
            Some(Value::Text(text)) => fill(&mut call, buffer, capacity, text.as_bytes()),
            _ => Ok(-1),
        },
    )?;
    linker.func_wrap(
        "eu07",
        "get_vec2_count",
        |mut call: Call, key: u32, length: u32| {
            Ok::<i32, Error>(match value(&mut call, key, length)? {
                Some(Value::Points(points)) => i32::try_from(points.len()).unwrap_or(i32::MAX),
                _ => 0,
            })
        },
    )?;
    linker.func_wrap(
        "eu07",
        "get_vec2",
        |mut call: Call, key: u32, length: u32, index: i32, out: u32| {
            let Some(Value::Points(points)) = value(&mut call, key, length)? else {
                return Ok::<i32, Error>(0);
            };
            let Some([x, y]) = usize::try_from(index).ok().and_then(|index| points.get(index)) else {
                return Ok(0);
            };
            let mut bytes = [0; 8];
            bytes[..4].copy_from_slice(&x.to_le_bytes());
            bytes[4..].copy_from_slice(&y.to_le_bytes());
            write(&mut call, out, &bytes)?;
            Ok(1)
        },
    )?;
    linker.func_wrap(
        "eu07",
        "command",
        |mut call: Call, name: u32, length: u32, first: i32, second: i32| {
            let name = text(&mut call, name, length)?;
            let host = call.data_mut();
            if host.is_drawing {
                host.output.command(host.kind, &name, [first, second]);
            }
            Ok::<(), Error>(())
        },
    )?;
    linker.func_wrap("eu07", "log", |mut call: Call, line: u32, length: u32| {
        let line = text(&mut call, line, length)?;
        call.data_mut().output.log(&line);
        Ok::<(), Error>(())
    })?;
    linker.func_wrap("eu07", "time", |call: Call| call.data().now)?;
    linker.func_wrap(
        "eu07",
        "led_post",
        |mut call: Call, source: u32, width: i32, height: i32, target: u32, bloom: i32| {
            let Some(size) = sides([width, height]) else {
                return Ok(0);
            };
            let bloom = bloom != 0;
            let work = (size[0] * size[1]) as u64 * if bloom { 16 } else { 1 };
            post(&mut call, source, size, target, PostStep::Led { bloom }, work)
        },
    )?;
    linker.func_wrap(
        "eu07",
        "resize_lanczos",
        |mut call: Call,
         source: u32,
         width: i32,
         height: i32,
         target: u32,
         new_width: i32,
         new_height: i32| {
            let Some([width, height, new_width, new_height]) = sides([width, height, new_width, new_height])
            else {
                return Ok(0);
            };
            let work = width * height + new_width * height + new_width * new_height * 2;
            let step = PostStep::Resize {
                width: new_width,
                height: new_height,
            };
            post(&mut call, source, [width, height], target, step, work as u64)
        },
    )?;
    linker.func_wrap(
        "eu07",
        "file_read",
        |mut call: Call, path: u32, length: u32, buffer: u32, capacity: u32| {
            let path = text(&mut call, path, length)?;
            pay(&mut call, 1000)?;
            match call.data().place.read(path.as_bytes()) {
                Some(contents) => fill(&mut call, buffer, capacity, &contents),
                None => Ok(-1),
            }
        },
    )?;
    Ok(linker)
}

/// A screen in WebAssembly.
pub(super) struct WasmScreen {
    store: Store<Host>,
    memory: Memory,
    draw: TypedFunc<(), i32>,
    width: TypedFunc<(), i32>,
    height: TypedFunc<(), i32>,
    limits: ScreenLimits,
}

fn failure(part: &'static str, error: &Error) -> ScreenError {
    let is_out =
        error.as_trap_code() == Some(TrapCode::OutOfFuel) || matches!(error.kind(), ErrorKind::Fuel(_));
    if is_out {
        ScreenError::Stopped {
            part,
            reason: StopReason::Instructions,
        }
    } else {
        ScreenError::Failed {
            part,
            text: error.to_string(),
        }
    }
}

impl WasmScreen {
    pub fn load(
        place: ScriptPlace,
        kind: ScreenKind,
        limits: ScreenLimits,
        now: f64,
        lines: &mut Vec<LogLine>,
    ) -> Result<Self, ScreenError> {
        let bytes = place.read_script().ok_or(ScreenError::Unreadable)?;
        let mut config = Config::default();
        config
            .consume_fuel(true)
            .set_max_recursion_depth(MAX_DEPTH)
            .set_max_stack_height(MAX_STACK)
            .ignore_custom_sections(true)
            .enforced_limits(EnforcedLimits::strict());
        let engine = Engine::new(&config);
        let module = Module::new(&engine, &bytes)
            .map_err(|error| ScreenError::Broken(format!("not a module which can be run: {error}")))?;
        drop(bytes);
        let host = Host {
            place,
            kind,
            limits: StoreLimitsBuilder::new()
                .memory_size(limits.memory)
                .table_elements(MAX_TABLE)
                .instances(1)
                .memories(1)
                .tables(10)
                .build(),
            output: Output::default(),
            values: HashMap::new(),
            now,
            is_drawing: false,
        };
        let mut store = Store::new(&engine, host);
        store.limiter(|host| &mut host.limits);
        let result = Self::start(store, &engine, &module, limits, lines);
        result.map(|mut screen| {
            lines.append(&mut screen.store.data_mut().output.lines);
            screen
        })
    }

    fn start(
        mut store: Store<Host>,
        engine: &Engine,
        module: &Module,
        limits: ScreenLimits,
        lines: &mut Vec<LogLine>,
    ) -> Result<Self, ScreenError> {
        let broken = |error: Error| ScreenError::Broken(format!("it can't be joined with the game: {error}"));
        let linker = linker(engine).map_err(broken)?;
        store.set_fuel(limits.call.instructions).map_err(broken)?;
        // a module may have code of its own which runs here
        let instance = linker
            .instantiate_and_start(&mut store, module)
            .map_err(|error| match failure("the start of the module", &error) {
                stopped @ ScreenError::Stopped { .. } => stopped,
                _ => broken(error),
            })?;
        let function = |name: &str| instance.get_typed_func::<(), i32>(&store, name).ok();
        let parts = (
            function("screen_render"),
            function("screen_width"),
            function("screen_height"),
            instance.get_memory(&store, "memory"),
        );
        let (Some(draw), Some(width), Some(height), Some(memory)) = parts else {
            return Err(ScreenError::Broken(
                "the module has to export screen_render, screen_width and screen_height, which take nothing and give an \
                 i32, and memory"
                    .to_owned(),
            ));
        };
        let init = instance.get_func(&store, "screen_init");
        let init = init.map(|init| init.typed::<(), i32>(&store)).transpose();
        let init = init
            .map_err(|_| ScreenError::Broken("screen_init has to take nothing and give an i32".to_owned()))?;
        let mut screen = Self {
            store,
            memory,
            draw,
            width,
            height,
            limits,
        };
        if let Some(init) = init {
            let result = screen.call("screen_init", init);
            lines.append(&mut screen.store.data_mut().output.lines);
            let result = result?;
            if result != 0 {
                return Err(ScreenError::Broken(format!("screen_init gave {result}")));
            }
        }
        Ok(screen)
    }

    /// Calls a function of the module, with the whole of its fuel.
    fn call(&mut self, part: &'static str, function: TypedFunc<(), i32>) -> Result<i32, ScreenError> {
        self.store
            .set_fuel(self.limits.call.instructions)
            .and_then(|()| function.call(&mut self.store, ()))
            .map_err(|error| failure(part, &error))
    }

    pub fn render(
        &mut self,
        values: &Values,
        now: f64,
        lines: &mut Vec<LogLine>,
    ) -> Result<Drawn, ScreenError> {
        let told = in_order(values).into_iter();
        let told = told
            .map(|(name, value)| (name.to_owned(), value.clone()))
            .collect();
        let host = self.store.data_mut();
        (host.values, host.now, host.is_drawing) = (told, now, true);
        host.output.start_call();
        let result = self.call("screen_render", self.draw);
        let host = self.store.data_mut();
        (host.values, host.is_drawing) = (HashMap::new(), false);
        let commands = std::mem::take(&mut host.output.commands);
        let picture = result.and_then(|address| match address {
            0 => Ok(None),
            address => self.picture(address as u32).map(Some),
        });
        lines.append(&mut self.store.data_mut().output.lines);
        Ok(Drawn {
            picture: picture?,
            commands,
        })
    }

    /// The picture at an address of the memory of the module.
    fn picture(&mut self, address: u32) -> Result<Picture, ScreenError> {
        let width = self.call("screen_width", self.width)?;
        let height = self.call("screen_height", self.height)?;
        let Some([width, height]) = sides([width, height]) else {
            return Err(ScreenError::Broken(format!(
                "a picture of {width} x {height}: each side has to be between 1 and {MAX_SIDE}"
            )));
        };
        let bytes = self
            .memory
            .data(&self.store)
            .get(range(address, width * height * 4));
        let pixels = bytes.ok_or_else(|| {
            ScreenError::Broken("the picture lies outside of the memory of the module".to_owned())
        })?;
        Ok(Picture {
            width,
            height,
            pixels: pixels.to_vec(),
            steps: Vec::new(),
        })
    }
}
