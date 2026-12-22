// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp (coupler_physics_parameters)
//! The parameters of the coupling of a vehicle end from the few figures the vehicle definitions give of it.

use super::{EndParameters, LinkStrength, SpringCurve};
use crate::num::{clamp, max, min};
use serde::{Deserialize, Serialize};

/// The damping of the coupling, to the sum of the strengths of its springs.
const COUPLER_TUNE: f64 = 0.1;

/// The kind of the coupler of a vehicle end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CouplerType {
    /// None set up.
    #[default]
    None,
    /// The joint of two sections of one vehicle.
    Articulated,
    Bare,
    Chain,
    Screw,
    Automatic,
}

impl CouplerType {
    /// The play of a coupling as made \[m\]: a screw coupling is tightened so that the buffers touch, the knuckles of an
    /// automatic coupler have about a centimetre between them, a chain hangs loose.
    pub fn default_slack(self) -> f64 {
        match self {
            CouplerType::Automatic => 0.005,
            CouplerType::Chain => 0.05,
            _ => 0.0,
        }
    }
}

/// The figures of a coupler which every vehicle definition has (`BuffCoupl`), in SI units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rating {
    pub kind: CouplerType,
    /// Stiffness of the buffers, N/m (`kB`).
    pub buffer_stiffness: f64,
    /// Travel of the buffers, m (`DmaxB`).
    pub buffer_travel: f64,
    /// Strength of the buffers, N (`FmaxB`).
    pub buffer_force: f64,
    /// Stiffness of the draw gear, N/m (`kC`).
    pub draw_stiffness: f64,
    /// Travel of the draw gear, m (`DmaxC`).
    pub draw_travel: f64,
    /// Rated breaking force of the coupling, N (`FmaxC`).
    pub draw_force: f64,
    /// Damping (`beta`).
    pub beta: f64,
}

/// What a vehicle definition may give of its coupler besides, in SI units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EndOverrides {
    /// Play of the coupling of this end, m; negative for a screw coupling tightened to press the buffers in (`Slack`).
    pub slack: Option<f64>,
    /// Progression of the buffers (`ProgB`).
    pub buffers_progression: Option<f64>,
    /// Progression of the draw gear (`ProgC`).
    pub draw_gear_progression: Option<f64>,
    /// Force of the unloading curve of the buffers to that of the loading one (`UnloadB`).
    pub buffers_unloading: Option<f64>,
    /// The same of the draw gear (`UnloadC`).
    pub draw_gear_unloading: Option<f64>,
    /// The force past which the link stretches for good, N (`FyieldC`).
    pub yield_force: Option<f64>,
    /// The elongation at which it breaks, m (`DbreakC`).
    pub breaking_elongation: Option<f64>,
    /// Stiffness of the steel parts past the travel of the springs, N/m (`kL`).
    pub link_stiffness: Option<f64>,
    /// The force the buffers give under, N (`FcrushB`).
    pub crush_force: Option<f64>,
    /// Coefficient of restitution of a hit on the springs gone solid (`RestitutionSolid`).
    pub solid_restitution: Option<f64>,
}

impl EndParameters {
    /// The parameters of the end, without the scatter of the strength as made ([`LinkStrength::scaled`] by
    /// [`super::strength_scatter`]).
    pub fn from_rating(rating: &Rating, given: &EndOverrides) -> Self {
        // a force or a stiffness of 0 or less counts as not given
        let positive = |value: Option<f64>, default: f64| value.filter(|v| *v > 0.0).unwrap_or(default);
        // only a screw coupling can be tightened to press the buffers in, and not past their travel
        let tightest = if rating.kind == CouplerType::Screw {
            -rating.buffer_travel
        } else {
            0.0
        };
        // the legacy model sprang back at beta of the force it was loaded with
        let unloading = if rating.beta > 0.0 && rating.beta < 1.0 {
            rating.beta
        } else {
            0.5
        };
        let ultimate = max(rating.draw_force, 1.0);
        let yield_force = min(positive(given.yield_force, 0.8 * ultimate), ultimate);
        let elongation = max(given.breaking_elongation.unwrap_or(0.02), 0.001);
        Self {
            buffers: SpringCurve::new(
                rating.buffer_stiffness,
                rating.buffer_travel,
                clamp(given.buffers_progression.unwrap_or(0.5), 0.0, 0.9),
            ),
            draw_gear: SpringCurve::new(
                rating.draw_stiffness,
                rating.draw_travel,
                clamp(given.draw_gear_progression.unwrap_or(0.3), 0.0, 0.9),
            ),
            slack: max(given.slack.unwrap_or(rating.kind.default_slack()), tightest),
            buffers_unloading: clamp(given.buffers_unloading.unwrap_or(unloading), 0.05, 1.0),
            draw_gear_unloading: clamp(given.draw_gear_unloading.unwrap_or(unloading), 0.05, 1.0),
            // as much as the legacy model had
            damping: COUPLER_TUNE * (rating.draw_force + rating.buffer_force) * max(rating.beta, 0.0),
            // the steel parts give a few millimetres under the rated force
            link_stiffness: positive(given.link_stiffness, ultimate / 0.003),
            crush_force: positive(
                given.crush_force,
                2.5 * max(rating.buffer_force, rating.draw_force),
            ),
            solid_restitution: clamp(given.solid_restitution.unwrap_or(0.2), 0.05, 0.95),
            link: LinkStrength {
                yield_force,
                ultimate,
                hardening: max((ultimate - yield_force) / elongation, 1.0),
                breakable: rating.kind != CouplerType::Articulated,
            },
        }
    }
}
