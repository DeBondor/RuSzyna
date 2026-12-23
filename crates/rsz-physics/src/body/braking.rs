// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (BrakeForce, BrakeForceR, BrakeForceP)
//! The force of the brakes at the wheels, from the pressure in the cylinders.

use rsz_brakes::{BrakeDelays, BrakeMaterial, BrakeSystem, FrictionPair, LocalBrakeKind};
use rsz_dynamics::weather;
use rsz_vehicle_def::fiz::{DynamicBrakeKind, TrainKind};

use crate::air::levers::{local_brake_ratio, manual_brake_ratio};
use crate::definition::VehicleDefinition;
use crate::state::VehicleState;

/// The material of the shoes as the weather knows it.
pub(super) fn weather_material(material: BrakeMaterial) -> weather::BrakeMaterial {
    match material {
        BrakeMaterial::CastIron => weather::BrakeMaterial::CastIron,
        BrakeMaterial::Composite => weather::BrakeMaterial::Composite,
        BrakeMaterial::Disc => weather::BrakeMaterial::Disc,
    }
}

/// The force of the pistons on the rods for a pressure in the cylinders \[kN\], less that of the springs.
fn rod_force(definition: &VehicleDefinition, state: &VehicleState, pressure: f64) -> f64 {
    let brakes = &definition.fiz.brakes;
    (pressure * brakes.pressure_to_force - brakes.cylinders.spring_force) * state.air.brakes.lever_ratio
        - brakes.cylinders.slack_adjuster_force
}

/// The force of the brakes at the wheels \[N\], without a direction (`BrakeForce`). It works out the force of the shoes with
/// the hysteresis of the rods on the way.
pub fn brake_force(definition: &VehicleDefinition, state: &mut VehicleState) -> f64 {
    let fiz = &definition.fiz.brakes;
    let mut force = match definition.brakes.local {
        LocalBrakeKind::Manual => fiz.max_force * manual_brake_ratio(state),
        LocalBrakeKind::Hydraulic => fiz.max_force * local_brake_ratio(definition, state),
        LocalBrakeKind::None | LocalBrakeKind::Pneumatic => 0.0,
    };
    if fiz.hand_brake {
        force = fiz.max_force * manual_brake_ratio(state);
    }
    // the spring brake of a vehicle prepared for hauling is released by hand: no force, whatever its cylinder has
    let spring = &state.air.brakes.spring;
    if spring.ready && !state.cab.pullee_mode {
        let short = (fiz.spring.min_force_pressure - spring.cylinder.pressure()).max(0.0);
        force += short * fiz.spring.max_force;
    }

    // the friction in the rods: they give less than the pistons press while the pressure rises, more while it falls
    let rods = rod_force(definition, state, state.air.brakes.cylinder_pressure);
    let efficiency = fiz.cylinders.rigging_efficiency;
    let shoes = &mut state.body.forces.shoes;
    if rods * efficiency > *shoes {
        *shoes = rods * efficiency;
    } else if rods * (2.0 - efficiency) < *shoes {
        *shoes = rods * (2.0 - efficiency);
    }
    let shoes = *shoes;
    state.body.forces.shoe_friction = rods;

    let axles = definition.fiz.wheels.axles;
    let blocks = axles.saturating_mul(fiz.blocks_per_axle);
    if blocks > 0 {
        if shoes > 0.0 {
            force += shoes;
        }
        // on one shoe
        force *= f64::from(fiz.cylinders.count) / (f64::from(axles) * f64::from(fiz.blocks_per_axle));
    }
    let brakes = &mut state.air.brakes;
    brakes.unit_force = match definition.brakes.system {
        BrakeSystem::Pneumatic | BrakeSystem::ElectroPneumatic => {
            let friction = brakes
                .distributor
                .base()
                .friction_coefficient(state.body.speed, force);
            state.body.forces.shoe_friction = friction;
            friction * force * 1000.0
        }
        BrakeSystem::Individual => force * 1000.0,
    };
    brakes.unit_force * f64::from(axles) * f64::from(fiz.blocks_per_axle.max(1))
}

/// The force the brakes would have at a pressure in the cylinders \[bar\] and a speed \[km/h\], in N (`BrakeForceP`).
pub fn force_at_pressure(
    definition: &VehicleDefinition,
    state: &VehicleState,
    pressure: f64,
    speed: f64,
) -> f64 {
    let fiz = &definition.fiz.brakes;
    let shoes = f64::from(
        definition
            .fiz
            .wheels
            .axles
            .saturating_mul(fiz.blocks_per_axle.max(1)),
    );
    let mut force = rod_force(definition, state, pressure) * fiz.cylinders.rigging_efficiency;
    force *= f64::from(fiz.cylinders.count) / shoes;
    state
        .air
        .brakes
        .distributor
        .base()
        .friction_coefficient(speed, force)
        * force
        * shoes
        * 1000.0
}

/// The force the brakes would have for a braking of `ratio` \[0 to 1\] by the pipe, at a speed \[km/h\], in N
/// (`BrakeForceR`). What the drivers reckon the braking distance by.
pub fn force_at_ratio(definition: &VehicleDefinition, state: &VehicleState, ratio: f64, speed: f64) -> f64 {
    let fiz = &definition.fiz.brakes;
    let brakes = &state.air.brakes;
    let highest = &fiz.max_cylinder_pressure;
    let mut ratio = brakes.distributor.brake_ratio(ratio);
    let pressure = if fiz.max_pressure_mass > 2.0 {
        // the brake weighs the load
        let empty = definition.fiz.body.empty_mass;
        let loaded = (state.body.mass.total - empty) / (fiz.max_pressure_mass - empty);
        highest.tare + (highest.loaded - highest.tare) * loaded.min(1.0)
    } else if highest.tare > 0.1 {
        match brakes.load_setting {
            0 => highest.local,
            1 => highest.tare,
            2 => highest.medium,
            _ => highest.loaded,
        }
    } else {
        if fiz.dynamic.kind == DynamicBrakeKind::Automatic {
            ratio += (1.5 - ratio) * (state.body.speed * 0.02).min(1.0);
        }
        let cast_iron = !matches!(
            definition.brakes.friction,
            FrictionPair::Cosid | FrictionPair::Disc1 | FrictionPair::Disc2
        );
        if brakes.delay_setting.contains(BrakeDelays::R) && cast_iron && definition.power() < 1.0 {
            ratio *= brakes.distributor.rapid_ratio(speed);
        }
        if definition.train_kind() == TrainKind::Dmu && speed < 30.0 {
            ratio -= 0.3;
        }
        highest.loaded
    };
    force_at_pressure(definition, state, pressure * ratio, speed)
}
