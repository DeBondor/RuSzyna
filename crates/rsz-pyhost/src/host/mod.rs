// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/PyInt.cpp
//! The process of the screens: a program of its own, which has no rights and runs the scripts.
//!
//! It makes sure that it is confined, loads the interpreter, and then draws what the game orders until the game
//! closes the pipe. What it knows of the world comes through that pipe, and the pictures go into the memory shared
//! with the game.

mod python;

use std::cell::RefCell;
use std::ffi::OsString;
use std::fs::File;
use std::path::PathBuf;

use self::python::{Arguments, Native, Object, Python};
use crate::led;
use crate::protocol::{Kind, LONGEST_ORDER, LONGEST_REPORT, Order, Refusal, Report, receive, send};
use crate::sys::{self, SharedMemory};
use crate::values::Values;

const BASE: &str = include_str!("../../python/base.py");
const HOST: &str = include_str!("../../python/host.py");

/// The other end: the game.
struct Game {
    channel: RefCell<(File, File)>,
    pictures: SharedMemory,
}

/// The numbers of the errors of `OSError`, the same on all systems.
const MISSING: i64 = 2;
const FORBIDDEN: i64 = 13;
const TOO_LARGE: i64 = 27;
const BROKEN: i64 = 32;

type Answer = Result<Object, (i64, String)>;

impl Game {
    fn report(&self, report: &Report) -> Result<(), String> {
        let mut channel = self.channel.borrow_mut();
        send(&mut channel.1, report, LONGEST_REPORT).map_err(|error| error.to_string())
    }

    fn order(&self) -> Result<Order, String> {
        receive(&mut self.channel.borrow_mut().0, LONGEST_ORDER).map_err(|error| error.to_string())
    }

    fn ask(&self, question: &Report) -> Result<Order, (i64, String)> {
        self.report(question)
            .and_then(|()| self.order())
            .map_err(|error| (BROKEN, error))
    }
}

fn refused(refusal: Refusal, path: &str) -> (i64, String) {
    match refusal {
        Refusal::Missing => (MISSING, format!("there is no such file: '{path}'")),
        Refusal::Forbidden => (FORBIDDEN, format!("a screen must not open '{path}'")),
        Refusal::TooLarge => (TOO_LARGE, format!("the file is too large: '{path}'")),
        Refusal::Unreadable => (FORBIDDEN, format!("the file can't be read: '{path}'")),
    }
}

fn astray<T>() -> Result<T, (i64, String)> {
    Err((BROKEN, "the game answered something else".to_owned()))
}

fn wrong<T>() -> Result<T, (i64, String)> {
    Err((22, "wrong arguments".to_owned()))
}

fn give(object: Result<Object, String>) -> Answer {
    object.map_err(|error| (12, error))
}

fn read(game: &Game, python: &Python, arguments: &Arguments) -> Answer {
    let Some(path) = arguments.text(0) else {
        return wrong();
    };
    match game.ask(&Report::Read(path.clone()))? {
        Order::Content(Ok(content)) => give(python.bytes(&content)),
        Order::Content(Err(refusal)) => Err(refused(refusal, &path)),
        _ => astray(),
    }
}

/// A font of the system, by the name of its file.
fn font(game: &Game, python: &Python, arguments: &Arguments) -> Answer {
    let Some(name) = arguments.text(0) else {
        return wrong();
    };
    match game.ask(&Report::Font(name.clone()))? {
        Order::Content(Ok(content)) => give(python.bytes(&content)),
        Order::Content(Err(refusal)) => Err(refused(refusal, &name)),
        _ => astray(),
    }
}

fn random(game: &Game, python: &Python, arguments: &Arguments) -> Answer {
    let Some(count) = arguments.number(0).and_then(|count| u32::try_from(count).ok()) else {
        return wrong();
    };
    match game.ask(&Report::Random(count))? {
        Order::Content(Ok(content)) if content.len() == count as usize => give(python.bytes(&content)),
        Order::Content(_) => Err((FORBIDDEN, "the system gives no random numbers".to_owned())),
        _ => astray(),
    }
}

fn look(game: &Game, python: &Python, arguments: &Arguments) -> Answer {
    let Some(path) = arguments.text(0) else {
        return wrong();
    };
    let (kind, size) = match game.ask(&Report::Look(path))? {
        Order::Kind(None) => (0, 0),
        Order::Kind(Some(Kind::File(size))) => (1, i64::try_from(size).unwrap_or(i64::MAX)),
        Order::Kind(Some(Kind::Folder)) => (2, 0),
        _ => return astray(),
    };
    give(python.tuple(&[python.integer(kind), python.integer(size)]))
}

