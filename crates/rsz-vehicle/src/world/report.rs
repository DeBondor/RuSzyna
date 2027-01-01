// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (report_derailment, report_buffer_stop, report_run_through)
//! What came of a step, for the rest of the simulation. The vehicles run no events and play no sounds themselves.

use rsz_core::{End, TrackId, VehicleId};
use rsz_dynamics::bufferstop::{StopNotice, cell_name};
use rsz_dynamics::derailment::{self, derailed_name};
use rsz_physics::VehicleEvent;
use rsz_track::Effect;
use serde::{Deserialize, Serialize};

use super::strikes::Strike;
use super::tidings::Tiding;
use crate::animation::mirrors::MirrorMove;
use crate::joints::Clatter;

/// Something the scenery may have events and memory cells for, by names it makes up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Notice {
    /// A vehicle derailed.
    Derailed {
        /// The vehicle.
        vehicle: VehicleId,
        /// How, where and how fast.
        notice: derailment::Notice,
    },
    /// A vehicle hit a buffer stop.
    BufferStop {
        /// The vehicle.
        vehicle: VehicleId,
        /// Its end.
        end: End,
        /// What came of it.
        notice: StopNotice,
    },
    /// A vehicle ran through a switch set the other way.
    RunThrough {
        /// The vehicle.
        vehicle: VehicleId,
        /// Its name.
        name: String,
        /// The switch.
        track: TrackId,
        /// The name of the switch, empty for one without.
        switch: String,
        /// How fast \[km/h\].
        speed: f64,
        /// The path the switch was set to.
        set: u8,
    },
}

/// What a memory cell gets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellContent {
    /// Its text.
    pub text: String,
    /// Its numbers.
    pub values: [f64; 2],
}

impl Notice {
    /// The names a memory cell, which gets [`Notice::content`], and an event, which is launched, may have for it.
    pub fn names(&self) -> Vec<String> {
        match self {
            Self::Derailed { notice, .. } => {
                vec![
                    "__simulation.derailment".to_owned(),
                    derailed_name(&notice.vehicle),
                ]
            }
            Self::BufferStop { notice, .. } => {
                vec!["__simulation.bufferstop".to_owned(), cell_name(&notice.track)]
            }
            Self::RunThrough { .. } => vec!["__simulation.runthrough".to_owned()],
        }
    }

    /// What those memory cells get.
    pub fn content(&self) -> CellContent {
        match self {
            Self::Derailed { notice, .. } => CellContent {
                text: notice.cell_text(),
                values: [notice.velocity, f64::from(notice.reason.code())],
            },
            Self::BufferStop { notice, .. } => CellContent {
                text: notice.cell_text(),
                values: [notice.velocity, f64::from(notice.outcome.code())],
            },
            Self::RunThrough {
                name,
                switch,
                speed,
                set,
                ..
            } => CellContent {
                text: format!("{} {name}", if switch.is_empty() { "none" } else { switch }),
                values: [*speed, f64::from(*set)],
            },
        }
    }

    /// The vehicle it is about.
    pub fn vehicle(&self) -> VehicleId {
        match self {
            Self::Derailed { vehicle, .. }
            | Self::BufferStop { vehicle, .. }
            | Self::RunThrough { vehicle, .. } => *vehicle,
        }
    }
}

/// Something of a vehicle which is only heard and seen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Sign {
    /// A wheel went over a joint of the rails.
    Clatter(Clatter),
    /// The mirrors of a side set off.
    Mirror(rsz_physics::types::Side, MirrorMove),
    /// A pantograph touched a live wire.
    PantographUp(usize),
    /// A pantograph left its wire folding down.
    PantographDown(usize),
    /// A pantograph drew an arc off an icy wire, so strong from 0 to 1.
    Arc(usize, f32),
    /// It hit another vehicle which was in its way at a crossing, a junction or a switch, closing in so fast \[m/s\].
    Hit(VehicleId, f64),
    /// The lamps of the compartments were switched.
    CompartmentLights(bool),
}

/// All that came of a step, in the order it happened.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// From the tracks: the events of the scenery to be launched, by their ids, the sections taken and left, and so on.
    pub effects: Vec<Effect>,
    /// From the vehicles: their sounds, what derailed, what the drivers are told.
    pub events: Vec<VehicleEvent>,
    /// What the scenery may have events for by names of its own.
    pub notices: Vec<Notice>,
    /// Trains here which run into trains of another machine.
    pub strikes: Vec<Strike>,
    /// What is only heard and seen.
    pub signs: Vec<(VehicleId, Sign)>,
    /// What only the log tells.
    pub tidings: Vec<(VehicleId, Tiding)>,
    /// The vehicles which left the simulation.
    pub removed: Vec<VehicleId>,
    /// The trains were joined or parted anew: who drives what is to be looked at again.
    pub trains_changed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_dynamics::bufferstop::StopOutcome;
    use rsz_dynamics::derailment::Reason;

    #[test]
    fn a_notice_has_the_names_and_the_numbers_of_the_original() {
        let derailed = Notice::Derailed {
            vehicle: VehicleId(3),
            notice: derailment::Notice {
                vehicle: "wagon".into(),
                reason: Reason::EndOfTrack,
                track: String::new(),
                velocity: 40.0,
            },
        };
        assert_eq!(derailed.names(), ["__simulation.derailment", "wagon:derailed"]);
        let content = derailed.content();
        assert_eq!(
            (&*content.text, content.values),
            ("wagon end_of_track none", [40.0, 3.0])
        );

        let stop = Notice::BufferStop {
            vehicle: VehicleId(3),
            end: End::Front,
            notice: StopNotice {
                vehicle: "wagon".into(),
                track: "siding".into(),
                outcome: StopOutcome::default(),
                velocity: 5.0,
            },
        };
        assert_eq!(stop.names(), ["__simulation.bufferstop", "siding:bufferstop"]);
        assert_eq!(stop.content().values[0], 5.0);

        let through = Notice::RunThrough {
            vehicle: VehicleId(1),
            name: "wagon".into(),
            track: TrackId(0),
            switch: String::new(),
            speed: 12.5,
            set: 1,
        };
        assert_eq!(through.content().text, "none wagon");
        assert_eq!(through.content().values, [12.5, 1.0]);
        assert_eq!(through.vehicle(), VehicleId(1));
    }
}
