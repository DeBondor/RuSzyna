// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/bufferstop.cpp
//! Buffer stops (kozioł oporowy, Prellbock) at the free ends of rail tracks, as plain functions of the stop and the vehicle
//! meeting it.
//!
//! A track end is a stop by the attribute `bufferstop1` / `bufferstop2` of its track ([`Definition::from_attribute`]), or by
//! a model of a stop placed at it ([`match_model`]); any other free end keeps the legacy derailment off the end of the track.
//!
//! A stop is three stages in series, met in this order, each optional:
//!
//! * elastic: the spring buffers of the stop (a buffered stop), in series with the buffers of the vehicle;
//! * dissipative: a hydraulic absorber (a steady force over its stroke, recovering when unloaded) or the brake elements of a
//!   sliding stop (a steady force over the run-out, staying displaced);
//! * the frame: a crush curve as the ends of the vehicles have, demolished past a depth; the hit on it goes through
//!   [`crate::collision::hit`] and the ride-up through [`crate::collision::override_of`], the stop an immovable body.
//!
//! Sources of the figures:
//!
//! * Ie-1 (PLK, 2025) par. 10 ust. 7: a track ending in a buffer stop shows Z 1 "Stój" on the stop or ahead of it; Ir-1
//!   par. 38 ust. 9-10: a train is let onto such a track only exceptionally, at 20 km/h at most;
//! * BN-79/9310-06 "Kozły oporowe" (1979): fixed, sliding, destroyed and vehicle-destroying stops; PLK ST-T1-A8 (2021): the
//!   stop takes W >= k * 1/2 m v^2, v 10 or 15 km/h, k 1.2 to 2.0 (both after Kowalczyk D., "Urządzenia zakończenia torów
//!   kolejowych", Problemy Kolejnictwa 202, 2024);
//! * Kowalczyk, FEM of a rail stop of BN-79 (49E1, its beam 960 mm above the rail): 50 t at 3 m/s deform it by about 0.18 m,
//!   some 85 % of the energy going into the deformation;
//! * RAIB 13/2022, Enfield Town 2021: a unit of some 140 t at 12 km/h rode up a fixed stop, its leading wheels 800 mm above
//!   the rails; RAIB 07/2022, Kirkby 2021: 47 km/h demolished the stop;
//! * the friction stop 10 EB of Rawie, the calculation of 21.11.2024: 40 kN for each brake element over the first 5 m of the
//!   slide, 36 / 32 / 28 kN past 5 / 8 / 12 m (Ril 800.0113A02, safety factor 1.5);
//! * the fixed hydraulic stop of Oleo: 336 kJ over a recoverable stroke of 600 mm.

mod attribute;
mod contact;
mod models;

pub use attribute::AttributeError;
pub use contact::{ContactInput, ContactResult, after_override, contact, frame_hit};
pub use models::{
    MODEL_REACH, MODEL_SETBACK_LIMIT, ModelRule, Placement, RuleFault, RuleFaultKind, StopModel,
    default_rules, match_model, read_rules, wildcard,
};

use crate::collision::CrushCurve;
use crate::coupler::{Hysteresis, SpringCurve};
use crate::num::max;
use serde::{Deserialize, Serialize};

/// The lift of the end of a vehicle riding up a stop: the leading wheels of Enfield came to rest 800 mm above the rails, m.
pub const RIDE_UP_LIFT: f64 = 0.8;
/// The stop of no mass to move, as a wall in a collision, kg.
pub const IMMOVABLE: f64 = 1e12;

/// A brake element of a sliding stop holds less the longer it slides: up to the distance \[m\], the force \[N\].
const ELEMENT_FORCE: [(f64, f64); 3] = [(5.0, 40.0e3), (8.0, 36.0e3), (12.0, 32.0e3)];
/// Past them, N.
const ELEMENT_FORCE_LAST: f64 = 28.0e3;

/// The kind of a buffer stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StopKind {
    /// No stop: the end opts out of the automatic rule.
    None,
    /// Rails bent up or concrete with a beam (BN-79), most of the Polish stops.
    #[default]
    Rigid,
    /// Rigid, with the spring buffers of EN 15551 on its beam.
    Buffered,
    /// A hydraulic absorber over a recoverable stroke.
    Hydraulic,
    /// Sliding on brake elements clamped to the rails over a run-out ("samohamowny").
    Friction,
}

impl StopKind {
    /// All of them.
    pub const ALL: [Self; 5] = [
        StopKind::None,
        StopKind::Rigid,
        StopKind::Buffered,
        StopKind::Hydraulic,
        StopKind::Friction,
    ];

    /// The name of the kind in the attribute and the log, e.g. "rigid".
    pub fn name(self) -> &'static str {
        match self {
            StopKind::None => "none",
            StopKind::Rigid => "rigid",
            StopKind::Buffered => "buffered",
            StopKind::Hydraulic => "hydraulic",
            StopKind::Friction => "friction",
        }
    }

    /// The kind of the name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// What a stop is.
