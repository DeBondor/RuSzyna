// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/ladderlogic.cpp, scripting/ladderlogic.h
//! The programmable controller of a vehicle: ladder logic in the instruction list form (`ld`, `and`, `or`, `out`, `set`,
//! `rst`...), run once in every step of the vehicle, with variables, timers and counters told apart by their names.
//!
//! ```
//! let mut controller = rsz_script::ladder::Controller::default();
//! controller.load("ld start\nor run\nani stop\nout run\n").unwrap();
//! let (start, run) = (controller.element("start"), controller.element("run"));
//! controller.set_input(start, 1);
//! controller.update(0.01);
//! controller.set_input(start, 0);
//! controller.update(0.01);
//! assert_eq!(controller.output(run), 1);
//! ```
//!
//! [`vehicle`] joins the elements with the values and the switches of a vehicle.

pub mod vehicle;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// The timers go on in steps of this many seconds.
pub const TIMER_STEP: f64 = 0.1;
/// The longest program, in bytes.
pub const MAX_PROGRAM: usize = 1024 * 1024;
/// The most elements of a program; the original's handles to them are 16-bit numbers.
pub const MAX_ELEMENTS: usize = i16::MAX as usize;

/// An element of a [`Controller`], good for that controller only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ElementId(u16);

/// What an element is; in a program, told by the letters of its name before the first digit or hyphen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ElementKind {
    /// Gives what was put in it.
    #[default]
    Variable,
    /// `t`, `ton`, `timer.*`: gives its input once that was on for the set time.
    Timer,
    /// `c`, `counter.*`: on once its input went on the set number of times.
    Counter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Data {
    Variable,
    Timer { preset: i16, elapsed: i16 },
    Counter { limit: i16, count: i16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Element {
    value: i32,
    data: Data,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Load(ElementId),
    LoadInverted(ElementId),
    And(ElementId),
    AndInverted(ElementId),
    AndBlock,
    Or(ElementId),
    OrInverted(ElementId),
    OrBlock,
    Out(ElementId, i16),
    Set(ElementId),
    Reset(ElementId),
}

/// Something wrong with a program which doesn't stop it: a line is passed over.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {problem}")]
pub struct Fault {
    /// Counted from 1.
    pub line: usize,
    pub problem: Problem,
}

/// What is wrong with a line of a program.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("unknown command \"{0}\"")]
    UnknownCommand(String),
    #[error("\"{0}\" with nothing loaded before it")]
    NothingLoaded(&'static str),
    #[error("\"{0}\" with a single block, two are needed")]
    OneBlock(&'static str),
}

/// Why a program wasn't loaded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    #[error("no line to read")]
    Empty,
    #[error("longer than {MAX_PROGRAM} bytes")]
    TooLong,
    #[error("line {0}: more than {MAX_ELEMENTS} elements")]
    TooManyElements(usize),
    #[error("line {line}: \"{command}\" expects the name of an element")]
    NoElement { line: usize, command: String },
    #[error("line {line}: \"{word}\": expected letters, then a whole number from -32768 to 32767 or nothing")]
    BadNumber { line: usize, word: String },
}

/// The states of the elements of a controller, by their names: all that changes as it runs. The program isn't in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ControllerState {
    elements: Vec<(String, Element)>,
    pending: f64,
}

/// A saved state which no controller can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a state of a ladder controller")]
pub struct BadState;

/// The controller: its elements, their states, and the program.
#[derive(Clone, Debug, Default)]
pub struct Controller {
    elements: Vec<Element>,
    names: HashMap<String, ElementId>,
    timers: Vec<ElementId>,
    /// The operations and the lines they are on.
    program: Vec<(Operation, usize)>,
    /// Those of the operations a fault was reported of already.
    reported: Vec<bool>,
    faults: Vec<Fault>,
    accumulator: Vec<i32>,
    /// The rung was given out: the next `ld` or `ldi` starts a new one.
    published: bool,
    /// Time not yet given to the timers, seconds.
    pending: f64,
}

fn inverse(value: i32) -> i32 {
    i32::from(value == 0)
}

/// The letters before the first digit or hyphen, and the number there (0 when there is none); `None` when what is there
/// isn't a number.
fn split_name_and_number(word: &str) -> Option<(&str, i32)> {
    let numeric = |c: char| c == '-' || c.is_ascii_digit();
    let Some(start) = word.find(numeric) else {
        return Some((word, 0));
    };
    let (name, number) = word.split_at(start);
    // as std::stoi: a sign, digits, and whatever comes after them
    let digits = number.strip_prefix('-').unwrap_or(number);
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    let end = end + (number.len() - digits.len());
    Some((name, number.get(..end)?.parse().ok()?))
}

fn kind_of(letters: &str) -> ElementKind {
    match letters {
        "t" | "ton" => ElementKind::Timer,
        "c" => ElementKind::Counter,
        _ if letters.starts_with("timer.") => ElementKind::Timer,
        _ if letters.starts_with("counter.") => ElementKind::Counter,
        _ => ElementKind::Variable,
    }
}

/// The lines of a program and their numbers, in lower case and without comments (`//` to the end of the line, `/*` to
/// `*/`). As in the parser of the game a comment ends the line it is in, also when more text follows it there.
fn lines(text: &str) -> Vec<(usize, String)> {
    let mut lines = Vec::new();
    let mut number = 1;
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    while !rest.is_empty() {
        let bytes = rest.as_bytes();
        let comment = |at: usize| matches!(bytes.get(at..at + 2), Some(b"//" | b"/*"));
        let end = (0..bytes.len())
            .find(|&at| matches!(bytes[at], b'\n' | b'\r') || comment(at))
            .unwrap_or(bytes.len());
        let (line, after) = rest.split_at(end);
        lines.push((number, line.to_ascii_lowercase()));
        let skipped = if after.starts_with("//") {
            after.find('\n').unwrap_or(after.len())
        } else if after.starts_with("/*") {
            after.find("*/").map_or(after.len(), |end| end + 2)
        } else {
            after.len().min(1)
        };
        let (gone, after) = after.split_at(skipped);
        number += gone.matches('\n').count();
        rest = after;
    }
    lines.retain(|(_, line)| !line.trim_matches([' ', '\t', ';']).is_empty());
    lines
}

impl Controller {
    /// Replaces the program. The elements of the one before stay, with their states. Gives the lines which are passed over;
    /// after an error the controller has no program.
    ///
    /// An operation a line: the command, the element, and for `out` of a timer or a counter its time in milliseconds or its
    /// limit, with letters before it or without (`out t1 k300`).
    pub fn load(&mut self, text: &str) -> Result<Vec<Fault>, LoadError> {
        self.program.clear();
        self.reported.clear();
        self.faults.clear();
        self.pending = 0.0;
        let mut faults = Vec::new();
        match self.read(text, &mut faults) {
            Ok(()) => {
                self.reported.resize(self.program.len(), false);
                Ok(faults)
            }
            Err(error) => {
                self.program.clear();
                Err(error)
            }
        }
    }

    fn read(&mut self, text: &str, faults: &mut Vec<Fault>) -> Result<(), LoadError> {
        if text.len() > MAX_PROGRAM {
            return Err(LoadError::TooLong);
        }
        let lines = lines(text);
        if lines.is_empty() {
            return Err(LoadError::Empty);
        }
        for (line, content) in lines {
            let mut words = content.split(['\t', ' ', ';']).filter(|word| !word.is_empty());
            let command = words.next().unwrap_or_default();
            // it doesn't end the program
            if command == "end" {
                continue;
            }
            if command == "anb" || command == "orb" {
                let block = if command == "anb" {
                    Operation::AndBlock
                } else {
                    Operation::OrBlock
                };
                self.program.push((block, line));
                continue;
            }
            if !["ld", "ldi", "and", "ani", "or", "ori", "out", "set", "rst"].contains(&command) {
                faults.push(Fault {
                    line,
                    problem: Problem::UnknownCommand(command.into()),
                });
                continue;
            }
            let bad_number = |word: &str| LoadError::BadNumber {
                line,
                word: word.into(),
            };
            let name = words.next().ok_or_else(|| LoadError::NoElement {
                line,
                command: command.into(),
            })?;
            let (letters, _) = split_name_and_number(name).ok_or_else(|| bad_number(name))?;
            let parameter = match words.next() {
                Some(word) => split_name_and_number(word)
                    .and_then(|(_, number)| i16::try_from(number).ok())
                    .ok_or_else(|| bad_number(word))?,
                None => 0,
            };
            let element = self
                .find_or_insert(name, kind_of(letters))
                .ok_or(LoadError::TooManyElements(line))?;
            let operation = match command {
                "ld" => Operation::Load(element),
                "ldi" => Operation::LoadInverted(element),
                "and" => Operation::And(element),
                "ani" => Operation::AndInverted(element),
                "or" => Operation::Or(element),
                "ori" => Operation::OrInverted(element),
                "out" => Operation::Out(element, parameter),
                "set" => Operation::Set(element),
                _ => Operation::Reset(element),
            };
            self.program.push((operation, line));
        }
        Ok(())
    }

    /// The states of all elements, for a saved game or another machine.
    pub fn state(&self) -> ControllerState {
        let mut names: Vec<_> = self.names.iter().collect();
        names.sort_unstable_by_key(|(_, id)| id.0);
        ControllerState {
            elements: names
                .into_iter()
                .map(|(name, id)| (name.clone(), self.elements[usize::from(id.0)]))
                .collect(),
            pending: self.pending,
        }
    }

    /// Goes on from a state, after the program it is of was loaded. An element the program has, but as another kind, keeps the
    /// state it has here: it's of another version of the program.
    pub fn set_state(&mut self, state: &ControllerState) -> Result<(), BadState> {
        if !(0.0..=TIMER_STEP).contains(&state.pending) {
            return Err(BadState);
        }
        for (name, element) in &state.elements {
            let kind = match element.data {
                Data::Variable => ElementKind::Variable,
                Data::Timer { .. } => ElementKind::Timer,
                Data::Counter { .. } => ElementKind::Counter,
            };
            let id = self.find_or_insert(name, kind).ok_or(BadState)?;
            let there = &mut self.elements[usize::from(id.0)];
            if std::mem::discriminant(&there.data) == std::mem::discriminant(&element.data) {
                *there = *element;
            }
        }
        self.pending = state.pending;
        Ok(())
    }

    /// The names of the elements, in the order they were made.
    pub fn names(&self) -> Vec<&str> {
        let mut names: Vec<_> = self.names.iter().collect();
        names.sort_unstable_by_key(|(_, id)| id.0);
        names.into_iter().map(|(name, _)| name.as_str()).collect()
    }

    fn find_or_insert(&mut self, name: &str, kind: ElementKind) -> Option<ElementId> {
        if let Some(&there) = self.names.get(name) {
            return Some(there);
        }
        if self.elements.len() >= MAX_ELEMENTS {
            return None;
        }
        let id = ElementId(u16::try_from(self.elements.len()).ok()?);
        let data = match kind {
            ElementKind::Variable => Data::Variable,
            ElementKind::Timer => Data::Timer {
                preset: 0,
                elapsed: 0,
            },
            ElementKind::Counter => Data::Counter { limit: 0, count: 0 },
        };
        self.elements.push(Element { value: 0, data });
        self.names.insert(name.to_owned(), id);
        if kind == ElementKind::Timer {
            self.timers.push(id);
        }
        Some(id)
    }

    /// The element of the name, made as a variable when there is none. Programs name their elements in lower case.
    ///
    /// # Panics
    /// When the controller has [`MAX_ELEMENTS`] already.
    pub fn element(&mut self, name: &str) -> ElementId {
        self.element_of_kind(name, ElementKind::Variable)
    }

    /// The element of the name, made of that kind when there is none; one which is there stays what it is.
    ///
    /// # Panics
    /// When the controller has [`MAX_ELEMENTS`] already.
    pub fn element_of_kind(&mut self, name: &str, kind: ElementKind) -> ElementId {
        self.find_or_insert(name, kind)
            .expect("too many elements of a controller")
    }

    /// The element of the name, if there is one.
    pub fn find(&self, name: &str) -> Option<ElementId> {
        self.names.get(name).copied()
    }

    /// Puts a value in the element: 0 is off, anything else on.
    ///
    /// # Panics
    /// When the element is of another controller which has more of them.
    pub fn set_input(&mut self, element: ElementId, value: i32) {
        self.elements[usize::from(element.0)].value = value;
    }

    /// What the element gives to the operations.
    ///
    /// # Panics
    /// When the element is of another controller which has more of them.
    pub fn output(&self, element: ElementId) -> i32 {
        let Element { value, data } = self.elements[usize::from(element.0)];
        match data {
            Data::Variable => value,
            Data::Timer { preset, elapsed } => {
                if elapsed >= preset {
                    value
                } else {
                    0
                }
            }
            Data::Counter { limit, count } => i32::from(count >= limit),
        }
    }

    /// Lets the timers go on by `dt` seconds, then runs one cycle of the program.
    pub fn update(&mut self, dt: f64) {
        if !self.timers.is_empty() && dt.is_finite() {
            self.pending += dt;
            let steps = (self.pending / TIMER_STEP).floor();
            if steps > 0.0 {
                self.advance_timers((steps * 1000.0 * TIMER_STEP) as i32);
                self.pending -= TIMER_STEP * steps;
            }
        }
        self.run();
    }

    /// The operations found with nothing to work on since the last call; each is told once for a program, and passed over
    /// whenever it happens.
    pub fn take_faults(&mut self) -> Vec<Fault> {
        std::mem::take(&mut self.faults)
    }

    fn advance_timers(&mut self, milliseconds: i32) {
        for timer in &self.timers {
            let element = &mut self.elements[usize::from(timer.0)];
            if let Data::Timer { preset, elapsed } = &mut element.data {
                *elapsed = if element.value > 0 {
                    // the original adds in 16 bits, and a time set close to 32767 could wrap around and never pass
                    let sum = i32::from(*elapsed).saturating_add(milliseconds);
                    i32::from(*preset).min(sum) as i16
                } else {
                    0
                };
            }
        }
    }

    fn run(&mut self) {
        self.accumulator.clear();
        self.published = false;
        for index in 0..self.program.len() {
            let (operation, line) = self.program[index];
            if let Err(problem) = self.execute(operation)
                && !std::mem::replace(&mut self.reported[index], true)
            {
                self.faults.push(Fault { line, problem });
            }
        }
    }

    fn execute(&mut self, operation: Operation) -> Result<(), Problem> {
        match operation {
            Operation::Load(element) => self.start_block(self.output(element)),
            Operation::LoadInverted(element) => self.start_block(inverse(self.output(element))),
            Operation::And(element) => *self.top("and")? &= self.output(element),
            Operation::AndInverted(element) => *self.top("ani")? &= inverse(self.output(element)),
            Operation::Or(element) => *self.top("or")? |= self.output(element),
            Operation::OrInverted(element) => *self.top("ori")? |= inverse(self.output(element)),
            Operation::AndBlock => {
                let block = self.take_block("anb")?;
                *self.top("anb")? &= block;
            }
            Operation::OrBlock => {
                let block = self.take_block("orb")?;
                *self.top("orb")? |= block;
            }
            Operation::Out(element, parameter) => self.out(element, parameter)?,
            Operation::Set(element) => {
                let value = *self.top("set")?;
                if value != 0 {
                    let target = &mut self.elements[usize::from(element.0)];
                    target.value = value;
                    if let Data::Counter { limit, count } = &mut target.data {
                        *limit = *count;
                    }
                    self.published = true;
                }
            }
            Operation::Reset(element) => {
                if *self.top("rst")? != 0 {
                    let target = &mut self.elements[usize::from(element.0)];
                    target.value = 0;
                    if let Data::Counter { count, .. } = &mut target.data {
                        *count = 0;
                    }
                    self.published = true;
                }
            }
        }
        Ok(())
    }

    /// `ld`, `ldi`: a new block on top of the others, in a new rung when the one before was given out.
    fn start_block(&mut self, value: i32) {
        if std::mem::take(&mut self.published) {
            self.accumulator.pop();
        }
        self.accumulator.push(value);
    }

    fn out(&mut self, element: ElementId, parameter: i16) -> Result<(), Problem> {
        let value = *self.top("out")?;
        let target = &mut self.elements[usize::from(element.0)];
        let before = std::mem::replace(&mut target.value, value);
        match &mut target.data {
            Data::Variable => {}
            Data::Timer { preset, .. } => *preset = parameter,
            Data::Counter { limit, count } => {
                *limit = parameter;
                if before == 0 && value != 0 {
                    *count = parameter.min(count.saturating_add(1));
                }
            }
        }
        self.published = true;
        Ok(())
    }

    fn top(&mut self, command: &'static str) -> Result<&mut i32, Problem> {
        self.accumulator.last_mut().ok_or(Problem::NothingLoaded(command))
    }

    fn take_block(&mut self, command: &'static str) -> Result<i32, Problem> {
        if self.accumulator.len() < 2 {
            return Err(Problem::OneBlock(command));
        }
        self.accumulator.pop().ok_or(Problem::OneBlock(command))
    }
}
