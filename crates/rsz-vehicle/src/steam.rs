// SPDX-License-Identifier: MPL-2.0
//! What a steam locomotive with the figures of its engine shows of itself: the smoke out of its chimney, its fire, and its cranks and beats on a
//! machine which only shows it. The original has no such locomotives.

use std::f64::consts::{FRAC_PI_2, TAU};

use rsz_physics::VehicleState;
use rsz_physics::definition::VehicleDefinition;
use rsz_physics::diesel::steam::SteamReadings;

use crate::smoke::Exhaust;

/// Steam chests under this pressure \[bar\] give no beat: the locomotive drifts.
const DRIFTS: f64 = 0.1;
/// Things begin to glow at this temperature (the point of Draper, 798 K), and the gases of a fire at hard work are as hot as the second
/// one \[degrees C\].
const GLOWS: f64 = 525.0;
const BRIGHT: f64 = 1100.0;

/// How much comes out of the chimney of a steam locomotive, and how it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plume {
    /// The steam by the most its injectors can give the boiler back, which is about the most it can make: 0 standing, some 0.5 at
    /// hard work.
    pub load: f64,
    /// How much of what comes out can be seen, 0 to 1: the share of the steam, and the soot in the gases of the fire.
    pub density: f64,
    /// How black it is, 0 to 1: white steam alone is 0.
    pub darkness: f64,
}

/// What a steam locomotive lets out of its chimney now. None for any other vehicle.
pub fn plume(definition: &VehicleDefinition, state: &VehicleState) -> Option<Plume> {
    let feed = &definition.steam.as_ref()?.parameters().auxiliaries.injector_flow;
    let readings = state.diesel.steam.as_ref()?.readings;
    let (steam, gas) = (readings.chimney_steam.max(0.0), readings.chimney_gas.max(0.0));
    let out = steam + gas;
    if out <= 0.0 {
        return Some(Plume::default());
    }
    let most: f64 = feed.iter().sum();
    let (white, black) = (steam / out, readings.smoke.clamp(0.0, 1.0) * gas / out);
    let density = white + black;
    Some(Plume {
        load: if most > 0.0 { steam / most } else { 0.0 },
        density,
        darkness: if density > 0.0 { black / density } else { 0.0 },
    })
}

impl Plume {
    /// The same for the sources of smoke in the models: the harder the blast, the faster.
    pub(crate) fn exhaust(&self) -> Exhaust {
        Exhaust {
            opacity: self.density as f32,
            velocity: (1.0 + self.load) as f32,
            darkness: Some(self.darkness as f32),
        }
    }
}

/// The fire of a steam locomotive as it is seen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glow {
    /// How brightly it glows, 0 to 1.
    pub brightness: f32,
    /// How far the firehole door is open, 0 to 1: so much of its light gets into the cab.
    pub door: f32,
}

/// How the fire of a steam locomotive glows. None for any other vehicle.
pub fn glow(definition: &VehicleDefinition, state: &VehicleState) -> Option<Glow> {
    definition.steam.as_ref()?;
    let fire = state.diesel.steam.as_ref()?.readings.fire_temperature;
    Some(Glow {
        brightness: ((fire - GLOWS) / (BRIGHT - GLOWS)).clamp(0.0, 1.0) as f32,
        door: state.diesel.steam_controls.firehole_door.clamp(0.0, 1.0) as f32,
    })
}

