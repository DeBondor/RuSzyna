// SPDX-License-Identifier: MPL-2.0
//! What is on the glass of a cab: water which runs, wipers, snow, dirt.
//!
//! There are plain drops which follow the rain (`shaders/windscreen/plain.wgsl`). For more the surfaces ask `surface.wgsl` there once
//! [`Switches`](crate::effects::Switches) `GLASS` is on.

use std::marker::PhantomData;

use crate::effects::Effect;
use crate::settings::Quality;
#[cfg(test)]
use crate::shaders::Program;

/// What is on the glass of a cab.
#[derive(Clone, Debug, PartialEq)]
pub struct WindscreenSettings {}

impl WindscreenSettings {
    /// Those of a level of quality.
    pub fn of(_quality: Quality) -> Self {
        Self {}
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        self
    }
}

impl Default for WindscreenSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindscreenInput<'a> {
    #[doc(hidden)]
    pub nothing: PhantomData<&'a ()>,
}

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Windscreen {}

impl Effect for Windscreen {
    fn name(&self) -> &'static str {
        "windscreen"
    }
}

/// The programs of this effect, for the tests which check them all.
#[cfg(test)]
pub(crate) const PROGRAMS: &[Program] = &[];
