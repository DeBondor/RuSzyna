// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/eventconditions.cpp, utilities/comparison.h
//! What has to hold for an event to run.

use serde::{Deserialize, Serialize};

use crate::Name;
use crate::event::is_event_keyword;
use crate::input::{Input, shown};

/// How two values are compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum Operator {
    #[default]
    Equal,
    NotEqual,
    Less,
    Greater,
    LessOrEqual,
    GreaterOrEqual,
}

impl Operator {
    /// The operator as an event writes it. Anything else stands for `==`, as in the original.
    pub fn from_word(word: &str) -> Self {
        match word {
            "!=" => Self::NotEqual,
            "<" => Self::Less,
            ">" => Self::Greater,
            "<=" => Self::LessOrEqual,
            ">=" => Self::GreaterOrEqual,
            _ => Self::Equal,
        }
    }

    /// Whether it holds for the two values.
    pub fn holds<T: PartialOrd + ?Sized>(self, left: &T, right: &T) -> bool {
        match self {
            Self::Equal => left == right,
            Self::NotEqual => left != right,
            Self::Less => left < right,
            Self::Greater => left > right,
            Self::LessOrEqual => left <= right,
            Self::GreaterOrEqual => left >= right,
        }
    }
}

/// How the comparisons of a memory cell are put together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pass {
    /// Every one has to hold.
    #[default]
    All,
    /// One is enough.
    Any,
    /// None may hold.
    None,
}

/// What a memory cell is compared with. What isn't given isn't compared.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    /// How the three are put together.
    pub pass: Pass,
    /// Its text. A `*` in it stands for any end of it.
    pub text: Option<(Operator, Name)>,
    /// Its numbers.
    pub values: [Option<(Operator, f64)>; 2],
}

impl Comparison {
    /// Whether nothing is compared.
    pub fn is_empty(&self) -> bool {
        self.text.is_none() && self.values == [None, None]
    }

    /// Whether a cell with these contents passes.
    pub fn holds(&self, text: &str, values: [f64; 2]) -> bool {
        let text = self.text.as_ref().map(|(operator, wanted)| {
            // only what is before the "*" counts, in both
            let end = wanted.find('*');
            let cut = |text: &str| -> Vec<u8> { text.bytes().take(end.unwrap_or(usize::MAX)).collect() };
            operator.holds(&cut(text), &cut(wanted))
        });
        let values = self
            .values
            .iter()
            .zip(values)
            .map(|(check, value)| check.map(|(operator, wanted)| operator.holds(&value, &wanted)));
        let mut results = values.chain([text]).flatten();
        match self.pass {
            Pass::All => results.all(|holds| holds),
            Pass::Any => results.any(|holds| holds),
            Pass::None => !results.any(|holds| holds),
        }
    }
}

/// What has to hold for an event to run. All of what is given has to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Condition {
    /// There are vehicles on every track which is a target of the event.
    pub tracks_occupied: bool,
    /// There are no vehicles on any track which is a target of the event.
    pub tracks_free: bool,
    /// The chance, 0 to 1.
    pub probability: Option<f32>,
    /// What the memory cells which are the targets of the event have to hold.
    pub cells: Comparison,
}

impl Condition {
    /// Whether nothing has to hold.
    pub fn is_empty(&self) -> bool {
        !self.tracks_occupied && !self.tracks_free && self.probability.is_none() && self.cells.is_empty()
    }

    /// Reads what follows `condition`. The first word which isn't a part of it stays as the word read last.
    pub(crate) fn read(&mut self, input: &mut Input<'_>) {
        while input.next() && !is_event_keyword(&input.word) {
            match input.word.as_str() {
                "trackoccupied" => self.tracks_occupied = true,
                "trackfree" => self.tracks_free = true,
                // misspelt in the older sceneries
                "probability" | "propability" => {
                    self.probability = Some(input.value("the chance of an event"))
                }
                "memcompare" => self.read_comparison(false, input),
                "memcompareex" => {
                    input.next();
                    self.cells.pass = match input.word.as_str() {
                        "any" => Pass::Any,
                        "none" => Pass::None,
                        _ => Pass::All,
                    };
                    self.read_comparison(true, input);
                }
                other => {
                    // a name after "trackfree", say: the tracks are those the event has for its targets
                    let other = shown(other);
                    input.warning(format!("unknown word \"{other}\" in the condition of an event"));
                }
            }
        }
    }

    /// The text and the two numbers, `*` for each which isn't compared; with their operators in the extended form.
    fn read_comparison(&mut self, operators: bool, input: &mut Input<'_>) {
        let text = Self::read_operator(operators, true, input);
        if let Some(operator) = text {
            self.cells.text = Some((operator, input.name_of_word("the text to compare")));
        }
        for value in &mut self.cells.values {
            if let Some(operator) = Self::read_operator(operators, false, input) {
                *value = Some((operator, input.value_of_word("the value to compare")));
            }
        }
    }

    /// The operator, with the value to compare with as the word read last; nothing for a `*`.
    fn read_operator(operators: bool, cased: bool, input: &mut Input<'_>) -> Option<Operator> {
        let mut next = |cased: bool| if cased { input.next_cased() } else { input.next() };
        next(cased && !operators);
        if input.is("*") || input.word.is_empty() {
            return None;
        }
        if !operators {
            return Some(Operator::Equal);
        }
        let operator = Operator::from_word(&input.word);
        if cased {
            input.next_cased();
        } else {
            input.next();
        }
        Some(operator)
    }
}
