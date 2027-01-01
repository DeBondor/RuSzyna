// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/universalpositions.h, vehicle/universalpositions.cpp
//! The positions of the universal controller (the rows of `UCList:`) the computer goes to. It stays out of the one of the
//! emergency brake (`UniCtrlEmergency`); a vehicle without that has all the rows to choose from.

use rsz_physics::VehicleCommand as C;
use rsz_physics::VehicleDefinition;
use rsz_physics::controllers::positions::{no_power, universal_emergency_positions};
use rsz_physics::controllers::rows;

use crate::driver::Driver;
use crate::scene::Scene;

/// A row which lowers the demand does it faster than this \[1/s\], one which keeps it slower.
const LOWERS: f64 = 0.01;

/// The full service braking (`FullBrake`).
pub(crate) fn full_brake(definition: &VehicleDefinition) -> i32 {
    universal_emergency_positions(definition)
}

/// The highest position the test holds for, of those the computer may go to.
fn highest(definition: &VehicleDefinition, test: impl Fn(f64, f64) -> bool) -> Option<i32> {
    let last = definition.fiz.control.main_positions;
    (universal_emergency_positions(definition)..=last)
        .rev()
        .find(|position| {
            let row = rows::universal(definition, *position);
            test(row.target, row.speed_down)
        })
}

/// Where the drive of a diesel railcar goes down (`PowerDown`).
pub(crate) fn power_down(definition: &VehicleDefinition) -> i32 {
    highest(definition, |target, down| target <= 0.0 && down > LOWERS)
        .unwrap_or_else(|| universal_emergency_positions(definition))
}

/// Where it goes down fast, one position lower (`PowerDownFast`).
pub(crate) fn power_down_fast(definition: &VehicleDefinition) -> i32 {
    (power_down(definition) - 1).max(universal_emergency_positions(definition))
}

/// Where it stays as it is (`PowerHold`).
pub(crate) fn power_hold(definition: &VehicleDefinition) -> i32 {
    // the last but one should hold, a working guess of the original
    highest(definition, |target, down| target <= 0.0 && down < LOWERS)
        .unwrap_or(definition.fiz.control.main_positions - 1)
}

/// Where the power of a diesel-electric stays (`PowerSettling`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Settling {
    /// It stays there.
    pub keep: i32,
    /// It goes down there.
    pub down: i32,
}

pub(crate) fn power_settling(definition: &VehicleDefinition) -> Settling {
    let lowest = universal_emergency_positions(definition);
    let mut settling = Settling {
        keep: lowest,
        down: lowest,
    };
    for position in (lowest..=definition.fiz.control.main_positions).rev() {
        let row = rows::universal(definition, position);
        if row.target > 0.0 {
            continue;
        }
        if row.speed_down == 0.0 {
            settling.keep = position;
        }
        if row.speed_down > LOWERS {
            settling.down = position;
            break;
        }
    }
    settling
}

/// The position he leaves the controller of any vehicle at with the power off: 0, but for a vehicle whose first position is
/// the emergency brake (`PowerOff`).
pub(crate) fn power_off(definition: &VehicleDefinition) -> i32 {
    if universal_emergency_positions(definition) > 0 {
        no_power(definition)
    } else {
        0
    }
}

impl Driver {
    fn main_and_off(&self, scene: &Scene<'_, '_>) -> (i32, i32) {
        scene.body(self.controlling).map_or((0, 0), |motors| {
            (motors.state.controllers.main, power_off(motors.definition))
        })
    }

    /// The controller down to that position, notch by notch; a braking one under it stays as it is (`SwitchPowerOff`).
    pub(crate) fn switch_power_off(&self, scene: &mut Scene<'_, '_>) {
        loop {
            let (main, off) = self.main_and_off(scene);
            if main <= off || !scene.command(self.controlling, C::DecMainCtrl { speed: 1 }) {
                return;
            }
        }
    }

    /// The controller down by so much as `DecMainCtrl` takes it, but not under that position; whether it moved (`StepDown`).
    pub(crate) fn step_down(&self, scene: &mut Scene<'_, '_>, speed: i32) -> bool {
        let (main, off) = self.main_and_off(scene);
        if off == 0 {
            return scene.command(self.controlling, C::DecMainCtrl { speed });
        }
        if main <= off {
            // he repeats the step until it does nothing
            return false;
        }
        let moved = scene.command(self.controlling, C::DecMainCtrl { speed });
        // a fast step may go too far
        self.up_to_power_off(scene);
        moved
    }

