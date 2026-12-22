// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/fizparser.cpp, physics/components/braking.h
//! The names of the distributors and of the driver's valves.

use serde::{Deserialize, Serialize};

use crate::macros::words;

/// The model of a distributor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(non_camel_case_types, missing_docs)] // the names of the devices
pub enum DistributorKind {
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
    /// The model of the name. The text of an ESt valve holds its parameters too, so an unknown name with "ESt" in it is
    /// an ESt3.
    pub fn from_name(name: &str) -> Self {
        const NAMES: &[(&str, DistributorKind)] = {
            use DistributorKind::*;
            &[
                ("W", W),
                ("W_Lu_L", W_Lu_L),
                ("W_Lu_XR", W_Lu_XR),
                ("W_Lu_VI", W_Lu_VI),
                ("K", K),
                ("Kg", Kg),
                ("Kp", Kp),
                ("Kss", Kss),
                ("Kkg", Kkg),
                ("Kkp", Kkp),
                ("Kks", Kks),
                ("Hikp1", Hikp1),
                ("Hikss", Hikss),
                ("Hikg1", Hikg1),
                ("KE", KE),
                ("SW", SW),
                ("EStED", EStED),
                ("NESt3", NESt3),
                ("ESt3", ESt3),
                ("LSt", LSt),
                ("ESt4", ESt4),
                ("ESt3AL2", ESt3AL2),
                ("EP1", EP1),
                ("EP2", EP2),
                ("M483", M483),
                ("CV1_L_TR", CV1_L_TR),
                ("CV1", CV1),
                ("CV1_R", CV1_R),
            ]
        };
        match NAMES.iter().find(|(known, _)| *known == name) {
            Some((_, kind)) => *kind,
            None if name.contains("ESt") => Self::ESt3,
            None => Self::Other,
        }
    }

    /// The family of the model.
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

/// The family of a distributor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrakeSubsystem {
    /// None, or one the original leaves without a family.
    #[default]
    None,
    /// Westinghouse.
    W,
    /// Oerlikon.
    ESt,
    /// Knorr KE.
    KE,
    /// Oerlikon LSt, of locomotives.
    LSt,
    /// Dako.
    Dako,
}

words! {
    /// The model of a driver's valve.
    #[allow(non_camel_case_types, missing_docs)] // the names of the devices
    pub enum HandleKind {
        NoHandle,
        West "Westinghouse",
        FV4a "FV4a",
        M394 "M394",
        FVE408 "FVE408",
        FVel6 "FVel6",
        D2 "D2",
        Knorr "Knorr",
        FD1 "FD1",
        Test "test",
        St113 "St113",
        MHZ_EN57 "MHZ_EN57",
        MHZ_K5P "MHZ_K5P",
        MHZ_K8P "MHZ_K8P",
        MHZ_6P "MHZ_6P",
    }
}
