// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.h, world/catenary_cantilever.cpp
//! Brackets put together from the parts of a catalogue.
//!
//! The catalogue (`data/traction_cantilevers.txt` and `data/traction_supports.txt` of an installation) has the parts with their sizes,
//! the cards with the part of every role, and the ways of assembly: steps like "a tube from here, tangent to that eye" or "the hole of
//! the stay which fits best". The solver knows no bracket by itself. What comes out is a list of [`Placed`]: which model stands where.
//!
//! Axes: zero on the axis of the contact wires, X along the track, Y level towards the support, Z up; metres.

mod arms;
mod build;
mod catalog;
mod fit;
mod parse;
mod plane;
mod pole;
mod sign;
mod solve;
mod steps;
mod tee;

pub use catalog::{Arm, Beam, Catalogue, Item, Mast, Member, Mount, Part, Pole, Registration, Rules, Scheme};
pub use plane::Flat;
pub use pole::{OnPole, Side, share_consoles, share_umbrella};
pub use solve::{Input, Overrides, solve};
pub use steps::{Op, Step, Term, Word};

use std::collections::BTreeMap;

use rsz_core::glam::{DMat3, DMat4, DVec3};

pub(super) use parse::to_number;

/// A part of a bracket in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// What it is for.
    pub role: String,
    /// Its number.
    pub part: String,
    /// The path of its model, when it isn't the one of the part.
    pub model: String,
    /// Where its zero is.
    pub position: [f64; 3],
    /// By rows; the columns are the axes of the part.
    pub rotation: [f64; 9],
    /// Along its own axes.
    pub scale: [f64; 3],
}

impl Placed {
    pub(super) fn new(role: &str, part: &str, position: [f64; 3]) -> Self {
        Self {
            role: role.to_owned(),
            part: part.to_owned(),
            model: String::new(),
            position,
            rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        }
    }

    /// A point of the part in the axes of the bracket, without the scale.
    pub fn point(&self, at: [f64; 3]) -> [f64; 3] {
        let r = &self.rotation;
        std::array::from_fn(|row| {
            self.position[row] + r[row * 3] * at[0] + r[row * 3 + 1] * at[1] + r[row * 3 + 2] * at[2]
        })
    }

    /// As a model of the scenery stands: from its own axes (X, Y up, Z) to those of the scenery, from the axis of the contact wires.
    /// `heading` is the level direction to the support, atan2(x, z).
    pub fn in_scenery(&self, heading: f64) -> DMat4 {
        // x = -X, y = Z, z = Y, for the model and for where it stands
        let r = &self.rotation;
        let rows =
            DMat3::from_cols_array(&[r[0], -r[2], -r[1], -r[6], r[8], r[7], -r[3], r[5], r[4]]).transpose();
        let turned = DMat3::from_rotation_y(heading);
        let at = turned * DVec3::new(-self.position[0], self.position[2], self.position[1]);
        let scale = DVec3::new(self.scale[0], self.scale[2], self.scale[1]);
        DMat4::from_translation(at) * DMat4::from_mat3(turned * rows * DMat3::from_diagonal(scale))
    }
}

/// A bracket put together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solved {
    /// Its parts.
    pub parts: Vec<Placed>,
    /// What doesn't fit by the rules; the parts are there all the same.
    pub warnings: Vec<String>,
    /// Numbers the steps left, as `strut.overhang` or `mount.stay`.
    pub values: BTreeMap<String, f64>,
}

impl Solved {
    /// The part of a role.
    pub fn find(&self, role: &str) -> Option<&Placed> {
        self.parts.iter().find(|placed| placed.role == role)
    }
}
