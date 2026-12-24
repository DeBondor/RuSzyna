// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14frame.cpp (setup_contact_shadows) and the
// settings gfx.contactshadows of utilities/Globals.cpp
//! Small shadows where things touch: a knob on the desk, a bolt on a rail, a wheel on the ground.
//!
//! The maps of the shadows are too coarse for them. Here each lit surface follows a short ray towards the light through the depth of
//! the picture (`shaders/contact/surface.wgsl`), so only what is in the picture casts such a shadow. It draws nothing of its own and
//! keeps nothing: it asks for the early depth and gives some numbers to the frame.

use glam::Vec4;

use crate::effects::{Effect, Needs, Switches};
use crate::gpu::Gpu;
use crate::settings::{Quality, Settings};

/// How the small shadows are looked for.
#[derive(Clone, Debug, PartialEq)]
pub struct ContactSettings {
    /// Steps of the ray towards the sun or the moon, up to 64; 0: there are none of these shadows at all.
    pub steps: u32,
    /// Steps of the ray towards a lamp, up to 64.
    pub lamp_steps: u32,
    /// Lamps a pixel follows a ray to, up to 8: the first ones which light it noticeably. 0: none.
    pub lamps: u32,
    /// Length of a ray, metres, 0.05 to 5.
    pub length: f32,
    /// Farther away than this there are none, metres, 1 to 1000.
    pub range: f32,
}

impl ContactSettings {
    /// Those of a level of quality.
    pub fn of(quality: Quality) -> Self {
        let (steps, lamp_steps, lamps) = match quality {
            Quality::Low | Quality::Medium => (0, 0, 0),
            Quality::High => (8, 0, 0),
            Quality::Ultra => (16, 12, 4),
        };
        Self {
            steps,
            lamp_steps,
            lamps,
            length: 0.5,
            range: 50.0,
        }
    }

    /// None of them, whatever the level.
    pub fn nothing() -> Self {
        Self::of(Quality::Low)
    }

    /// With each number in the range the effect takes.
    pub(crate) fn checked(self) -> Self {
        let number = |value: f32, otherwise: f32, least: f32, most: f32| {
            if value.is_finite() { value } else { otherwise }.clamp(least, most)
        };
        Self {
            steps: self.steps.min(64),
            lamp_steps: self.lamp_steps.min(64),
            lamps: self.lamps.min(8),
            length: number(self.length, 0.5, 0.05, 5.0),
            range: number(self.range, 50.0, 1.0, 1000.0),
        }
    }

    fn on(&self) -> bool {
        self.steps > 0 || (self.lamps > 0 && self.lamp_steps > 0)
    }
}

impl Default for ContactSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the shaders get: `frame.contact` and `frame.contact_more`. `phase`: which part of a step the rays begin with, another one in each
/// frame when the frames are blended, else 0.
pub(crate) fn numbers(gpu: &Gpu, settings: &ContactSettings, phase: f32) -> [Vec4; 2] {
    if !settings.on() || !gpu.takes_effects() {
        return [Vec4::ZERO; 2];
    }
    [
        Vec4::new(
            settings.length,
            settings.range,
            settings.steps as f32,
            settings.lamp_steps as f32,
        ),
        Vec4::new(settings.lamps as f32, phase, 0.0, 0.0),
    ]
}

/// The effect.
#[derive(Debug, Default)]
pub(crate) struct Contact;

impl Effect for Contact {
    fn name(&self) -> &'static str {
        "contact shadows"
    }

    fn needs(&self, gpu: &Gpu, settings: &Settings) -> Needs {
        if !settings.contact.on() || !gpu.takes_effects() {
            return Needs::default();
        }
        Needs {
            early_depth: true,
            depth: true,
            switches: Switches::CONTACT,
            ..Needs::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_are_in_range_and_nothing_is_nothing() {
        for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
            let settings = ContactSettings::of(quality);
            assert_eq!(settings.clone().checked(), settings);
        }
        assert!(!ContactSettings::nothing().on());
        let wrong = ContactSettings {
            steps: u32::MAX,
            lamp_steps: 1000,
            lamps: 1000,
            length: f32::NAN,
            range: -1.0,
        }
        .checked();
        assert_eq!((wrong.steps, wrong.lamp_steps, wrong.lamps), (64, 64, 8));
        assert_eq!((wrong.length, wrong.range), (0.5, 1.0));
    }
}
