// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/setup.cpp (InitializeCab), vehicle/cabdefinitions.cpp
//! What all vehicles of a kind share of their cabs: the definitions, and the submodels which are there.

use std::sync::Arc;

use rsz_vehicle_def::cab::{ByCab, CabDef, CabPlace, CabSounds, Cabs};
use rsz_vehicle_def::mmd::Mmd;

use crate::parts::CabParts;

/// The cabs of a kind of vehicle.
#[derive(Clone, Debug, PartialEq)]
pub struct CabKit {
    /// What the `.mmd` says of them.
    pub cabs: Cabs,
    /// Their sounds.
    pub sounds: CabSounds,
    /// The submodels of each.
    pub parts: ByCab<CabParts>,
    /// The cabs are one room, whose light is switched for all of them.
    pub joint_cabs: bool,
}

impl CabKit {
    /// Of the definition of a vehicle. `parts` tells the submodels of the models a cab is made of; see [`CabParts::of_models`].
    pub fn new(mmd: &Mmd, parts: impl Fn(CabPlace, &CabDef) -> CabParts) -> Arc<Self> {
        let of = |place: CabPlace| {
            mmd.cabs
                .get(place)
                .map(|cab| parts(place, cab))
                .unwrap_or_default()
        };
        Arc::new(Self {
            parts: ByCab {
                front: of(CabPlace::Front),
                middle: of(CabPlace::Middle),
                rear: of(CabPlace::Rear),
            },
            cabs: mmd.cabs.clone(),
            sounds: mmd.cab_sounds.clone(),
            joint_cabs: mmd.internal.joint_cabs,
        })
    }

    /// The submodels of a cab.
    pub fn parts(&self, place: CabPlace) -> &CabParts {
        match place {
            CabPlace::Front => &self.parts.front,
            CabPlace::Middle => &self.parts.middle,
            CabPlace::Rear => &self.parts.rear,
        }
    }
}
