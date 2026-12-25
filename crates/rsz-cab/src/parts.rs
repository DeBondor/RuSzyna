// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Gauge.cpp (find_submodel), vehicle/Button.cpp (Load)
//! Which submodels the models of a cab have, and where.
//!
//! Whether a control works depends on its submodel in many places: a horn nobody drew can't be blown. So whoever runs a cab needs
//! the names of the submodels, also a server without pictures.

use std::collections::BTreeMap;

use rsz_core::glam::Vec3;
use rsz_model::Model;

/// A submodel nearer to the middle of its model than this \[m\] probably has its place in its points and not in its transform.
const UNPLACED: f32 = 1.0;

/// Where a submodel is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    /// By its transform.
    origin: Vec3,
    /// The middle of its points, if it has any.
    middle: Option<Vec3>,
}

/// Which model of the vehicle a submodel of a cab is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whence {
    /// That of the cab.
    Cab,
    /// The simple interior.
    Interior,
    /// The vehicle seen from outside.
    Outside,
}

/// The submodels of the models a cab looks into for its controls and lamps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CabParts {
    /// The places by the names in small letters, in the frame of the model.
    places: BTreeMap<String, Place>,
    /// Those of the simple interior which the model of the cab hasn't got.
    inside: BTreeMap<String, Place>,
    /// Those only a lamp may use: the parts of the vehicle seen from outside.
    outside: BTreeMap<String, Place>,
    /// Every name counts as there.
    is_everything: bool,
}

impl CabParts {
    /// The models a cab is made of: its own one, then the simple interior of the vehicle. `outside` is the vehicle itself, where
    /// only lamps are looked for.
    pub fn of_models<'m>(cab: impl IntoIterator<Item = &'m Model>, outside: Option<&'m Model>) -> Self {
        let mut parts = Self::default();
        for model in cab {
            gather(model, &mut parts.places);
        }
        if let Some(model) = outside {
            gather(model, &mut parts.outside);
        }
        parts
    }

    /// The models a vehicle has for a cab, in the order they are looked into.
    pub fn of_vehicle(cab: Option<&Model>, interior: Option<&Model>, outside: Option<&Model>) -> Self {
        let mut parts = Self::of_models(cab, outside);
        if let Some(model) = interior {
            gather(model, &mut parts.inside);
        }
        parts
    }

    /// The model a submodel is in: the first which has it. None if there is none, or nobody looked.
    pub fn whence(&self, name: &str) -> Option<Whence> {
        let name = name.to_ascii_lowercase();
        let models = [
            (&self.places, Whence::Cab),
            (&self.inside, Whence::Interior),
            (&self.outside, Whence::Outside),
        ];
        let mut found = models
            .into_iter()
            .filter(|(places, _)| places.contains_key(&name));
        found.next().map(|(_, whence)| whence)
    }

    /// Submodels by their names, all in the middle of the cab.
    pub fn of_names<'n>(names: impl IntoIterator<Item = &'n str>) -> Self {
        let places = names
            .into_iter()
            .map(|name| (name.to_ascii_lowercase(), Place::default()));
        Self {
            places: places.collect(),
            ..Self::default()
        }
    }

    /// Whatever the definition names is there, but for the submodels of a switched state: for a cab without its models.
    pub fn everything() -> Self {
        Self {
            is_everything: true,
            ..Self::default()
        }
    }

    /// Whether a submodel is there for a control.
    pub fn has(&self, name: &str) -> bool {
        (self.is_everything && !name.ends_with("_on"))
            || matches!(self.whence(name), Some(Whence::Cab | Whence::Interior))
    }

    /// Whether it is there for a lamp.
    pub fn has_for_lamp(&self, name: &str) -> bool {
        self.is_everything || self.whence(name).is_some()
    }

    /// Where a control is \[m\], in the frame of its model.
    pub fn place(&self, name: &str) -> Option<Vec3> {
        let name = name.to_ascii_lowercase();
        let place = self.places.get(&name).or_else(|| self.inside.get(&name))?;
        Some(match place.middle {
            Some(middle) if place.origin.length() < UNPLACED => middle,
            _ => place.origin,
        })
    }

    /// Where a lamp is \[m\]: always by its points, for lamps are seldom placed by their transforms.
    pub fn place_of_lamp(&self, name: &str) -> Option<Vec3> {
        let name = name.to_ascii_lowercase();
        let mut models = [&self.places, &self.inside, &self.outside].into_iter();
        let place = models.find_map(|places| places.get(&name))?;
        Some(place.middle.unwrap_or(place.origin))
    }
}

fn gather(model: &Model, places: &mut BTreeMap<String, Place>) {
    let transforms = model.rest_transforms();
    for ((_, submodel), transform) in model.iter().zip(&transforms) {
        let name = submodel.name.to_ascii_lowercase();
        // the first of one name counts
        if name.is_empty() || places.contains_key(&name) {
            continue;
        }
        let vertices = submodel
            .geometry()
            .map_or(&[][..], |geometry| geometry.vertices());
        let sum: Vec3 = vertices.iter().map(|vertex| vertex.position).sum();
        let middle = (!vertices.is_empty()).then(|| sum / vertices.len() as f32);
        let place = Place {
            origin: transform.transform_point3(Vec3::ZERO),
            middle: middle.map(|middle| transform.transform_point3(middle)),
        };
        places.insert(name, place);
    }
}

#[cfg(test)]
mod tests {
    use rsz_model::Submodel;

    use super::*;

    #[test]
    fn names_are_found_in_any_case_and_lamps_look_further() {
        let mut cab = Model::default();
        cab.add(None, Submodel::new("Lever", rsz_model::Kind::Group));
        let mut vehicle = Model::default();
        vehicle.add(None, Submodel::new("lamp_on", rsz_model::Kind::Group));
        let parts = CabParts::of_models([&cab], Some(&vehicle));
        assert!(parts.has("lever") && parts.has("LEVER") && !parts.has("lamp_on"));
        assert!(parts.has_for_lamp("lamp_on") && parts.has_for_lamp("lever"));
        assert_eq!(parts.place("lever"), Some(Vec3::ZERO));
        assert_eq!(parts.place_of_lamp("lamp_ON"), Some(Vec3::ZERO));
        assert_eq!(parts.place("lamp_on"), None);
        assert_eq!(parts.place("nothing"), None);
        let interior = vehicle.clone();
        let parts = CabParts::of_vehicle(Some(&cab), Some(&interior), Some(&vehicle));
        assert!(parts.has("Lamp_on"), "a control may be in the simple interior");
        assert_eq!(parts.whence("LAMP_on"), Some(Whence::Interior));
        assert_eq!(parts.whence("lever"), Some(Whence::Cab));
        assert_eq!(parts.whence("nothing"), None);
        assert!(CabParts::everything().has("nothing") && !CabParts::everything().has("nothing_on"));
    }
}
