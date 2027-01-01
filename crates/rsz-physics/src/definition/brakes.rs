// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/setup.cpp (CreateBrakeValve, CreateBrakeHandles, CreateBrakePipes)
//! The brakes of a definition in the shapes of `rsz_brakes`.

use rsz_brakes::distributors::{DistributorConfig, DistributorSetup};
use rsz_brakes::{
    AnyDistributor, AnyHandle, BrakeDelays, BrakeSubsystem, BrakeSystem, DistributorKind, FrictionPair,
    HandleKind, HandleParams, LocalBrakeKind, OperatingModes, Reservoir,
};
use rsz_vehicle_def::fiz::{self, FizDef};
use serde::{Deserialize, Serialize};

/// The least length the pipes along the train are reckoned with \[m\].
const LEAST_PIPE_LENGTH: f64 = 14.0;

/// The valves and the handles of the brakes, ready to be made.
///
/// The pressures, the cylinders, the pipe lock, the emergency valve, the blending, the spring brake and the rest are read
/// straight from the `.fiz` part of the definition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrakeDefinition {
    /// The kind of the train brake (`BrakeSystem`).
    pub system: BrakeSystem,
    /// The family of the distributor (`BrakeSubsystem`).
    pub subsystem: BrakeSubsystem,
    /// The model of the distributor (`BrakeValve`).
    pub distributor: DistributorKind,
    /// What the distributor is made with.
    pub distributor_setup: DistributorSetup,
    /// The model of the driver's valve (`BrakeHandle`).
    pub handle: HandleKind,
    /// The settings of the driver's valve.
    pub handle_params: HandleParams,
    /// The model of the valve of the independent brake (`LocalBrakeHandle`).
    pub independent_handle: HandleKind,
    /// The kind of the independent brake (`LocalBrake`).
    pub local: LocalBrakeKind,
    /// What rubs on what (`BrakeMethod`).
    pub friction: FrictionPair,
    /// The delays it can be set to (`BrakeDelays`).
    pub available_delays: BrakeDelays,
    /// The modes the driver can choose (`BrakeOpModes`).
    pub available_modes: OperatingModes,
    /// The volume of the brake pipe and of the main reservoir pipe of the vehicle \[l\].
    pub pipe_capacity: f64,
}

/// The same model by its name in another crate.
macro_rules! same_names {
    ($value:expr, $from:ident => $to:ident: $($name:ident)*) => {
        match $value {
            $( fiz::$from::$name => $to::$name, )*
        }
    };
}

fn system(system: fiz::BrakeSystem) -> BrakeSystem {
    same_names!(system, BrakeSystem => BrakeSystem: Individual Pneumatic ElectroPneumatic)
}

fn subsystem(subsystem: fiz::BrakeSubsystem) -> BrakeSubsystem {
    same_names!(subsystem, BrakeSubsystem => BrakeSubsystem: None W ESt KE LSt Dako)
}

fn distributor(kind: fiz::DistributorKind) -> DistributorKind {
    same_names!(kind, DistributorKind => DistributorKind:
        NoValve W W_Lu_VI W_Lu_L W_Lu_XR K Kg Kp Kss Kkg Kkp Kks Hikg1 Hikss Hikp1 KE SW EStED NESt3 ESt3 LSt ESt4
        ESt3AL2 EP1 EP2 M483 CV1_L_TR CV1 CV1_R Other)
}

fn handle(kind: fiz::HandleKind) -> HandleKind {
    same_names!(kind, HandleKind => HandleKind:
        NoHandle West FV4a M394 FVE408 FVel6 D2 Knorr FD1 Test St113 MHZ_EN57 MHZ_K5P MHZ_K8P MHZ_6P)
}

fn local(kind: fiz::LocalBrakeKind) -> LocalBrakeKind {
    same_names!(kind, LocalBrakeKind => LocalBrakeKind: None Manual Pneumatic Hydraulic)
}

/// The settings of a set of numbers, those out of range left out.
fn bits(number: i32) -> u8 {
    u8::try_from(number & 0xff).unwrap_or_default()
}

