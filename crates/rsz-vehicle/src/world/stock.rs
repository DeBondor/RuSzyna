// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lifecycle.cpp (Init), vehicle/dynamic/mmd.cpp
//! What all vehicles of one type and one model share.

use std::sync::Arc;

use rsz_model::Model;
use rsz_model::rig::Rig;
use rsz_physics::VehicleDefinition;
use rsz_physics::definition::DefinitionError;
use rsz_vehicle_def::VehicleDef;
use rsz_vehicle_def::mmd::Mmd;

use crate::animation::Parts;
use crate::animation::interior::Interior;
use crate::animation::look::Look;
use crate::destination::Sign;
use crate::own_wipers;

/// A type of vehicles: its definition, and what was found in its model.
#[derive(Clone, Debug)]
pub struct Stock {
    /// Its folder in `dynamic/`, empty or with a `/` at the end.
    pub folder: String,
    /// The name of its files.
    pub type_name: String,
    /// How it drives.
    pub definition: Arc<VehicleDefinition>,
    /// How it looks and sounds.
    pub mmd: Mmd,
    /// The parts of its model which move.
    pub parts: Parts,
    /// The parts which are shown or hidden.
    pub look: Look,
    /// The board with its destination.
    pub sign: Option<Sign>,
    /// Its compartments and its cabs seen from outside.
    pub interior: Interior,
}

/// The models of a type of vehicles.
#[derive(Clone, Copy, Debug)]
pub struct StockModels<'m> {
    /// The vehicle.
    pub main: &'m Model,
    /// Its simple interior.
    pub interior: Option<&'m Model>,
    /// What moves the model of the vehicle: its clips. Nothing where nobody looked for them.
    pub rig: Option<&'m Rig>,
}

impl Stock {
    /// Of the definition read from the files. Without the models, as on a server, every part the definition speaks of is taken to
    /// be there.
    pub fn new(
        definition: VehicleDef,
        models: Option<StockModels<'_>>,
    ) -> Result<Arc<Self>, DefinitionError> {
        let has_own_wipers = own_wipers::has_own(&definition);
        let VehicleDef {
            folder,
            type_name,
            fiz,
            mmd,
        } = definition;
        let definition = VehicleDefinition::new(&type_name, fiz)?;
        let main = models.map(|models| models.main);
        let interior = models.and_then(|models| models.interior);
        let mut parts = Parts::find(&mmd.models, &definition, main);
        if has_own_wipers {
            parts.wipers = own_wipers::OWN_WIPERS;
        }
        if let Some(rig) = models.and_then(|models| models.rig) {
            parts.keep_clips(|name| rig.clip(name).is_some());
        }
        Ok(Arc::new(Self {
            parts,
            look: main.map_or_else(Look::whole, |main| Look::find(main, interior)),
            sign: main.and_then(Sign::find),
            interior: Interior::find(interior, main),
            folder,
            type_name,
            definition,
            mmd,
        }))
    }

    /// Where the wheels clatter over the joints, along the vehicle from its middle \[m\].
    pub fn wheel_places(&self) -> impl Iterator<Item = f64> + '_ {
        self.mmd
            .sounds
            .wheel_clatter
            .iter()
            .map(|wheel| f64::from(wheel.along))
    }
}
