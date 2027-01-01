// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/setup.cpp (CheckLocomotiveParameters)
//! The vehicle as its definition has it: what never changes after loading, shared by every vehicle of the kind.
//!
//! [`rsz_vehicle_def`] reads the `.fiz` and completes it. Here the values are put into the shapes the standalone models of
//! `rsz_brakes`, `rsz_dynamics` and `rsz_protection` take, once, and the definition is checked for what the physics can't
//! work with. A part which needs a table of its own puts it into the module of the part, and here a field for it.
//!
//! What differs between two vehicles of one kind, by chance or by their names, isn't here but in
//! [`crate::vehicle::Individual`], a part of the state.

pub mod brakes;
mod convert;
pub mod couplers;

use std::sync::Arc;

use rsz_core::{ByEnd, End};
use rsz_dynamics::adhesion::AdhesionConfig;
use rsz_dynamics::diesel_cooling::CoolingConfig;
use rsz_dynamics::induction_motor::{InductionMotorConfig, SupplySystem};
use rsz_protection::ProtectionConfig;
use rsz_steam::SteamTables;
use rsz_vehicle_def::fiz::{
    self, BrakeSubsystem, BrakeSystem, CurrentCollector, EngineKind, FizDef, SourceKind, TrainKind,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use brakes::BrakeDefinition;
pub use couplers::CouplerDefinition;

use crate::diesel::steam::SteamEngine;

/// Why a definition can't be driven.
#[derive(Clone, Debug, Error, PartialEq, Serialize, Deserialize)]
pub enum DefinitionError {
    /// A number the physics divides by isn't above zero.
    #[error("vehicle type {type_name}: {what} is {value}, a number above 0 is needed")]
    NotPositive {
        /// The name of the definition.
        type_name: String,
        /// What it is, by the section and the key.
        what: &'static str,
        /// What the definition gives.
        value: f64,
    },
    /// A number which has to be finite isn't.
    #[error("vehicle type {type_name}: {what} isn't a finite number")]
    NotFinite {
        /// The name of the definition.
        type_name: String,
        /// What it is, by the section and the key.
        what: &'static str,
    },
    /// The figures of a steam engine nobody could build.
    #[error("vehicle type {type_name}: SteamLocomotive: {why}")]
    Steam {
        /// The name of the definition.
        type_name: String,
        /// The figure, and what it may be.
        why: String,
    },
}

/// What is odd about a definition which can be driven all the same.
///
/// The original refuses such a vehicle (`CheckLocomotiveParameters`, "Parameters mismatch"). Here it is for the caller to
/// decide: none of the vehicles which come with the game has any of it.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq, Serialize, Deserialize)]
pub enum DefinitionWarning {
    /// The motors of the first position of `RList` aren't as many as the powered axles.
    #[error("the first position of RList connects {connected} motors, the axles have {axles}")]
    MotorsAndAxles {
        /// `Bn` times `Mn` of the first position.
        connected: i32,
        /// The powered axles of the arrangement.
        axles: i32,
    },
    /// `BrakeSystem=Individual` with a distributor.
    #[error("BrakeSystem=Individual with a brake valve")]
    IndividualWithDistributor,
}

/// A kind of vehicle: its `.fiz` with what the physics makes of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VehicleDefinition {
    /// The name of the definition (`TypeName`).
    pub type_name: String,
    /// The definition as read and completed.
    pub fiz: FizDef,
    /// The couplers of the ends, for both models of them.
    pub couplers: ByEnd<CouplerDefinition>,
    /// The brake valves and handles.
    pub brakes: BrakeDefinition,
    /// The adhesion of each wheelset by the law of Polach, for `AdhesionModel=Polach`.
    pub adhesion: Option<AdhesionConfig>,
    /// The induction motors, for `EngineType=ElectricInductionMotor`.
    pub induction: Option<InductionMotorConfig>,
    /// The supply systems of such a vehicle for more than one, with the drive as it is on each. Ask [`VehicleDefinition::drive`].
    pub supply_systems: Vec<SupplySystem>,
    /// The cooling by the heat balance, for `CoolingModel=HeatBalance`.
    pub cooling: Option<CoolingConfig>,
    /// The steam engine, for `EngineType=SteamEngine` with `SteamLocomotive:`. The files of the game have no such section, and their
    /// steam engines give no force.
    pub steam: Option<SteamEngine>,
    /// The vigilance device, the cab signal and the train protection.
    pub protection: ProtectionConfig,
    /// What is odd about it.
    pub warnings: Vec<DefinitionWarning>,
}

