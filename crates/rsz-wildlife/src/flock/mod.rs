// SPDX-License-Identifier: MPL-2.0
//! Birds in the air near the observer. They are only a picture: each computer has its own, and nothing depends on them.

mod raven;
mod sparrow;
#[cfg(test)]
mod tests;

pub use raven::{RavenSettings, Ravens};
pub use sparrow::{SparrowSettings, Sparrows};

use rsz_core::glam::DVec3;

use crate::input::{Sky, Train, Wire};

/// The world around the birds in a frame.
#[derive(Clone, Copy, Debug)]
pub struct Air<'a> {
    /// The train of the player: no birds without one.
    pub train: Option<&'a Train<'a>>,
    /// The spans of the contact wire near the line ahead, up to some 250 m from the train. More of them only cost time.
    pub wires: &'a [Wire],
    pub camera: DVec3,
    pub sky: &'a Sky,
}
