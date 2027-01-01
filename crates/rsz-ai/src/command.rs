// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/orders.cpp (PutCommand), utilities/Classes.h (TCommandType)
//! The words a scenery talks to a driver with: the commands of its events, and the signs he reads ahead.

use rsz_core::MemCellId;
use rsz_core::glam::DVec3;
use rsz_events::SignCommand;
use rsz_scenery::Name;
use rsz_track::road::RoadOrder;
use serde::{Deserialize, Serialize};

use crate::signal_scope::SpeedEnd;

/// A command for a driver, by its text. The numbers with it are given apart: two of them, whatever the command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command<'a> {
    /// `CabSignal`: the train ran over the magnet of the cab signal.
    CabSignal,
    /// `Overhead`: the voltage of the wire, and how to drive under it.
    Overhead,
    /// `Emergency_brake`.
    EmergencyBrake,
    /// `Timetable:<name>`: a new timetable, `none` for none, an empty name for one without stations.
    Timetable(&'a str),
    /// `SetVelocity`: drive as a train, at the first number, the second one at the next place.
    SetVelocity,
    /// `PointVelocity`, `SetProximityVelocity`: read ahead only; as commands they do nothing.
    ReadAheadOnly,
    /// `ShuntVelocity`: shunt at this speed.
    ShuntVelocity,
    /// `Wait_for_orders`: so many seconds, or till the next order.
    WaitForOrders,
    /// `Prepare_engine`: above 0 on, 0 off.
    PrepareEngine,
    /// `Change_direction`.
    ChangeDirection,
    /// `SetSignal`: show a signal of the train, by its number: Pc6 or A1, or none of them.
    SetSignal,
    /// `Obey_train`.
    ObeyTrain,
    /// `Bank`.
    Bank,
    /// `Shunt`, or `Loose_shunt` if `loose`: the first number is of vehicles, the second one the couplings.
    Shunt {
        /// Pushes without coupling.
        loose: bool,
    },
    /// `Jump_to_first_order`.
    JumpToFirstOrder,
    /// `Jump_to_order`: the number of the order, -1 the next one.
    JumpToOrder,
    /// `Warning_signal`: seconds, and which horns.
    WarningSignal,
    /// `Radio_channel`.
    RadioChannel,
    /// `SetLights`: the lamps at the head and at the tail.
    SetLights,
}

impl<'a> Command<'a> {
    /// By the text of an event or a cell, in its very case. None: not for a driver, but maybe for his vehicle.
    pub fn parse(text: &'a str) -> Option<Self> {
        if let Some(name) = text.strip_prefix("Timetable:") {
            return Some(Self::Timetable(name));
        }
        Some(match text {
            "CabSignal" => Self::CabSignal,
            "Overhead" => Self::Overhead,
            "Emergency_brake" => Self::EmergencyBrake,
            "SetVelocity" => Self::SetVelocity,
            "PointVelocity" | "SetProximityVelocity" => Self::ReadAheadOnly,
            "ShuntVelocity" => Self::ShuntVelocity,
            "Wait_for_orders" => Self::WaitForOrders,
            "Prepare_engine" => Self::PrepareEngine,
            "Change_direction" => Self::ChangeDirection,
            "SetSignal" => Self::SetSignal,
            "Obey_train" => Self::ObeyTrain,
            "Bank" => Self::Bank,
            "Shunt" => Self::Shunt { loose: false },
            "Loose_shunt" => Self::Shunt { loose: true },
            "Jump_to_first_order" => Self::JumpToFirstOrder,
            "Jump_to_order" => Self::JumpToOrder,
            "Warning_signal" => Self::WarningSignal,
            "Radio_channel" => Self::RadioChannel,
            "SetLights" => Self::SetLights,
            _ => return None,
        })
    }
}

/// What a sign ahead says (`TCommandType`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SignKind {
    /// A signal for trains.
    SetVelocity,
    /// The speed of the line from here on (W27).
    RoadVelocity,
    /// A speed limit for a stretch (W9).
    SectionVelocity,
    /// A signal for shunting.
    ShuntVelocity,
    /// Tells of a limit ahead.
    SetProximityVelocity,
    /// A speed to have at a point some way after the sign.
    PointVelocity,
    /// Turn round.
    ChangeDirection,
    /// A place to stop at (W4).
    PassengerStopPoint,
    /// The end of the station for shunting (W5).
    OutsideStation,
    /// Stops who runs over it.
    EmergencyBrake,
    /// The magnet of the cab signal.
    Magnet,
    /// The end of the area of the signal passed before.
    SignalAreaEnd,
    /// Something else: a command to be taken at it, or nothing.
    #[default]
    Unknown,
}

