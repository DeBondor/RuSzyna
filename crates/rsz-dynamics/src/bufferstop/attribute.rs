// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/bufferstop.cpp
//! The value of the attribute `bufferstop1` / `bufferstop2` of a track.

use super::{Definition, StopKind};
use crate::num::{max, min};
use thiserror::Error;

/// Why a value isn't that of a buffer stop.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum AttributeError {
    #[error("more than the four fields <kind>;<a>;<b>;<setback>")]
    TooManyFields,
    #[error("\"{0}\" is no kind of a buffer stop: expected none, rigid, buffered, hydraulic or friction")]
    UnknownKind(String),
    #[error("\"{0}\" is not a number")]
    NotANumber(String),
    #[error("\"{0}\" has to be more than 0")]
    NotPositive(String),
    #[error("the numbers are too large for a buffer stop")]
    TooLarge,
    #[error("a friction stop with its face at the end of the track or past it has no run-out left to slide")]
    NoRunout,
}

/// The white space of the C locale.
fn is_space(character: char) -> bool {
    matches!(character, ' ' | '\t'..='\r')
}

pub(super) fn trimmed(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// A number the way `std::from_chars` reads one: no plus sign in front, no infinity, nothing past the range.
pub(super) fn read_number(text: &str) -> Option<f64> {
    if text.starts_with('+') {
        return None;
    }
    let value: f64 = text.parse().ok()?;
    let mantissa = text.split(['e', 'E']).next().unwrap_or(text);
    let underflow = value == 0.0 && mantissa.contains(|c: char| ('1'..='9').contains(&c));
    (value.is_finite() && !underflow).then_some(value)
}

/// A field of the attribute: `None` when empty.
fn field(text: Option<&str>) -> Result<Option<f64>, AttributeError> {
    let text = trimmed(text.unwrap_or(""));
    if text.is_empty() {
        return Ok(None);
    }
    read_number(text)
        .map(Some)
        .ok_or_else(|| AttributeError::NotANumber(shortened(text)))
}

/// A field as an error quotes it.
fn shortened(text: &str) -> String {
    text.chars().take(40).collect()
}

/// An energy, a stroke, the elements and a run-out are more than nothing.
fn positive(value: Option<f64>) -> Result<Option<f64>, AttributeError> {
    match value {
        Some(value) if value <= 0.0 => Err(AttributeError::NotPositive(value.to_string())),
        value => Ok(value),
    }
}

impl Definition {
    /// The stop of the value of the attribute: `<kind>[;<a>[;<b>[;<setback>]]]`, with `a` and `b`
    ///
    /// * buffered: the energy of its buffers \[kJ\];
    /// * hydraulic: the energy \[kJ\] and the stroke \[m\];
    /// * friction: the elements and the run-out \[m\].
    ///
    /// What's left out (or empty) comes from the preset, the setback of a friction stop is its run-out.
    pub fn from_attribute(value: &str) -> Result<Self, AttributeError> {
        let mut fields = trimmed(value).split(';');
        let kind = trimmed(fields.next().unwrap_or("")).to_ascii_lowercase();
        let (first, second, setback) = (fields.next(), fields.next(), fields.next());
        if fields.next().is_some() {
            return Err(AttributeError::TooManyFields);
        }
        let kind = StopKind::from_name(&kind).ok_or_else(|| AttributeError::UnknownKind(shortened(&kind)))?;
        let mut stop = Self::preset(kind);
        if kind == StopKind::None {
            return Ok(stop);
        }
        let (first, second, setback) = (field(first)?, field(second)?, field(setback)?);
        let (first, second) = (positive(first)?, positive(second)?);
        match kind {
            StopKind::Buffered => {
                if let Some(energy) = first {
                    stop.buffer_energy = energy * 1000.0;
                }
            }
            StopKind::Hydraulic => {
                let energy = first.unwrap_or(stop.absorber_force * stop.absorber_stroke / 1000.0) * 1000.0;
                stop.absorber_stroke = second.unwrap_or(stop.absorber_stroke);
                stop.absorber_force = energy / stop.absorber_stroke;
            }
            StopKind::Friction => {
                if let Some(elements) = first {
                    // past the range it's as many as there can be
                    stop.elements = (elements.round() as u32).max(1);
                }
                stop.runout = second.unwrap_or(stop.runout);
                stop.setback = stop.runout;
            }
            StopKind::None | StopKind::Rigid => {}
        }
        if let Some(setback) = setback {
            stop.setback = setback;
            if kind == StopKind::Friction {
                // the track ends where the run-out does: a face nearer the end leaves less of it
                stop.runout = min(stop.runout, max(setback, 0.0));
            }
        }
        if !(stop.buffer_energy.is_finite() && stop.absorber_force.is_finite()) {
            return Err(AttributeError::TooLarge);
        }
        if kind == StopKind::Friction && stop.runout <= 0.0 {
            // the stop couldn't slide at all and would hold as its base frame, harder than a rigid stop
            return Err(AttributeError::NoRunout);
        }
        Ok(stop)
    }
}
