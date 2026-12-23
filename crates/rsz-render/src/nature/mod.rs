// SPDX-License-Identifier: MPL-2.0
//! What grows and what it grows on: fields of grass, terrain of heights with layers of materials, trees which sway, tracks which pass
//! into the ground.
//!
//! Nothing of it is there yet. The surfaces ask `shaders/nature/surface.wgsl` once [`Switches`](crate::effects::Switches) `SWAY` or
//! `TRACK` is on.

use std::marker::PhantomData;

use crate::effects::Effect;
use crate::settings::Quality;
#[cfg(test)]
use crate::shaders::Program;

/// How much grows, and how it moves.
#[derive(Clone, Debug, PartialEq)]
pub struct NatureSettings {}

impl NatureSettings {
    /// Those of a level of quality.
    pub fn of(_quality: Quality) -> Self {
        Self {}
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        self
    }
}

impl Default for NatureSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct NatureInput<'a> {
    #[doc(hidden)]
    pub nothing: PhantomData<&'a ()>,
}

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Nature {}

impl Effect for Nature {
    fn name(&self) -> &'static str {
        "nature"
    }
}

/// The programs of this effect, for the tests which check them all.
#[cfg(test)]
pub(crate) const PROGRAMS: &[Program] = &[];