impl VehicleDefinition {
    /// Makes the definition of a kind of vehicle from its `.fiz`.
    pub fn new(type_name: impl Into<String>, fiz: FizDef) -> Result<Arc<Self>, DefinitionError> {
        let type_name = type_name.into();
        check(&type_name, &fiz)?;
        let steam = steam_engine(&type_name, &fiz)?;
        let couplers = ByEnd::new(
            CouplerDefinition::new(&fiz.couplers[End::Front]),
            CouplerDefinition::new(&fiz.couplers[End::Rear]),
        );
        let induction = (fiz.engine.kind == EngineKind::ElectricInductionMotor)
            .then(|| convert::induction(&fiz.induction));
        Ok(Arc::new(Self {
            couplers,
            brakes: BrakeDefinition::new(&fiz),
            adhesion: convert::adhesion(&fiz.wheels),
            supply_systems: induction
                .as_ref()
                .map(|drive| convert::supply_systems(&fiz.induction, drive))
                .unwrap_or_default(),
            induction,
            cooling: fiz
                .diesel_electric
                .cooling
                .enabled
                .then(|| convert::cooling(&fiz.diesel_electric.cooling)),
            steam,
            protection: convert::protection(&fiz),
            warnings: warnings(&fiz),
            type_name,
            fiz,
        }))
    }

    /// The kind of the engine.
    pub fn engine(&self) -> EngineKind {
        self.fiz.engine.kind
    }

    /// The kinds of vehicles handled their own way (`trainType`).
    pub fn train_kind(&self) -> TrainKind {
        self.fiz.body.kind
    }

    /// The supply system of this number, of a vehicle which has one: [`crate::traction::state::TractionState::supply_system`].
    pub fn supply_system(&self, number: i32) -> Option<&SupplySystem> {
        self.supply_systems.iter().find(|system| system.number == number)
    }

    /// The induction motors as they are on the supply system of this number, or by `Engine:` alone without one.
    pub fn drive(&self, supply_system: i32) -> Option<&InductionMotorConfig> {
        self.supply_system(supply_system)
            .map(|system| &system.drive)
            .or(self.induction.as_ref())
    }

    /// An electric or a diesel multiple unit (`is_multiple_unit`).
    pub fn is_multiple_unit(&self) -> bool {
        matches!(self.train_kind(), TrainKind::Emu | TrainKind::Dmu)
    }

    /// Runs on rails.
    pub fn is_rail(&self) -> bool {
        self.fiz.body.category.flag() & 1 != 0
    }

    /// The bits of the kind of vehicle, as the tracks have them (`CategoryFlag`).
    pub fn category_flag(&self) -> i32 {
        self.fiz.body.category.flag()
    }

    /// The power of the engine \[kW\] (`Power`).
    pub fn power(&self) -> f64 {
        self.fiz.body.power
    }

    /// The length over the buffers \[m\] (`Dim.L`).
    pub fn length(&self) -> f64 {
        self.fiz.body.length
    }

    /// The diameter of the driving wheels \[m\] (`WheelDiameter`).
    pub fn wheel_diameter(&self) -> f64 {
        f64::from(self.fiz.wheels.diameter)
    }

    /// The gauge of the wheels \[m\] (`TrackW`).
    pub fn gauge(&self) -> f64 {
        f64::from(self.fiz.wheels.gauge)
    }

    /// Whether it takes its power through pantographs (`EnginePowerSource.SourceType == CurrentCollector`).
    pub fn has_collectors(&self) -> bool {
        self.fiz.power.engine.kind == SourceKind::CurrentCollector
    }