    /// From the braking positions of a controller with the emergency brake up to the one without power.
    pub(crate) fn up_to_power_off(&self, scene: &mut Scene<'_, '_>) {
        loop {
            let (main, off) = self.main_and_off(scene);
            if main >= off || !scene.command(self.controlling, C::IncMainCtrl { speed: 1 }) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::VehicleId;
    use rsz_vehicle_def::fiz::{EimController, EngineKind, FizDef, UniversalEmergency, UniversalPosition};

    use super::*;
    use crate::testing::{Yard, track};

    /// A railcar with this table, its first position the emergency brake or not.
    fn railcar(rows: &[(f64, f64)], emergency: bool) -> impl Fn(&mut FizDef) + '_ {
        move |fiz| {
            fiz.engine.kind = EngineKind::DieselEngine;
            let control = &mut fiz.control;
            control.eim_controller = EimController::List;
            control.main_positions = rows.len() as i32 - 1;
            if emergency {
                control.universal.emergency = UniversalEmergency::BrakePipe;
            }
            control.universal.positions = rows
                .iter()
                .map(|(target, speed_down)| UniversalPosition {
                    target: *target,
                    speed_down: *speed_down,
                    max: target.max(0.0),
                    ..UniversalPosition::default()
                })
                .collect();
        }
    }

    fn definition(rows: &[(f64, f64)], emergency: bool) -> VehicleDefinition {
        let mut fiz = rsz_physics::rig::wagon();
        railcar(rows, emergency)(&mut fiz);
        VehicleDefinition::clone(&VehicleDefinition::new("railcar", fiz).expect("a definition"))
    }

    /// What he chose before there was the emergency brake, as the original's driver had it: fast is one under down.
    fn before(rows: &[(f64, f64)]) -> [i32; 5] {
        let last = rows.len() as i32 - 1;
        let find = |test: fn(f64, f64) -> bool| {
            let at = rows.iter().rposition(|row| row.0 <= 0.0 && test(row.0, row.1));
            at.map(|at| at as i32)
        };
        let down = find(|_, down| down > 0.01).unwrap_or(0);
        let mut keep = 0;
        for (position, row) in (0..).zip(rows).skip(down as usize) {
            // the lowest one over where it goes down
            if row.0 <= 0.0 && row.1 == 0.0 {
                keep = position;
                break;
            }
        }
        let hold = find(|_, down| down < 0.01).unwrap_or(last - 1);
        [down, (down - 1).max(0), hold, keep, down]
    }

    fn chosen(definition: &VehicleDefinition) -> [i32; 5] {
        let settling = power_settling(definition);
        [
            power_down(definition),
            power_down_fast(definition),
            power_hold(definition),
            settling.keep,
            settling.down,
        ]
    }

    /// Every table of up to four rows of the kinds the choices tell apart.
    #[test]
    fn he_goes_where_he_went_before_and_never_to_the_emergency_brake() {
        let kinds: Vec<(f64, f64)> = [-1.0, 0.0, 1.0]
            .into_iter()
            .flat_map(|target| [0.0, 0.005, 0.01, 0.25].map(|down| (target, down)))
            .collect();
        let none = [(0.0, 0.0); 4];
        let (mut plain, mut fitted) = (definition(&none, false), definition(&none, true));
        assert_eq!((full_brake(&plain), full_brake(&fitted)), (0, 1));
        let mut tables = 0;
        for length in 1..=4_u32 {
            for number in 0..kinds.len().pow(length) {
                let mut rest = number;
                let rows: Vec<_> = (0..length)
                    .map(|_| {
                        let kind = kinds[rest % kinds.len()];
                        rest /= kinds.len();
                        kind
                    })
                    .collect();
                for definition in [&mut plain, &mut fitted] {
                    let control = &mut definition.fiz.control;
                    control.main_positions = length as i32 - 1;
                    for (row, (target, down)) in control.universal.positions.iter_mut().zip(&rows) {
                        (row.target, row.speed_down) = (*target, *down);
                    }
                }
                tables += 1;
                assert_eq!(chosen(&plain), before(&rows), "{rows:?}");
                // that brake needs a position without power over it, and one which gives it
                if length > 2 {
                    assert!(chosen(&fitted).iter().all(|position| *position >= 1), "{rows:?}");
                }
            }
        }
        assert_eq!(tables, 12 + 144 + 1728 + 20736);
    }

    /// The emergency brake, a braking position, two without power, one which drives.
    const ROWS: [(f64, f64); 5] = [(-1.0, 1.0), (-1.0, 0.5), (0.0, 0.3), (0.0, 0.0), (1.0, 0.0)];

    fn occupied(emergency: bool) -> (Yard, VehicleId) {
        let mut yard = Yard::new(&track("line", 0.0, 2000.0, ""));
        let id = yard.put("railcar", "line", 500.0, |fiz| {
            railcar(&ROWS, emergency)(fiz);
            fiz.control.universal.no_power_position = 3;
        });
        yard.man(id, false);
        (yard, id)
    }

    fn main(yard: &Yard, id: VehicleId) -> i32 {
        let fleet = yard.vehicles.fleet();
        fleet.vehicle(id).expect("there").state.controllers.main
    }

    #[test]
    fn taking_the_power_off_he_leaves_the_controller_out_of_the_emergency_brake() {
        for speed in 0..=3 {
            for position in 0..=4 {
                let set = C::SetMainCtrlPos { position };
                // the emergency brake isn't there: as far down as the command goes
                let (mut yard, id) = occupied(false);
                yard.with(id, |_, scene| {
                    scene.command(id, set.clone());
                    scene.command(id, C::DecMainCtrl { speed })
                });
                let lower = main(&yard, id);
                let moved = yard.with(id, |driver, scene| {
                    scene.command(id, set.clone());
                    driver.step_down(scene, speed)
                });
                assert_eq!((main(&yard, id), moved), (lower, lower != position));
                yard.with(id, |driver, scene| {
                    scene.command(id, set.clone());
                    driver.switch_power_off(scene);
                });
                assert_eq!(main(&yard, id), 0);

                let (mut yard, id) = occupied(true);
                let moved = yard.with(id, |driver, scene| {
                    scene.command(id, set.clone());
                    driver.step_down(scene, speed)
                });
                // a braking position stays
                let wanted = lower.max(position.min(3));
                assert_eq!((main(&yard, id), moved), (wanted, wanted != position));
                yard.with(id, |driver, scene| {
                    scene.command(id, set);
                    driver.switch_power_off(scene);
                });
                assert_eq!(main(&yard, id), position.min(3));
            }
        }
    }
}