impl BrakeDefinition {
    /// The brakes of a definition.
    pub fn new(fiz: &FizDef) -> Self {
        let brakes = &fiz.brakes;
        let friction = FrictionPair::from_id(brakes.friction_pair.id())
            .map_or(FrictionPair::default(), |(pair, _)| pair);
        let available_delays =
            BrakeDelays::from_bits(bits(brakes.available_delays.flags())).unwrap_or_default();
        let settings = &brakes.handle_settings;
        Self {
            system: system(brakes.system),
            subsystem: subsystem(brakes.subsystem),
            distributor: distributor(brakes.distributor),
            distributor_setup: DistributorSetup {
                config: DistributorConfig {
                    max_pressure: brakes.max_cylinder_pressure.loaded,
                    cylinder_radius: brakes.cylinders.radius,
                    cylinder_stroke: brakes.cylinders.stroke,
                    auxiliary_volume: brakes.valve_volume,
                    cylinder_count: u32::try_from(brakes.cylinders.count).unwrap_or_default(),
                    delays: available_delays,
                    friction,
                }
                .with_auxiliary_reservoir(brakes.system == fiz::BrakeSystem::Individual),
                size: brakes.distributor_size,
                parameters: brakes.distributor_parameters.clone(),
                tare_mass: fiz.body.empty_mass,
                load_mass: brakes.max_pressure_mass,
                tare_pressure: brakes.max_cylinder_pressure.tare,
                anti_slip_pressure: brakes.max_cylinder_pressure.anti_slip,
                rapid_ratio: brakes.rapid_ratio,
                rapid_speed: brakes.rapid_speed,
                rapid_on_speed: brakes.rapid_on_speed,
                rapid_off_speed: brakes.rapid_off_speed,
            },
            handle: handle(brakes.handle),
            handle_params: HandleParams {
                automatic_overload: settings.automatic_overload,
                manual_overload: settings.manual_overload,
                overpressure: settings.parameter1,
                filling_stroke: settings.parameter2,
                overload_max: settings.overload_max_pressure,
                overload_decrease: settings.overload_pressure_decrease,
                release_overcharge: settings.automatic_overload_pressure,
                release_rate: settings.fill_rate,
            },
            independent_handle: handle(brakes.independent_handle),
            local: local(brakes.local),
            friction,
            available_delays,
            available_modes: OperatingModes::from_bits(bits(brakes.available_modes.flags()))
                .unwrap_or_default(),
            pipe_capacity: (fiz.body.length.max(LEAST_PIPE_LENGTH) + 0.5) * brakes.pipe_section,
        }
    }

    /// The distributor of a new vehicle (`CreateBrakeValve`).
    pub fn make_distributor(&self) -> AnyDistributor {
        AnyDistributor::new(self.distributor, &self.distributor_setup)
    }

    /// The driver's valve of a new vehicle (`CreateBrakeHandles`).
    pub fn make_handle(&self) -> AnyHandle {
        AnyHandle::new(self.handle, &self.handle_params)
    }

    /// The valve of the independent brake of a new vehicle, of its highest pressure \[bar\].
    pub fn make_independent_handle(&self, max_pressure: f64, multiple_unit: bool) -> AnyHandle {
        AnyHandle::independent(self.independent_handle, max_pressure, multiple_unit)
    }

    /// A pipe along the train, empty (`CreateBrakePipes`).
    pub fn make_pipe(&self) -> Reservoir {
        Reservoir::new(self.pipe_capacity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::wagon;

    #[test]
    fn a_brake_comes_out_as_the_definition_has_it() {
        let mut fiz = wagon();
        fiz.brakes.system = fiz::BrakeSystem::Pneumatic;
        fiz.brakes.distributor = fiz::DistributorKind::ESt3;
        fiz.brakes.available_delays = fiz::BrakeDelays::Gpr;
        fiz.brakes.available_modes = fiz::BrakeModes::PnEp;
        fiz.brakes.friction_pair = fiz::FrictionPair::Disc1;
        fiz.brakes.max_cylinder_pressure.loaded = 3.8;
        fiz.brakes.cylinders.count = 1;
        fiz.brakes.cylinders.radius = 0.2;
        fiz.brakes.cylinders.stroke = 0.1;
        fiz.brakes.pipe_section = 0.507;
        let brakes = BrakeDefinition::new(&fiz);
        assert_eq!(brakes.distributor, DistributorKind::ESt3);
        assert_eq!(brakes.available_delays.bits(), 7);
        assert_eq!(brakes.available_modes.bits(), 7);
        assert_eq!(brakes.friction, FrictionPair::from_id(9).unwrap().0);
        assert!((brakes.pipe_capacity - 14.5 * 0.507).abs() < 1e-12);
        assert!(brakes.distributor_setup.config.auxiliary_volume > 1.0);
        assert!(matches!(brakes.make_distributor(), AnyDistributor::Nest3(_)));
    }

    #[test]
    fn a_vehicle_without_a_brake_gets_plain_valves() {
        let brakes = BrakeDefinition::new(&wagon());
        assert_eq!(brakes.distributor, DistributorKind::NoValve);
        assert!(matches!(brakes.make_distributor(), AnyDistributor::Plain(_)));
        assert_eq!(brakes.handle, HandleKind::NoHandle);
    }
}
