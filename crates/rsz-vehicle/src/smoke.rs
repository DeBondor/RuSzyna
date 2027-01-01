// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/smoke.cpp, vehicle/smoke.h, vehicle/dynamic/lights.cpp (ExhaustScales)
//! The smoke of the engine of a vehicle, let out by the sources in its model: how many particles, how dark and how fast.

use rsz_physics::VehicleState;
use rsz_physics::definition::VehicleDefinition;
use rsz_physics::diesel::rows;
use rsz_vehicle_def::fiz::EngineKind;

use crate::steam;

/// What a source spawns before the engine is taken into account.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpawnRate {
    /// Particles left to spawn from the updates before.
    pub pending: f32,
    /// Particles a second.
    pub rate: f32,
    /// What the settings of the smoke multiply it by.
    pub fidelity: f32,
    /// The most the source can have.
    pub limit: f32,
}

/// How hard the engine works, which scales the rate of the source.
fn engine_load(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    if let Some(plume) = steam::plume(definition, state) {
        return plume.load;
    }
    let traction = &state.traction;
    if let Some(genset) = &definition.fiz.power.genset {
        return state.electrics.genset.smoke_load(genset);
    }
    if state.diesel.engine.spinning_up {
        // it puffs harder the faster the starter turns it
        return (traction.revolutions / 4.0) * 0.01;
    }
    let asked = rows::generator(definition, state, state.controllers.main).rpm;
    let rise = (asked - traction.revolutions) / 60.0;
    let power = traction.engine_power * 0.005;
    if state.controllers.direction_absolute == 0 || traction.motor_current == 0.0 {
        rise * 0.02 * power
    } else {
        // the more current the motors draw, the more smoke; driving backwards the current is under zero, for which the
        // original takes the root of a negative number and lets out nothing
        rise * (traction.motor_current.abs().sqrt() * 0.01) * 0.02 * power
    }
}

/// How many particles a source of a vehicle has to spawn after `dt` seconds: its steady rate and a share which grows with the
/// work of the engine. None off the tracks, from an engine the starter turns but which hasn't fired, from a generator set which
/// stands. What is over a whole particle is kept by the caller in [`SpawnRate::pending`].
pub fn spawn_count(
    definition: &VehicleDefinition,
    state: &VehicleState,
    on_tracks: bool,
    rate: &SpawnRate,
    dt: f64,
) -> f32 {
    let genset_stands = definition.fiz.power.genset.is_some() && !state.electrics.genset.active;
    if !on_tracks || state.diesel.engine.firing_countdown > 0.0 || genset_stands {
        return 0.0;
    }
    let born = f64::from(rate.rate) * dt * f64::from(rate.fidelity);
    let steady = ((f64::from(rate.pending) + born) as f32).min(rate.limit);
    ((f64::from(steady) + born * engine_load(definition, state)) as f32).min(rate.limit)
}

/// The look of the smoke of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exhaust {
    /// What the opacity of the particles is multiplied by.
    pub opacity: f32,
    /// What their speed is multiplied by.
    pub velocity: f32,
    /// How black they are in place of the colour of the source, 0 white steam, 1 soot. Only a steam locomotive tells it.
    pub darkness: Option<f32>,
}

/// The look of the smoke by the state of the engine (`ExhaustScales`). What isn't set by it stays as the source has it.
pub fn exhaust(definition: &VehicleDefinition, state: &VehicleState) -> Exhaust {
    if let Some(plume) = steam::plume(definition, state) {
        return plume.exhaust();
    }
    let mut exhaust = Exhaust {
        opacity: state.diesel.engine.fill as f32,
        velocity: 1.0,
        darkness: None,
    };
    if definition.engine() == EngineKind::DieselElectric {
        let turning = state.traction.revolutions;
        exhaust.velocity = if state.diesel.engine.spinning_up {
            0.38 * (turning / 2.0 * 0.5)
        } else {
            turning / 60.0 * 0.6 * (state.traction.engine_power * 0.03)
        } as f32;
    }
    exhaust
}

#[cfg(test)]
mod tests {
    use rsz_core::VehicleId;
    use rsz_physics::Vehicle;
    use rsz_physics::rig::Rig;
    use rsz_vehicle_def::fiz::{GeneratorPosition, Genset};

    use super::*;

    const SOURCE: SpawnRate = SpawnRate {
        pending: 0.0,
        rate: 20.0,
        fidelity: 1.0,
        limit: 100.0,
    };
    const DT: f64 = 0.1;

    fn diesel(rig: &mut Rig, genset: Option<Genset>) -> VehicleId {
        let id = rig.add_with("diesel", |fiz| {
            fiz.control.main_positions = 1;
            fiz.diesel_electric.positions = vec![
                GeneratorPosition::default(),
                GeneratorPosition {
                    rpm: 1500.0,
                    ..Default::default()
                },
            ];
            fiz.power.genset = genset;
        });
        let state = &mut rig.vehicle_mut(id).state;
        state.controllers.main = 1;
        state.controllers.direction_absolute = 0;
        state.traction.revolutions = 300.0;
        state.traction.engine_power = 400.0;
        id
    }