///
/// The ceiling of its frame is infinite, which JSON has no way to write (see [`CrushCurve`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Definition {
    pub kind: StopKind,
    /// How far its face stands before the rail end, negative past it, m.
    pub setback: f64,
    /// Of its beam or buffers above the rail, m.
    pub height: f64,
    /// The energy its spring buffers take in over their stroke, both; 0 for none, J.
    pub buffer_energy: f64,
    /// m.
    pub buffer_stroke: f64,
    /// Of a hydraulic one, N.
    pub absorber_force: f64,
    /// m.
    pub absorber_stroke: f64,
    /// The brake elements of a friction one.
    pub elements: u32,
    /// How far a friction one may slide, m.
    pub runout: f64,
    /// The body of a friction one, that slides with the vehicle, kg.
    pub body_mass: f64,
    /// Past the stages above.
    pub frame: CrushCurve,
    /// The crush of the frame past which it's wrecked, m.
    pub demolish: f64,
    /// Of its structure in series with the steel of the vehicle, N/m.
    pub stiffness: f64,
    /// Of the rebound of the vehicle off it.
    pub restitution: f64,
}

/// A rigid stop of rails or concrete gives at 1.5 MN, then at 1.0 MN as it bends (Kowalczyk: 225 kJ of the FEM case deform
/// it by about 0.2 m), wrecked past 0.6 m (Kirkby).
const RIGID_FRAME: CrushCurve = frame(1.5e6, 1.0e6);
/// The concrete base of a hydraulic or a sliding stop is stronger than the end of a coach or a wagon (3 MN at its peak, 2 MN
/// past it), the end crushes first.
const BASE_FRAME: CrushCurve = frame(3.5e6, 2.5e6);

const fn frame(peak: f64, plateau: f64) -> CrushCurve {
    CrushCurve {
        peak,
        plateau,
        onset: 0.05,
        densify: 1.0,
        hardening: 0.0,
        ceiling: f64::INFINITY,
        limit: 1.5,
    }
}

impl Definition {
    /// The stop of the kind with the numbers of the sources of the module.
    pub fn preset(kind: StopKind) -> Self {
        let plain = Self {
            kind,
            setback: 0.0,
            // the beam of a stop of BN-79 is 960 mm above the rail (Kowalczyk)
            height: 0.96,
            buffer_energy: 0.0,
            buffer_stroke: 0.0,
            absorber_force: 0.0,
            absorber_stroke: 0.0,
            elements: 0,
            runout: 0.0,
            body_mass: 0.0,
            // no stop has the frame of a wagon, which nothing reads
            frame: crate::collision::VehicleKind::Wagon.default_crush(),
            demolish: 0.6,
            stiffness: f64::INFINITY,
            restitution: 0.4,
        };
        match kind {
            StopKind::None => plain,
            StopKind::Rigid => Self {
                frame: RIGID_FRAME,
                // its structure gives elastically: with 17.5 MN/m in series with the steel of the vehicle some 15 % of the
                // energy of the FEM case springs back, as there
                stiffness: 17.5e6,
                ..plain
            },
            StopKind::Buffered => Self {
                // two buffers of EN 15551 category A, 2 x 30 kJ over 105 mm
                height: 1.04,
                buffer_energy: 60.0e3,
                buffer_stroke: 0.105,
                frame: RIGID_FRAME,
                stiffness: 17.5e6,
                ..plain
            },
            StopKind::Hydraulic => Self {
                // Oleo: 336 kJ over 0.6 m, so a steady 560 kN
                height: 1.04,
                absorber_force: 336.0e3 / 0.6,
                absorber_stroke: 0.6,
                frame: BASE_FRAME,
                demolish: 0.4,
                ..plain
            },
            StopKind::Friction => Self {
                // Rawie 10 EB: 6 elements, 8 m of braking distance; the body some 3 t. the track ends where the run-out does,
                // its face stands that far before the rail end
                height: 1.04,
                elements: 6,
                runout: 8.0,
                setback: 8.0,
                body_mass: 3000.0,
                frame: BASE_FRAME,
                demolish: 0.4,
                ..plain
            },
        }
    }

    /// The spring buffers of the stop, both side by side; a travel of 0 for none.
    pub fn buffers(&self) -> SpringCurve {
        if self.buffer_energy <= 0.0 || self.buffer_stroke <= 0.0 {
            return SpringCurve::RIGID;
        }
        // linear: the energy is half the end force over the stroke
        let end_force = 2.0 * self.buffer_energy / self.buffer_stroke;
        SpringCurve::new(end_force / self.buffer_stroke, self.buffer_stroke, 0.0)
    }

