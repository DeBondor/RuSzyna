// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/collision.cpp
//! The energy of a hit, for the crush.

use crate::num::{max, min};
use serde::{Deserialize, Serialize};

/// Vehicles pressed onto each other past the stop of their buffers and the crush of their ends by more than this, more
/// than a hit could have taken them in a step, are inside each other: a scenery put them down overlapping. No hit the
/// crush could tell anything of, the elastic exchange handles them, m.
pub const INSIDE_MARGIN: f64 = 0.5;
/// A pair whose ends crushed within this time is still in its hit, not put down inside each other. The crush left from an
/// earlier hit doesn't count, nor does a vehicle put down against a crushed end later, s.
pub const HIT_WINDOW: f64 = 1.0;

/// The buffers of a pair in a step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ContactStep {
    /// The buffers press.
    pub pressed: bool,
    /// They are pressed all the way.
    pub solid: bool,
    /// The closing velocity at the start of the step, m/s.
    pub closing: f64,
    /// The force pressing the buffers at the start of the step, N.
    pub force: f64,
    /// How far they're pressed in, m.
    pub compression: f64,
    /// The length of the step, s.
    pub dt: f64,
}

/// The energy budget of the crush in a contact of two ends.
///
/// What a hit brings to the stop of the buffers is the kinetic energy of the relative motion of the pair there, and what
/// its buffers took in on the way (the springs of the vehicle definition, which may take less than the buffers of
/// EN 15551 would). The buffers of EN 15551 of both ends take in their capacity of it first, the crush may take only the
/// rest: `budget = 1/2 mu v^2 - max(0, capacity - absorbed)`.
///
/// Over the steps of a crush the crush done already is in neither term, so the crush of the whole hit never takes more
/// than the hit brought past the buffers. The train behind the pair pushing it on through the crush brings in more: it's
/// in the velocity the pair closes in with in the next step. The buffers take in in the stroke under way: the buffers
/// pressed and the pair closing in. Springing back they keep what they still hold, so a train pushing at a stand never
/// builds up what it feeds into their damping. The buffers pressed all the way from the start of the contact took in
/// nothing: vehicles put down inside each other, or knocked onto each other by a hit elsewhere, bring in only the kinetic
/// energy they close in with. Nor do the buffers of vehicles found inside each other in the contact ([`INSIDE_MARGIN`])
/// take in anything until they part: their springs pressed past the stop and back throw the pair about, which is no hit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ContactEnergy {
    absorbed: f64,
    crushed: f64,
    inside: bool,
}

impl ContactEnergy {
    /// The step of the pair.
    pub fn update(&mut self, step: &ContactStep) {
        if !step.pressed {
            // the buffers apart, the contact is over
            self.reset();
            return;
        }
        if step.solid || self.inside {
            // pressed all the way, the buffers take in nothing more; nor do those of vehicles inside each other
            return;
        }
        let force = max(step.force, 0.0);
        if step.closing > 0.0 {
            self.absorbed += force * step.closing * max(step.dt, 0.0);
        } else if step.closing < 0.0 {
            // springing back, they hold no more than their springs pressed in so far
            self.absorbed = min(self.absorbed, 0.5 * force * max(step.compression, 0.0));
        }
    }

    /// The vehicles of the pair are inside each other: what the buffers took in is gone, and they take in nothing more
    /// until the contact is over.
    pub fn inside(&mut self) {
        self.absorbed = 0.0;
        self.inside = true;
    }

    /// The crush of the hit took the energy \[J\].
    pub fn crushed(&mut self, work: f64) {
        self.crushed += max(work, 0.0);
    }

    /// The energy the crush may take now, closing in at the velocity \[m/s\] with the reduced mass \[kg\], the buffers of
    /// both ends taking in the capacity \[J\]; zero or less, the hit stays elastic.
    pub fn budget(&self, mass: f64, closing: f64, capacity: f64) -> f64 {
        let closing = max(closing, 0.0);
        // what the buffers of EN 15551 would still take in: the springs of the definition taking in more leave no more
        // energy past the buffers than the hit has
        0.5 * max(mass, 0.0) * closing * closing - max(0.0, capacity - self.absorbed)
    }

    /// What the buffers took in in the stroke under way, J.
    pub fn absorbed(&self) -> f64 {
        self.absorbed
    }

    /// The crush in the contact took, J.
    pub fn crush_work(&self) -> f64 {
        self.crushed
    }

    /// The contact is over.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