fn names(game: &Game, python: &Python, arguments: &Arguments) -> Answer {
    let Some(path) = arguments.text(0) else {
        return wrong();
    };
    match game.ask(&Report::List(path.clone()))? {
        Order::Names(Ok(names)) => {
            give(python.list(&names.iter().map(|name| python.text(name)).collect::<Vec<_>>()))
        }
        Order::Names(Err(refusal)) => Err(refused(refusal, &path)),
        _ => astray(),
    }
}

fn keep(game: &Game, python: &Python, arguments: &Arguments) -> Answer {
    let (Some(path), Some(content)) = (arguments.text(0), arguments.bytes(1)) else {
        return wrong();
    };
    let report = Report::Keep {
        path: path.clone(),
        content: content.to_vec(),
    };
    game.report(&report)
        .map_err(|_| refused(Refusal::TooLarge, &path))?;
    give(python.nothing())
}

fn log(game: &Game, python: &Python, arguments: &Arguments) -> Answer {
    let (Some(fault), Some(mut text)) = (arguments.number(0), arguments.text(1)) else {
        return wrong();
    };
    text.truncate(text.floor_char_boundary(4000));
    game.report(&Report::Log {
        fault: fault != 0,
        text,
    })
    .map_err(|error| (BROKEN, error))?;
    give(python.nothing())
}

fn led_post(_: &Game, python: &Python, arguments: &Arguments) -> Answer {
    let (Some(pixels), Some(width), Some(height), Some(bloom)) = (
        arguments.bytes(0),
        arguments.number(1),
        arguments.number(2),
        arguments.number(3),
    ) else {
        return wrong();
    };
    let (Ok(width), Ok(height)) = (usize::try_from(width), usize::try_from(height)) else {
        return wrong();
    };
    match led::post(pixels, width, height, bloom != 0) {
        Some(picture) => give(python.bytes(&picture)),
        None => wrong(),
    }
}

/// Where the interpreter lies, as the game says on the command line.
struct Place {
    library: PathBuf,
    home: PathBuf,
    canary: PathBuf,
    modules: Vec<PathBuf>,
}

/// The interpreter with our side of it, ready to draw.
struct Host {
    game: &'static Game,
    python: &'static Python,
    draw: Object,
    forget: Object,
}

impl Host {
    fn start(game: &'static Game, place: &Place) -> Result<(Self, Report), String> {
        let modules: Vec<_> = place
            .modules
            .iter()
            .map(|folder| folder.to_string_lossy().into_owned())
            .collect();
        let python = Python::start(&place.library, &place.home, &modules)
            .map_err(|error| format!("the interpreter doesn't start: {error}"))?;
        // it lives as long as the process
        let python: &'static Python = Box::leak(Box::new(python));
        let functions: [(&'static str, &'static std::ffi::CStr, Native<Game>); 8] = [
            ("read", c"read", read),
            ("font", c"font", font),
            ("random", c"random", random),
            ("look", c"look", look),
            ("names", c"names", names),
            ("keep", c"keep", keep),
            ("log", c"log", log),
            ("led_post", c"led_post", led_post),
        ];
        let mut given = Vec::new();
        for (name, c_name, function) in functions {
            given.push((name, python.function(c_name, game, function)?));
        }
        let globals = python.run(HOST, "<host>", &given)?;
        let start = python.find(globals, "start")?;
        let versions = python.call(start, &[python.text(BASE)])?;
        let items = python.items(versions);
        let (Some(version), Some(pillow)) = (items.text(0), items.text(1)) else {
            return Err(items.text(0).unwrap_or_else(|| "it doesn't start".to_owned()));
        };
        let host = Self {
            game,
            python,
            draw: python.find(globals, "draw")?,
            forget: python.find(globals, "forget")?,
        };
        Ok((
            host,
            Report::Ready {
                python: version,
                pillow,
            },
        ))
    }

    fn draw(&self, renderer: u32, script: &str, values: &Values) -> Result<Report, String> {
        let python = self.python;
        let result = python.call(
            self.draw,
            &[
                python.integer(renderer.into()),
                python.text(script),
                python.dictionary(values),
            ],
        )?;
        let report = self.deliver(result);
        python.release(result);
        report
    }

