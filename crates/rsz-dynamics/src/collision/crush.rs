// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/collision.cpp
//! The ends of the vehicles: how they crush, and the buffers in front of them.

use crate::coupler::SpringCurve;
use crate::num::{clamp, max, min};
use serde::{Deserialize, Serialize};

/// Force-crush characteristic of the underframe at one end of a vehicle.
///
/// The ceiling of a crash zone is infinite, which JSON has no way to write; the binary formats and TOML have.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrushCurve {
    /// The force the crushing starts at, N.
    pub peak: f64,
    /// Of the crushing past the onset, N.
    pub plateau: f64,
    /// The crush past which the peak drops to the plateau, m.
    pub onset: f64,
    /// The crush past which the crushed structure packs down and stiffens, m.
    pub densify: f64,
    /// The growth of the force past it, to the plateau for each metre, 1/m.
    pub hardening: f64,
    /// The most force the end gives at, never below the peak nor the plateau: the force packing down grows to it, and the
    /// structure behind the end crushes at it on to the limit, N.
    pub ceiling: f64,
    /// The end can't be crushed past it, it's rigid from there, m.
    pub limit: f64,
}

/// The work over a length of crush the force is linear in, J.
fn linear_work(force_from: f64, force_to: f64, length: f64) -> f64 {
    0.5 * (force_from + force_to) * max(length, 0.0)
}

impl CrushCurve {
    /// The force the end gives at with the crush \[m\], N; infinite past the limit, where there's no force it gives at.
    pub fn force(&self, crush: f64) -> f64 {
        if crush >= self.limit {
            f64::INFINITY
        } else if crush < self.onset {
            min(self.peak, self.ceiling)
        } else if crush < self.densify {
            min(self.plateau, self.ceiling)
        } else {
            self.packing_force(crush)
        }
    }

    fn packing_force(&self, crush: f64) -> f64 {
        min(
            self.plateau * (1.0 + self.hardening * (crush - self.densify)),
            self.ceiling,
        )
    }

    /// The work it takes to crush the end from the one depth to the other one \[m\], J.
    pub fn energy(&self, from: f64, to: f64) -> f64 {
        let from = max(from, 0.0);
        let to = min(to, self.limit);
        if to <= from {
            return 0.0;
        }
        let mut work = 0.0;
        // the peak
        work += min(self.peak, self.ceiling) * max(0.0, min(to, self.onset) - from);
        // the plateau
        let packed = max(self.densify, self.onset);
        let plateau_from = max(from, self.onset);
        let plateau_to = min(to, packed);
        work += min(self.plateau, self.ceiling) * max(0.0, plateau_to - plateau_from);
        // packing down, up to the ceiling
        let dense_from = max(from, packed);
        if to <= dense_from {
            return work;
        }
        let mut top = to;
        if self.hardening > 0.0 && self.plateau > 0.0 && self.ceiling.is_finite() {
            top = clamp(
                self.densify + (self.ceiling / self.plateau - 1.0) / self.hardening,
                dense_from,
                to,
            );
        }
        work += linear_work(self.force(dense_from), self.packing_force(top), top - dense_from);
        // and on at the ceiling
        work += self.packing_force(to) * max(0.0, to - top);
        work
    }
}

/// What the vehicle is, for the defaults of its ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VehicleKind {
    /// A freight wagon.
    #[default]
    Wagon,
    /// A passenger coach, or a car of a unit.
    Coach,
    Locomotive,
    /// A vehicle built to EN 15227, with the energy absorbers and the anticlimbers at its ends.
    CrashZone,
}

impl VehicleKind {
    /// What the vehicle is by its definition.
    pub fn of(powered: bool, passenger: bool, crash_zone: bool) -> Self {
        if crash_zone {
            VehicleKind::CrashZone
        } else if passenger {
            VehicleKind::Coach
        } else if powered {
            VehicleKind::Locomotive
        } else {
            VehicleKind::Wagon
        }
    }