    /// The pantographs it takes its power through. A vehicle without a power has none, even where its definition gives the
    /// figures of some: many cars of multiple units copy them from the motor car.
    pub fn collector(&self) -> Option<&CurrentCollector> {
        self.fiz
            .power
            .engine
            .collector()
            .filter(|_| self.has_collectors())
    }

    /// Whether it has a cab: the driver's brake valve, which wagons and the cars without a cab don't have
    /// (`HasDriverCab`).
    pub fn has_cab(&self) -> bool {
        self.fiz.brakes.handle != fiz::HandleKind::NoHandle
    }

    /// Whether somebody can sit down in it to drive: it has a cab, or it isn't a rail vehicle and is driven from its own seat, or it
    /// is an engine without the brake of a train, as the small ones with nothing but a hand brake. A motor car without a cab has the
    /// brake of its train and no valve for it. The original looks for the valve on the way to another vehicle, and lets a player
    /// begin in any.
    pub fn is_drivable(&self) -> bool {
        let goes_by_itself = match self.fiz.engine.kind {
            EngineKind::None | EngineKind::Main => false,
            // a handcar has the power of arms, a dynamo none
            EngineKind::WheelsDriven => self.power() > 0.0,
            _ => true,
        };
        // a file which names no valve leaves one which does nothing
        let has_no_train_brake = matches!(
            self.fiz.brakes.distributor,
            fiz::DistributorKind::NoValve | fiz::DistributorKind::Other
        );
        self.has_cab() || !self.is_rail() || (goes_by_itself && has_no_train_brake)
    }
}

/// The steam engine of the figures of the file.
fn steam_engine(type_name: &str, fiz: &FizDef) -> Result<Option<SteamEngine>, DefinitionError> {
    let Some(steam) = fiz
        .steam
        .as_ref()
        .filter(|_| fiz.engine.kind == EngineKind::SteamEngine)
    else {
        return Ok(None);
    };
    if fiz.body.power <= 0.0 {
        // one without a power is never asked for a force
        return Err(DefinitionError::NotPositive {
            type_name: type_name.into(),
            what: "Param: PWR",
            value: fiz.body.power,
        });
    }
    let engine = SteamEngine::new(steam.parameters.clone(), Arc::new(SteamTables::new()));
    engine.map(Some).map_err(|error| DefinitionError::Steam {
        type_name: type_name.into(),
        why: error.to_string(),
    })
}

fn check(type_name: &str, fiz: &FizDef) -> Result<(), DefinitionError> {
    let finite = [
        ("Param: M", fiz.body.empty_mass),
        ("Param: Mred", fiz.body.rotating_mass),
        ("Param: Vmax", fiz.body.max_speed),
        ("Param: PWR", fiz.body.power),
        ("Dimensions: L", fiz.body.length),
        ("Dimensions: H", fiz.body.height),
        ("Dimensions: W", fiz.body.width),
        ("Dimensions: Cx", fiz.body.drag),
        ("Wheels: D", f64::from(fiz.wheels.diameter)),
        ("Wheels: Tw", f64::from(fiz.wheels.gauge)),
        ("Wheels: AIM", fiz.wheels.inertia),
    ];
    for (what, value) in finite {
        if !value.is_finite() {
            return Err(DefinitionError::NotFinite {
                type_name: type_name.into(),
                what,
            });
        }
    }
    let positive = [
        ("Param: M", fiz.body.empty_mass + fiz.body.rotating_mass),
        ("Wheels: D", f64::from(fiz.wheels.diameter)),
        ("Wheels: Tw", f64::from(fiz.wheels.gauge)),
    ];
    for (what, value) in positive {
        if value <= 0.0 {
            return Err(DefinitionError::NotPositive {
                type_name: type_name.into(),
                what,
                value,
            });
        }
    }
    Ok(())
}