    /// Takes what a renderer gave to the game.
    fn deliver(&self, result: Object) -> Result<Report, String> {
        let items = self.python.items(result);
        if items.len() < 6 {
            let reason = items.text(1).unwrap_or_default();
            return Ok(Report::Failed {
                loading: items.number(0) != Some(0),
                reason,
            });
        }
        let failed = |reason: String| {
            Ok(Report::Failed {
                loading: false,
                reason,
            })
        };
        let side = |index| items.number(index).and_then(|side| u32::try_from(side).ok());
        let (Some(width), Some(height), Some(pixels)) = (side(0), side(1), items.bytes(2)) else {
            return failed("it gave no picture".to_owned());
        };
        let row = width as usize * 4;
        let size = row.checked_mul(height as usize);
        if size.is_none_or(|size| size == 0 || size > pixels.len()) {
            return failed(format!(
                "it gave {} bytes for {width} x {height} pixels",
                pixels.len()
            ));
        }
        let Order::Place(place) = self
            .game
            .ask(&Report::Place { width, height })
            .map_err(|(_, error)| error)?
        else {
            return Err("the game answered something else".to_owned());
        };
        let Some(place) = place.and_then(|place| usize::try_from(place).ok()) else {
            return failed(format!("there is no room for a picture of {width} x {height}"));
        };
        let opaque = items.number(3) == Some(1);
        let upside_down = items.number(4) == Some(1);
        let mut buffer = Vec::new();
        for (index, line) in pixels.chunks_exact(row).take(height as usize).enumerate() {
            let line = if opaque {
                // Pillow leaves the fourth byte of a picture without transparency at whatever it was
                buffer.clear();
                buffer.extend_from_slice(line);
                buffer
                    .iter_mut()
                    .skip(3)
                    .step_by(4)
                    .for_each(|alpha| *alpha = 255);
                &buffer
            } else {
                line
            };
            let to = if upside_down {
                height as usize - 1 - index
            } else {
                index
            };
            if !self.game.pictures.write(place + to * row, line) {
                return Err("the game gave a place outside of the memory".to_owned());
            }
        }
        Ok(Report::Drawn {
            width,
            height,
            commands: items.texts(5),
        })
    }

    fn serve(&self) -> Result<(), String> {
        loop {
            // the game has gone, or wants us gone
            let Ok(order) = self.game.order() else {
                return Ok(());
            };
            match order {
                Order::Draw {
                    renderer,
                    script,
                    values,
                } => {
                    let report = self.draw(renderer, &script, &values)?;
                    if self.game.report(&report).is_err() {
                        let reason = "its commands are too long".to_owned();
                        self.game.report(&Report::Failed {
                            loading: false,
                            reason,
                        })?;
                    }
                }
                Order::Forget(renderers) => {
                    for renderer in renderers {
                        let done = self
                            .python
                            .call(self.forget, &[self.python.integer(renderer.into())])?;
                        self.python.release(done);
                    }
                }
                _ => return Err("an answer to nothing".to_owned()),
            }
        }
    }
}

fn place(arguments: &mut dyn Iterator<Item = OsString>) -> Option<Place> {
    let mut next = || arguments.next().map(PathBuf::from);
    let (library, home, canary) = (next()?, next()?, next()?);
    Some(Place {
        library,
        home,
        canary,
        modules: arguments.map(PathBuf::from).collect(),
    })
}

/// The whole life of the process. Gives its exit code.
pub fn run() -> i32 {
    let mut arguments = std::env::args_os().skip(1);
    let mut numbers = arguments
        .by_ref()
        .map(|argument| argument.to_string_lossy().into_owned());
    let Ok(inherited) = sys::inherit(&mut numbers) else {
        eprintln!("rsz-pyhost draws the Python screens for RuSzyna, which starts it by itself.");
        return 2;
    };
    // it lives as long as the process
    let game: &'static Game = Box::leak(Box::new(Game {
        channel: RefCell::new((inherited.input, inherited.output)),
        pictures: inherited.pictures,
    }));
    let mut confined = false;
    let host = place(&mut arguments)
        .ok_or_else(|| "it wasn't told where the interpreter is".to_owned())
        .and_then(|place| {
            sys::seal(&place.home).map_err(|error| error.to_string())?;
            confined = true;
            let host = Host::start(game, &place)?;
            confined = false;
            sys::seal_for_good(&place.canary).map_err(|error| error.to_string())?;
            Ok(host)
        });
    match host {
        Ok((host, ready)) => match game.report(&ready).and_then(|()| host.serve()) {
            Ok(()) => 0,
            Err(_) => 3,
        },
        Err(reason) => {
            let _ = game.report(&Report::Unable { confined, reason });
            4
        }
    }
}