    /// The crush of the ends of the kind.
    ///
    /// A wagon or a coach gives at 1.5 times the force of the proof test of EN 12663 at the height of the buffers (2 MN),
    /// a locomotive at 4 MN; the plateau is the 2 MN of the crush of the cab car of the FRA test. The absorbers of a crash
    /// zone give a steady 2 MN over 0.8 m, as the deformation tubes and the crash buffers do, and the survival space
    /// behind them stays whole (EN 15227). A vehicle without a crash zone has no such space: past its end the body behind
    /// crushes on, packing down to at most twice the plateau, up to 4 m, which puts the crush of the head-on collision of
    /// Szczekociny 2012 (PKBWK 1/2013) on the locomotives and the first coaches, as it was.
    pub fn default_crush(self) -> CrushCurve {
        let (peak, plateau, onset, densify, hardening, ceiling, limit) = match self {
            VehicleKind::Locomotive => (4.0e6, 3.0e6, 0.05, 0.6, 2.0, 6.0e6, 4.0),
            VehicleKind::CrashZone => (2.0e6, 2.0e6, 0.0, 0.8, 2.5, f64::INFINITY, 1.2),
            VehicleKind::Wagon | VehicleKind::Coach => (3.0e6, 2.0e6, 0.05, 0.8, 2.0, 4.0e6, 4.0),
        };
        CrushCurve {
            peak,
            plateau,
            onset,
            densify,
            hardening,
            ceiling,
            limit,
        }
    }

    /// The buffers of an end without the category given: of category A, those of a coach of its own category (EN 15551,
    /// 30 kJ a buffer either way).
    pub fn default_buffers(self) -> BufferCategory {
        if self == VehicleKind::Coach {
            BufferCategory::Passenger
        } else {
            BufferCategory::A
        }
    }
}

/// The buffers of EN 15551, by their category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BufferCategory {
    /// 105 mm, 30 kJ.
    A,
    /// 105 mm, 50 kJ.
    B,
    /// 105 mm, 70 kJ.
    C,
    /// The long stroke, 150 mm.
    L,
    /// 110 mm, of the coaches.
    Passenger,
}

/// The stroke and the energy of one buffer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BufferRating {
    /// m.
    pub stroke: f64,
    /// Dynamic energy of one buffer, J.
    pub energy: f64,
}

impl BufferCategory {
    /// The category of the letter of the vehicle definitions, either case.
    pub fn from_letter(letter: char) -> Option<Self> {
        match letter.to_ascii_uppercase() {
            'A' => Some(BufferCategory::A),
            'B' => Some(BufferCategory::B),
            'C' => Some(BufferCategory::C),
            'L' => Some(BufferCategory::L),
            'P' => Some(BufferCategory::Passenger),
            _ => None,
        }
    }

    /// The figures of the standard.
    pub fn rating(self) -> BufferRating {
        let (stroke, energy) = match self {
            BufferCategory::A => (0.105, 30.0e3),
            BufferCategory::B => (0.105, 50.0e3),
            BufferCategory::C => (0.105, 70.0e3),
            BufferCategory::L => (0.150, 70.0e3),
            BufferCategory::Passenger => (0.110, 30.0e3),
        };
        BufferRating { stroke, energy }
    }
}

/// The optional keys of a vehicle definition for an end (`BuffCoupl`): what's not given comes from the kind of the
/// vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EndDefinition {
    /// `FcrushPeak`, N.
    pub peak: Option<f64>,
    /// `FcrushPlateau`, N.
    pub plateau: Option<f64>,
    /// `CrushOnset`, m.
    pub onset: Option<f64>,
    /// `CrushDensify`, m.
    pub densify: Option<f64>,
    /// `CrushHardening`, 1/m.
    pub hardening: Option<f64>,
    /// `FcrushMax`, N.
    pub ceiling: Option<f64>,
    /// `CrushLimit`, m.
    pub limit: Option<f64>,
    /// `CrashZone`: built to EN 15227.
    pub crash_zone: Option<bool>,
    /// `AntiClimber`.
    pub anticlimber: Option<bool>,
    /// `BufferHeight`, of the empty vehicle above the rail, m.
    pub buffer_height: Option<f64>,
    /// `BufferCategory`.
    pub buffers: Option<BufferCategory>,
}

