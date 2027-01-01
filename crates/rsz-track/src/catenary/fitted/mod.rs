// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The brackets and portals of a scenery put together of the parts of an installation.
//!
//! [`super::cantilever`] knows how a bracket is put together, here is what the scenery says of it: where it stands, what else is on its
//! pole, how the temperature has turned it, what is left of it and which textures it has. What comes out is a list of models with their
//! places ([`ScenePart`]) and the cords, which have no models, as shapes.
//!
//! Nothing of this is worked out as a scenery is read: [`Catenary::fitted`] does it for the brackets of one pole when they are to be
//! drawn. Without the catalogue there is no [`Stock`], and [`Catenary::bracket`] draws them in code.

mod anchor;
mod cords;
mod ends;
mod fallen;
mod group;
mod job;
mod portal;
mod skins;
mod stock;
mod swing;
mod tied;
mod wreck;

use std::sync::Arc;

use rsz_core::glam::{DMat4, DVec3};
use rsz_core::math::{atan2, cos, sin};

use super::cantilever::Placed;
use super::look::Detail;
use super::scene::Catenary;
use super::shape::WireShape;
use super::solid::Shape;

pub(super) use anchor::{Anchoring, Stand};
pub use stock::{Marks, Stock};
pub(super) use wreck::luck;

/// The arms which hold two contact wires wider apart than the type of the line, and how far, metres.
const WIDE_ARMS: [&str; 2] = ["6207-", "6208-"];
const WIDE: f64 = 0.10;

/// A model which is a part of the line.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenePart {
    /// The path of the model from the folder of the models.
    pub model: String,
    /// Its texture; empty for its own.
    pub skin: String,
    /// Where it is, in the scenery.
    pub at: DMat4,
}

/// How brackets are asked for.
#[derive(Clone, Copy, Debug)]
pub struct Asked<'a> {
    /// The brackets turn by it, degrees.
    pub temperature: f64,
    /// How the wires hang.
    pub shape: &'a WireShape,
    /// The shapes are against it.
    pub origin: DVec3,
    /// The cords are finer from near. From afar there are no parts at all.
    pub detail: Detail,
}

/// A bracket, or what else is put together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fitted {
    /// The models.
    pub parts: Vec<ScenePart>,
    /// What has no model, against the origin asked for.
    pub shapes: Vec<Shape>,
    /// The pole is among the parts.
    pub pole: bool,
}

/// The axes of a bracket in the scenery: X along the track, Y level to the support, Z up, from the axis of the contact wires.
#[derive(Clone, Copy, Debug)]
struct Frame {
    wire: DVec3,
    /// The level direction to the support, atan2(x, z).
    heading: f64,
    sine: f64,
    cosine: f64,
}

impl Frame {
    fn new(wire: DVec3, toward: DVec3) -> Self {
        Self::turned(wire, atan2(toward.x, toward.z))
    }

    fn turned(wire: DVec3, heading: f64) -> Self {
        Self {
            wire,
            heading,
            sine: sin(heading),
            cosine: cos(heading),
        }
    }

    /// X of the bracket in the scenery.
    fn along(&self) -> DVec3 {
        DVec3::new(-self.cosine, 0.0, self.sine)
    }

    /// Y of the bracket in the scenery.
    fn out(&self) -> DVec3 {
        DVec3::new(self.sine, 0.0, self.cosine)
    }

    fn to_scene(self, at: DVec3) -> DVec3 {
        self.wire + self.along() * at.x + self.out() * at.y + DVec3::Y * at.z
    }

    fn to_local(self, at: DVec3) -> DVec3 {
        let offset = at - self.wire;
        DVec3::new(offset.dot(self.along()), offset.dot(self.out()), offset.y)
    }

    fn place(&self, placed: &Placed) -> DMat4 {
        DMat4::from_translation(self.wire) * placed.in_scenery(self.heading)
    }
}

impl Catenary {
    /// How far from each other the arms of a bracket hold two contact wires, metres. 0: as the type of the line has them.
    pub(super) fn held_apart(&self, index: usize) -> f64 {
        let entry = &self.suspensions[index].entry;
        let Some(stock) = &self.stock else { return 0.0 };
        let Some(scheme) = stock.catalogue.schemes.get(&(entry.card, entry.execution)) else {
            return 0.0;
        };
        let wide = scheme.roles.iter().any(|(role, own)| {
            let given = entry.overrides.iter().rfind(|(other, _)| other == role);
            let part = given.map_or(own, |(_, part)| part);
            WIDE_ARMS.iter().any(|family| part.starts_with(family))
        });
        if wide { WIDE } else { 0.0 }
    }

    /// The points of the models of some parts, see [`Stock::MARKED`]. Without them cords are tied where such parts usually have them.
    pub fn set_marks(&mut self, marks: Marks) {
        if let Some(stock) = &mut self.stock {
            Arc::make_mut(stock).marks = marks;
        }
    }

    /// The parts, if there are any.
    pub fn stock(&self) -> Option<&Stock> {
        self.stock.as_deref()
    }

    /// The parts, if they are to be seen: see [`Catenary::shows_parts`].
    fn shown_stock(&self) -> Option<&Stock> {
        self.stock().filter(|_| self.shows_parts)
    }

    /// Whether the bracket of a suspension turns with the temperature: one of a chain which is held fast in its middle.
    pub fn turns(&self, index: usize) -> bool {
        let other = self.temperature + 10.0;
        let shift = |temperature| {
            self.suspensions
                .get(index)
                .and_then(|held| self.shift_at(held, temperature))
        };
        self.shown_stock().is_some()
            && shift(other).is_some_and(|there| shift(self.temperature) != Some(there))
    }

    /// The folder of the models of the parts, if the lines are put together of them.
    pub fn models(&self) -> Option<&str> {
        self.stock().map(|stock| &*stock.catalogue.models)
    }

    /// The brackets of the pole of a suspension, each with its number and its parts: those of the whole pole for the first one of them,
    /// which puts the pole, and nothing for the others. None for a bracket which can't be put together: that is for
    /// [`Catenary::bracket`].
    pub fn fitted(&self, index: usize, asked: &Asked<'_>) -> Vec<(usize, Option<Fitted>)> {
        let Some(stock) = self.shown_stock().filter(|_| group::is_near(asked.detail)) else {
            return vec![(index, None)];
        };
        group::Group {
            line: self,
            stock,
            asked,
        }
        .assemble(index)
    }

    /// The number of the suspension which puts the pole of another one: the first of those on it.
    pub fn first_on_pole(&self, index: usize) -> usize {
        self.stock().map_or(index, |stock| stock.first_on_pole(index))
    }
}
