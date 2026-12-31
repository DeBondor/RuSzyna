// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_fit.cpp
//! How a model which wasn't made for it is hung on the arm of a pole.
//!
//! The original writes a new text of the model for that, with everything in its place. Here the model stays as it is, and what this gives
//! is a transform, which parts are lit, and where the light is. The numbers are in the axes of the text models, `z` up, as the catalogue has
//! them; a [`Model`] has `y` up.

use rsz_core::glam::{DMat4, DVec3, DVec4};
use rsz_model::{Kind, Model, SubmodelId};

/// Which way a model reaches out from its spigot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs, reason = "each is what it says")]
pub enum FitAxis {
    #[default]
    PlusX,
    MinusX,
    PlusY,
    MinusY,
}

impl FitAxis {
    /// By its word in the catalogue.
    pub fn named(word: &str) -> Option<Self> {
        Some(match word {
            "+x" => Self::PlusX,
            "-x" => Self::MinusX,
            "+y" => Self::PlusY,
            "-y" => Self::MinusY,
            _ => return None,
        })
    }
}

/// How a model is hung.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LampFit {
    /// Its axis from the spigot to its far end, which is laid along the arm.
    pub axis: FitAxis,
    /// The point which goes on the end of the arm, metres.
    pub spigot: DVec3,
    /// Its part shown with the light on; empty for none.
    pub lit: String,
    /// Its part shown with the light off; empty for none.
    pub unlit: String,
}

/// A model as it is hung: `x` along the arm from its end, `z` up, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitMeasure {
    /// The box around it.
    pub low: DVec3,
    /// The box around it.
    pub high: DVec3,
    /// Where the light comes out: the middle of the bottom of its lit part, or of all of it where it has none.
    pub lamp: DVec3,
}

/// From the axes of a [`Model`] to those of a text model. It is its own inverse.
pub(super) const TO_TEXT: DMat4 = DMat4::from_cols(
    DVec4::new(-1.0, 0.0, 0.0, 0.0),
    DVec4::new(0.0, 0.0, 1.0, 0.0),
    DVec4::new(0.0, 1.0, 0.0, 0.0),
    DVec4::W,
);

/// The box of the points of these submodels under a transform.
fn box_of(model: &Model, parts: impl Iterator<Item = SubmodelId>, transform: DMat4) -> Option<[DVec3; 2]> {
    let places = model.rest_transforms();
    let mut found: Option<[DVec3; 2]> = None;
    for id in parts {
        let place = transform * TO_TEXT * places[id.index()].as_dmat4();
        let mut add = |point: rsz_core::glam::Vec3| {
            let point = place.transform_point3(point.as_dvec3());
            let [low, high] = found.unwrap_or([point; 2]);
            found = Some([low.min(point), high.max(point)]);
        };
        match &model[id].kind {
            Kind::Mesh(geometry) => geometry.vertices().iter().for_each(|vertex| add(vertex.position)),
            Kind::Stars(stars) => stars.iter().for_each(|star| add(star.position)),
            _ => {}
        }
    }
    found
}

fn all(model: &Model) -> impl Iterator<Item = SubmodelId> + '_ {
    model.iter().map(|(id, _)| id)
}

impl LampFit {
    /// The transform which hangs the model: from its axes to those of the end of the arm, both with `z` up.
    pub fn transform(&self) -> DMat4 {
        // about the upright alone
        let (x, y) = match self.axis {
            FitAxis::PlusX => (DVec3::X, DVec3::Y),
            FitAxis::MinusX => (DVec3::NEG_X, DVec3::NEG_Y),
            FitAxis::PlusY => (DVec3::NEG_Y, DVec3::X),
            FitAxis::MinusY => (DVec3::Y, DVec3::NEG_X),
        };
        let turn = DMat4::from_cols(x.extend(0.0), y.extend(0.0), DVec4::Z, DVec4::W);
        turn * DMat4::from_translation(-self.spigot)
    }

    /// How large the model is as it is hung. None for one without points.
    pub fn measure(&self, model: &Model) -> Option<FitMeasure> {
        let transform = self.transform();
        let [low, high] = box_of(model, all(model), transform)?;
        let lit = model.find(&self.lit).filter(|_| !self.lit.is_empty());
        let lit = lit.and_then(|lit| box_of(model, model.branch(lit), transform));
        let [least, most] = lit.unwrap_or([low, high]);
        let middle = (least + most) * 0.5;
        Some(FitMeasure {
            low,
            high,
            lamp: middle.with_z(least.z),
        })
    }

    /// How a model is hung, guessed: along the longer of its sides, from the end nearer to its origin; its parts are those which are named
    /// `light_on...` and `light_off...`.
    pub fn guess(model: &Model) -> Self {
        let named = |start: &str| {
            let mut names = model.iter().map(|(_, submodel)| &submodel.name);
            let found = names.find(|name| name.to_lowercase().starts_with(start));
            found.cloned().unwrap_or_default()
        };
        let mut fit = Self {
            lit: named("light_on"),
            unlit: named("light_off"),
            ..Self::default()
        };
        let Some([low, high]) = box_of(model, all(model), DMat4::IDENTITY) else {
            return fit;
        };
        let size = high - low;
        let along = usize::from(size.y > size.x);
        let across = 1 - along;
        let from_low = low[along].abs() <= high[along].abs();
        fit.axis = match (along, from_low) {
            (0, true) => FitAxis::PlusX,
            (0, false) => FitAxis::MinusX,
            (_, true) => FitAxis::PlusY,
            (_, false) => FitAxis::MinusY,
        };
        fit.spigot[along] = if from_low { low[along] } else { high[along] };
        fit.spigot[across] = 0.5 * (low[across] + high[across]);
        let holds_origin = low.z <= 0.0 && high.z >= 0.0;
        fit.spigot.z = if holds_origin { 0.0 } else { 0.5 * (low.z + high.z) };
        fit
    }
}