    /// The force the brake elements of a sliding stop hold it with, having slid the distance \[m\]: each element 40 kN,
    /// falling to 36 / 32 / 28 kN past 5 / 8 / 12 m, N.
    pub fn friction_force(&self, slid: f64) -> f64 {
        let slid = max(slid, 0.0);
        let element = ELEMENT_FORCE
            .iter()
            .find(|(up_to, _)| slid < *up_to)
            .map_or(ELEMENT_FORCE_LAST, |(_, force)| *force);
        f64::from(self.elements) * element
    }

    /// The force of the stage between the buffers and the frame: the absorber over its stroke, the brake elements over the
    /// run-out; infinite past them.
    fn stage_force(&self, state: &StopState) -> f64 {
        match self.kind {
            StopKind::Hydraulic if state.absorber < self.absorber_stroke => self.absorber_force,
            StopKind::Friction if state.slid < self.runout => self.friction_force(state.slid),
            _ => f64::INFINITY,
        }
    }
}

/// What the stop went through, kept with the track end until the scenery loads again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StopState {
    /// The stroke of the absorber in use now, it recovers unloaded, m.
    pub absorber: f64,
    /// m.
    pub slid: f64,
    /// Of the frame, m.
    pub crush: f64,
    pub demolished: bool,
    pub overrun: bool,
    /// A vehicle rode up onto it.
    pub climbed: bool,
    /// The most it took, for the log, N.
    pub peak_force: f64,
    /// The energy the buffers took in in the contact under way, J.
    pub absorbed: f64,
    /// The friction of the buffers in the contact under way.
    pub elastic: Hysteresis,
    /// The body of a sliding stop moves with the vehicle.
    pub sliding: bool,
}

impl StopState {
    /// The stop gives nothing any more: past it the end is a free one.
    pub fn is_spent(&self) -> bool {
        self.demolished || self.overrun
    }

    /// A vehicle met it since the scenery loaded: anything of it differs from a stop as it was built.
    pub fn is_touched(&self) -> bool {
        self.absorber > 0.0
            || self.slid > 0.0
            || self.crush > 0.0
            || self.demolished
            || self.overrun
            || self.climbed
            || self.peak_force > 0.0
            || self.absorbed > 0.0
            || self.elastic.force.abs() > 0.0
            || self.elastic.deflection.abs() > 0.0
            || self.sliding
    }
}

/// How a hit came out, the worse the later. The codes are public: the memory cell `__simulation.bufferstop` holds them in
/// its value 2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum StopOutcome {
    #[default]
    None = 0,
    /// It stopped the vehicle, nothing crushed worth telling.
    Held = 1,
    /// Its frame deformed past [`crate::collision::CRUSH_MARK`].
    Damaged = 2,
    /// The vehicle climbed onto it and came to rest there.
    RodeUp = 3,
    /// Wrecked: the vehicle went on past it.
    Demolished = 4,
    /// A sliding stop slid to the end of its run-out: the vehicle went on past it.
    Overrun = 5,
}

impl StopOutcome {
    /// The public code.
    pub fn code(self) -> u8 {
        self as u8
    }

    /// The name of the outcome in the memory cell, e.g. "rode_up".
    pub fn name(self) -> &'static str {
        match self {
            StopOutcome::None => "none",
            StopOutcome::Held => "held",
            StopOutcome::Damaged => "damaged",
            StopOutcome::RodeUp => "rode_up",
            StopOutcome::Demolished => "demolished",
            StopOutcome::Overrun => "overrun",
        }
    }

    /// The worse of the two, for a hit over many steps.
    pub fn worse(self, other: Self) -> Self {
        self.max(other)
    }
}

/// A vehicle hit a stop: the memory cells `__simulation.bufferstop` and `<track>:bufferstop`, and their events.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StopNotice {
    pub vehicle: String,
    /// Name of the track, empty for one without.
    pub track: String,
    pub outcome: StopOutcome,
    /// As it hit, km/h.
    pub velocity: f64,
}

impl StopNotice {
    /// The text of the memory cell: `<vehicle> <outcome> <track>`, "none" for a track without a name.
    pub fn cell_text(&self) -> String {
        let track = if self.track.is_empty() {
            "none"
        } else {
            &self.track
        };
        format!("{} {} {track}", self.vehicle, self.outcome.name())
    }
}

/// The name of the memory cell of the stop at the end of the track: `<track>:bufferstop`.
pub fn cell_name(track: &str) -> String {
    format!("{track}:bufferstop")
}

/// The stop at a track end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Installation {
    pub stop: Definition,
    pub now: StopState,
    /// The name of the track.
    pub track: String,
    /// The end of the track: 0 at its point 1, 1 at its point 2.
    pub end: u8,
    /// What made it a stop: the attribute or the model.
    pub source: String,
}

#[cfg(test)]
mod tests;