fn warnings(fiz: &FizDef) -> Vec<DefinitionWarning> {
    let mut warnings = Vec::new();
    if fiz.engine.kind == EngineKind::ElectricSeriesMotor && fiz.wheels.axle_arrangement.contains('o') {
        let connected = fiz
            .series
            .resistors
            .get(1)
            .map_or(0, |row| row.branches.saturating_mul(row.motors));
        if connected != fiz.wheels.powered_axles {
            warnings.push(DefinitionWarning::MotorsAndAxles {
                connected,
                axles: fiz.wheels.powered_axles,
            });
        }
    }
    if fiz.brakes.system == BrakeSystem::Individual && fiz.brakes.subsystem != BrakeSubsystem::None {
        warnings.push(DefinitionWarning::IndividualWithDistributor);
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::wagon;

    #[test]
    fn a_vehicle_without_mass_is_refused() {
        let mut fiz = wagon();
        fiz.body.empty_mass = 0.0;
        fiz.body.rotating_mass = 0.0;
        let error = VehicleDefinition::new("nothing", fiz).unwrap_err();
        assert_eq!(
            error.to_string(),
            "vehicle type nothing: Param: M is 0, a number above 0 is needed"
        );
        let mut fiz = wagon();
        fiz.body.length = f64::NAN;
        assert!(matches!(
            VehicleDefinition::new("nan", fiz),
            Err(DefinitionError::NotFinite {
                what: "Dimensions: L",
                ..
            })
        ));
    }

    #[test]
    fn a_wagon_is_fine() {
        let definition = VehicleDefinition::new("wagon", wagon()).unwrap();
        assert!(definition.warnings.is_empty());
        assert!(definition.is_rail() && !definition.has_cab() && !definition.is_multiple_unit());
        assert_eq!(definition.adhesion, None);
    }

    #[test]
    fn an_engine_with_a_hand_brake_only_can_be_driven() {
        let is_drivable = |change: &dyn Fn(&mut FizDef)| {
            let mut fiz = wagon();
            change(&mut fiz);
            VehicleDefinition::new("one", fiz).unwrap().is_drivable()
        };
        // DL2, ASF: their files name no valve
        assert!(is_drivable(&|fiz| {
            fiz.engine.kind = EngineKind::DieselEngine;
            fiz.brakes.distributor = fiz::DistributorKind::from_name("");
            fiz.brakes.local = fiz::LocalBrakeKind::Manual;
        }));
        // the motor car of an EN57, a wagon with a hand brake, a dynamo
        assert!(!is_drivable(&|fiz| {
            fiz.engine.kind = EngineKind::ElectricSeriesMotor;
            fiz.brakes.distributor = fiz::DistributorKind::EP2;
        }));
        assert!(!is_drivable(
            &|fiz| fiz.brakes.distributor = fiz::DistributorKind::NoValve
        ));
        assert!(!is_drivable(&|fiz| {
            fiz.engine.kind = EngineKind::WheelsDriven;
            fiz.body.power = 0.0;
            fiz.brakes.distributor = fiz::DistributorKind::NoValve;
        }));
        // the handcar DR2
        assert!(is_drivable(&|fiz| {
            fiz.engine.kind = EngineKind::WheelsDriven;
            fiz.body.power = 6.0;
            fiz.brakes.distributor = fiz::DistributorKind::NoValve;
        }));
        assert!(is_drivable(&|fiz| {
            fiz.brakes.distributor = fiz::DistributorKind::ESt3;
            fiz.brakes.handle = fiz::HandleKind::FV4a;
        }));
    }

    #[test]
    fn motors_have_to_be_as_many_as_the_axles() {
        let mut fiz = wagon();
        fiz.engine.kind = EngineKind::ElectricSeriesMotor;
        fiz.wheels.axle_arrangement = "Bo'Bo'".into();
        fiz.wheels.powered_axles = 4;
        let definition = VehicleDefinition::new("electric", fiz).unwrap();
        assert_eq!(
            definition.warnings,
            [DefinitionWarning::MotorsAndAxles {
                connected: 0,
                axles: 4
            }]
        );
    }
}
