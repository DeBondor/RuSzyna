// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicletypes.h, physics/components/fizparser.cpp, physics/components/fizsections.cpp
//! What brakes there are, and the words the .fiz definitions call them by.

use serde::{Deserialize, Serialize};

/// The kind of the train brake (`BrakeSystem=`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrakeSystem {
    /// The vehicle brakes only itself.
    #[default]
    Individual,
    /// Air alone.
    Pneumatic,
    /// Air, and the electropneumatic brake.
    ElectroPneumatic,
}

impl BrakeSystem {
    /// The system of this name; the original takes any other word as [`BrakeSystem::Individual`].
    pub fn from_fiz(name: &str) -> Option<Self> {
        Some(match name {
            "Pneumatic" => Self::Pneumatic,
            "ElectroPneumatic" => Self::ElectroPneumatic,
            "Individual" => Self::Individual,
            _ => return None,
        })
    }
}

/// The family of a distributor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrakeSubsystem {
    #[default]
    None,
    W,
    K,
    KK,
    Hik,
    ESt,
    KE,
    LSt,
    MT,
    Dako,
}

/// The model of a distributor (`BrakeValve=`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(non_camel_case_types)] // the names of the devices
pub enum DistributorKind {
    /// Not given.
    #[default]
    NoValve,
    W,
    W_Lu_VI,
    W_Lu_L,
    W_Lu_XR,
    K,
    Kg,
    Kp,
    Kss,
    Kkg,
    Kkp,
    Kks,
    Hikg1,
    Hikss,
    Hikp1,
    KE,
    SW,
    EStED,
    NESt3,
    ESt3,
    LSt,
    ESt4,
    ESt3AL2,
    EP1,
    EP2,
    M483,
    CV1_L_TR,
    CV1,
    CV1_R,
    /// A name the original doesn't know.
    Other,
}

impl DistributorKind {
    /// The model `BrakeValve=` of a .fiz names. The same text holds the parameters of an ESt valve, so an unknown name
    /// with "ESt" in it is an [`DistributorKind::ESt3`]; any other one is [`DistributorKind::Other`], which works as a
    /// valve that does nothing and is worth a warning.
    pub fn from_fiz(name: &str) -> Self {
        match name {
            "W" => Self::W,
            "W_Lu_L" => Self::W_Lu_L,
            "W_Lu_XR" => Self::W_Lu_XR,
            "W_Lu_VI" => Self::W_Lu_VI,
            "K" => Self::K,
            "Kg" => Self::Kg,
            "Kp" => Self::Kp,
            "Kss" => Self::Kss,
            "Kkg" => Self::Kkg,
            "Kkp" => Self::Kkp,
            "Kks" => Self::Kks,
            "Hikp1" => Self::Hikp1,
            "Hikss" => Self::Hikss,
            "Hikg1" => Self::Hikg1,
            "KE" => Self::KE,
            "SW" => Self::SW,
            "EStED" => Self::EStED,
            "NESt3" => Self::NESt3,
            "ESt3" => Self::ESt3,
            "LSt" => Self::LSt,
            "ESt4" => Self::ESt4,
            "ESt3AL2" => Self::ESt3AL2,
            "EP1" => Self::EP1,
            "EP2" => Self::EP2,
            "M483" => Self::M483,
            "CV1_L_TR" => Self::CV1_L_TR,
            "CV1" => Self::CV1,
            "CV1_R" => Self::CV1_R,
            _ if name.contains("ESt") => Self::ESt3,
            _ => Self::Other,
        }
    }

    /// The family of the model. The original leaves [`DistributorKind::K`] and [`DistributorKind::NESt3`] without one.
    pub fn subsystem(self) -> BrakeSubsystem {
        match self {
            Self::W | Self::W_Lu_L | Self::W_Lu_VI | Self::W_Lu_XR => BrakeSubsystem::W,
            Self::ESt3 | Self::ESt3AL2 | Self::ESt4 | Self::EP2 | Self::EP1 => BrakeSubsystem::ESt,
            Self::KE => BrakeSubsystem::KE,
            Self::CV1 | Self::CV1_L_TR => BrakeSubsystem::Dako,
            Self::LSt | Self::EStED => BrakeSubsystem::LSt,
            _ => BrakeSubsystem::None,
        }
    }
}

