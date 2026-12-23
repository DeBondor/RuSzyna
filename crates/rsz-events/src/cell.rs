// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/MemCell.cpp, world/MemCell.h
//! What a memory cell holds.

use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

/// The longest text a cell can grow to by `addvalues`, bytes. The original has no limit, and a scenery which adds to a
/// text over and over would eat the memory.
const LONGEST_TEXT: usize = 1 << 16;

/// The text and the two numbers of a memory cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contents {
    /// The text.
    pub text: Name,
    /// The two numbers.
    pub values: [f64; 2],
}

impl Default for Contents {
    fn default() -> Self {
        Self::new("", [0.0; 2])
    }
}

impl Contents {
    /// These.
    pub fn new(text: impl Into<Name>, values: [f64; 2]) -> Self {
        Self {
            text: text.into(),
            values,
        }
    }
}

/// A command which a memory cell gives, by its text. All but the last two are read by a driver ahead of the place and
/// never sent to a standing train.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum SignCommand {
    SetVelocity,
    ShuntVelocity,
    OutsideStation,
    PassengerStopPoint,
    SetProximityVelocity,
    PointVelocity,
    EmergencyBrake,
    CabSignal,
    ChangeDirection,
    /// None of these: something for the driver to do, or no command at all.
    Unknown,
}

impl SignCommand {
    /// By the text of the cell.
    pub fn from_text(text: &str) -> Self {
        match text {
            "SetVelocity" => Self::SetVelocity,
            "ShuntVelocity" => Self::ShuntVelocity,
            "Change_direction" => Self::ChangeDirection,
            "OutsideStation" => Self::OutsideStation,
            "SetProximityVelocity" => Self::SetProximityVelocity,
            "PointVelocity" => Self::PointVelocity,
            "Emergency_brake" => Self::EmergencyBrake,
            "CabSignal" => Self::CabSignal,
            _ if text.starts_with("PassengerStopPoint:") => Self::PassengerStopPoint,
            _ => Self::Unknown,
        }
    }

    /// A driver takes it from the cell when the train has stopped.
    pub fn is_sent(self) -> bool {
        matches!(self, Self::ChangeDirection | Self::Unknown)
    }

    /// An event which reads a cell with it is a signal: drivers see it ahead, and it isn't put into the queue.
    pub fn is_velocity(self) -> bool {
        matches!(
            self,
            Self::SetVelocity | Self::ShuntVelocity | Self::PointVelocity | Self::SetProximityVelocity
        )
    }
}

/// A memory cell as it is now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Cell {
    pub contents: Contents,
    /// It has a command which no driver took yet.
    pub to_send: bool,
}

impl Cell {
    /// As the scenery gives it.
    pub fn written(contents: Contents) -> Self {
        let to_send = SignCommand::from_text(&contents.text).is_sent();
        Self { contents, to_send }
    }

    /// Puts the parts given into the cell, or adds them to what it has.
    pub fn update(&mut self, text: Option<&Name>, values: [Option<f64>; 2], add: bool) {
        let contents = &mut self.contents;
        if let Some(text) = text {
            contents.text = match add {
                true => joined(&contents.text, text),
                false => text.clone(),
            };
            self.to_send = SignCommand::from_text(&contents.text).is_sent();
        }
        for (value, new) in contents.values.iter_mut().zip(values) {
            if let Some(new) = new {
                *value = if add { *value + new } else { new };
            }
        }
    }
}

fn joined(text: &str, more: &str) -> Name {
    let mut end = more.len().min(LONGEST_TEXT.saturating_sub(text.len()));
    while !more.is_char_boundary(end) {
        end -= 1;
    }
    format!("{text}{}", more.get(..end).unwrap_or_default()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_text_is_a_command_to_send_unless_it_is_a_signal() {
        let mut cell = Cell::default();
        assert!(!cell.to_send);
        for (text, sent) in [
            ("SetVelocity", false),
            ("ShuntVelocity", false),
            ("Change_direction", true),
            ("OutsideStation", false),
            ("PassengerStopPoint:Wzorowo", false),
            ("SetProximityVelocity", false),
            ("PointVelocity", false),
            ("Emergency_brake", false),
            ("CabSignal", false),
            ("Timetable:x", true),
            ("", true),
        ] {
            cell.update(Some(&text.into()), [None; 2], false);
            assert_eq!(cell.to_send, sent, "{text}");
        }
        // the numbers alone don't bring a command back which was taken
        cell.to_send = false;
        cell.update(None, [Some(1.0), None], false);
        assert!(!cell.to_send);
        assert_eq!(cell.contents.values, [1.0, 0.0]);
    }

    #[test]
    fn signals_are_read_ahead() {
        let read_ahead = |text| SignCommand::from_text(text).is_velocity();
        assert!(
            [
                "SetVelocity",
                "ShuntVelocity",
                "PointVelocity",
                "SetProximityVelocity"
            ]
            .map(read_ahead)
                == [true; 4]
        );
        assert!(["OutsideStation", "setvelocity", "Emergency_brake", ""].map(read_ahead) == [false; 4]);
    }

    #[test]
    fn adding_joins_texts_up_to_a_limit() {
        let mut cell = Cell::written(Contents::new("a", [1.0, 2.0]));
        cell.update(Some(&"b".into()), [Some(0.5), None], true);
        assert_eq!(cell.contents, Contents::new("ab", [1.5, 2.0]));
        let long: Name = "ż".repeat(1000).into();
        for _ in 0..100 {
            cell.update(Some(&long), [None; 2], true);
        }
        assert!((LONGEST_TEXT - 1..=LONGEST_TEXT).contains(&cell.contents.text.len()));
    }
}