/// Turns the cranks of a locomotive another machine moves, by the revolutions of its wheels, and counts its beats: one at each
/// quarter of a turn, as long as there is steam in the chests.
pub(crate) fn turn_cranks(state: &mut VehicleState, time: f64) {
    let traction = &mut state.traction;
    let before = traction.crank_angle;
    let after = before + TAU * traction.revolutions * time;
    if !after.is_finite() {
        return;
    }
    traction.crank_angle = after.rem_euclid(TAU);
    let quarters = |angle: f64| (angle / FRAC_PI_2).floor();
    if let Some(steam) = &mut state.diesel.steam {
        let readings: &mut SteamReadings = &mut steam.readings;
        if readings.chest_pressure > DRIFTS {
            let beats = (quarters(after) - quarters(before)).abs() as u32;
            readings.beats = readings.beats.wrapping_add(beats);
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::VehicleId;
    use rsz_physics::rig::Rig;
    use rsz_vehicle_def::fiz::{EngineKind, Steam};

    use super::*;
    use crate::smoke::{self, SpawnRate};

    fn locomotive() -> (Rig, VehicleId) {
        let mut rig = Rig::new();
        let id = rig.add_with("steam", |fiz| {
            fiz.engine.kind = EngineKind::SteamEngine;
            fiz.body.power = 1000.0;
            fiz.steam = Some(Box::new(Steam::default()));
        });
        (rig, id)
    }

    #[test]
    fn hard_work_gives_a_thick_plume_and_a_cold_boiler_none() {
        let (mut rig, id) = locomotive();
        let seen = |rig: &mut Rig, readings: SteamReadings| {
            let vehicle = rig.vehicle_mut(id);
            vehicle.state.diesel.steam.as_mut().unwrap().readings = readings;
            let one = SpawnRate {
                rate: 20.0,
                fidelity: 1.0,
                limit: 100.0,
                ..SpawnRate::default()
            };
            let (definition, state) = (vehicle.definition(), &vehicle.state);
            (
                plume(definition, state).unwrap(),
                smoke::exhaust(definition, state),
                smoke::spawn_count(definition, state, true, &one, 0.1),
            )
        };
        let (plume, exhaust, _) = seen(&mut rig, SteamReadings::default());
        assert_eq!((plume, exhaust.opacity), (Plume::default(), 0.0));
        // the document at 60 km/h and 40 % and a locomotive which stands with a clean fire
        let hard = SteamReadings {
            chimney_steam: 3.8,
            chimney_gas: 8.9,
            smoke: 0.5,
            ..SteamReadings::default()
        };
        let quiet = SteamReadings {
            chimney_steam: 0.1,
            chimney_gas: 1.0,
            ..SteamReadings::default()
        };
        let (hard, thick, many) = seen(&mut rig, hard);
        let (quiet, thin, few) = seen(&mut rig, quiet);
        assert!((0.3..0.7).contains(&hard.load), "{hard:?}");
        assert!(hard.density > 5.0 * quiet.density && quiet.darkness == 0.0);
        assert!((hard.darkness - 0.54).abs() < 0.01, "{hard:?}");
        assert_eq!(thick.darkness, Some(hard.darkness as f32));
        assert!(thick.opacity > thin.opacity && thick.velocity > thin.velocity);
        // two particles in the time by the rate of the source, and more with the blast
        assert!((f64::from(few) - 2.0 * (1.0 + quiet.load)).abs() < 1e-4);
        assert!((f64::from(many) - 2.0 * (1.0 + hard.load)).abs() < 1e-4);
    }

    #[test]
    fn a_hot_fire_glows_and_its_light_gets_out_by_the_door() {
        let (mut rig, id) = locomotive();
        let mut seen = |temperature: f64, door: f64| {
            let vehicle = rig.vehicle_mut(id);
            let steam = vehicle.state.diesel.steam.as_mut().unwrap();
            steam.readings.fire_temperature = temperature;
            vehicle.state.diesel.steam_controls.firehole_door = door;
            glow(vehicle.definition(), &vehicle.state).unwrap()
        };
        assert_eq!(
            seen(20.0, 1.0),
            Glow {
                brightness: 0.0,
                door: 1.0
            }
        );
        let (low, hot) = (seen(800.0, 0.0), seen(1044.0, 0.5));
        assert!(0.4 < low.brightness && low.brightness < hot.brightness && hot.brightness < 1.0);
        assert_eq!((low.door, hot.door), (0.0, 0.5));
        let other = rig.add_with("other", |fiz| fiz.engine.kind = EngineKind::SteamEngine);
        let vehicle = rig.vehicle_mut(other);
        assert_eq!(glow(vehicle.definition(), &vehicle.state), None);
        assert_eq!(
            smoke::exhaust(vehicle.definition(), &vehicle.state).darkness,
            None
        );
    }

    #[test]
    fn shown_elsewhere_its_cranks_turn_with_its_wheels_and_beat_four_times_a_turn() {
        let (mut rig, id) = locomotive();
        let state = &mut rig.vehicle_mut(id).state;
        state.traction.crank_angle = 0.1;
        let run = |state: &mut VehicleState, revolutions: f64| {
            state.traction.revolutions = revolutions;
            (0..100).for_each(|_| turn_cranks(state, 0.02));
            state.diesel.steam.as_ref().unwrap().readings.beats
        };
        assert_eq!(run(state, 2.5), 0, "drifting");
        assert!((state.traction.crank_angle - 0.1).abs() < 1e-9);
        state.diesel.steam.as_mut().unwrap().readings.chest_pressure = 8.0;
        assert_eq!(run(state, 2.5), 20);
        assert_eq!(run(state, -2.5), 40, "backwards too");
        assert_eq!(run(state, 0.0), 40);
    }
}