/// The model of a driver's valve (`BrakeHandle=`, `LocBrakeHandle=`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(non_camel_case_types)] // the names of the devices
pub enum HandleKind {
    /// None, or a name the original doesn't know.
    #[default]
    NoHandle,
    West,
    FV4a,
    M394,
    M254,
    FVE408,
    FVel6,
    D2,
    /// The H14K1 as the train brake, the H1405 as the independent one.
    Knorr,
    FD1,
    BS2,
    /// The handle for trying things out (`test`).
    Test,
    St113,
    MHZ_P,
    MHZ_T,
    MHZ_EN57,
    MHZ_K5P,
    MHZ_K8P,
    MHZ_6P,
}

impl HandleKind {
    /// The model `BrakeHandle=` of a .fiz names; the original takes any other word as [`HandleKind::NoHandle`].
    pub fn from_fiz(name: &str) -> Option<Self> {
        Some(match name {
            "FV4a" => Self::FV4a,
            "test" => Self::Test,
            "D2" => Self::D2,
            "MHZ_EN57" => Self::MHZ_EN57,
            "MHZ_K5P" => Self::MHZ_K5P,
            "MHZ_K8P" => Self::MHZ_K8P,
            "MHZ_6P" => Self::MHZ_6P,
            "M394" => Self::M394,
            "Knorr" => Self::Knorr,
            "Westinghouse" => Self::West,
            "FVel6" => Self::FVel6,
            "FVE408" => Self::FVE408,
            "St113" => Self::St113,
            _ => return None,
        })
    }

    /// The model `LocBrakeHandle=` of a .fiz names; the original takes any other word as [`HandleKind::NoHandle`].
    pub fn independent_from_fiz(name: &str) -> Option<Self> {
        Some(match name {
            "FD1" => Self::FD1,
            "Knorr" => Self::Knorr,
            "Westinghouse" => Self::West,
            _ => return None,
        })
    }
}

/// The kind of the individual brake (`LocalBrake=`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LocalBrakeKind {
    #[default]
    None,
    Manual,
    Pneumatic,
    Hydraulic,
}

impl LocalBrakeKind {
    /// The kind of this name; the original takes any other word as [`LocalBrakeKind::None`].
    pub fn from_fiz(name: &str) -> Option<Self> {
        Some(match name {
            "ManualBrake" => Self::Manual,
            "PneumaticBrake" => Self::Pneumatic,
            "HydraulicBrake" => Self::Hydraulic,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distributor_names() {
        assert_eq!(DistributorKind::from_fiz("CV1_L_TR"), DistributorKind::CV1_L_TR);
        assert_eq!(DistributorKind::from_fiz("ESt4"), DistributorKind::ESt4);
        // the parameters of an ESt valve are part of its name
        assert_eq!(DistributorKind::from_fiz("ESt4d-s216-AL2"), DistributorKind::ESt3);
        assert_eq!(DistributorKind::from_fiz("ESt"), DistributorKind::ESt3);
        assert_eq!(DistributorKind::from_fiz(""), DistributorKind::Other);
        assert_eq!(DistributorKind::from_fiz("ke"), DistributorKind::Other);
    }

    #[test]
    fn families() {
        assert_eq!(DistributorKind::EStED.subsystem(), BrakeSubsystem::LSt);
        assert_eq!(DistributorKind::EP2.subsystem(), BrakeSubsystem::ESt);
        assert_eq!(DistributorKind::K.subsystem(), BrakeSubsystem::None);
        assert_eq!(DistributorKind::NESt3.subsystem(), BrakeSubsystem::None);
    }

    #[test]
    fn handle_names() {
        assert_eq!(HandleKind::from_fiz("Westinghouse"), Some(HandleKind::West));
        assert_eq!(HandleKind::from_fiz("FD1"), None);
        assert_eq!(HandleKind::independent_from_fiz("FD1"), Some(HandleKind::FD1));
        assert_eq!(HandleKind::independent_from_fiz("FV4a"), None);
    }
}