/// What a driver reads from an event ahead, as it is now.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// What it says.
    pub kind: SignKind,
    /// In its own words.
    pub text: Name,
    /// The two numbers.
    pub values: [f64; 2],
    /// Where the sign or its memory cell is.
    pub position: DVec3,
    /// The cell it is read from: a `getvalues` event. Nothing for a sign with a command of its own, a `putvalues` event.
    pub cell: Option<MemCellId>,
    /// The cell has a command for a train which stands before it (`is_command`).
    pub to_take: bool,
    /// An order of a road for those who drive on it: a closed level crossing, a junction to give way at (`road_order`).
    pub of_road: bool,
    /// Where the speed it gives ends, for a signal written as a statement of the scenery.
    pub speed_end: SpeedEnd,
}

impl Reading {
    /// Of a sign of `rsz-events`.
    pub fn of(sign: &rsz_events::Sign<'_>) -> Self {
        Self {
            kind: match sign.cell {
                Some(_) => SignKind::in_cell(sign.command),
                None => SignKind::on_sign(sign.command),
            },
            text: sign.command.clone(),
            values: sign.values,
            position: sign.position,
            cell: sign.cell,
            to_take: sign.to_take,
            of_road: false,
            speed_end: SpeedEnd::Unknown,
        }
    }

    /// Of an order at the end of a lane: to a car it is what a signal is to a train.
    pub fn of_order(order: &RoadOrder) -> Self {
        let velocity = if order.stop {
            0.0
        } else {
            order.slow.unwrap_or(-1.0)
        };
        Self {
            kind: SignKind::SetVelocity,
            text: "SetVelocity".into(),
            values: [velocity; 2],
            position: order.position,
            cell: None,
            to_take: false,
            of_road: true,
            speed_end: SpeedEnd::Unknown,
        }
    }
}

impl SignKind {
    /// The kind of a text in a memory cell.
    pub fn in_cell(text: &str) -> Self {
        match SignCommand::from_text(text) {
            SignCommand::SetVelocity => Self::SetVelocity,
            SignCommand::ShuntVelocity => Self::ShuntVelocity,
            SignCommand::OutsideStation => Self::OutsideStation,
            SignCommand::PassengerStopPoint => Self::PassengerStopPoint,
            SignCommand::SetProximityVelocity => Self::SetProximityVelocity,
            SignCommand::PointVelocity => Self::PointVelocity,
            SignCommand::EmergencyBrake => Self::EmergencyBrake,
            SignCommand::CabSignal => Self::Magnet,
            SignCommand::ChangeDirection => Self::ChangeDirection,
            SignCommand::Unknown => Self::Unknown,
        }
    }

    /// The kind of a text of a `putvalues` event. It isn't the same list as that of the cells.
    pub fn on_sign(text: &str) -> Self {
        use rsz_scenery::Command as C;
        match C::from_text(text) {
            C::PassengerStopPoint => Self::PassengerStopPoint,
            C::SetVelocity => Self::SetVelocity,
            C::RoadVelocity => Self::RoadVelocity,
            C::SectionVelocity => Self::SectionVelocity,
            C::PointVelocity => Self::PointVelocity,
            C::ShuntVelocity => Self::ShuntVelocity,
            C::OutsideStation => Self::OutsideStation,
            C::CabSignal => Self::Magnet,
            C::SignalAreaEnd => Self::SignalAreaEnd,
            C::Other => Self::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_told_by_their_text() {
        assert_eq!(
            Command::parse("Timetable:os_1234"),
            Some(Command::Timetable("os_1234"))
        );
        assert_eq!(Command::parse("Timetable:"), Some(Command::Timetable("")));
        assert_eq!(Command::parse("Shunt"), Some(Command::Shunt { loose: false }));
        assert_eq!(
            Command::parse("Loose_shunt"),
            Some(Command::Shunt { loose: true })
        );
        for other in [
            "shunt",
            "Load=wegiel",
            "Crew:ep07",
            "",
            "Timetable",
            "SectionVelocity",
        ] {
            assert_eq!(Command::parse(other), None, "{other}");
        }
    }

    #[test]
    fn a_cell_and_a_sign_know_different_words() {
        for (text, cell, sign) in [
            ("SetVelocity", SignKind::SetVelocity, SignKind::SetVelocity),
            ("RoadVelocity", SignKind::Unknown, SignKind::RoadVelocity),
            ("SectionVelocity", SignKind::Unknown, SignKind::SectionVelocity),
            ("SignalAreaEnd", SignKind::Unknown, SignKind::SignalAreaEnd),
            ("Emergency_brake", SignKind::EmergencyBrake, SignKind::Unknown),
            (
                "SetProximityVelocity",
                SignKind::SetProximityVelocity,
                SignKind::Unknown,
            ),
            (
                "PassengerStopPoint:Wzorowo",
                SignKind::PassengerStopPoint,
                SignKind::PassengerStopPoint,
            ),
            ("CabSignal", SignKind::Magnet, SignKind::Magnet),
        ] {
            assert_eq!(
                (SignKind::in_cell(text), SignKind::on_sign(text)),
                (cell, sign),
                "{text}"
            );
        }
    }
}