    fn count(vehicle: &Vehicle, on_tracks: bool, rate: &SpawnRate) -> f32 {
        spawn_count(vehicle.definition(), &vehicle.state, on_tracks, rate, DT)
    }

    #[test]
    fn a_vehicle_off_the_tracks_puffs_no_more() {
        let mut rig = Rig::new();
        let id = diesel(&mut rig, None);
        let vehicle = rig.vehicle_mut(id);
        let pending = SpawnRate {
            pending: 5.0,
            ..SOURCE
        };
        let mut check = |change: &dyn Fn(&mut VehicleState)| {
            change(&mut vehicle.state);
            assert!(count(vehicle, true, &SOURCE) >= 1.0);
            assert_eq!(count(vehicle, false, &pending), 0.0);
        };
        check(&|_| {});
        check(&|state| {
            state.controllers.direction_absolute = 1;
            state.traction.motor_current = 400.0;
        });
        check(&|state| state.traction.motor_current = -400.0);
        check(&|state| state.diesel.engine.spinning_up = true);
    }

    #[test]
    fn the_engine_adds_to_the_steady_rate() {
        let mut rig = Rig::new();
        let id = diesel(&mut rig, None);
        let vehicle = rig.vehicle_mut(id);
        vehicle.state.traction.engine_power = 0.0;
        assert!((count(vehicle, true, &SOURCE) - 2.0).abs() < 1e-5);
        vehicle.state.traction.engine_power = 400.0;
        // 1200 rpm to go: (20 * 0.02) * (400 * 0.005) of the rate on top of it
        assert!((count(vehicle, true, &SOURCE) - 2.0 * 1.8).abs() < 1e-5);
        // the faster the starting engine turns, the more it puffs
        vehicle.state.diesel.engine.spinning_up = true;
        vehicle.state.traction.revolutions = 100.0;
        let slow = count(vehicle, true, &SOURCE);
        vehicle.state.traction.revolutions = 400.0;
        assert!(count(vehicle, true, &SOURCE) > slow);
        // never more than there is room for
        vehicle.state.traction.revolutions = 1e5;
        assert_eq!(
            count(
                vehicle,
                true,
                &SpawnRate {
                    pending: 99.0,
                    ..SOURCE
                }
            ),
            100.0
        );
        // not before it fires
        vehicle.state.diesel.engine.firing_countdown = 0.5;
        assert_eq!(
            count(
                vehicle,
                true,
                &SpawnRate {
                    pending: 5.0,
                    ..SOURCE
                }
            ),
            0.0
        );
    }

    #[test]
    fn a_generator_set_puffs_only_while_it_runs() {
        let mut rig = Rig::new();
        let genset = Genset {
            power: 520.0,
            idle_revolutions: 700.0,
            max_revolutions: 1800.0,
            ..Genset::default()
        };
        let id = diesel(&mut rig, Some(genset));
        let vehicle = rig.vehicle_mut(id);
        let pending = SpawnRate {
            pending: 5.0,
            ..SOURCE
        };
        assert_eq!(count(vehicle, true, &pending), 0.0);
        vehicle.state.electrics.genset.cranking = true;
        assert_eq!(count(vehicle, true, &pending), 0.0);
        vehicle.state.electrics.genset.active = true;
        let idle = count(vehicle, true, &SOURCE);
        assert!(idle > 2.0);
        vehicle.state.electrics.genset.output = 520.0;
        assert!(count(vehicle, true, &SOURCE) > idle);
    }

    #[test]
    fn the_smoke_is_as_dark_as_the_engine_is_full() {
        let mut rig = Rig::new();
        let id = diesel(&mut rig, None);
        let vehicle = rig.vehicle_mut(id);
        vehicle.state.diesel.engine.fill = 0.25;
        assert_eq!(
            exhaust(vehicle.definition(), &vehicle.state),
            Exhaust {
                opacity: 0.25,
                velocity: 1.0,
                darkness: None
            }
        );
        let id = rig.add_with("electric", |fiz| fiz.engine.kind = EngineKind::DieselElectric);
        let vehicle = rig.vehicle_mut(id);
        vehicle.state.traction.revolutions = 600.0;
        vehicle.state.traction.engine_power = 100.0;
        assert!((exhaust(vehicle.definition(), &vehicle.state).velocity - 18.0).abs() < 1e-4);
        vehicle.state.diesel.engine.spinning_up = true;
        assert!((exhaust(vehicle.definition(), &vehicle.state).velocity - 57.0).abs() < 1e-4);
    }
}