/// The crush of the end of a vehicle of the kind, with what its definition gives.
pub fn crush_of(definition: &EndDefinition, kind: VehicleKind) -> CrushCurve {
    let kind = if definition.crash_zone.unwrap_or(false) {
        VehicleKind::CrashZone
    } else {
        kind
    };
    let default = kind.default_crush();
    // the ceiling of the kind goes with the plateau given
    let ceiling = default.ceiling / default.plateau;
    let peak = max(definition.peak.unwrap_or(default.peak), 1.0);
    let plateau = max(definition.plateau.unwrap_or(default.plateau), 1.0);
    let onset = max(definition.onset.unwrap_or(default.onset), 0.0);
    CrushCurve {
        peak,
        plateau,
        onset,
        densify: max(definition.densify.unwrap_or(default.densify), onset),
        hardening: max(definition.hardening.unwrap_or(default.hardening), 0.0),
        // the ceiling caps the packing down only: it never takes the peak or the plateau down with it
        ceiling: max(
            max(definition.ceiling.unwrap_or(ceiling * plateau), plateau),
            peak,
        ),
        limit: max(definition.limit.unwrap_or(default.limit), onset),
    }
}

/// How deep an end crushes before it reaches the running gear \[m\]: half of the length of the vehicle past its pivots
/// and the axle base of its bogies, less the buffers in front of the headstock.
///
/// `None` where the dimensions don't place the running gear behind the crush zone of the end (`zone`, its densify): many
/// definitions give pivots and an axle base that fill the whole length or more (the SM41: 11.30 m, 10.3 m and 1.75 m),
/// and with them the body would be torn off at the first centimetre of crush.
pub fn running_gear_reach(length: f64, pivots: f64, axle_base: f64, buffers: f64, zone: f64) -> Option<f64> {
    let reach = 0.5 * (length - pivots - axle_base) - buffers;
    if reach <= 0.0 || reach < zone {
        None
    } else {
        Some(reach)
    }
}

/// Whether the end has anticlimbers.
pub fn anticlimber_of(definition: &EndDefinition, kind: VehicleKind) -> bool {
    definition
        .anticlimber
        .unwrap_or(definition.crash_zone.unwrap_or(kind == VehicleKind::CrashZone))
}

/// Height of the buffers above the rail \[m\]: UIC 940 to 1065 mm. Without a given one, a wagon has them at the top of
/// the range empty and lower by 125 mm fully loaded on its springs, a locomotive or a coach at 1040 mm.
pub fn buffer_height(definition: &EndDefinition, kind: VehicleKind, load_share: f64) -> f64 {
    let wagon = kind == VehicleKind::Wagon;
    let empty = definition
        .buffer_height
        .unwrap_or(if wagon { 1.065 } else { 1.040 });
    if wagon {
        // the springs of a wagon give 125 mm under its full load
        empty - 0.125 * clamp(load_share, 0.0, 1.0)
    } else {
        empty
    }
}

/// The spring curve of the two buffers of an end side by side, of the progression given, which takes in their energy
/// over the stroke.
pub fn buffer_curve(category: BufferCategory, progression: f64) -> SpringCurve {
    let buffer = category.rating();
    let progression = clamp(progression, 0.0, 0.9);
    // the energy of the curve to the end of the stroke is F_end * stroke * ((1 - p) / 2 + p / 4), of two buffers
    let end_force = 2.0 * buffer.energy / (buffer.stroke * ((1.0 - progression) / 2.0 + progression / 4.0));
    SpringCurve::new(end_force / buffer.stroke, buffer.stroke, progression)
}

/// The energy the two buffers of an end take in over their stroke, of the category given or the default of the kind, J.
pub fn buffer_capacity(definition: &EndDefinition, kind: VehicleKind) -> f64 {
    // two buffers side by side
    2.0 * definition
        .buffers
        .unwrap_or(kind.default_buffers())
        .rating()
        .energy
}
