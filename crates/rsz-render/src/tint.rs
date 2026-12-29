// SPDX-License-Identifier: MPL-2.0
//! Colours as authored, made ready for the card once instead of in every frame.

use glam::Vec3;

/// A colour as authored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    /// As it was given, sRGB.
    pub authored: Vec3,
    linear: Vec3,
    brightest: f32,
}

impl Tint {
    /// Of a colour, sRGB.
    pub fn new(authored: Vec3) -> Self {
        let colour = authored.max(Vec3::ZERO);
        Self {
            authored,
            linear: colour.powf(2.2),
            brightest: colour.max_element().max(1e-4),
        }
    }

    /// The linear colour a texture is multiplied by when it is so bright: as the colour itself, if nothing else is said.
    pub fn with(&self, brightness: Option<f32>) -> Vec3 {
        self.linear * (brightness.unwrap_or(self.brightest) / self.brightest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_linear_and_as_bright_as_asked() {
        let tint = |colour, brightness| Tint::new(colour).with(brightness);
        assert!((tint(Vec3::ONE, None) - Vec3::ONE).length() < 1e-6);
        assert!((tint(Vec3::splat(0.5), Some(0.5)) - Vec3::splat(0.5_f32.powf(2.2))).length() < 1e-6);
        assert!((tint(Vec3::splat(0.5), Some(1.0)) - Vec3::splat(2.0 * 0.5_f32.powf(2.2))).length() < 1e-6);
        assert!(tint(Vec3::ZERO, None).is_finite());
    }
}
