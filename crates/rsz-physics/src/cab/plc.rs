// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (ComputeMovement), scripting/ladderlogic.h (basic_controller)
//! The programmable controller of a vehicle (`m_plc`), behind a trait, so that the physics knows no interpreter. That of the
//! original's ladder logic is `rsz_script::ladder::Controller`.
//!
//! The original steps the controller of every vehicle but never loads a program into one, nor connects its elements with
//! anything. So no vehicle has one here unless whoever puts it down gives it one ([`crate::Vehicle::set_plc`]), and which
//! elements are which switches of the vehicle is up to the implementation.

use std::fmt::Debug;

use crate::fleet::{Own, Turn};

/// A program which runs in a vehicle.
pub trait Plc: Debug + Send + Sync {
    /// One cycle of the program: it may read the vehicle and work its switches. Called in every step, after the doors and
    /// before the power goes along the train (`m_plc.update`).
    fn update(&mut self, vehicle: Own<'_>, dt: f64);

    /// The same program in the same state, for a copy of the vehicle.
    fn duplicate(&self) -> Box<dyn Plc>;
}

/// The place of the controller in a vehicle.
#[derive(Debug, Default)]
pub(crate) struct PlcSlot(pub(crate) Option<Box<dyn Plc>>);

impl Clone for PlcSlot {
    fn clone(&self) -> Self {
        Self(self.0.as_ref().map(|plc| plc.duplicate()))
    }
}

/// What a program keeps to itself can't be compared: two vehicles differ in it if only one has a program.
impl PartialEq for PlcSlot {
    fn eq(&self, other: &Self) -> bool {
        self.0.is_some() == other.0.is_some()
    }
}

/// Runs the program of the vehicle, if it has one.
pub(crate) fn update_plc(turn: &mut Turn<'_, '_>, dt: f64) {
    if !turn.vehicle().has_plc() {
        return;
    }
    let (id, settings) = (turn.id(), turn.settings());
    if let Some(vehicle) = turn.group_mut().iter_mut().find(|vehicle| vehicle.id() == id) {
        vehicle.run_plc(settings, dt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::Rig;

    /// Switches the radio of the wagon on after a while.
    #[derive(Clone, Debug, Default)]
    struct Timer {
        elapsed: f64,
    }

    impl Plc for Timer {
        fn update(&mut self, vehicle: Own<'_>, dt: f64) {
            self.elapsed += dt;
            vehicle.state.cab.radio = self.elapsed > 0.5;
        }

        fn duplicate(&self) -> Box<dyn Plc> {
            Box::new(self.clone())
        }
    }

    #[test]
    fn a_program_runs_in_every_step_of_its_vehicle_only() {
        let mut rig = Rig::new();
        let [first, second] = ["first", "second"].map(|name| rig.add_with(name, |_| {}));
        for id in [first, second] {
            rig.vehicle_mut(id).state.cab.radio = false;
        }
        rig.vehicle_mut(second).set_plc(Some(Box::new(Timer::default())));
        assert!(!rig.vehicle_mut(first).has_plc());
        rig.run(0.4);
        assert!(!rig.state(second).cab.radio);
        // a copy goes on from where the program is
        let copy = rig.vehicle_mut(second).clone();
        assert_eq!(&copy, rig.vehicle_mut(second));
        rig.run(0.2);
        assert!(rig.state(second).cab.radio);
        assert!(!rig.state(first).cab.radio);
        rig.vehicle_mut(second).set_plc(None);
        assert!(!rig.vehicle_mut(second).has_plc());
    }
}
