// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/visual.cpp (interior light levels), vehicle/dynamic/update.cpp (updatePantograph)
//! What a vehicle of the simulation does to the air and to the light around it, in the words of the scene.

use rsz_cab::Cab;
use rsz_core::End;
use rsz_core::glam::DVec3;
use rsz_physics::VehicleState;
use rsz_scenery::Surroundings;
use rsz_sim::Simulation;
use rsz_sim::view::VehicleView;
use rsz_vehicle::animation::interior::SectionKind;
use rsz_vehicle::smoke::SpawnRate;
use rsz_vehicle_def::cab::CabPlace;

use super::shape::Names;
use crate::world::works::{
    AdapterScene, ExhaustScene, FireScene, LoadScene, SectionScene, StripScene, Works,
};

/// Particles of a source which gives one a second are counted over a second.
const ONE: SpawnRate = SpawnRate {
    pending: 0.0,
    rate: 1.0,
    fidelity: 1.0,
    limit: f32::MAX,
};

/// Changes of the current smaller than this aren't told, amperes.
const CURRENT_STEP: f64 = 5.0;

/// The works of a vehicle now. `cab` is the one somebody works in.
pub fn works(simulation: &Simulation, seen: &VehicleView<'_>, cab: Option<&Cab>, names: &mut Names) -> Works {
    let id = seen.id();
    let vehicles = simulation.vehicles();
    let Some(body) = vehicles.fleet().vehicle(id) else {
        return Works::default();
    };
    let state = &body.state;
    let vehicle = seen.vehicle();
    let exhaust = vehicles.exhaust(id).map(|exhaust| ExhaustScene {
        rate: hundredths(vehicles.smoke(id, &ONE, 1.0)),
        opacity: hundredths(exhaust.opacity),
        speed: hundredths(exhaust.velocity),
        darkness: exhaust.darkness.map(hundredths),
    });
    let has_fire = vehicle.stock.mmd.models.fire.is_some();
    let fire = has_fire.then(|| vehicles.fire(id)).flatten();
    // also of a cab somebody works in at another machine: beside them, on a seat behind or from a platform it is as bright
    let lighting = cab.map_or_else(|| simulation.lighting(id), Cab::lighting);
    let has_110v = state.electrics.low_voltage.power_110v;
    let cabs =
        [CabPlace::Middle, CabPlace::Front, CabPlace::Rear].map(|place| lighting.level(place, has_110v));
    let levels = seen.compartments();
    let sections = vehicle.stock.interior.sections().iter().zip(levels);
    let sections = sections.map(|(section, level)| {
        let level = match section.kind {
            SectionKind::Cab(number) => cabs.get(usize::from(number)).copied().unwrap_or(level).max(level),
            _ => level,
        };
        SectionScene {
            submodel: names.get(&section.name),
            level,
            is_cab: matches!(section.kind, SectionKind::Cab(_)),
        }
    });
    let arms = &state.cab.wipers.arms;
    Works {
        exhaust: exhaust.unwrap_or_default(),
        fire: fire.map(|glow| FireScene {
            brightness: hundredths(glow.brightness),
            light: hundredths(glow.brightness * glow.door),
        }),
        horn: !state.cab.horns.is_none(),
        feels_ice: {
            let physics = &simulation.rules().physics.weather;
            physics.enabled && physics.pantographs
        },
        snow: hundredths(vehicles.snow_wake(id).map_or(0.0, |wake| wake.strength)),
        strips: strips(simulation, seen, state),
        sections: sections.collect(),
        load: LoadScene {
            kind: state.load.kind.as_ref().map(|kind| names.get(&kind.name)),
            share: if state.load.capacity > 0.0 {
                hundredths((state.load.amount / state.load.capacity).clamp(0.0, 1.0))
            } else {
                1.0
            },
            offset: hundredths(vehicles.load_offset(id)),
        },
        cabs,
        wipers: arms
            .iter()
            .map(|arm| (arm.position as f32, arm.returning))
            .collect(),
        wipers_stand: !arms.is_empty() && {
            let config = &vehicle.stock.definition.fiz.wipers;
            (0..arms.len()).all(|wiper| {
                let row = usize::try_from(state.cab.wipers.selector_of(config, wiper));
                let row = row.ok().and_then(|row| config.schemes.get(row));
                row.is_none_or(|row| row.mask == 0)
            })
        },
        driven_from: if state.cab.occupied != 0 {
            state.cab.occupied.signum()
        } else {
            state.cab.active.signum()
        },
        in_tunnel: vehicle
            .track()
            .and_then(|track| simulation.network().track(track))
            .is_some_and(|track| track.surroundings == Surroundings::Tunnel),
        sign: vehicle.stock.sign.filter(|sign| sign.has_light).map(|sign| {
            let lit = vehicles.sign(id).is_some_and(|showing| showing.lit);
            (sign.submodel.index() as u32, lit)
        }),
        adapters: End::BOTH
            .into_iter()
            .filter_map(|end| {
                let (model, place) = vehicles.adapter(id, end)?;
                Some(AdapterScene {
                    model: names.get(model),
                    place: seen.pose.to_local(place),
                })
            })
            .collect(),
    }
}

/// So that a value which trembles isn't another one in every frame.
pub(super) fn hundredths(value: f32) -> f32 {
    (value * 100.0).round() / 100.0
}

/// The current a vehicle takes from the wire, amperes (`CatenaryCurrent`, but for the braking factor of motors with coils).
fn current(state: &VehicleState) -> f64 {
    let traction = &state.traction;
    let on_resistors = state.air.brakes.electrodynamic.on && traction.resistors_on;
    let drawn = if on_resistors {
        0.0
    } else {
        traction.total_current.abs()
    };
    drawn + traction.line_current
}

fn strips(simulation: &Simulation, seen: &VehicleView<'_>, state: &VehicleState) -> Vec<StripScene> {
    let vehicle = seen.vehicle();
    let pantographs = &state.electrics.pantographs;
    let measures = &vehicle.stock.parts.pantographs;
    let arms = &vehicle.state.moves.pantographs;
    let mut strips: Vec<StripScene> = measures
        .iter()
        .zip(arms)
        .zip(&vehicle.state.contacts)
        .enumerate()
        .map(|(number, ((measures, arms), contact))| {
            let end = if number & 1 == 0 { End::Front } else { End::Rear };
            let touching =
                contact.wire.is_some() && pantographs[end].active && arms.at_wire() && !arms.is_broken();
            let wire = contact.wire.filter(|_| touching).map(|id| {
                let supply = simulation
                    .wires()
                    .wire(id)
                    .and_then(|wire| wire.section.or(wire.fed_by));
                (id.0, supply.map(|supply| supply.0))
            });
            StripScene {
                place: measures.place + DVec3::Y * if touching { arms.wire } else { arms.height },
                touching,
                current: 0.0,
                wire,
                arc: contact.arc,
            }
        })
        .collect();
    let on_wire = strips.iter().filter(|strip| strip.touching).count();
    if on_wire > 0 {
        let share = current(state).abs() / on_wire as f64;
        let share = (share / CURRENT_STEP).round() * CURRENT_STEP;
        for strip in strips.iter_mut().filter(|strip| strip.touching) {
            strip.current = share;
        }
    }
    strips
}
