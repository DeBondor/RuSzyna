// SPDX-License-Identifier: MPL-2.0
//! A vehicle made in code, whose parts are worked by hand.

use rsz_brakes::distributors::{DistributorConfig, DistributorSetup, InitialState};
use rsz_brakes::{AnyDistributor, BrakeDelays, DistributorInput, DistributorKind};
use rsz_core::VehicleId;
use rsz_vehicle_def::fiz::{
    CurrentCollector, EngineKind, FizDef, MotorCurve, ResistorPosition, SourceDetails, SourceKind,
};

use crate::definition::VehicleDefinition;
use crate::event::Event;
use crate::fleet::Turn;
use crate::rig::Rig;
use crate::state::VehicleState;

pub struct Bench {
    pub rig: Rig,
    pub id: VehicleId,
}

impl Bench {
    /// The wagon of the rig, changed into something else.
    pub fn new(change: impl FnOnce(&mut FizDef)) -> Self {
        let mut rig = Rig::new();
        let id = rig.add_with("bench", change);
        Self { rig, id }
    }

    /// The motors of [`series_motors`], with the breaker and the contactors closed.
    pub fn running(change: impl FnOnce(&mut FizDef)) -> Self {
        let mut bench = Self::new(|fiz| {
            series_motors(fiz);
            change(fiz);
        });
        let state = bench.state_mut();
        state.traction.main.line_breaker.closed = true;
        state.traction.main.contactors.closed = true;
        state.traction.overload_time = 0.0;
        state.electrics.low_voltage.power_110v = true;
        state.electrics.low_voltage.power_24v = true;
        state.air.brake_pipe.pressure = 5.0;
        bench
    }

    pub fn state(&self) -> &VehicleState {
        self.rig.state(self.id)
    }

    pub fn state_mut(&mut self) -> &mut VehicleState {
        &mut self.rig.vehicle_mut(self.id).state
    }

    pub fn definition(&self) -> &VehicleDefinition {
        self.rig.fleet.vehicle(self.id).expect("the vehicle").definition()
    }

    /// Works on the vehicle as in its turn of a step.
    pub fn turn<R>(&mut self, work: impl FnOnce(&mut Turn<'_, '_>) -> R) -> R {
        self.rig.fleet.with_turn(self.id, work).expect("the vehicle")
    }

    /// What happened to it since the last time.
    pub fn happened(&mut self) -> Vec<Event> {
        self.state_mut().outbox.take_events()
    }
}

/// Pantographs for 3 kV.
pub fn collectors(fiz: &mut FizDef) {
    fiz.power.engine.kind = SourceKind::CurrentCollector;
    fiz.power.engine.max_voltage = 3600.0;
    fiz.power.engine.details = SourceDetails::CurrentCollector(CurrentCollector {
        count: 2,
        min_voltage: 2000.0,
        max_voltage: 4000.0,
        overvoltage_relay: true,
        ..CurrentCollector::default()
    });
}

fn row(resistance: f64, branches: i32, motors: i32) -> ResistorPosition {
    ResistorPosition {
        resistance,
        branches,
        motors,
        shunt_stage: 255,
        ..ResistorPosition::default()
    }
}

/// Four series motors: on the first position all in series with a resistor, on the second without it, on the third in two
/// branches. A stage of field shunting.
pub fn series_motors(fiz: &mut FizDef) {
    fiz.body.power = 2000.0;
    fiz.wheels.powered_axles = 4;
    fiz.engine.kind = EngineKind::ElectricSeriesMotor;
    fiz.engine.max_revolutions = 30.0;
    fiz.engine.transmission.ratio = 4.0;
    fiz.engine.transmission.efficiency = 0.98;
    collectors(fiz);
    fiz.control.main_positions = 3;
    fiz.control.second_positions = 1;
    fiz.control.delay = 0.6;
    let series = &mut fiz.series;
    series.circuit_resistance = 0.2;
    series.winding_resistance = 0.1;
    series.min_current_low = 200;
    series.min_current_high = 300;
    series.max_current_low = 400;
    series.max_current_high = 600;
    series.resistors = vec![row(0.0, 0, 0), row(10.0, 1, 4), row(0.0, 1, 4), row(0.0, 2, 2)];
    let full = MotorCurve {
        mfi: 24.0,
        m_isat: 250.0,
        mfi0: 0.05,
        fi: 160.0,
        isat: 200.0,
        fi0: 0.04,
        auto_switch: false,
    };
    let shunted = MotorCurve {
        mfi: 18.0,
        fi: 120.0,
        ..full.clone()
    };
    series.motor = vec![full, shunted];
}

/// A distributor which has followed a brake pipe down from 5 bar, and asks the electrodynamic brake for the pressure of that:
/// 3.8 bar at 3.5 bar and under it.
pub fn asking_distributor(pipe: f64) -> Box<AnyDistributor> {
    let setup = DistributorSetup {
        config: DistributorConfig {
            max_pressure: 3.8,
            cylinder_radius: 0.1,
            cylinder_stroke: 0.1,
            auxiliary_volume: 100.0,
            cylinder_count: 4,
            delays: BrakeDelays::P,
            ..DistributorConfig::default()
        },
        ..DistributorSetup::default()
    };
    let mut valve = AnyDistributor::new(DistributorKind::LSt, &setup);
    valve.init(&InitialState {
        pipe: 5.0,
        pipe_high: 5.0,
        pipe_low: 3.5,
        cylinder: 0.0,
        delay: BrakeDelays::P,
    });
    for _ in 0..3000 {
        valve.step(&DistributorInput {
            pipe,
            dt: 0.01,
            speed: 50.0,
        });
    }
    Box::new(valve)
}
